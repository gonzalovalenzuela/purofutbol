use purofutbol_native::{net, player::VideoBounds, resolve};
use url::Url;

#[cfg(windows)]
mod windows {
    use super::*;
    use crate::set_fullscreen;
    use raw_window_handle::HasWindowHandle;
    use std::{cell::Cell, path::PathBuf, rc::Rc, time::Instant};
    use webview2_com::{
        AcceleratorKeyPressedEventHandler,
        Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
            COREWEBVIEW2_PHYSICAL_KEY_STATUS, ICoreWebView2_2,
        },
        WebResourceResponseReceivedEventHandler, take_pwstr,
    };
    use windows_core::{Interface, PWSTR};
    use wry::{
        NewWindowResponse, PageLoadEvent, PermissionResponse, Rect, WebContext, WebView,
        WebViewBuilder, WebViewExtWindows,
        dpi::{PhysicalPosition, PhysicalSize},
    };

    // Valores de las teclas virtuales que entrega WebView2.
    const VK_ESCAPE: u32 = 0x1B;
    const VK_F11: u32 = 0x7A;

    #[derive(Clone, Copy, Default, PartialEq)]
    pub enum Page {
        #[default]
        Loading,
        Open,
        Failed(u16),
    }

    pub struct WebPlayer {
        view: WebView,
        _context: WebContext,
        state: Rc<Cell<Page>>,
        bounds: VideoBounds,
    }

    impl WebPlayer {
        pub fn open(
            url: &Url,
            parent: &impl HasWindowHandle,
            bounds: VideoBounds,
            ctx: &eframe::egui::Context,
            fullscreen: Rc<Cell<bool>>,
        ) -> net::Result<Self> {
            if !resolve::webview_permitted(url) {
                return Err("Reproductor web fuera de la configuración".into());
            }
            let base =
                std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from);
            let mut context = WebContext::new(Some(base.join("PuroFutbolNative").join("WebView2")));
            let state = Rc::new(Cell::new(Page::Loading));
            let status = Rc::clone(&state);
            let repaint = ctx.clone();
            let origin = url.origin();
            let embed = url.clone();
            let started = Instant::now();
            let view = WebViewBuilder::new_with_web_context(&mut context)
                .with_bounds(native_bounds(bounds))
                .with_background_color((8, 15, 31, 255))
                .with_autoplay(true)
                .with_devtools(false)
                .with_clipboard(false)
                .with_general_autofill_enabled(false)
                .with_navigation_handler(move |location| {
                    Url::parse(&location)
                        .is_ok_and(|url| net::valid_https(&url) && url.origin() == origin)
                })
                .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
                .with_download_started_handler(|_, _| false)
                .with_drag_drop_handler(|_| true)
                .with_permission_handler(|_| PermissionResponse::Deny)
                .with_on_page_load_handler(move |event, address| {
                    if matches!(event, PageLoadEvent::Finished) && status.get() == Page::Loading {
                        status.set(Page::Open);
                        resolve::record(
                            embed.as_str(),
                            "WebView2",
                            &address,
                            None,
                            started,
                            "reproductor integrado",
                        );
                        repaint.request_repaint();
                    }
                })
                .build_as_child(parent)
                .map_err(|error| format!("No se pudo iniciar WebView2 integrado. {error}"))?;

            let observed = url.clone();
            let status = Rc::clone(&state);
            let repaint = ctx.clone();
            // La página sólo se carga después de desactivar el acceso a objetos nativos.
            unsafe {
                let controller = view.controller();
                let context = ctx.clone();
                let mut accelerator_token = 0;
                controller
                    .add_AcceleratorKeyPressed(
                        &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                            let Some(args) = args else { return Ok(()) };
                            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
                            args.KeyEventKind(&mut kind)?;
                            if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN {
                                return Ok(());
                            }
                            let mut key = 0;
                            args.VirtualKey(&mut key)?;
                            let current = fullscreen.get();
                            if key == VK_F11 || (current && key == VK_ESCAPE) {
                                args.SetHandled(true)?;
                                let mut status = COREWEBVIEW2_PHYSICAL_KEY_STATUS::default();
                                args.PhysicalKeyStatus(&mut status)?;
                                if !status.WasKeyDown.as_bool() {
                                    set_fullscreen(&fullscreen, &context, !current);
                                }
                            }
                            Ok(())
                        })),
                        &mut accelerator_token,
                    )
                    .map_err(|error| error.to_string())?;
                let core = controller
                    .CoreWebView2()
                    .map_err(|error| error.to_string())?;
                let settings = core.Settings().map_err(|error| error.to_string())?;
                settings
                    .SetAreHostObjectsAllowed(false)
                    .map_err(|error| error.to_string())?;
                settings
                    .SetIsWebMessageEnabled(false)
                    .map_err(|error| error.to_string())?;
                settings
                    .SetAreDefaultScriptDialogsEnabled(false)
                    .map_err(|error| error.to_string())?;
                let core = core
                    .cast::<ICoreWebView2_2>()
                    .map_err(|error| error.to_string())?;
                let mut token = 0;
                core.add_WebResourceResponseReceived(
                    &WebResourceResponseReceivedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        let mut code = 0;
                        args.Response()?.StatusCode(&mut code)?;
                        if (400..600).contains(&code) {
                            let mut uri = PWSTR::null();
                            args.Request()?.Uri(&mut uri)?;
                            let address = take_pwstr(uri);
                            if Url::parse(&address).is_ok_and(|target| {
                                resolve::webview_player_request(&observed, &target)
                            }) {
                                resolve::record(
                                    observed.as_str(),
                                    "WebView2",
                                    &address,
                                    Some(code as u16),
                                    started,
                                    "reproductor rechazado",
                                );
                                status.set(Page::Failed(code as u16));
                                repaint.request_repaint();
                            }
                        }
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|error| error.to_string())?;
            }
            view.load_url(url.as_str())
                .map_err(|error| error.to_string())?;
            Ok(Self {
                view,
                _context: context,
                state,
                bounds,
            })
        }

        pub fn is_stream(&self) -> bool {
            false
        }

        pub fn visible(&self) -> bool {
            true
        }

        pub fn progressed(&mut self) -> bool {
            false
        }

        pub fn finished(&self) -> bool {
            false
        }

        pub fn error(&self) -> Option<String> {
            match self.state.get() {
                Page::Failed(code) => Some(format!("El reproductor web devolvió HTTP {code}.")),
                _ => None,
            }
        }

        pub fn resize(&mut self, bounds: VideoBounds) -> net::Result<()> {
            if bounds != self.bounds {
                self.view
                    .set_bounds(native_bounds(bounds))
                    .map_err(|error| error.to_string())?;
                self.bounds = bounds;
            }
            Ok(())
        }
    }

    fn native_bounds(bounds: VideoBounds) -> Rect {
        Rect {
            position: PhysicalPosition::new(bounds.x, bounds.y).into(),
            size: PhysicalSize::new(bounds.width as u32, bounds.height as u32).into(),
        }
    }
}

#[cfg(windows)]
pub use windows::WebPlayer;

#[cfg(target_os = "macos")]
mod macos {
    use super::*;
    use crate::set_fullscreen;
    use purofutbol_native::{relay::Relay, resolve::Playback};
    use raw_window_handle::HasWindowHandle;
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
        time::{Duration, Instant},
    };
    use wry::{
        NewWindowResponse, PageLoadEvent, Rect, WebView, WebViewBuilder,
        dpi::{PhysicalPosition, PhysicalSize},
    };

    const STALL: Duration = Duration::from_secs(12);

    // Página local que reproduce HLS con AVFoundation y avisa su progreso por IPC.
    // Local page that plays HLS through AVFoundation and reports progress over IPC.
    const STREAM_PAGE: &str = r#"<!doctype html><html><head><meta charset="utf-8"><style>
html,body{margin:0;height:100%;background:#000;overflow:hidden}
video{width:100%;height:100%;object-fit:contain;background:#000}
</style></head><body><video id="v" autoplay playsinline controls></video><script>
const v=document.getElementById("v");
const send=m=>window.ipc.postMessage(m);
let last=-1;
v.addEventListener("timeupdate",()=>{if(v.currentTime!==last){last=v.currentTime;send("progress")}});
v.addEventListener("error",()=>send("error:"+(v.error?v.error.code:0)));
v.addEventListener("ended",()=>send("ended"));
v.addEventListener("pause",()=>{if(!v.ended)send("pause")});
v.addEventListener("play",()=>send("play"));
document.addEventListener("keydown",e=>{
if(e.key==="Escape"){send("exit");e.preventDefault()}
else if(e.metaKey&&e.ctrlKey&&e.code==="KeyF"){send("toggle");e.preventDefault()}
});
v.src=__SOURCE__;
</script></body></html>"#;

    #[derive(Default)]
    struct Stream {
        progress: Option<Instant>,
        paused: bool,
        ended: bool,
        error: Option<String>,
    }

    pub struct WebPlayer {
        view: WebView,
        bounds: VideoBounds,
        started: Instant,
        stream: Option<(Relay, Rc<RefCell<Stream>>, String, String)>,
        reported: bool,
    }

    fn builder<'a>(bounds: VideoBounds) -> WebViewBuilder<'a> {
        WebViewBuilder::new()
            .with_bounds(native_bounds(bounds))
            .with_background_color((0, 0, 0, 255))
            .with_autoplay(true)
            .with_devtools(false)
            .with_clipboard(false)
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_download_started_handler(|_, _| false)
            .with_drag_drop_handler(|_| true)
    }

    impl WebPlayer {
        pub fn open(
            url: &Url,
            parent: &impl HasWindowHandle,
            bounds: VideoBounds,
            ctx: &eframe::egui::Context,
            _fullscreen: Rc<Cell<bool>>,
        ) -> net::Result<Self> {
            if !resolve::webview_permitted(url) {
                return Err("Reproductor web fuera de la configuración".into());
            }
            let loaded = Rc::new(Cell::new(false));
            let repaint = ctx.clone();
            let origin = url.origin();
            let navigation_embed = url.clone();
            let embed = url.clone();
            let started = Instant::now();
            let view = builder(bounds)
                .with_navigation_handler(move |location| {
                    Url::parse(&location).is_ok_and(|url| {
                        net::valid_https(&url)
                            && (url.origin() == origin
                                || resolve::webview_player_request(&navigation_embed, &url))
                    })
                })
                .with_on_page_load_handler(move |event, address| {
                    if matches!(event, PageLoadEvent::Finished) && !loaded.replace(true) {
                        resolve::record(
                            embed.as_str(),
                            "WKWebView",
                            &address,
                            None,
                            started,
                            "reproductor integrado",
                        );
                        repaint.request_repaint();
                    }
                })
                .with_url(url.as_str())
                .build_as_child(parent)
                .map_err(|error| format!("No se pudo iniciar el reproductor web. {error}"))?;
            Ok(Self {
                view,
                bounds,
                started,
                stream: None,
                reported: false,
            })
        }

        pub fn stream(
            playback: &Playback,
            parent: &impl HasWindowHandle,
            bounds: VideoBounds,
            ctx: &eframe::egui::Context,
            fullscreen: Rc<Cell<bool>>,
        ) -> net::Result<Self> {
            let relay = Relay::start()?;
            let local = relay.register(playback)?;
            let source = serde_json::to_string(&local).map_err(|error| error.to_string())?;
            let address = relay.page(STREAM_PAGE.replace("__SOURCE__", &source));
            let allowed = address.clone();
            let status = Rc::new(RefCell::new(Stream::default()));
            let events = Rc::clone(&status);
            let context = ctx.clone();
            let view = builder(bounds)
                .with_navigation_handler(move |location| location == allowed)
                .with_ipc_handler(move |request| {
                    let message = request.body().as_str();
                    let mut stream = events.borrow_mut();
                    match message {
                        "progress" => stream.progress = Some(Instant::now()),
                        "ended" => stream.ended = true,
                        "pause" => stream.paused = true,
                        "play" => {
                            stream.paused = false;
                            if stream.progress.is_some() {
                                stream.progress = Some(Instant::now());
                            }
                        }
                        "toggle" => set_fullscreen(&fullscreen, &context, !fullscreen.get()),
                        "exit" => set_fullscreen(&fullscreen, &context, false),
                        error => {
                            let code = error.strip_prefix("error:").unwrap_or(error);
                            stream.error =
                                Some(format!("WebKit no pudo reproducir la señal ({code})"));
                        }
                    }
                    context.request_repaint();
                })
                .with_url(&address)
                .build_as_child(parent)
                .map_err(|error| format!("No se pudo iniciar el reproductor. {error}"))?;
            Ok(Self {
                view,
                bounds,
                started: Instant::now(),
                stream: Some((relay, status, playback.embed.clone(), local)),
                reported: false,
            })
        }

        pub fn is_stream(&self) -> bool {
            self.stream.is_some()
        }

        pub fn visible(&self) -> bool {
            self.stream
                .as_ref()
                .is_none_or(|(_, status, ..)| status.borrow().progress.is_some())
        }

        pub fn progressed(&mut self) -> bool {
            let Some((_, status, embed, local)) = &self.stream else {
                return false;
            };
            if status.borrow().progress.is_none() {
                return false;
            }
            if !self.reported {
                self.reported = true;
                resolve::record(
                    embed,
                    "WKWebView",
                    local,
                    None,
                    self.started,
                    "video integrado",
                );
            }
            true
        }

        pub fn finished(&self) -> bool {
            self.stream
                .as_ref()
                .is_some_and(|(_, status, ..)| status.borrow().ended)
        }

        pub fn error(&self) -> Option<String> {
            let (_, status, embed, local) = self.stream.as_ref()?;
            let status = status.borrow();
            let error = match (&status.error, status.progress) {
                (Some(error), _) => error.clone(),
                (None, None) if self.started.elapsed() >= STALL => {
                    "WebKit no presentó video".into()
                }
                (None, Some(last)) if !status.paused && last.elapsed() >= STALL => {
                    "La señal dejó de avanzar".into()
                }
                _ => return None,
            };
            resolve::record(
                embed,
                "WKWebView",
                local,
                None,
                self.started,
                &format!("Muerta. {error}"),
            );
            Some(error)
        }

        pub fn resize(&mut self, bounds: VideoBounds) -> net::Result<()> {
            if bounds != self.bounds {
                self.view
                    .set_bounds(native_bounds(bounds))
                    .map_err(|error| error.to_string())?;
                self.bounds = bounds;
            }
            Ok(())
        }
    }

    fn native_bounds(bounds: VideoBounds) -> Rect {
        Rect {
            position: PhysicalPosition::new(bounds.x, bounds.y).into(),
            size: PhysicalSize::new(bounds.width as u32, bounds.height as u32).into(),
        }
    }
}

#[cfg(target_os = "macos")]
pub use macos::WebPlayer;

#[cfg(not(any(windows, target_os = "macos")))]
mod unsupported {
    use super::*;
    use std::{cell::Cell, rc::Rc};

    pub struct WebPlayer;

    impl WebPlayer {
        pub fn open<P>(
            _url: &Url,
            _parent: &P,
            _bounds: VideoBounds,
            _ctx: &eframe::egui::Context,
            _fullscreen: Rc<Cell<bool>>,
        ) -> net::Result<Self> {
            Err("El reproductor web integrado no está disponible en este sistema".into())
        }

        pub fn is_stream(&self) -> bool {
            false
        }

        pub fn visible(&self) -> bool {
            true
        }

        pub fn progressed(&mut self) -> bool {
            false
        }

        pub fn finished(&self) -> bool {
            false
        }

        pub fn error(&self) -> Option<String> {
            None
        }

        pub fn resize(&mut self, _bounds: VideoBounds) -> net::Result<()> {
            Ok(())
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub use unsupported::WebPlayer;
