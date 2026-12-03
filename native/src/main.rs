#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod interface;
mod web_player;

use chrono::Utc;
use eframe::egui;
use purofutbol_native::{
    club,
    model::{self, Event},
    player::{Player, State, VideoBounds},
    resolve::{self, Resolver, Verdict},
    schedule::{self, Agenda},
};
use std::{
    cell::Cell,
    collections::{HashSet, VecDeque},
    path::PathBuf,
    rc::Rc,
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};
use url::Url;
use web_player::WebPlayer;

fn main() -> eframe::Result {
    let offline = std::env::args().any(|arg| arg == "--offline");
    eframe::run_native(
        "PuroFútbol",
        eframe::NativeOptions {
            viewport: window(),
            ..Default::default()
        },
        Box::new(move |cc| Ok(Box::new(App::new(&cc.egui_ctx, offline)))),
    )
}

fn window() -> egui::ViewportBuilder {
    let builder = egui::ViewportBuilder::default()
        .with_inner_size([1220., 790.])
        .with_min_inner_size([760., 590.]);
    // En macOS el contenido ocupa la barra de título y los botones de ventana quedan sobre la app.
    // On macOS the content fills the title bar and the window buttons sit over the app.
    if cfg!(target_os = "macos") {
        builder
            .with_title("PuroFútbol")
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false)
    } else {
        builder
    }
}

// Atajos de pantalla completa: F11 en Windows y ⌃⌘F en macOS; Esc siempre sale.
// Full-screen shortcuts: F11 on Windows and ⌃⌘F on macOS; Esc always exits.
fn fullscreen_key(key: egui::Key, modifiers: egui::Modifiers, fullscreen: bool) -> bool {
    let toggle = if cfg!(target_os = "macos") {
        key == egui::Key::F && modifiers.mac_cmd && modifiers.ctrl
    } else {
        key == egui::Key::F11
    };
    toggle || (fullscreen && key == egui::Key::Escape)
}

fn close_key(key: egui::Key, modifiers: egui::Modifiers) -> bool {
    cfg!(target_os = "macos") && key == egui::Key::W && modifiers.mac_cmd
}

// Menú de la app en español; reemplaza al menú en inglés que crea winit en macOS.
// Spanish app menu; replaces the English menu winit creates on macOS.
#[cfg(target_os = "macos")]
fn app_menu() -> Option<muda::Menu> {
    use muda::{AboutMetadata, Menu, PredefinedMenuItem, Submenu};
    let about = AboutMetadata {
        name: Some("PuroFútbol".into()),
        version: Some(env!("CARGO_PKG_VERSION").into()),
        ..Default::default()
    };
    let application = Submenu::with_items(
        "PuroFútbol",
        true,
        &[
            &PredefinedMenuItem::about(Some("Acerca de PuroFútbol"), Some(about)),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::services(Some("Servicios")),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::hide(Some("Ocultar PuroFútbol")),
            &PredefinedMenuItem::hide_others(Some("Ocultar otros")),
            &PredefinedMenuItem::show_all(Some("Mostrar todo")),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::quit(Some("Salir de PuroFútbol")),
        ],
    )
    .ok()?;
    let menu = Menu::with_items(&[&application]).ok()?;
    menu.init_for_nsapp();
    Some(menu)
}

enum ActivePlayer {
    Native(Player),
    Web(WebPlayer),
}

#[derive(Clone, Copy, PartialEq)]
enum Section {
    Matches,
    Club,
    Channels,
}

struct App {
    offline: bool,
    loading: Option<Receiver<Result<Agenda, String>>>,
    verify: Option<Receiver<(usize, Verdict)>>,
    agenda: Agenda,
    club_calendar: Option<club::Calendar>,
    club_loading: Option<Receiver<Result<club::Calendar, String>>>,
    club_refresh: Option<Instant>,
    club_error: Option<String>,
    club_crest: Option<egui::TextureHandle>,
    club_crest_loading: Option<Receiver<Vec<u8>>>,
    section: Section,
    query: String,
    date: u64,
    sport: String,
    club_only: bool,
    selected: Option<Event>,
    signals: Vec<model::Signal>,
    statuses: Vec<Verdict>,
    candidates: VecDeque<usize>,
    tried: HashSet<usize>,
    player: Option<ActivePlayer>,
    playing: Option<usize>,
    requested: Option<usize>,
    video_visible: bool,
    fullscreen: Rc<Cell<bool>>,
    note: String,
    refresh: Instant,
    stopped: bool,
    successful_hosts: Vec<String>,
    host_to_record: Option<String>,
    #[cfg(target_os = "macos")]
    _menu: Option<muda::Menu>,
}

fn history_path() -> Option<PathBuf> {
    Some(purofutbol_native::config::data_dir()?.join("hosts.json"))
}

fn load_history() -> Vec<String> {
    history_path()
        .and_then(|path| std::fs::read(path).ok())
        .filter(|bytes| bytes.len() <= 8192)
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn remember_host(hosts: &mut Vec<String>, host: String) {
    hosts.retain(|prior| prior != &host);
    hosts.insert(0, host);
    hosts.truncate(30);
    if let Some(path) = history_path() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(bytes) = serde_json::to_vec(hosts) {
            let _ = std::fs::write(path, bytes);
        }
    }
}

fn set_fullscreen(state: &Cell<bool>, ctx: &egui::Context, fullscreen: bool) {
    if state.replace(fullscreen) != fullscreen {
        ctx.send_viewport_cmd_to(
            egui::ViewportId::ROOT,
            egui::ViewportCommand::Fullscreen(fullscreen),
        );
    }
}

impl App {
    fn new(ctx: &egui::Context, offline: bool) -> Self {
        interface::configure(ctx);
        let mut app = Self {
            offline,
            loading: None,
            verify: None,
            agenda: Agenda::default(),
            club_calendar: None,
            club_loading: None,
            club_refresh: None,
            club_error: None,
            club_crest: None,
            club_crest_loading: None,
            section: Section::Matches,
            query: String::new(),
            date: 0,
            sport: String::new(),
            club_only: false,
            selected: None,
            signals: Vec::new(),
            statuses: Vec::new(),
            candidates: VecDeque::new(),
            tried: HashSet::new(),
            player: None,
            playing: None,
            requested: None,
            video_visible: false,
            fullscreen: Rc::default(),
            note: String::new(),
            refresh: Instant::now(),
            stopped: false,
            successful_hosts: load_history(),
            host_to_record: None,
            #[cfg(target_os = "macos")]
            _menu: app_menu(),
        };
        app.reload(ctx);
        app
    }

    fn reload(&mut self, ctx: &egui::Context) {
        if self.loading.is_some() {
            return;
        }
        self.refresh = Instant::now();
        let (tx, rx) = mpsc::channel();
        self.loading = Some(rx);
        let offline = self.offline;
        let ctx = ctx.clone();
        thread::spawn(move || {
            let loaded = if offline {
                std::env::var("PUROFUTBOL_AGENDA_FILE")
                    .map_err(|_| "Configura PUROFUTBOL_AGENDA_FILE para el modo local".to_owned())
                    .and_then(|path| schedule::offline(&path))
            } else {
                Ok(schedule::live(Utc::now()))
            };
            let _ = tx.send(loaded);
            ctx.request_repaint();
        });
    }

    fn reload_club(&mut self, ctx: &egui::Context) {
        if self.offline || self.club_loading.is_some() {
            return;
        }
        if self.club_crest.is_none() && self.club_crest_loading.is_none() {
            let (tx, rx) = mpsc::channel();
            self.club_crest_loading = Some(rx);
            let ctx = ctx.clone();
            thread::spawn(move || {
                if let Ok(bytes) = club::crest() {
                    let _ = tx.send(bytes);
                }
                ctx.request_repaint();
            });
        }
        self.club_refresh = Some(Instant::now());
        let (tx, rx) = mpsc::channel();
        self.club_loading = Some(rx);
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(club::load());
            ctx.request_repaint();
        });
    }

    fn open(&mut self, event: Event, ctx: &egui::Context) {
        self.player = None;
        self.playing = None;
        self.requested = None;
        self.video_visible = false;
        self.stopped = false;
        self.tried.clear();
        self.candidates.clear();
        self.note.clear();
        let mut signals = resolve::signals(&event);
        signals.sort_by_key(|signal| {
            let rank = Url::parse(&signal.embed_url)
                .ok()
                .and_then(|url| {
                    self.successful_hosts
                        .iter()
                        .position(|host| Some(host.as_str()) == url.host_str())
                })
                .unwrap_or(usize::MAX);
            (signal.weight, rank)
        });
        self.statuses = vec![Verdict::Pending; signals.len()];
        self.signals = signals.clone();
        self.selected = Some(event);
        let (tx, rx) = mpsc::channel();
        self.verify = Some(rx);
        let ctx = ctx.clone();
        thread::spawn(move || {
            Resolver::default().run(&signals, |index, verdict| {
                let active = tx.send((index, verdict)).is_ok();
                ctx.request_repaint();
                active
            });
        });
    }

    fn play(
        &mut self,
        index: usize,
        frame: &eframe::Frame,
        bounds: VideoBounds,
        ctx: &egui::Context,
    ) {
        let Some(event) = &self.selected else { return };
        let Some(verdict) = self.statuses.get(index) else {
            return;
        };
        self.player = None;
        self.playing = None;
        self.video_visible = false;
        self.tried.insert(index);
        self.stopped = false;
        self.host_to_record = Url::parse(&self.signals[index].embed_url)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned));
        let result = match verdict {
            #[cfg(target_os = "macos")]
            Verdict::Ready(playback) if playback.manifest.is_some() => {
                WebPlayer::stream(playback, frame, bounds, ctx, Rc::clone(&self.fullscreen))
                    .map(ActivePlayer::Web)
            }
            Verdict::Ready(playback) => {
                Player::open_embedded(playback, &event.title, bounds).map(ActivePlayer::Native)
            }
            Verdict::Browser(url) | Verdict::Official(url) => {
                WebPlayer::open(url, frame, bounds, ctx, Rc::clone(&self.fullscreen))
                    .map(ActivePlayer::Web)
            }
            _ => return,
        };
        match result {
            Ok(player) => {
                self.player = Some(player);
                self.playing = Some(index);
                self.note.clear();
            }
            Err(error) => {
                self.statuses[index] = Verdict::Dead;
                self.note = error;
            }
        }
    }

    fn stop(&mut self) {
        self.player = None;
        self.playing = None;
        self.requested = None;
        self.video_visible = false;
        self.stopped = true;
    }

    fn browse(&mut self, section: Section) {
        self.stop();
        self.selected = None;
        self.verify = None;
        self.note.clear();
        self.section = section;
    }

    fn fail_player(&mut self, error: String) {
        self.player = None;
        self.video_visible = false;
        if let Some(index) = self.playing.take() {
            self.statuses[index] = Verdict::Dead;
        }
        self.note = error;
    }

    fn next_signal(&mut self) -> Option<usize> {
        if self
            .signals
            .first()
            .is_some_and(|signal| signal.kind == "saved-channel")
        {
            let (index, status) = self.statuses.iter().enumerate().find(|(index, status)| {
                !self.tried.contains(index)
                    && !matches!(status, Verdict::Dead | Verdict::Unsupported(_))
            })?;
            return matches!(status, Verdict::Ready(_)).then_some(index);
        }
        while let Some(index) = self.candidates.pop_front() {
            if !self.tried.contains(&index) {
                return Some(index);
            }
        }
        if self.verify.is_none() {
            return self
                .statuses
                .iter()
                .enumerate()
                .find_map(|(index, status)| {
                    (matches!(status, Verdict::Browser(_)) && !self.tried.contains(&index))
                        .then_some(index)
                });
        }
        None
    }

    fn tick(&mut self, ctx: &egui::Context) {
        if let Some(result) = self.club_crest_loading.as_ref().map(Receiver::try_recv) {
            match result {
                Ok(bytes) => {
                    self.club_crest_loading = None;
                    self.club_crest = interface::load_club_crest(ctx, &bytes);
                }
                Err(mpsc::TryRecvError::Disconnected) => self.club_crest_loading = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(result) = self.loading.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.loading = None;
            match result {
                Ok(agenda) => self.agenda = agenda,
                Err(error) => self.note = error,
            }
        }
        if let Some(result) = self.club_loading.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.club_loading = None;
            match result {
                Ok(calendar) => {
                    self.club_calendar = Some(calendar);
                    self.club_error = None;
                }
                Err(error) => self.club_error = Some(error),
            }
        }
        if !self.offline
            && self.section == Section::Club
            && self
                .club_refresh
                .is_none_or(|since| since.elapsed() >= Duration::from_secs(60))
        {
            self.reload_club(ctx);
        }
        if let Some(rx) = &self.verify {
            loop {
                match rx.try_recv() {
                    Ok((index, verdict)) => {
                        if matches!(verdict, Verdict::Ready(_)) {
                            self.candidates.push_back(index);
                        }
                        self.statuses[index] = verdict;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.verify = None;
                        break;
                    }
                }
            }
        }
        let ended = match self.player.as_mut() {
            Some(ActivePlayer::Native(player)) => match player.poll() {
                State::Running(progress) => {
                    if progress.clock.is_some() {
                        if let Some(host) = self.host_to_record.take() {
                            remember_host(&mut self.successful_hosts, host);
                        }
                    }
                    None
                }
                State::Finished => Some(Ok(())),
                State::Failed(error) => Some(Err(error)),
            },
            Some(ActivePlayer::Web(player)) => {
                if player.progressed()
                    && let Some(host) = self.host_to_record.take()
                {
                    remember_host(&mut self.successful_hosts, host);
                }
                if player.finished() {
                    Some(Ok(()))
                } else {
                    player.error().map(Err)
                }
            }
            None => None,
        };
        if let Some(result) = ended {
            match result {
                Ok(()) => self.stop(),
                Err(error) => self.fail_player(error),
            }
        }
        if !self.offline && self.refresh.elapsed() >= Duration::from_secs(60) {
            self.reload(ctx);
        }
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.tick(ctx);
        let close = ctx.input(|input| {
            input.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. }
                        if close_key(*key, *modifiers)
                )
            })
        });
        if close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.player.is_none() {
            set_fullscreen(&self.fullscreen, ctx, false);
        } else {
            let fullscreen = self.fullscreen.get();
            let toggle = ctx.input(|input| {
                input.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. }
                            if fullscreen_key(*key, *modifiers, fullscreen)
                    )
                })
            });
            if toggle {
                set_fullscreen(&self.fullscreen, ctx, !fullscreen);
            }
        }
        let Some(rect) = interface::draw(self, ctx) else {
            return;
        };
        let scale = ctx.pixels_per_point();
        let bounds = VideoBounds {
            x: (rect.left() * scale).round() as i32,
            y: (rect.top() * scale).round() as i32,
            width: (rect.width() * scale).round().max(1.) as i32,
            height: (rect.height() * scale).round().max(1.) as i32,
        };
        let next = self.requested.take().or_else(|| {
            if self.player.is_none() && !self.stopped {
                self.next_signal()
            } else {
                None
            }
        });
        if let Some(index) = next {
            self.play(index, frame, bounds, ctx);
        }
        let placement = match self.player.as_mut() {
            Some(ActivePlayer::Native(player)) => player.place_embedded(frame, bounds),
            Some(ActivePlayer::Web(player)) => player.resize(bounds).map(|_| player.visible()),
            None => return,
        };
        match placement {
            Ok(visible) => {
                if visible != self.video_visible {
                    self.video_visible = visible;
                    ctx.request_repaint();
                } else if !visible {
                    ctx.request_repaint_after(Duration::from_millis(40));
                }
            }
            Err(error) => self.fail_player(error),
        }
    }
}
