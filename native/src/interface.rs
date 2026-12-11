use super::{ActivePlayer, App, Section, set_fullscreen};
use chrono::{DateTime, Datelike, Days, NaiveDate, Utc};
use chrono_tz::America::Santiago;
use eframe::egui::{
    self, Align, Align2, Button, Color32, Context, CornerRadius, FontId, Frame, Layout, Margin,
    Rect, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2,
};
use purofutbol_native::{
    club::Fixture,
    hls,
    model::{self, Event, Signal},
    resolve::{self, Verdict},
};

// Paleta y radios: Windows conserva el diseño original; macOS usa los colores del sistema en modo oscuro.
// Palette and radii: Windows keeps the original design; macOS uses the system dark-mode colors.
#[cfg(not(target_os = "macos"))]
mod palette {
    use super::Color32;
    pub const BG: Color32 = Color32::from_rgb(8, 15, 31);
    pub const PANEL: Color32 = Color32::from_rgb(13, 24, 45);
    pub const CARD: Color32 = Color32::from_rgb(18, 33, 60);
    pub const BORDER: Color32 = Color32::from_rgb(43, 66, 105);
    pub const BLUE: Color32 = Color32::from_rgb(38, 81, 222);
    pub const BLUE_LIGHT: Color32 = Color32::from_rgb(157, 183, 255);
    pub const RED: Color32 = Color32::from_rgb(245, 76, 103);
    pub const WHITE: Color32 = Color32::from_rgb(244, 248, 255);
    pub const MUTED: Color32 = Color32::from_rgb(161, 181, 214);
    pub const GREEN: Color32 = Color32::from_rgb(115, 233, 193);
    pub const AMBER: Color32 = Color32::from_rgb(255, 200, 122);
    pub const HOVER: Color32 = Color32::from_rgb(35, 59, 103);
    pub const SELECTED: Color32 = Color32::from_rgb(32, 55, 101);
    pub const CARD_HOVER: Color32 = Color32::from_rgb(26, 49, 94);
    pub const HERO: Color32 = Color32::from_rgb(22, 53, 141);
    pub const HERO_RING: Color32 = Color32::from_rgb(47, 79, 177);
    pub const CLUB_HERO: Color32 = Color32::from_rgb(19, 49, 134);
    pub const CLUB_RING: Color32 = Color32::from_rgb(48, 81, 171);
    pub const TILE: Color32 = Color32::from_rgb(22, 47, 92);
    pub const RADIUS_SCALE: f32 = 1.;
}

#[cfg(target_os = "macos")]
mod palette {
    use super::Color32;
    pub const BG: Color32 = Color32::from_rgb(30, 30, 30);
    pub const PANEL: Color32 = Color32::from_rgb(40, 40, 42);
    pub const CARD: Color32 = Color32::from_rgb(44, 44, 46);
    pub const BORDER: Color32 = Color32::from_rgb(58, 58, 60);
    pub const BLUE: Color32 = Color32::from_rgb(10, 132, 255);
    pub const BLUE_LIGHT: Color32 = Color32::from_rgb(100, 170, 255);
    pub const RED: Color32 = Color32::from_rgb(255, 69, 58);
    pub const WHITE: Color32 = Color32::from_rgb(242, 242, 247);
    pub const MUTED: Color32 = Color32::from_rgb(152, 152, 157);
    pub const GREEN: Color32 = Color32::from_rgb(48, 209, 88);
    pub const AMBER: Color32 = Color32::from_rgb(255, 159, 10);
    pub const HOVER: Color32 = Color32::from_rgb(58, 58, 60);
    pub const SELECTED: Color32 = Color32::from_rgb(28, 58, 98);
    pub const CARD_HOVER: Color32 = Color32::from_rgb(54, 54, 58);
    pub const HERO: Color32 = Color32::from_rgb(0, 88, 200);
    pub const HERO_RING: Color32 = Color32::from_rgb(40, 120, 230);
    pub const CLUB_HERO: Color32 = Color32::from_rgb(0, 80, 184);
    pub const CLUB_RING: Color32 = Color32::from_rgb(40, 112, 214);
    pub const TILE: Color32 = Color32::from_rgb(58, 58, 60);
    pub const RADIUS_SCALE: f32 = 0.65;
}

use palette::*;

// Escala un radio de esquina según la plataforma.
// Scales a corner radius for the current platform.
fn radius(value: f32) -> f32 {
    (value * RADIUS_SCALE).round()
}

fn corner(value: f32) -> CornerRadius {
    CornerRadius::same(radius(value) as u8)
}

pub fn configure(ctx: &Context) {
    if let Some((name, data)) = system_font() {
        let mut fonts = egui::FontDefinitions::default();
        fonts
            .font_data
            .insert(name.into(), egui::FontData::from_owned(data).into());
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, name.into());
        ctx.set_fonts(fonts);
    }
    // En macOS la app es siempre oscura; sin esto egui sigue el tema claro del sistema y deja texto negro sobre fondo oscuro.
    // On macOS the app is always dark; otherwise egui follows the system light theme and draws black text on dark panels.
    let theme = if cfg!(target_os = "macos") {
        ctx.set_theme(egui::Theme::Dark);
        egui::Theme::Dark
    } else {
        ctx.theme()
    };
    let mut style = (*ctx.style_of(theme)).clone();
    style.visuals = egui::Visuals::dark();
    style.visuals.panel_fill = BG;
    style.visuals.window_fill = PANEL;
    style.visuals.extreme_bg_color = PANEL;
    style.visuals.faint_bg_color = CARD;
    style.visuals.selection.bg_fill = BLUE;
    style.visuals.override_text_color = Some(WHITE);
    style.visuals.widgets.inactive.bg_fill = CARD;
    style.visuals.widgets.inactive.weak_bg_fill = CARD;
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    style.visuals.widgets.hovered.bg_fill = HOVER;
    style.visuals.widgets.hovered.weak_bg_fill = HOVER;
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BLUE_LIGHT);
    style.visuals.widgets.active.bg_fill = BLUE;
    style.visuals.widgets.active.weak_bg_fill = BLUE;
    style.visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, BLUE_LIGHT);
    style.visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, BORDER);
    style.spacing.item_spacing = vec2(8., 8.);
    style.spacing.button_padding = vec2(12., 7.);
    style.spacing.interact_size.y = 34.;
    if cfg!(target_os = "macos") {
        ctx.set_style_of(theme, style);
    } else {
        ctx.set_style(style);
    }
}

// Fuente de la interfaz del sistema: Segoe UI en Windows y SF Pro en macOS.
// System UI font: Segoe UI on Windows and SF Pro on macOS.
fn system_font() -> Option<(&'static str, Vec<u8>)> {
    if cfg!(target_os = "macos") {
        let data = std::fs::read("/System/Library/Fonts/SFNS.ttf").ok()?;
        return Some(("SF Pro", data));
    }
    let folder = std::env::var_os("WINDIR")?;
    let path = std::path::PathBuf::from(folder)
        .join("Fonts")
        .join("segoeui.ttf");
    Some(("Segoe UI", std::fs::read(path).ok()?))
}

pub fn load_club_crest(ctx: &Context, bytes: &[u8]) -> Option<egui::TextureHandle> {
    // Se limita el tamaño de la imagen antes de decodificarla.
    if bytes.get(..8)? != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    for field in [16..20, 20..24] {
        let size = u32::from_be_bytes(bytes.get(field)?.try_into().ok()?);
        if !(1..=1024).contains(&size) {
            return None;
        }
    }
    let png = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    let size = [png.width() as usize, png.height() as usize];
    let texture = egui::ColorImage::from_rgba_unmultiplied(size, &png);
    Some(ctx.load_texture(
        "escudo Universidad de Chile",
        texture,
        egui::TextureOptions::LINEAR,
    ))
}

pub fn draw(app: &mut App, ctx: &Context) -> Option<Rect> {
    if app.fullscreen.get() {
        return Some(
            egui::CentralPanel::default()
                .frame(Frame::new().fill(Color32::BLACK))
                .show(ctx, |ui| ui.max_rect())
                .inner,
        );
    }
    let now = Utc::now();
    let today = model::day(now);
    let mut selection = None;
    header(app, ctx);
    if app.section != Section::Club || app.selected.is_some() {
        signals(app, ctx, now, &mut selection);
    }
    let surface = egui::CentralPanel::default()
        .frame(Frame::new().fill(BG).inner_margin(Margin::same(18)))
        .show(ctx, |ui| {
            if app.selected.is_some() {
                return player_panel(app, ui);
            }
            match app.section {
                Section::Matches => calendar(app, ui, now, today, &mut selection),
                Section::Club => club_page(app, ui, now, &mut selection),
                Section::Channels => channels(ui, now, &mut selection),
            }
            None
        })
        .inner;
    if let Some(event) = selection {
        if event.key.starts_with("canal:") {
            app.section = Section::Channels;
        }
        app.open(event, ctx);
        ctx.request_repaint();
    }
    surface
}

// Franja superior bajo los botones de ventana de macOS: muestra el título y permite mover la ventana.
// Strip under the macOS window buttons: shows the title and lets the window be dragged.
fn title_bar(ui: &mut Ui) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::click_and_drag());
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        "PuroFútbol",
        FontId::proportional(13.),
        MUTED,
    );
    if response.double_clicked() {
        let maximized = ui.input(|input| input.viewport().maximized.unwrap_or(false));
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
    } else if response.drag_started() {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
}

fn header(app: &mut App, ctx: &Context) {
    egui::TopBottomPanel::top("barra superior")
        .frame(Frame::new().fill(PANEL))
        .show(ctx, |ui| {
            if cfg!(target_os = "macos") {
                title_bar(ui);
            }
            let (stripe, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 3.), Sense::hover());
            ui.painter().rect_filled(stripe, 0., RED);
            Frame::new()
                .inner_margin(Margin::symmetric(18, 9))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (mark, _) = ui.allocate_exact_size(vec2(42., 42.), Sense::hover());
                        ui.painter().rect_filled(mark, radius(12.), BLUE);
                        ui.painter().rect_filled(
                            Rect::from_min_size(
                                pos2(mark.left() + 30., mark.top() + 5.),
                                vec2(7., 7.),
                            ),
                            3.,
                            RED,
                        );
                        ui.painter().text(
                            mark.center(),
                            Align2::CENTER_CENTER,
                            "PF",
                            FontId::proportional(18.),
                            WHITE,
                        );
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.;
                            ui.label(RichText::new("PuroFútbol").size(24.).strong());
                            ui.label(RichText::new("Guía y transmisiones").size(12.).color(MUTED));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let club_tab = app.section == Section::Club;
                            let busy = if club_tab {
                                app.club_loading.is_some() || app.loading.is_some()
                            } else {
                                app.loading.is_some()
                            };
                            let refresh = ui.add_enabled(
                                !busy && !(club_tab && app.offline),
                                action("Actualizar", false),
                            );
                            if refresh.clicked() {
                                app.reload(ctx);
                                if club_tab {
                                    app.reload_club(ctx);
                                }
                            }
                            if ui
                                .add(chip("Canales", app.section == Section::Channels))
                                .clicked()
                            {
                                app.browse(Section::Channels);
                            }
                            if ui.add(chip("La U", club_tab)).clicked() {
                                app.browse(Section::Club);
                            }
                            if ui
                                .add(chip("Partidos", app.section == Section::Matches))
                                .clicked()
                            {
                                app.browse(Section::Matches);
                            }
                            if busy {
                                ui.spinner();
                            }
                        });
                    });
                });
        });
}

fn club_page(app: &App, ui: &mut Ui, now: DateTime<Utc>, selection: &mut Option<Event>) {
    let (hero, _) = ui.allocate_exact_size(vec2(ui.available_width(), 148.), Sense::hover());
    ui.painter().rect_filled(hero, radius(18.), CLUB_HERO);
    let decoration = ui.painter().with_clip_rect(hero.shrink(10.));
    for radius in [48., 77., 106., 135.] {
        decoration.circle_stroke(
            pos2(hero.right() - 42., hero.center().y),
            radius,
            Stroke::new(1.2_f32, CLUB_RING),
        );
    }
    let tile = Rect::from_min_size(pos2(hero.left() + 23., hero.top() + 19.), vec2(110., 110.));
    ui.painter().rect_filled(tile, radius(14.), WHITE);
    if let Some(crest) = &app.club_crest {
        ui.painter().image(
            crest.id(),
            tile.shrink(8.),
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            Color32::WHITE,
        );
    } else {
        ui.painter().text(
            tile.center(),
            Align2::CENTER_CENTER,
            "U",
            FontId::proportional(48.),
            BLUE,
        );
    }
    let x = tile.right() + 21.;
    let available = hero.right() - x - 18.;
    ui.painter().rect_filled(
        Rect::from_min_size(pos2(x, hero.top() + 33.), vec2(32., 3.)),
        2.,
        RED,
    );
    single_line(
        ui,
        pos2(x, hero.top() + 44.),
        "Universidad de Chile",
        32.,
        available,
        WHITE,
    );
    single_line(
        ui,
        pos2(x, hero.top() + 90.),
        "Partidos y transmisiones",
        16.,
        available,
        BLUE_LIGHT,
    );
    ui.add_space(6.);

    if app.offline {
        ui.label(
            RichText::new("Calendario en línea desactivado en modo sin conexión.").color(MUTED),
        );
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("ESPN · Hora de Chile").color(MUTED));
        if let Some(calendar) = &app.club_calendar {
            let time = calendar
                .updated_at
                .with_timezone(&Santiago)
                .format("%H:%M:%S");
            ui.label(
                RichText::new(format!("Última actualización {time}"))
                    .size(13.)
                    .color(MUTED),
            );
        }
        if app.club_loading.is_some() || app.club_refresh.is_none() {
            ui.spinner();
        }
    });
    if let Some(error) = &app.club_error {
        let caption = if app.club_calendar.is_some() {
            "Falló la actualización. Se muestra la última consulta."
        } else {
            "El calendario de ESPN no respondió."
        };
        ui.label(RichText::new(caption).color(AMBER))
            .on_hover_text(error);
    }
    let Some(calendar) = &app.club_calendar else {
        return;
    };
    let mut fixtures = calendar
        .fixtures
        .iter()
        .filter(|fixture| fixture.visible(now))
        .peekable();
    if fixtures.peek().is_none() {
        ui.label(RichText::new("No hay próximos partidos publicados.").color(MUTED));
        return;
    }
    ui.add_space(4.);
    egui::ScrollArea::vertical()
        .id_salt("agenda de la U")
        .show(ui, |ui| {
            for fixture in fixtures {
                let event = fixture.transmissions(app.agenda.transmission_events());
                let count = event
                    .as_ref()
                    .map_or(0, |event| resolve::signals(event).len());
                if club_fixture(ui, fixture, count, app.loading.is_some()) {
                    *selection = event;
                }
            }
        });
}

fn club_fixture(ui: &mut Ui, fixture: &Fixture, signal_count: usize, loading: bool) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 133.), Sense::hover());
    ui.painter().rect(
        rect,
        radius(13.),
        CARD,
        Stroke::new(1.0_f32, BORDER),
        StrokeKind::Inside,
    );
    let tile = Rect::from_min_size(pos2(rect.left() + 11., rect.top() + 10.), vec2(114., 59.));
    ui.painter().rect_filled(tile, radius(9.), TILE);
    let weekdays = ["Lun", "Mar", "Mié", "Jue", "Vie", "Sáb", "Dom"];
    let months = [
        "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic",
    ];
    let date = fixture.day;
    let date = format!(
        "{} {} {}",
        weekdays[date.weekday().num_days_from_monday() as usize],
        date.day(),
        months[date.month0() as usize]
    );
    let time = fixture.kickoff.map_or_else(
        || "Por confirmar".to_owned(),
        |kickoff| kickoff.with_timezone(&Santiago).format("%H:%M").to_string(),
    );
    ui.painter().text(
        pos2(tile.center().x, tile.top() + 8.),
        Align2::CENTER_TOP,
        date,
        FontId::proportional(13.),
        BLUE_LIGHT,
    );
    ui.painter().text(
        pos2(tile.center().x, tile.top() + 26.),
        Align2::CENTER_TOP,
        time,
        FontId::proportional(17.),
        WHITE,
    );

    let x = tile.right() + 17.;
    let width = rect.right() - x - 88.;
    let competition = fixture.phase.map_or_else(
        || fixture.competition.clone(),
        |phase| format!("{} · {phase}", fixture.competition),
    );
    single_line(
        ui,
        pos2(x, rect.top() + 16.),
        &competition,
        13.,
        width,
        BLUE_LIGHT,
    );
    single_line(
        ui,
        pos2(x, rect.top() + 36.),
        &format!("{} vs {}", fixture.home, fixture.away),
        18.,
        width,
        WHITE,
    );
    let (role, accent) = if fixture.live {
        ("En vivo", RED)
    } else if fixture.is_home {
        ("Local", BLUE)
    } else {
        ("Visita", PANEL)
    };
    let badge = Rect::from_min_size(
        pos2(rect.right() - 75., tile.center().y - 13.),
        vec2(60., 26.),
    );
    ui.painter().rect_filled(badge, radius(7.), accent);
    ui.painter().text(
        badge.center(),
        Align2::CENTER_CENTER,
        role,
        FontId::proportional(12.),
        WHITE,
    );

    if let Some(coverage) = fixture.coverage() {
        single_line(
            ui,
            pos2(x, rect.top() + 62.),
            &coverage.video,
            13.,
            rect.right() - x - 13.,
            MUTED,
        );
    }
    let actions = Rect::from_min_max(
        pos2(x, rect.top() + 86.),
        pos2(rect.right() - 13., rect.bottom() - 10.),
    );
    ui.new_child(egui::UiBuilder::new().max_rect(actions))
        .horizontal(|ui| {
            if signal_count > 0 {
                ui.add(action(format!("Ver señales ({signal_count})"), true))
                    .clicked()
            } else {
                let status = if loading {
                    "Consultando enlaces de video…"
                } else {
                    "Video en la app por verificar"
                };
                ui.label(RichText::new(status).size(13.).color(MUTED));
                false
            }
        })
        .inner
}

fn signals(app: &mut App, ctx: &Context, now: DateTime<Utc>, selection: &mut Option<Event>) {
    let width = if ctx.screen_rect().width() < 900. {
        266.
    } else {
        330.
    };
    egui::SidePanel::right("reproduccion")
        .exact_width(width)
        .resizable(false)
        .frame(
            Frame::new()
                .fill(PANEL)
                .stroke(Stroke::new(1.0_f32, BORDER))
                .inner_margin(Margin::same(16)),
        )
        .show(ctx, |ui| {
            ui.label(RichText::new("Reproducción").size(19.).strong());
            ui.add_space(2.);
            let Some(event) = &app.selected else {
                Frame::new()
                    .fill(CARD)
                    .corner_radius(corner(13.))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        let prompt = if app.section == Section::Channels {
                            "Elige un canal"
                        } else {
                            "Elige un partido"
                        };
                        ui.label(RichText::new(prompt).size(18.).strong());
                        ui.label(
                            RichText::new("Aquí aparecerán las señales disponibles para verlo.")
                                .color(MUTED),
                        );
                    });
                if ui.add(action("Probar reproductor", false)).clicked() {
                    *selection = Some(channel_event(
                        "demo",
                        "Muestra HLS pública",
                        now,
                        vec![hls::demo_signal()],
                    ));
                }
                return;
            };
            let mut requested = None;
            let mut stop = false;
            let ready = app
                .statuses
                .iter()
                .filter(|state| matches!(state, Verdict::Ready(_)))
                .count();
            let browser = app
                .statuses
                .iter()
                .filter(|state| matches!(state, Verdict::Browser(_)))
                .count();
            let official = app
                .statuses
                .iter()
                .filter(|state| matches!(state, Verdict::Official(_)))
                .count();
            let checking = app.verify.is_some();
            let play_index = app.statuses.iter().position(|state| {
                matches!(
                    state,
                    Verdict::Ready(_) | Verdict::Browser(_) | Verdict::Official(_)
                )
            });
            Frame::new()
                .fill(CARD)
                .corner_radius(corner(13.))
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if let Some(league) = &event.league {
                        ui.label(RichText::new(league).size(12.).color(BLUE_LIGHT));
                    }
                    ui.label(RichText::new(&event.title).size(19.).strong());
                    ui.add_space(2.);
                    if let Some(player) = &app.player {
                        let mode = if !app.video_visible {
                            "Conectando…"
                        } else {
                            match player {
                                ActivePlayer::Native(_) if cfg!(windows) => "En reproducción",
                                ActivePlayer::Native(_) => {
                                    "En reproducción en la ventana de FFplay"
                                }
                                ActivePlayer::Web(player) if player.is_stream() => {
                                    "En reproducción"
                                }
                                ActivePlayer::Web(_) => "Reproductor web integrado",
                            }
                        };
                        ui.label(RichText::new(format!("●  {mode}")).color(GREEN).size(13.));
                        stop = ui
                            .add_sized([ui.available_width(), 36.], action("Detener", false))
                            .clicked();
                    } else if let Some(index) = play_index {
                        let label = match &app.statuses[index] {
                            Verdict::Official(_) => "Abrir HBO Max",
                            Verdict::Browser(_) => "Abrir reproductor web",
                            _ => "Reproducir",
                        };
                        if ui
                            .add_sized([ui.available_width(), 36.], action(label, true))
                            .clicked()
                        {
                            requested = Some(index);
                        }
                    } else if checking {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new("Buscando señales…").color(MUTED));
                        });
                    } else {
                        ui.label(RichText::new("Sin señal disponible").color(AMBER));
                        if app.section != Section::Club
                            && club(event)
                            && ui
                                .add_sized(
                                    [ui.available_width(), 36.],
                                    action("Abrir TNT Sports", true),
                                )
                                .clicked()
                        {
                            *selection = Some(channel_event(
                                "canal:tnt",
                                "TNT Sports",
                                now,
                                resolve::tnt_channels(),
                            ));
                        }
                    }
                });

            if !app.note.is_empty() {
                ui.label(RichText::new(&app.note).color(AMBER));
            }
            if !app.signals.is_empty() {
                ui.add_space(6.);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Señales").size(15.).strong());
                    ui.label(
                        RichText::new(format!(
                            "{ready} listas · {browser} web · {official} oficiales"
                        ))
                        .size(12.)
                        .color(MUTED),
                    );
                });
                egui::ScrollArea::vertical()
                    .id_salt("fuentes del partido")
                    .show(ui, |ui| {
                        for (index, signal) in app.signals.iter().enumerate() {
                            let selected = app.playing == Some(index);
                            if signal_row(ui, signal, &app.statuses[index], selected).clicked() {
                                requested = Some(index);
                            }
                        }
                    });
            }
            if stop {
                app.stop();
            }
            if let Some(index) = requested {
                app.requested = Some(index);
            }
        });
}

fn signal_row(ui: &mut Ui, signal: &Signal, state: &Verdict, selected: bool) -> egui::Response {
    let enabled = matches!(
        state,
        Verdict::Ready(_) | Verdict::Browser(_) | Verdict::Official(_)
    );
    let size = vec2(ui.available_width(), 51.);
    let (id, rect) = ui.allocate_space(size);
    let response = ui.interact(
        rect,
        id,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let bg = if selected || response.hovered() && enabled {
        SELECTED
    } else {
        CARD
    };
    let color = match state {
        Verdict::Ready(_) => GREEN,
        Verdict::Browser(_) | Verdict::Official(_) => BLUE_LIGHT,
        Verdict::Dead => RED,
        Verdict::Unsupported(_) => AMBER,
        _ => MUTED,
    };
    ui.painter().rect(
        rect,
        radius(10.),
        bg,
        Stroke::new(1.0_f32, if selected { BLUE_LIGHT } else { BORDER }),
        StrokeKind::Inside,
    );
    ui.painter()
        .circle_filled(pos2(rect.left() + 14., rect.top() + 20.), 3.5, color);
    let x = rect.left() + 25.;
    let host = url::Url::parse(&signal.embed_url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned));
    let label = signal
        .label
        .rsplit_once(" · ")
        .map_or(signal.label.as_str(), |(_, channel)| channel);
    let label = label.strip_prefix("TNT Sports Premium ").unwrap_or(label);
    single_line(
        ui,
        pos2(x, rect.top() + 7.),
        label,
        14.,
        rect.right() - x - 10.,
        WHITE,
    );
    let text = if selected {
        "Reproduciendo"
    } else {
        state.name()
    };
    let text = state
        .detail()
        .map_or_else(|| text.to_owned(), |detail| format!("{text} · {detail}"));
    let subtitle = host.map_or_else(|| text.clone(), |host| format!("{text} · {host}"));
    single_line(
        ui,
        pos2(x, rect.top() + 27.),
        &subtitle,
        11.5,
        rect.right() - x - 10.,
        color,
    );
    let detail = state
        .detail()
        .map_or_else(String::new, |reason| format!(" · {reason}"));
    response.on_hover_text(format!("{} · {}{}", signal.label, state.name(), detail))
}

fn player_panel(app: &mut App, ui: &mut Ui) -> Option<Rect> {
    let section = app.section;
    let back = match section {
        Section::Matches => "‹  Partidos",
        Section::Club => "‹  La U",
        Section::Channels => "‹  Canales",
    };
    let back_clicked = ui
        .horizontal(|ui| {
            let back_clicked = ui.add(action(back, false)).clicked();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let button = ui
                    .add_enabled(app.player.is_some(), action("Pantalla completa", false))
                    .on_hover_text(if cfg!(target_os = "macos") {
                        "⌃⌘F para alternar · Esc para salir"
                    } else {
                        "F11 para alternar · Esc para salir"
                    });
                if button.clicked() {
                    set_fullscreen(&app.fullscreen, ui.ctx(), true);
                }
            });
            back_clicked
        })
        .inner;
    if back_clicked {
        app.browse(section);
        return None;
    }
    let event = app.selected.as_ref()?;
    ui.add_space(6.);
    ui.label(RichText::new(&event.title).size(26.).strong());
    let padding = 4.;
    let width = ui
        .available_width()
        .min((ui.available_height() - padding).max(1.) * (16. / 9.));
    let height = width * (9. / 16.);
    let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let rect = Rect::from_center_size(outer.center(), vec2(width, height));
    ui.painter().rect(
        rect,
        radius(8.),
        Color32::BLACK,
        Stroke::new(1.0_f32, BORDER),
        StrokeKind::Inside,
    );
    if !app.video_visible {
        let message = if app.verify.is_some() || app.player.is_some() {
            "Conectando con la señal…"
        } else if app.statuses.iter().any(|status| {
            matches!(
                status,
                Verdict::Ready(_) | Verdict::Browser(_) | Verdict::Official(_)
            )
        }) {
            "Elige una señal para reproducir"
        } else {
            "Sin señal disponible"
        };
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            message,
            FontId::proportional(16.),
            MUTED,
        );
    }
    Some(rect.shrink(2.))
}

fn channels(ui: &mut Ui, now: DateTime<Utc>, selection: &mut Option<Event>) {
    ui.label(RichText::new("Canales").size(32.).strong());
    ui.label(RichText::new("Elige un canal para verlo en PuroFútbol.").color(MUTED));
    ui.add_space(10.);
    egui::ScrollArea::vertical()
        .id_salt("lista de canales")
        .show(ui, |ui| {
            if channel_row(
                ui,
                "TNT",
                "TNT Sports",
                "HBO Max oficial · ArgentinaHD 1080p · Alternativas 480p",
                RED,
            )
            .clicked()
            {
                *selection = Some(channel_event(
                    "canal:tnt",
                    "TNT Sports",
                    now,
                    resolve::tnt_channels(),
                ));
            }
            for entry in resolve::channels() {
                let badge = entry.name.split_whitespace().next().unwrap_or(&entry.name);
                if channel_row(ui, badge, &entry.name, "Señales de la guía", BLUE).clicked() {
                    let mut event = channel_event(
                        &format!("canal:{}", entry.key),
                        &entry.name,
                        now,
                        Vec::new(),
                    );
                    event.references = entry.references.clone();
                    event.declared = event.references.len();
                    *selection = Some(event);
                }
            }
        });
}

fn channel_row(
    ui: &mut Ui,
    badge: &str,
    title: &str,
    detail: &str,
    accent: Color32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 76.), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, title));
    let hover = response.hovered();
    ui.painter().rect(
        rect,
        radius(13.),
        if hover { CARD_HOVER } else { CARD },
        Stroke::new(1.0_f32, if hover { BLUE_LIGHT } else { BORDER }),
        StrokeKind::Inside,
    );
    let mark = Rect::from_min_size(pos2(rect.left() + 13., rect.top() + 13.), vec2(62., 50.));
    ui.painter().rect_filled(mark, radius(10.), accent);
    ui.painter().text(
        mark.center(),
        Align2::CENTER_CENTER,
        badge,
        FontId::proportional(17.),
        WHITE,
    );
    let x = rect.left() + 91.;
    let width = rect.right() - x - 34.;
    single_line(ui, pos2(x, rect.top() + 12.), title, 19., width, WHITE);
    single_line(ui, pos2(x, rect.top() + 41.), detail, 13., width, MUTED);
    ui.painter().text(
        pos2(rect.right() - 15., rect.center().y),
        Align2::RIGHT_CENTER,
        "›",
        FontId::proportional(25.),
        BLUE_LIGHT,
    );
    response
}

fn calendar(
    app: &mut App,
    ui: &mut Ui,
    now: DateTime<Utc>,
    today: NaiveDate,
    selection: &mut Option<Event>,
) {
    let date = today.checked_add_days(Days::new(app.date)).unwrap_or(today);
    let mut query = model::fold(app.query.trim());
    query.retain(|ch| ch != '.');
    let count = app
        .agenda
        .events
        .iter()
        .filter(|event| matches_event(event, date, &app.sport, app.club_only, &query))
        .count();
    hero(ui, date, count);

    ui.horizontal_wrapped(|ui| {
        for offset in 0..7 {
            let Some(day) = today.checked_add_days(Days::new(offset)) else {
                break;
            };
            let label = if offset == 0 {
                "Hoy".into()
            } else {
                let abbr = ["Lun", "Mar", "Mié", "Jue", "Vie", "Sáb", "Dom"];
                format!(
                    "{} {}",
                    abbr[day.weekday().num_days_from_monday() as usize],
                    day.day()
                )
            };
            if ui.add(chip(label, app.date == offset)).clicked() {
                app.date = offset;
            }
        }
    });
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 190.).max(110.);
        ui.add_sized(
            [width, 36.],
            TextEdit::singleline(&mut app.query)
                .hint_text("Buscar equipo o liga")
                .margin(Margin::symmetric(10, 7)),
        );
        if ui.add(chip("Solo la U", app.club_only)).clicked() {
            app.club_only = !app.club_only;
            if app.club_only {
                app.sport.clear();
            }
        }
        egui::ComboBox::from_id_salt("deportes")
            .width(85.)
            .selected_text(sport_name(&app.sport))
            .show_ui(ui, |ui| {
                for sport in [
                    "", "futbol", "nba", "nfl", "nhl", "f1", "tenis", "ufc", "otros",
                ] {
                    if ui
                        .selectable_value(&mut app.sport, sport.to_owned(), sport_name(sport))
                        .clicked()
                        && !matches!(sport, "" | "futbol")
                    {
                        app.club_only = false;
                    }
                }
            });
    });

    if !app.agenda.unavailable.is_empty() {
        ui.label(
            RichText::new(format!(
                "Agendas sin respuesta · {}",
                app.agenda.unavailable.join(", ")
            ))
            .color(AMBER),
        );
    }
    if app.selected.is_none() && !app.note.is_empty() {
        ui.label(RichText::new(&app.note).color(AMBER));
    }
    let mut query = model::fold(app.query.trim());
    query.retain(|ch| ch != '.');
    let visible = |event: &&Event| matches_event(event, date, &app.sport, app.club_only, &query);
    let mut rows: Vec<_> = app.agenda.events.iter().filter(visible).collect();
    rows.sort_by_key(|event| (!live(event, now), event.starts_at));
    if rows.is_empty() {
        let empty = if app.loading.is_some() {
            "Cargando agenda…"
        } else {
            "No hay partidos con estos filtros."
        };
        ui.add_space(8.);
        ui.label(RichText::new(empty).color(MUTED));
        if app.loading.is_none()
            && (!app.query.is_empty() || !app.sport.is_empty() || app.club_only)
        {
            if ui.add(action("Limpiar filtros", false)).clicked() {
                app.query.clear();
                app.sport.clear();
                app.club_only = false;
            }
        }
    }
    egui::ScrollArea::vertical()
        .id_salt("agenda de partidos")
        .show(ui, |ui| {
            for event in rows {
                let current = app
                    .selected
                    .as_ref()
                    .is_some_and(|selected| selected.key == event.key);
                if event_row(ui, event, now, current).clicked() {
                    *selection = Some(event.clone());
                }
            }
        });
}

fn matches_event(
    event: &Event,
    date: NaiveDate,
    sport: &str,
    only_club: bool,
    query: &str,
) -> bool {
    if model::day(event.starts_at) != date
        || !sport.is_empty() && event.sport != sport
        || only_club && !club(event)
    {
        return false;
    }
    if query.is_empty() {
        return true;
    }
    let mut name = model::fold(&format!(
        "{} {}",
        event.title,
        event.league.as_deref().unwrap_or("")
    ));
    name.retain(|ch| ch != '.');
    name.contains(query) || club(event) && matches!(query, "la u" | "u de chile")
}

fn hero(ui: &mut Ui, date: NaiveDate, count: usize) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 109.), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, radius(17.), HERO);
    let decor = painter.with_clip_rect(rect.shrink(12.));
    let center = pos2(rect.right() - 40., rect.center().y + 4.);
    for radius in [30., 58., 86., 114.] {
        decor.circle_stroke(center, radius, Stroke::new(1.2_f32, HERO_RING));
    }
    decor.line_segment(
        [
            pos2(rect.right() - 43., rect.bottom() - 14.),
            pos2(rect.right() - 43., rect.top() + 14.),
        ],
        Stroke::new(1.2_f32, HERO_RING),
    );
    painter.rect_filled(
        Rect::from_min_size(pos2(rect.left() + 19., rect.top() + 17.), vec2(29., 3.)),
        2.,
        RED,
    );
    painter.text(
        pos2(rect.left() + 18., rect.top() + 24.),
        Align2::LEFT_TOP,
        "Partidos",
        FontId::proportional(32.),
        WHITE,
    );
    let day = [
        "Lunes",
        "Martes",
        "Miércoles",
        "Jueves",
        "Viernes",
        "Sábado",
        "Domingo",
    ][date.weekday().num_days_from_monday() as usize];
    let label = format!(
        "{day} {:02}/{:02} · {count} {}",
        date.day(),
        date.month(),
        if count == 1 { "partido" } else { "partidos" }
    );
    single_line(
        ui,
        pos2(rect.left() + 20., rect.top() + 69.),
        &label,
        14.,
        rect.width() - 38.,
        BLUE_LIGHT,
    );
}

fn event_row(ui: &mut Ui, event: &Event, now: DateTime<Utc>, current: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 65.), Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &event.title));
    let active = current || response.hovered();
    let bg = if active { CARD_HOVER } else { CARD };
    let border = if active { BLUE_LIGHT } else { BORDER };
    let is_club = club(event);
    let painter = ui.painter();
    painter.rect(
        rect,
        radius(12.),
        bg,
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    if is_club || current {
        painter.rect_filled(
            Rect::from_min_size(pos2(rect.left() + 1., rect.top() + 18.), vec2(3., 29.)),
            2.,
            RED,
        );
    }
    let time = event.starts_at.with_timezone(&Santiago).format("%H:%M");
    painter.text(
        pos2(rect.left() + 14., rect.top() + 20.),
        Align2::LEFT_TOP,
        time,
        FontId::monospace(15.),
        WHITE,
    );
    let x = rect.left() + 78.;
    let trailing = if rect.width() > 370. { 88. } else { 34. };
    let max = rect.right() - x - trailing;
    let playing_live = live(event, now);
    let tier = match (playing_live, event.league.as_deref()) {
        (true, Some(league)) => format!("● En vivo · {league}"),
        (true, None) => "● En vivo".into(),
        (false, Some(league)) => league.to_owned(),
        (false, None) => sport_name(&event.sport).into(),
    };
    single_line(
        ui,
        pos2(x, rect.top() + 10.),
        &tier,
        12.,
        max,
        if playing_live { RED } else { BLUE_LIGHT },
    );
    let title = event
        .home
        .as_ref()
        .zip(event.away.as_ref())
        .map(|(home, away)| format!("{home} vs {away}"));
    let clipped = single_line(
        ui,
        pos2(x, rect.top() + 30.),
        title.as_deref().unwrap_or(&event.title),
        16.5,
        max,
        WHITE,
    );
    let count = event.declared + event.signals.len();
    if rect.width() > 370. {
        painter.text(
            pos2(rect.right() - 31., rect.center().y),
            Align2::RIGHT_CENTER,
            format!("{count} {}", if count == 1 { "enlace" } else { "enlaces" }),
            FontId::proportional(12.),
            MUTED,
        );
    }
    painter.text(
        pos2(rect.right() - 12., rect.center().y),
        Align2::RIGHT_CENTER,
        "›",
        FontId::proportional(24.),
        BLUE_LIGHT,
    );
    if clipped {
        response.on_hover_text(&event.title)
    } else {
        response
    }
}

fn single_line(
    ui: &Ui,
    pos: egui::Pos2,
    text: &str,
    size: f32,
    width: f32,
    color: Color32,
) -> bool {
    let mut job =
        egui::text::LayoutJob::simple_singleline(text.into(), FontId::proportional(size), color);
    job.wrap.max_width = width.max(0.);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = ui.painter().layout_job(job);
    let clipped = galley.elided;
    ui.painter().galley(pos, galley, color);
    clipped
}

fn live(event: &Event, now: DateTime<Utc>) -> bool {
    event.live_hint
        && event.starts_at <= now
        && now.signed_duration_since(event.starts_at) < chrono::Duration::hours(4)
}

fn chip(label: impl Into<String>, active: bool) -> Button<'static> {
    action(label, active).corner_radius(corner(10.))
}

fn action(label: impl Into<String>, primary: bool) -> Button<'static> {
    Button::new(RichText::new(label.into()).size(13.).strong())
        .fill(if primary { BLUE } else { CARD })
        .stroke(Stroke::new(1.0_f32, if primary { BLUE } else { BORDER }))
        .corner_radius(corner(9.))
}

fn sport_name(sport: &str) -> &'static str {
    match sport {
        "futbol" => "Fútbol",
        "nba" => "NBA",
        "nfl" => "NFL",
        "nhl" => "NHL",
        "f1" => "F1",
        "tenis" => "Tenis",
        "ufc" => "UFC",
        "otros" => "Otros",
        _ => "Todos",
    }
}

fn club(event: &Event) -> bool {
    let title = model::fold(&event.title);
    title.contains("universidad de chile")
        || title.contains("u. de chile")
        || title.contains("u de chile")
}

fn channel_event(key: &str, title: &str, starts_at: DateTime<Utc>, signals: Vec<Signal>) -> Event {
    Event {
        key: key.into(),
        title: title.into(),
        starts_at,
        league: None,
        home: None,
        away: None,
        sport: "futbol".into(),
        live_hint: false,
        sources: Default::default(),
        declared: 0,
        references: Vec::new(),
        signals,
    }
}
