use crate::{
    net,
    relay::Relay,
    resolve::{self, Playback},
};
use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

#[cfg(windows)]
mod win32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VideoBounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

const EARLY_EXIT: Duration = Duration::from_secs(3);
const STALL: Duration = Duration::from_secs(12);

#[derive(Clone, Copy)]
pub struct Progress {
    pub last_update: Instant,
    pub clock: Option<f64>,
    pub audio: bool,
}

pub enum State {
    Running(Progress),
    Finished,
    Failed(String),
}

pub struct Player {
    child: Child,
    _relay: Relay,
    started: Instant,
    progress: Arc<Mutex<Progress>>,
    embed: String,
    local: String,
    #[cfg(windows)]
    surface: Option<win32::Surface>,
    #[cfg(not(windows))]
    reported: bool,
}

impl Player {
    pub fn open(playback: &Playback, title: &str) -> net::Result<Self> {
        Self::start(playback, title, None)
    }

    pub fn open_embedded(
        playback: &Playback,
        title: &str,
        bounds: VideoBounds,
    ) -> net::Result<Self> {
        Self::start(playback, title, Some(bounds))
    }

    #[cfg(not(windows))]
    pub fn place_embedded<P>(&mut self, _parent: &P, _bounds: VideoBounds) -> net::Result<bool> {
        let visible = self.progress.lock().unwrap().clock.is_some();
        if !visible && self.started.elapsed() >= STALL {
            return Err("FFplay no presentó video".into());
        }
        if visible && !self.reported {
            self.reported = true;
            resolve::record(
                &self.embed,
                "ffplay",
                &self.local,
                None,
                self.started,
                "video en ventana propia",
            );
        }
        Ok(visible)
    }

    #[cfg(windows)]
    pub fn place_embedded(
        &mut self,
        parent: &impl raw_window_handle::HasWindowHandle,
        bounds: VideoBounds,
    ) -> net::Result<bool> {
        let surface = self
            .surface
            .as_mut()
            .ok_or("El reproductor no se inició dentro de la app")?;
        let before = surface.attached();
        let visible = surface.place(self.child.id(), parent, bounds)?;
        if !visible && self.started.elapsed() >= STALL {
            return Err("FFplay no presentó video dentro de la app".into());
        }
        if !before && visible {
            resolve::record(
                &self.embed,
                "ffplay integrado",
                &self.local,
                None,
                self.started,
                "video acoplado al panel",
            );
        }
        Ok(visible)
    }

    fn start(playback: &Playback, title: &str, embedded: Option<VideoBounds>) -> net::Result<Self> {
        let relay = Relay::start()?;
        let local = relay.register(playback)?;
        let referer = &playback.access.referer;
        let headers = format!("Referer: {referer}\r\nUser-Agent: {}\r\n", net::DESKTOP_UA);
        let mut command = ffplay_path().map_or_else(|| Command::new("ffplay"), Command::new);
        command.args([
            "-hide_banner",
            "-loglevel",
            "warning",
            "-stats",
            "-autoexit",
            "-window_title",
            title,
            "-headers",
            &headers,
            "-user_agent",
            net::DESKTOP_UA,
            "-referer",
            referer,
            "-protocol_whitelist",
            "file,http,https,tcp,tls,crypto",
            "-rw_timeout",
            "9000000",
            "-reconnect",
            "1",
            "-reconnect_streamed",
            "1",
            "-reconnect_delay_max",
            "5",
        ]);
        if playback.manifest.is_some() {
            command.args(["-allowed_extensions", "ALL", "-extension_picky", "0"]);
        } else {
            command.args(["-reconnect_at_eof", "1", "-f", "mpegts"]);
        }
        #[cfg(not(windows))]
        if let Some(bounds) = embedded {
            command
                .arg("-noborder")
                .arg("-x")
                .arg(bounds.width.to_string())
                .arg("-y")
                .arg(bounds.height.to_string());
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
            if let Some(bounds) = embedded {
                command
                    .show_window(0)
                    .args(["-left", "-32000", "-top", "-32000"])
                    .arg("-x")
                    .arg(bounds.width.to_string())
                    .arg("-y")
                    .arg(bounds.height.to_string());
            }
        }
        command
            .args(["-i", &local])
            .env_remove("http_proxy")
            .env_remove("HTTP_PROXY")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let started = Instant::now();
        let mut child = command.spawn().map_err(|error| {
            let reason = format!("No se pudo abrir ffplay: {error}");
            resolve::record(&playback.embed, "ffplay", &local, None, started, &reason);
            reason
        })?;
        let progress = Arc::new(Mutex::new(Progress {
            last_update: started,
            clock: None,
            audio: false,
        }));
        if let Some(stderr) = child.stderr.take() {
            let stats = Arc::clone(&progress);
            thread::spawn(move || {
                let mut input = BufReader::new(stderr);
                let mut line = Vec::new();
                while let Ok(count) = input.read_until(b'\r', &mut line) {
                    if count == 0 {
                        break;
                    }
                    let text = String::from_utf8_lossy(&line);
                    for line in text.lines() {
                        let mut fields = line.split_whitespace();
                        let Some(clock) = fields
                            .next()
                            .and_then(|value| value.parse::<f64>().ok())
                            .filter(|value| value.is_finite())
                        else {
                            continue;
                        };
                        let Some(mode @ ("A-V:" | "M-V:" | "M-A:")) = fields.next() else {
                            continue;
                        };
                        let mut last = stats.lock().unwrap();
                        if last.clock != Some(clock) {
                            *last = Progress {
                                last_update: Instant::now(),
                                clock: Some(clock),
                                audio: mode != "M-V:",
                            };
                        }
                    }
                    line.clear();
                }
            });
        }
        Ok(Self {
            child,
            _relay: relay,
            started,
            progress,
            embed: playback.embed.clone(),
            local,
            #[cfg(windows)]
            surface: embedded.map(|_| win32::Surface::new(title)),
            #[cfg(not(windows))]
            reported: false,
        })
    }

    pub fn poll(&mut self) -> State {
        let progress = *self.progress.lock().unwrap();
        let state = match self.child.try_wait() {
            Ok(Some(status))
                if self.started.elapsed() >= EARLY_EXIT
                    && status.success()
                    && progress.clock.is_some() =>
            {
                State::Finished
            }
            Ok(Some(status)) => State::Failed(format!("FFplay terminó ({status})")),
            Ok(None) if progress.last_update.elapsed() >= STALL => {
                State::Failed("FFplay dejó de avanzar".into())
            }
            Ok(None) => State::Running(progress),
            Err(error) => State::Failed(error.to_string()),
        };
        if let State::Failed(error) = &state {
            resolve::record(
                &self.embed,
                "ffplay",
                &self.local,
                None,
                self.started,
                &format!("Muerta. {error}"),
            );
        }
        state
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn ffplay_path() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    let name = if cfg!(windows) {
        "ffplay.exe"
    } else {
        "ffplay"
    };
    let mut candidates = Vec::new();
    if let Some(folder) = std::env::current_exe()
        .ok()
        .and_then(|app| app.parent().map(PathBuf::from))
    {
        candidates.push(folder.join(name));
        if cfg!(target_os = "macos") {
            candidates.push(folder.join("../Resources/player").join(name));
        }
    }
    if cfg!(target_os = "macos") {
        candidates.push(PathBuf::from("/opt/homebrew/bin/ffplay"));
        candidates.push(PathBuf::from("/usr/local/bin/ffplay"));
    }
    candidates.into_iter().find(|path| path.is_file())
}
