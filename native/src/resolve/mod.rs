mod extractors;

use crate::{
    config::config,
    hls,
    model::{Event, Signal},
    net,
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use extractors::Action;
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::PathBuf,
    sync::{
        Arc, Condvar, LazyLock, Mutex, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use url::Url;

const WORKERS: usize = 3;
const MAX_PAGE: usize = 1_000_000;
const MAX_MANIFEST: usize = 512 * 1024;
const SIGNAL_TIMEOUT: Duration = Duration::from_secs(14);

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Extractor {
    IframeSource,
    CdnPeer,
    Playback,
    RedirectPlayer,
    Econfig,
    WrappedPlayer,
    Source,
    Browser,
}

#[derive(Deserialize)]
struct Provider {
    hosts: Vec<String>,
    extractor: Extractor,
    #[serde(default)]
    browser_fallback: bool,
    #[serde(default)]
    player_frames: Vec<String>,
    iframe: Option<String>,
    #[serde(default)]
    expand: Vec<String>,
    #[serde(default)]
    routes: HashMap<String, String>,
}

#[derive(Deserialize)]
struct SavedChannel {
    name: String,
    url: String,
    transport_stream: bool,
}

#[derive(Deserialize)]
struct OfficialChannel {
    name: String,
    url: String,
}

#[derive(Deserialize)]
struct Settings {
    provider: Vec<Provider>,
    saved_channel: Vec<SavedChannel>,
    #[serde(default)]
    official_channel: Vec<OfficialChannel>,
    #[serde(default)]
    channel: Vec<Channel>,
}

#[derive(Deserialize)]
pub struct Channel {
    pub key: String,
    pub name: String,
    pub references: Vec<String>,
}

pub fn channels() -> &'static [Channel] {
    &settings().channel
}

fn settings() -> &'static Settings {
    static SETTINGS: LazyLock<Settings> = LazyLock::new(|| {
        toml::from_str(include_str!("../../../config/resolvers.toml"))
            .expect("config/resolvers.toml")
    });
    &SETTINGS
}

fn providers() -> &'static [Provider] {
    &settings().provider
}

pub fn saved_channels() -> Vec<Signal> {
    settings()
        .saved_channel
        .iter()
        .enumerate()
        .map(|(index, entry)| Signal {
            id: format!("tnt-{}", index + 1),
            label: entry.name.clone(),
            embed_url: entry.url.clone(),
            kind: "saved-channel".into(),
            weight: index as u16,
        })
        .collect()
}

fn tnt_official_channels() -> impl Iterator<Item = (&'static str, Url)> {
    settings().official_channel.iter().filter_map(|entry| {
        Url::parse(&entry.url)
            .ok()
            .filter(net::valid_https)
            .map(|url| (entry.name.as_str(), url))
    })
}

pub fn tnt_channels() -> Vec<Signal> {
    let mut signals: Vec<_> = tnt_official_channels()
        .enumerate()
        .map(|(index, (name, url))| Signal {
            id: format!("official-tnt-{}", index + 1),
            label: format!("{name} (oficial)"),
            embed_url: url.to_string(),
            kind: "official".into(),
            weight: index as u16,
        })
        .collect();
    let offset = signals.len() as u16;
    signals.extend(
        saved_channels()
            .into_iter()
            .enumerate()
            .map(|(index, mut signal)| {
                signal.weight = offset + index as u16;
                signal
            }),
    );
    signals
}

fn provider(url: &Url) -> Option<&'static Provider> {
    let host = url.host_str()?;
    providers()
        .iter()
        .find(|provider| provider.hosts.iter().any(|name| name == host))
}

pub fn webview_permitted(url: &Url) -> bool {
    net::valid_https(url)
        && provider(url)
            .is_some_and(|entry| entry.extractor == Extractor::Browser || entry.browser_fallback)
}

pub fn webview_player_request(embed: &Url, target: &Url) -> bool {
    target == embed
        || provider(embed).is_some_and(|entry| {
            entry
                .player_frames
                .iter()
                .filter_map(|base| Url::parse(base).ok())
                .any(|base| {
                    net::valid_https(target)
                        && target.origin() == base.origin()
                        && target.path().starts_with(base.path())
                })
        })
}

fn decode(value: &str) -> Option<String> {
    if value.len() > 4096 {
        return None;
    }
    String::from_utf8(
        STANDARD
            .decode(value)
            .or_else(|_| STANDARD_NO_PAD.decode(value))
            .ok()?,
    )
    .ok()
}

pub fn normalize(raw: &str) -> Option<Url> {
    let raw = raw.trim();
    let mut decoded = None;
    if Url::parse(raw).is_err() && !raw.starts_with('/') {
        decoded = decode(raw);
    }
    let raw = decoded.as_deref().unwrap_or(raw);
    let parsed = Url::parse(raw).ok();
    let query = parsed
        .as_ref()
        .and_then(Url::query)
        .or_else(|| raw.strip_prefix("/embed/eventos.html?"));
    let unwrapped = match query {
        Some(query) => {
            let encoded =
                url::form_urlencoded::parse(query.as_bytes()).find(|(name, _)| name == "r");
            if let Some((_, value)) = encoded {
                Some(Url::parse(&decode(&value.replace(' ', "+"))?).ok()?)
            } else {
                None
            }
        }
        None => None,
    };
    unwrapped.or(parsed).filter(net::valid_https)
}

pub fn signals(event: &Event) -> Vec<Signal> {
    let mut signals = event.signals.clone();
    let mut seen = HashSet::new();
    for reference in &event.references {
        let Some(url) = normalize(reference) else {
            if seen.insert(reference.clone()) {
                signals.push(agenda_signal(
                    reference.clone(),
                    "Referencia inválida".into(),
                    0,
                ));
            }
            continue;
        };
        let mut routes = vec![url.clone()];
        if let Some(provider) = provider(&url) {
            if provider.expand.iter().any(|path| path == url.path())
                && url
                    .query_pairs()
                    .any(|(key, value)| key == "stream" && !value.is_empty())
            {
                routes.extend(
                    provider
                        .expand
                        .iter()
                        .filter(|path| path.as_str() != url.path())
                        .map(|path| {
                            let mut alternative = url.clone();
                            alternative.set_path(path);
                            alternative
                        }),
                );
            }
        }
        for (index, target) in routes.into_iter().enumerate() {
            if seen.insert(target.to_string()) {
                let host = target.host_str().unwrap_or_default();
                let channel = target
                    .query_pairs()
                    .find(|(key, _)| key == "stream" || key == "channel")
                    .map(|(_, channel)| channel);
                let label = match (host, channel.as_deref()) {
                    ("streamx723.sbs", Some("tntsportscl")) => "StreamX · TNT Sports Chile".into(),
                    ("streamx723.sbs", Some(channel)) => format!("StreamX · {channel}"),
                    (_, Some(channel)) => format!("{host}{} · {channel}", target.path()),
                    (_, None) => format!("{host}{}", target.path()),
                };
                signals.push(agenda_signal(target.to_string(), label, index as u16));
            } else if index == 0 {
                // Una ruta declarada explícitamente conserva prioridad sobre las generadas.
                if let Some(signal) = signals
                    .iter_mut()
                    .find(|signal| signal.kind == "agenda" && signal.embed_url == target.as_str())
                {
                    signal.weight = 0;
                }
            }
        }
    }
    signals.sort_by_key(|signal| signal.weight);
    signals
}

fn agenda_signal(address: String, label: String, weight: u16) -> Signal {
    Signal {
        id: address.clone(),
        label,
        embed_url: address,
        kind: "agenda".into(),
        weight,
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Access {
    pub referer: String,
    catalog: bool,
    saved: Option<SavedAccess>,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct SavedAccess {
    url: Url,
    transport_stream: bool,
}

impl Access {
    fn from_embed(url: &Url, catalog: bool) -> Self {
        Self {
            referer: format!("{}/", url.origin().ascii_serialization()),
            catalog,
            saved: None,
        }
    }

    pub fn permits(&self, url: &Url) -> bool {
        if let Some(saved) = &self.saved {
            if !net::valid_web(url)
                || url.origin() != saved.url.origin()
                || url.path().contains('%')
            {
                return false;
            }
            if saved.transport_stream {
                return url == &saved.url;
            }
            let prefix = saved
                .url
                .path()
                .rsplit_once('/')
                .map_or("/", |(prefix, _)| prefix);
            url.path()
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with('/'))
        } else if self.catalog {
            config().media.permits(url)
        } else {
            net::valid_https(url)
        }
    }
}

#[derive(Clone, Debug)]
pub struct Playback {
    pub url: Url,
    pub access: Access,
    pub embed: String,
    pub manifest: Option<Arc<str>>,
    pub verified_at: Instant,
}

#[derive(Clone, Debug)]
pub enum Verdict {
    Pending,
    Resolving,
    Ready(Playback),
    Browser(Url),
    Official(Url),
    Dead,
    Unsupported(String),
}

impl Verdict {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Pending => "Pendiente",
            Self::Resolving => "Resolviendo",
            Self::Ready(_) => "Resuelta",
            Self::Browser(_) => "WebView",
            Self::Official(_) => "Proveedor oficial",
            Self::Dead => "Muerta",
            Self::Unsupported(_) => "No soportada",
        }
    }

    pub fn detail(&self) -> Option<&str> {
        match self {
            Self::Unsupported(reason) => Some(reason),
            _ => None,
        }
    }
}

type Checks = HashMap<(String, String), Arc<OnceLock<Verdict>>>;

#[derive(Default)]
pub struct Resolver {
    checks: Mutex<Checks>,
}

impl Resolver {
    pub fn run(&self, signals: &[Signal], publish: impl Fn(usize, Verdict) -> bool + Sync) {
        let next = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..WORKERS.min(signals.len()) {
                scope.spawn(|| {
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(signal) = signals.get(index) else {
                            break;
                        };
                        if !publish(index, Verdict::Resolving)
                            || !publish(index, self.verify(signal))
                        {
                            break;
                        }
                    }
                });
            }
        });
    }

    pub fn verify(&self, signal: &Signal) -> Verdict {
        let key = (signal.kind.clone(), signal.embed_url.clone());
        let entry = self.checks.lock().unwrap().entry(key).or_default().clone();
        entry
            .get_or_init(|| {
                let _slot = Slot::reserve();
                let mut verdict = Verdict::Dead;
                let started = Instant::now();
                if signal.kind == "official" {
                    verdict = Url::parse(&signal.embed_url)
                        .ok()
                        .filter(net::valid_https)
                        .map(Verdict::Official)
                        .unwrap_or(Verdict::Dead);
                    record(
                        &signal.embed_url,
                        "resolución",
                        &signal.embed_url,
                        None,
                        started,
                        verdict.name(),
                    );
                    return verdict;
                }
                let embed = (signal.kind == "agenda")
                    .then(|| normalize(&signal.embed_url))
                    .flatten();
                if let Some(url) = embed.as_ref().filter(|url| {
                    provider(url).is_some_and(|entry| entry.extractor == Extractor::Browser)
                }) {
                    record(
                        &signal.embed_url,
                        "resolución",
                        url.as_str(),
                        None,
                        started,
                        "WebView",
                    );
                    return Verdict::Browser(url.clone());
                }
                for attempt in 1..=2 {
                    let deadline = (Instant::now() + net::TIMEOUT).min(started + SIGNAL_TIMEOUT);
                    match inspect(signal, deadline) {
                        Ok(playback) => {
                            verdict = Verdict::Ready(playback);
                            break;
                        }
                        Err(error) => {
                            record(
                                &signal.embed_url,
                                "intento",
                                &signal.embed_url,
                                None,
                                started,
                                &format!("{attempt}: {}", error.reason),
                            );
                            if error.unsupported {
                                verdict = Verdict::Unsupported(error.reason);
                                break;
                            }
                        }
                    }
                }
                if matches!(verdict, Verdict::Dead) {
                    if let Some(url) = embed.filter(|url| webview_permitted(url)) {
                        verdict = Verdict::Browser(url);
                    }
                }
                record(
                    &signal.embed_url,
                    "resolución",
                    &signal.embed_url,
                    None,
                    started,
                    verdict.name(),
                );
                verdict
            })
            .clone()
    }
}

static ACTIVE: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

struct Slot;
impl Slot {
    fn reserve() -> Self {
        let (active, changed) = &ACTIVE;
        let mut count = changed
            .wait_while(active.lock().unwrap(), |count| *count >= WORKERS)
            .unwrap();
        *count += 1;
        Self
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let (active, changed) = &ACTIVE;
        *active.lock().unwrap() -= 1;
        changed.notify_one();
    }
}

struct Failure {
    unsupported: bool,
    reason: String,
}

impl Failure {
    fn unsupported(reason: &str) -> Self {
        Self {
            unsupported: true,
            reason: reason.into(),
        }
    }
}

impl From<String> for Failure {
    fn from(reason: String) -> Self {
        Self {
            unsupported: false,
            reason,
        }
    }
}

impl From<&str> for Failure {
    fn from(reason: &str) -> Self {
        reason.to_owned().into()
    }
}

fn inspect(signal: &Signal, deadline: Instant) -> Result<Playback, Failure> {
    if signal.kind == "saved-channel" {
        let entry = settings()
            .saved_channel
            .iter()
            .find(|entry| entry.url == signal.embed_url)
            .ok_or_else(|| Failure::unsupported("Canal fuera de la lista recuperada"))?;
        let url = Url::parse(&entry.url).map_err(|error| error.to_string())?;
        let mut access = Access::from_embed(&url, false);
        access.saved = Some(SavedAccess {
            url: url.clone(),
            transport_stream: entry.transport_stream,
        });
        return if entry.transport_stream {
            verify_transport_stream(signal, url, access, deadline)
        } else {
            verify_manifest(signal, url, access, deadline)
        };
    }
    let catalog = signal.kind != "agenda";
    let mut url = if catalog {
        signal
            .approved()
            .ok_or_else(|| Failure::unsupported("Señal fuera del catálogo"))?
    } else {
        normalize(&signal.embed_url).ok_or("Referencia inválida")?
    };
    let mut access = Access::from_embed(&url, catalog);
    let mut kind = if catalog {
        Extractor::Source
    } else {
        provider(&url)
            .ok_or_else(|| Failure::unsupported("Reproductor sin extractor"))?
            .extractor
    };
    if signal.kind == "direct" || url.path().ends_with(".m3u8") {
        return verify_manifest(signal, url, access, deadline);
    }
    let mut visited = HashSet::new();
    for _ in 0..4 {
        if !visited.insert(url.clone()) {
            return Err("Cadena de reproductores circular".into());
        }
        match kind {
            Extractor::Browser => return Err(Failure::unsupported("Reproductor para navegador")),
            Extractor::RedirectPlayer => {
                let next = provider(&url)
                    .and_then(|provider| provider.routes.get(url.path()))
                    .ok_or_else(|| Failure::unsupported("Ruta DASH o sin extractor"))?;
                let mut next = Url::parse(next).map_err(|err| err.to_string())?;
                let (_, stream) = url
                    .query_pairs()
                    .find(|(key, _)| key == "stream")
                    .ok_or("Falta stream")?;
                next.query_pairs_mut().append_pair("stream", &stream);
                let host =
                    provider(&next).ok_or_else(|| Failure::unsupported("Destino sin extractor"))?;
                record(
                    &signal.embed_url,
                    "redirección de reproductor",
                    next.as_str(),
                    None,
                    Instant::now(),
                    "ruta configurada",
                );
                url = next;
                kind = host.extractor;
                access = Access::from_embed(&url, catalog);
                continue;
            }
            _ => {}
        }
        let (page, html) = fetch(signal, "embed", &url, &access, deadline, MAX_PAGE)?;
        let action = extractors::extract(kind, provider(&page), &page, &html)
            .ok_or("Sin fuente HLS en el embed")?;
        match action {
            Action::Playlist(value) => {
                let playlist = page.join(&value).map_err(|err| err.to_string())?;
                return verify_manifest(
                    signal,
                    playlist,
                    Access::from_embed(&page, catalog),
                    deadline,
                );
            }
            Action::Player(next, extractor) => {
                access = Access::from_embed(&next, catalog);
                url = next;
                kind = extractor;
            }
            Action::Unsupported => return Err(Failure::unsupported("DASH o DRM")),
        }
    }
    Err("Demasiados reproductores anidados".into())
}

fn verify_transport_stream(
    signal: &Signal,
    url: Url,
    access: Access,
    deadline: Instant,
) -> Result<Playback, Failure> {
    let start = Instant::now();
    let mut response = net::playback(&url, None, &access.referer, deadline, |url| {
        access.permits(url)
    })?;
    let status = response.status().as_u16();
    let mut packets = [0u8; 188 * 3];
    let verified = response.status().is_success()
        && response.read_exact(&mut packets).is_ok()
        && packets.chunks_exact(188).all(|packet| packet[0] == 0x47);
    record(
        &signal.embed_url,
        "MPEG-TS",
        url.as_str(),
        Some(status),
        start,
        if verified {
            "Tres paquetes MPEG-TS válidos"
        } else {
            "Sin paquetes MPEG-TS válidos"
        },
    );
    if !verified {
        return Err("El canal no entregó MPEG-TS".into());
    }
    Ok(Playback {
        url,
        access,
        embed: signal.embed_url.clone(),
        manifest: None,
        verified_at: Instant::now(),
    })
}

fn verify_manifest(
    signal: &Signal,
    url: Url,
    access: Access,
    deadline: Instant,
) -> Result<Playback, Failure> {
    if url.path().to_ascii_lowercase().ends_with(".mpd") {
        return Err(Failure::unsupported("DASH"));
    }
    record(
        &signal.embed_url,
        "extracción",
        url.as_str(),
        None,
        Instant::now(),
        "URL HLS",
    );
    let (mut url, mut text) = fetch(signal, "playlist", &url, &access, deadline, MAX_MANIFEST)?;
    if access.catalog
        && hls::manifest(&text)
        && !hls::protected(&text)
        && text.contains("#EXT-X-STREAM-INF:")
        && !text.contains("#EXT-X-MEDIA:")
    {
        // Sin pistas separadas, el catálogo conserva la primera variante reproducible.
        let mut selected = None;
        for variant in hls::variants(&url, &text)
            .filter(|child| access.permits(child))
            .take(3)
        {
            if let Ok((final_url, media)) = fetch(
                signal,
                "variante",
                &variant,
                &access,
                deadline,
                MAX_MANIFEST,
            ) {
                if hls::manifest(&media)
                    && !hls::protected(&media)
                    && !media.contains("#EXT-X-STREAM-INF:")
                {
                    selected = Some((final_url, media));
                    break;
                }
            }
        }
        (url, text) = selected.ok_or("No hay variantes HLS reproducibles")?;
    }
    if hls::protected(&text) {
        return Err(Failure::unsupported("Manifiesto cifrado"));
    }
    hls::rewrite(&url, &text, |target| {
        access
            .permits(&target)
            .then(String::new)
            .ok_or("URI de manifiesto fuera de alcance".into())
    })?;
    Ok(Playback {
        url,
        access,
        embed: signal.embed_url.clone(),
        manifest: Some(text.into()),
        verified_at: Instant::now(),
    })
}

fn fetch(
    signal: &Signal,
    step: &str,
    url: &Url,
    access: &Access,
    deadline: Instant,
    limit: usize,
) -> Result<(Url, String), Failure> {
    let start = Instant::now();
    let result = net::playback(url, None, &access.referer, deadline, |url| {
        access.permits(url)
    });
    let response = result
        .inspect_err(|error| record(&signal.embed_url, step, url.as_str(), None, start, error))?;
    let status = response.status().as_u16();
    let final_url = response.url().clone();
    if !response.status().is_success() {
        record(
            &signal.embed_url,
            step,
            final_url.as_str(),
            Some(status),
            start,
            "rechazada",
        );
        return if matches!(status, 401 | 403 | 451) {
            Err(Failure::unsupported("El origen denegó acceso"))
        } else {
            Err(format!("HTTP {status}").into())
        };
    }
    let bytes = net::body(response, limit).inspect_err(|error| {
        record(
            &signal.embed_url,
            step,
            final_url.as_str(),
            Some(status),
            start,
            error,
        )
    })?;
    let preview = if matches!(step, "playlist" | "variante") {
        format!(
            "{} bytes, inicio {:?}",
            bytes.len(),
            String::from_utf8_lossy(&bytes[..bytes.len().min(7)])
        )
    } else {
        format!("{} bytes", bytes.len())
    };
    record(
        &signal.embed_url,
        step,
        final_url.as_str(),
        Some(status),
        start,
        &preview,
    );
    let text = String::from_utf8(bytes).map_err(|_| "Respuesta sin UTF-8 válido")?;
    Ok((final_url, text))
}

pub fn log_path() -> PathBuf {
    crate::config::data_dir()
        .unwrap_or_else(|| std::env::temp_dir().join("PuroFutbolNative"))
        .join("resolvers.jsonl")
}

fn log_url(raw: &str) -> String {
    Url::parse(raw).map_or_else(
        |_| "[referencia no normalizada]".into(),
        |mut url| {
            let _ = url.set_username("");
            let _ = url.set_password(None);
            let query: Vec<_> = url
                .query_pairs()
                .map(|(key, value)| {
                    let value = match key.as_ref() {
                        "stream" | "channel" => value.into_owned(),
                        "u" => Url::parse(&value).map_or_else(
                            |_| "[oculto]".into(),
                            |mut source| {
                                source.set_query(None);
                                source.to_string()
                            },
                        ),
                        _ => "[oculto]".into(),
                    };
                    (key.into_owned(), value)
                })
                .collect();
            url.set_query(None);
            if !query.is_empty() {
                url.query_pairs_mut().extend_pairs(query);
            }
            url.to_string()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_streams_only_allow_their_recorded_origin_and_mount() {
        let entries = &settings().saved_channel;
        assert!(entries.len() >= 3);
        for entry in entries {
            let url = Url::parse(&entry.url).unwrap();
            let mut access = Access::from_embed(&url, false);
            access.saved = Some(SavedAccess {
                url: url.clone(),
                transport_stream: entry.transport_stream,
            });
            assert!(access.permits(&url));
            assert!(!access.permits(&url.join("../../unrelated.ts").unwrap()));
            let mut another_origin = url.clone();
            another_origin.set_host(Some("example.invalid")).unwrap();
            assert!(!access.permits(&another_origin));
            assert_eq!(
                access.permits(&url.join("segment.ts").unwrap()),
                !entry.transport_stream
            );
        }
    }

    #[test]
    fn tnt_channels_starts_with_the_official_hbo_max_entry() {
        let channels = tnt_channels();
        assert!(matches!(channels.first(), Some(signal) if signal.kind == "official"));
        assert_eq!(
            channels.first().map(|signal| signal.label.as_str()),
            Some("HBO Max · TNT Sports (oficial)")
        );
    }

    #[test]
    fn browser_reference_is_a_valid_separate_verdict() {
        let embed = providers()
            .iter()
            .find(|provider| provider.extractor == Extractor::Browser)
            .unwrap();
        let url = Url::parse(&format!("https://{}/player", embed.hosts[0])).unwrap();
        let signal = agenda_signal(url.to_string(), "WebView".into(), 0);
        assert!(
            matches!(Resolver::default().verify(&signal), Verdict::Browser(target) if target == url)
        );
    }

    #[test]
    fn preserves_and_expands_declared_references() {
        let config = providers()
            .iter()
            .find(|provider| !provider.expand.is_empty())
            .unwrap();
        let url = Url::parse(&format!(
            "https://{}{}?stream=demo%2Buno",
            config.hosts[0], config.expand[2]
        ))
        .unwrap();
        let wrapped = format!("/embed/eventos.html?r={}", STANDARD.encode(url.as_str()));
        assert_eq!(normalize(&wrapped), Some(url.clone()));
        let mut event: Event = serde_json::from_value(serde_json::json!({
            "key": "demo", "title": "Demo", "startsAt": "2026-11-29T12:00:00Z",
            "sport": "futbol", "declared": 2,
            "references": [wrapped, url.as_str()]
        }))
        .unwrap();
        let candidates = signals(&event);
        assert_eq!(candidates.len(), 6);
        assert_eq!(candidates[0].embed_url, url.as_str());
        assert!(
            candidates
                .iter()
                .all(|signal| normalize(&signal.embed_url).unwrap().query() == url.query())
        );
        event.references.clear();
        assert!(signals(&event).is_empty());
    }

    #[test]
    fn reads_provider_html_without_running_scripts() {
        let url = Url::parse(&config().media.demo).unwrap();
        for (extractor, html) in [
            (
                Extractor::CdnPeer,
                r#"window.CDNPEER = {"src":"./live.m3u8?token=abc"};"#,
            ),
            (
                Extractor::CdnPeer,
                r#"cdnpeer.clappr(Clappr, {"src":"./live.m3u8?token=abc"});"#,
            ),
            (
                Extractor::Playback,
                r#"var playbackURL = './live.m3u8?token=abc';"#,
            ),
            (
                Extractor::Source,
                r#"<video><source src="./live.m3u8?token=abc"></video>"#,
            ),
        ] {
            assert!(matches!(
                extractors::extract(extractor, None, &url, html),
                Some(Action::Playlist(value)) if value == "./live.m3u8?token=abc"
            ));
        }
    }
}

pub fn record(embed: &str, step: &str, url: &str, http: Option<u16>, start: Instant, result: &str) {
    static LOG: Mutex<()> = Mutex::new(());
    let line = serde_json::json!({
        "at": chrono::Utc::now().to_rfc3339(),
        "embed": log_url(embed),
        "paso": step,
        "url": log_url(url),
        "http": http,
        "ms": start.elapsed().as_millis(),
        "resultado": result,
    });
    let _lock = LOG.lock().unwrap();
    let path = log_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{line}");
    }
    if std::env::var_os("PUROFUTBOL_AUDIT_VERBOSE").is_some() {
        eprintln!("{line}");
    }
}
