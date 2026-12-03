use crate::{
    hls, net,
    resolve::{self, Access, Playback},
};
use std::{
    collections::HashMap,
    net::{Ipv4Addr, SocketAddrV4},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tiny_http::{Header, Method, Request, Response, Server};
use url::Url;

const PREFIX: &str = "/hls";
const MAX_RESOURCES: usize = 8192;
const MAX_CAPTURE: usize = 24 * 1024 * 1024;

struct State {
    secret: String,
    origin: String,
    page: Option<String>,
    resources: Vec<Resource>,
    indices: HashMap<Resource, usize>,
    cache: HashMap<usize, Cached>,
}

#[derive(Clone, Eq, Hash, PartialEq)]
struct Resource {
    url: Url,
    access: Access,
    transport_stream: bool,
}

#[derive(Clone)]
struct Cached {
    until: Instant,
    mime: String,
    bytes: Vec<u8>,
    age: u64,
}

impl State {
    fn route(
        &mut self,
        url: Url,
        access: &Access,
        transport_stream: bool,
    ) -> net::Result<(usize, String)> {
        if !access.permits(&url) {
            return Err("Origen de reproducción fuera de alcance".into());
        }
        let resource = Resource {
            url,
            access: access.clone(),
            transport_stream,
        };
        let index = match self.indices.get(&resource) {
            Some(index) => *index,
            None if self.resources.len() >= MAX_RESOURCES => {
                return Err("Límite de recursos de la sesión".into());
            }
            None => {
                let index = self.resources.len();
                self.resources.push(resource.clone());
                self.indices.insert(resource, index);
                index
            }
        };
        Ok((index, self.path(index, &self.resources[index].url)))
    }

    fn path(&self, index: usize, url: &Url) -> String {
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("u", url.as_str())
            .append_pair("k", &format!("{}.{index}", self.secret))
            .finish();
        format!("{PREFIX}?{query}")
    }
}

pub struct Relay {
    address: String,
    running: Arc<AtomicBool>,
    state: Arc<Mutex<State>>,
}

impl Relay {
    pub fn start() -> net::Result<Self> {
        let server = Arc::new(
            Server::http(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
                .map_err(|error| error.to_string())?,
        );
        let address = server.server_addr().to_string();
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).map_err(|error| error.to_string())?;
        let secret = random.iter().map(|byte| format!("{byte:02x}")).collect();
        let state = Arc::new(Mutex::new(State {
            secret,
            origin: format!("http://{address}"),
            page: None,
            resources: Vec::new(),
            indices: HashMap::new(),
            cache: HashMap::new(),
        }));
        let running = Arc::new(AtomicBool::new(true));
        for _ in 0..4 {
            let (server, running, state) = (
                Arc::clone(&server),
                Arc::clone(&running),
                Arc::clone(&state),
            );
            thread::spawn(move || {
                while running.load(Ordering::Relaxed) {
                    match server.recv_timeout(Duration::from_millis(250)) {
                        Ok(Some(request)) => serve(request, &state),
                        Ok(None) => {}
                        Err(_) => break,
                    }
                }
            });
        }
        Ok(Self {
            address,
            running,
            state,
        })
    }

    pub fn register(&self, playback: &Playback) -> net::Result<String> {
        let started = Instant::now();
        let mut state = self.state.lock().unwrap();
        let (index, path) = state.route(
            playback.url.clone(),
            &playback.access,
            playback.manifest.is_none(),
        )?;
        let until = playback.verified_at + Duration::from_secs(2);
        if let Some(manifest) = playback
            .manifest
            .as_deref()
            .filter(|_| until > Instant::now())
        {
            let rewritten = hls::rewrite(&playback.url, manifest, |target| {
                state
                    .route(target, &playback.access, false)
                    .map(|(_, path)| path)
            })?;
            state.cache.insert(
                index,
                Cached {
                    until,
                    mime: "application/vnd.apple.mpegurl".into(),
                    bytes: rewritten.into_bytes(),
                    age: 2,
                },
            );
        }
        let local = format!("http://{}{path}", self.address);
        resolve::record(
            &playback.embed,
            "relay",
            &local,
            None,
            started,
            "registrada",
        );
        Ok(local)
    }

    /// Publica una página HTML propia en el relay y devuelve su URL. Sus peticiones son del mismo origen que el relay.
    /// Publishes an own HTML page on the relay and returns its URL. Its requests share the relay's origin.
    pub fn page(&self, html: String) -> String {
        let mut state = self.state.lock().unwrap();
        state.page = Some(html);
        format!("{}/player?k={}", state.origin, state.secret)
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
    }
}

fn serve(request: Request, state: &Mutex<State>) {
    let reject = |request: Request, code: u16| {
        let _ = request.respond(Response::empty(code));
    };
    if request.method() != &Method::Get {
        reject(request, 405);
        return;
    }
    // Fuera de macOS el relay solo atiende a FFplay y rechaza cualquier petición de navegador.
    // En macOS también atiende a su propia página de reproductor: mismo origen o navegación de la app.
    // Outside macOS the relay only serves FFplay and rejects any browser request.
    // On macOS it also serves its own player page: same origin or app-initiated navigation.
    let foreign = {
        let state = state.lock().unwrap();
        request.headers().iter().any(|header| {
            if !cfg!(target_os = "macos") {
                return header.field.equiv("Origin") || header.field.equiv("Sec-Fetch-Site");
            }
            (header.field.equiv("Origin") && header.value.as_str() != state.origin)
                || (header.field.equiv("Sec-Fetch-Site")
                    && !matches!(header.value.as_str(), "same-origin" | "none"))
        })
    };
    if foreign {
        reject(request, 403);
        return;
    }
    let path = request.url();
    let page = {
        let state = state.lock().unwrap();
        state
            .page
            .clone()
            .filter(|_| path == format!("/player?k={}", state.secret))
    };
    if let Some(page) = page {
        let mut response = output(page.into_bytes(), "text/html; charset=utf-8", 200, 0, None);
        if let Ok(header) = Header::from_bytes(
            "Content-Security-Policy",
            "default-src 'none'; media-src 'self'; style-src 'unsafe-inline'; script-src 'unsafe-inline'",
        ) {
            response.add_header(header);
        }
        let _ = request.respond(response);
        return;
    }
    let (index, resource, cached) = {
        let state = state.lock().unwrap();
        let found = path
            .strip_prefix("/hls?")
            .and_then(|query| query.rsplit_once("&k="))
            .and_then(|(_, key)| key.split_once('.'))
            .filter(|(secret, _)| *secret == state.secret)
            .and_then(|(_, index)| index.parse::<usize>().ok())
            .and_then(|index| state.resources.get(index).map(|resource| (index, resource)))
            .filter(|(index, resource)| path == state.path(*index, &resource.url));
        let Some((index, resource)) = found else {
            reject(request, 404);
            return;
        };
        let cached = state
            .cache
            .get(&index)
            .filter(|item| item.until > Instant::now())
            .cloned();
        (index, resource.clone(), cached)
    };
    let Resource {
        url,
        access,
        transport_stream,
    } = resource;
    let range = request
        .headers()
        .iter()
        .find(|header| header.field.equiv("Range"))
        .map(|header| header.value.as_str());
    let range = range.filter(|value| {
        !transport_stream
            && !url.path().ends_with(".m3u8")
            && value.len() < 64
            && value.strip_prefix("bytes=").is_some_and(|range| {
                range.split_once('-').is_some_and(|(start, end)| {
                    !start.is_empty()
                        && start
                            .bytes()
                            .chain(end.bytes())
                            .all(|byte| byte.is_ascii_digit())
                })
            })
    });
    if range.is_none() {
        if let Some(cached) = cached {
            let _ = request.respond(output(cached.bytes, &cached.mime, 200, cached.age, None));
            return;
        }
    }
    let Ok(response) = net::playback(
        &url,
        range,
        &access.referer,
        Instant::now() + net::TIMEOUT,
        |target| access.permits(target),
    ) else {
        reject(request, 502);
        return;
    };
    let status = response.status().as_u16();
    if !matches!(status, 200 | 206) {
        reject(request, if status == 416 { 416 } else { 502 });
        return;
    }
    if transport_stream {
        let headers = [
            ("Content-Type", "video/mp2t"),
            ("Cache-Control", "no-store"),
            ("X-Content-Type-Options", "nosniff"),
        ]
        .into_iter()
        .filter_map(|(name, value)| Header::from_bytes(name, value).ok())
        .collect();
        let _ = request.respond(Response::new(
            tiny_http::StatusCode(200),
            headers,
            response,
            None,
            None,
        ));
        return;
    }
    let final_url = response.url().clone();
    let mime = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_owned();
    let content_range = response
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let Ok(mut bytes) = net::body(response, MAX_CAPTURE) else {
        reject(request, 502);
        return;
    };
    let playlist = final_url.path().ends_with(".m3u8")
        || mime.contains("mpegurl")
        || bytes.starts_with(b"#EXTM3U");
    let (mime, ttl) = if playlist {
        let Ok(text) = std::str::from_utf8(&bytes) else {
            reject(request, 422);
            return;
        };
        let mut state = state.lock().unwrap();
        let Ok(rewritten) = hls::rewrite(&final_url, text, |target| {
            state.route(target, &access, false).map(|(_, path)| path)
        }) else {
            reject(request, 422);
            return;
        };
        bytes = rewritten.into_bytes();
        ("application/vnd.apple.mpegurl".to_owned(), 2)
    } else {
        let media = mime.split(';').next().unwrap_or_default().trim();
        if !media.starts_with("video/")
            && !media.starts_with("audio/")
            && !matches!(media, "application/octet-stream" | "text/vtt")
        {
            reject(request, 422);
            return;
        }
        (mime, 30)
    };
    if range.is_none() && status == 200 && bytes.len() <= 1_048_576 {
        let mut state = state.lock().unwrap();
        state.cache.retain(|_, value| value.until > Instant::now());
        if state.cache.len() < 24 {
            state.cache.insert(
                index,
                Cached {
                    until: Instant::now() + Duration::from_secs(ttl),
                    mime: mime.clone(),
                    bytes: bytes.clone(),
                    age: ttl,
                },
            );
        }
    }
    let _ = request.respond(output(
        bytes,
        &mime,
        if playlist { 200 } else { status },
        ttl,
        if playlist { None } else { content_range },
    ));
}

fn output(
    bytes: Vec<u8>,
    mime: &str,
    status: u16,
    ttl: u64,
    content_range: Option<String>,
) -> Response<std::io::Cursor<Vec<u8>>> {
    let mut response = Response::from_data(bytes).with_status_code(status);
    for (name, value) in [
        ("Content-Type", Some(mime.to_owned())),
        ("Cache-Control", Some(format!("private, max-age={ttl}"))),
        ("X-Content-Type-Options", Some("nosniff".into())),
        ("Content-Range", content_range),
    ] {
        if let Some(value) = value {
            if let Ok(header) = Header::from_bytes(name, value) {
                response.add_header(header);
            }
        }
    }
    response
}
