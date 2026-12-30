//! Colours, fonts, icons and the few custom-drawn controls.
use crate::covers::Covers;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontDefinitions, FontFamily, FontId, Key, Pos2, Rect,
    Response, Role, Sense, Shape, Stroke, Ui, Vec2, WidgetInfo, pos2, vec2,
};

pub const ACCENT: Color32 = Color32::from_rgb(240, 116, 62);
pub const BLACK: Color32 = Color32::from_rgb(0, 0, 0);
pub const PANEL: Color32 = Color32::from_rgb(18, 18, 18);
pub const RAISED: Color32 = Color32::from_rgb(31, 31, 31);
pub const HOVER: Color32 = Color32::from_rgb(42, 42, 42);
pub const MENU: Color32 = Color32::from_rgb(40, 40, 40);
pub const TEXT: Color32 = Color32::from_rgb(255, 255, 255);
pub const MUTED: Color32 = Color32::from_rgb(179, 179, 179);

/// How far a state change has progressed, from 0 to 1. egui stops repainting when it is done.
pub fn ease(ui: &Ui, id: egui::Id, on: bool, seconds: f32) -> f32 {
    let easing = egui::emath::easing::cubic_out;
    ui.ctx().animate_bool_with_time_and_easing(id, on, seconds, easing)
}

/// Fades a white highlight in while the pointer is over `response`.
pub fn hover_fill(ui: &Ui, response: &Response, radius: f32, alpha: u8) {
    let shown = ease(ui, response.id.with("hover"), response.hovered(), 0.12);
    if shown > 0.0 {
        let fill = Color32::from_white_alpha((f32::from(alpha) * shown) as u8);
        ui.painter().rect_filled(response.rect, radius, fill);
    }
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn setup(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = vec2(8.0, 6.0);
        style.spacing.interact_size.y = 32.0;
        style.spacing.button_padding = vec2(12.0, 6.0);
        style.spacing.scroll = egui::style::ScrollStyle::floating();
        let v = &mut style.visuals;
        v.panel_fill = BLACK;
        v.window_fill = MENU;
        v.popup_shadow = egui::Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(128),
        };
        v.window_stroke = Stroke::NONE;
        v.selection.bg_fill = Color32::from_rgb(120, 58, 31);
        v.selection.stroke = Stroke::new(1.0, TEXT);
        v.override_text_color = Some(TEXT);
        v.text_edit_bg_color = Some(RAISED);
    });
}

/// The system's UI font where it exists; egui's built-in font everywhere else.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    fonts.families.insert(FontFamily::Name("bold".into()), fallback);
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        let dir = std::path::Path::new(&root).join("Fonts");
        for (file, family) in [
            ("segoeui.ttf", FontFamily::Proportional),
            ("segoeuib.ttf", FontFamily::Name("bold".into())),
        ] {
            if let Ok(bytes) = std::fs::read(dir.join(file)) {
                fonts
                    .font_data
                    .insert(file.into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
                fonts.families.entry(family).or_default().insert(0, file.into());
            }
        }
    }
    fonts
}

/// One line of text, vertically centred on `y` and shortened with "…" to fit `width`.
pub fn line(ui: &Ui, pos: Pos2, width: f32, text: &str, font: FontId, color: Color32) -> f32 {
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
    let galley = ui.painter().layout_job(job);
    let size = galley.size();
    ui.painter().galley(pos2(pos.x, pos.y - size.y / 2.0), galley, color);
    size.x
}

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Play,
    Pause,
    Next,
    Previous,
    Shuffle,
    Repeat,
    RepeatOne,
    Home,
    Search,
    Device,
    Volume,
    Heart,
    Library,
    Sort,
    Queue,
    Lyrics,
    Back,
    Forward,
    Person,
    /// Leads out of the app.
    Outside,
}

/// Draws an icon about `s` × `s` large around `c`.
pub fn icon(painter: &egui::Painter, icon: Icon, c: Pos2, s: f32, color: Color32) {
    let u = s / 16.0;
    let at = |x: f32, y: f32| c + vec2(x, y) * u;
    let stroke = Stroke::new(1.6 * u, color);
    let fill = |points: Vec<Pos2>| {
        painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
    };
    let path = |points: Vec<Pos2>| {
        painter.add(Shape::line(points, stroke));
    };
    let block = |x: f32, y: f32, w: f32, h: f32| {
        painter.rect_filled(Rect::from_min_size(at(x, y), vec2(w, h) * u), u, color);
    };
    match icon {
        Icon::Play => fill(vec![at(-5.0, -7.0), at(7.0, 0.0), at(-5.0, 7.0)]),
        Icon::Pause => {
            block(-6.0, -7.0, 4.0, 14.0);
            block(2.0, -7.0, 4.0, 14.0);
        }
        Icon::Next => {
            fill(vec![at(-6.0, -6.5), at(4.0, 0.0), at(-6.0, 6.5)]);
            block(4.5, -6.5, 2.0, 13.0);
        }
        Icon::Previous => {
            fill(vec![at(6.0, -6.5), at(-4.0, 0.0), at(6.0, 6.5)]);
            block(-6.5, -6.5, 2.0, 13.0);
        }
        Icon::Shuffle => {
            path(vec![at(-7.0, 4.5), at(-3.5, 4.5), at(2.5, -4.5), at(6.5, -4.5)]);
            path(vec![at(-7.0, -4.5), at(-3.5, -4.5), at(-1.8, -2.0)]);
            path(vec![at(0.8, 2.0), at(2.5, 4.5), at(6.5, 4.5)]);
            for y in [-4.5, 4.5] {
                path(vec![at(4.5, y - 2.3), at(7.0, y), at(4.5, y + 2.3)]);
            }
        }
        Icon::Repeat | Icon::RepeatOne => {
            path(vec![at(-7.0, 1.0), at(-7.0, -4.0), at(6.0, -4.0)]);
            path(vec![at(3.5, -6.5), at(6.0, -4.0), at(3.5, -1.5)]);
            path(vec![at(7.0, -1.0), at(7.0, 4.0), at(-6.0, 4.0)]);
            path(vec![at(-3.5, 1.5), at(-6.0, 4.0), at(-3.5, 6.5)]);
            if icon == Icon::RepeatOne {
                painter.circle_filled(at(7.0, -6.0), 4.2 * u, color);
                let font = bold(7.0 * u);
                painter.text(at(7.0, -6.0), Align2::CENTER_CENTER, "1", font, BLACK);
            }
        }
        Icon::Home => {
            fill(vec![at(-7.0, -0.5), at(0.0, -7.0), at(7.0, -0.5)]);
            block(-5.5, -1.0, 4.0, 8.0);
            block(1.5, -1.0, 4.0, 8.0);
            block(-5.5, -1.0, 11.0, 3.0);
        }
        Icon::Search => {
            painter.circle_stroke(at(-1.0, -1.0), 5.5 * u, stroke);
            path(vec![at(3.0, 3.0), at(7.0, 7.0)]);
        }
        Icon::Device => {
            let body = Rect::from_min_max(at(-4.5, -7.0), at(4.5, 7.0));
            painter.rect_stroke(body, 1.5 * u, stroke, egui::StrokeKind::Middle);
            painter.circle_stroke(at(0.0, 2.0), 2.4 * u, stroke);
            painter.circle_filled(at(0.0, -4.0), 1.1 * u, color);
        }
        Icon::Volume => {
            block(-7.0, -2.5, 4.0, 5.0);
            fill(vec![at(-5.0, 0.0), at(0.5, -6.0), at(0.5, 6.0)]);
            path(vec![at(3.0, -3.0), at(4.2, 0.0), at(3.0, 3.0)]);
            path(vec![at(5.2, -5.5), at(7.2, 0.0), at(5.2, 5.5)]);
        }
        Icon::Heart => {
            painter.circle_filled(at(-3.0, -2.2), 3.7 * u, color);
            painter.circle_filled(at(3.0, -2.2), 3.7 * u, color);
            fill(vec![at(-6.1, -0.2), at(0.0, -2.5), at(6.1, -0.2), at(0.0, 6.8)]);
        }
        Icon::Sort => {
            path(vec![at(-7.0, -5.0), at(7.0, -5.0)]);
            path(vec![at(-7.0, 0.0), at(3.0, 0.0)]);
            path(vec![at(-7.0, 5.0), at(-1.0, 5.0)]);
        }
        Icon::Queue => {
            block(-7.0, -6.5, 14.0, 5.0);
            path(vec![at(-7.0, 2.0), at(7.0, 2.0)]);
            path(vec![at(-7.0, 6.0), at(7.0, 6.0)]);
        }
        Icon::Lyrics => {
            // A microphone.
            painter.circle_filled(at(3.2, -3.2), 3.6 * u, color);
            path(vec![at(0.2, -0.2), at(-6.5, 6.5)]);
            path(vec![at(-2.0, -1.5), at(1.5, 2.0)]);
        }
        Icon::Person => {
            painter.circle_filled(at(0.0, -3.0), 3.4 * u, color);
            let half = [(-6.5, 7.0), (-5.0, 3.6), (-2.0, 2.0), (2.0, 2.0), (5.0, 3.6), (6.5, 7.0)];
            fill(half.map(|(x, y)| at(x, y)).to_vec());
        }
        Icon::Outside => {
            path(vec![at(0.0, -5.0), at(-5.5, -5.0), at(-5.5, 5.5), at(5.0, 5.5), at(5.0, 0.0)]);
            path(vec![at(-1.0, 1.0), at(6.0, -6.0)]);
            path(vec![at(2.0, -6.0), at(6.0, -6.0), at(6.0, -2.0)]);
        }
        Icon::Back => path(vec![at(3.0, -6.0), at(-3.0, 0.0), at(3.0, 6.0)]),
        Icon::Forward => path(vec![at(-3.0, -6.0), at(3.0, 0.0), at(-3.0, 6.0)]),
        Icon::Library => {
            block(-7.0, -7.0, 1.8, 14.0);
            block(-2.8, -7.0, 1.8, 14.0);
            path(vec![at(2.5, -6.5), at(6.5, 6.5)]);
        }
    }
}

/// An icon button without a frame; `on` shows a switched-on state.
pub fn icon_button(ui: &mut Ui, what: Icon, name: &str, on: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), on, name));
    let lit = ease(ui, response.id.with("lit"), response.hovered(), 0.12);
    let color = match on {
        _ if !ui.is_enabled() => Color32::from_gray(80),
        true => ACCENT,
        false => MUTED.lerp_to_gamma(TEXT, lit),
    };
    icon(ui.painter(), what, rect.center(), 16.0, color);
    if on {
        ui.painter().circle_filled(rect.center() + vec2(0.0, 13.0), 2.0, ACCENT);
    }
    focus_ring(ui, &response, 16);
    response.on_hover_text(name)
}

/// A filled round button, used for play and pause.
pub fn round_button(
    ui: &Ui,
    rect: Rect,
    id: egui::Id,
    what: Icon,
    name: &str,
    fill: Color32,
) -> Response {
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
    let grown = ease(ui, id.with("grown"), response.hovered(), 0.12);
    let pressed = response.is_pointer_button_down_on();
    let radius = rect.width() / 2.0 * if pressed { 0.96 } else { 1.0 + 0.04 * grown };
    ui.painter().circle_filled(rect.center(), radius, fill);
    let nudge = if what == Icon::Play { 0.5 } else { 0.0 };
    icon(ui.painter(), what, rect.center() + vec2(nudge, 0.0), rect.width() * 0.4, BLACK);
    focus_ring(ui, &response, 255);
    response
}

pub fn focus_ring(ui: &Ui, response: &Response, radius: u8) {
    if response.has_focus() {
        let stroke = Stroke::new(2.0, TEXT);
        ui.painter().rect_stroke(response.rect, radius, stroke, egui::StrokeKind::Inside);
    }
}

/// A row of a menu. `outside` marks rows that open the browser.
pub fn menu_item(ui: &mut Ui, id: egui::Id, text: &str, outside: bool) -> Response {
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 40.0));
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 4.0, Color32::from_rgb(58, 58, 58));
    }
    line(ui, rect.left_center() + vec2(12.0, 0.0), rect.width() - 48.0, text, regular(14.0), TEXT);
    if outside {
        icon(ui.painter(), Icon::Outside, rect.right_center() - vec2(20.0, 0.0), 13.0, MUTED);
    }
    focus_ring(ui, &response, 4);
    response
}

/// An on/off switch. Returns true when the user flips it.
pub fn switch(ui: &mut Ui, id: egui::Id, on: bool, name: &str) -> bool {
    let (_, rect) = ui.allocate_space(vec2(36.0, 20.0));
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, name));
    let at = ease(ui, id.with("on"), on, 0.12);
    let track = Color32::from_gray(102).lerp_to_gamma(ACCENT, at);
    ui.painter().rect_filled(rect, 10.0, track);
    let knob = pos2(rect.left() + 10.0 + 16.0 * at, rect.center().y);
    ui.painter().circle_filled(knob, 8.0, TEXT);
    focus_ring(ui, &response, 10);
    response.clicked()
}

/// A thin draggable bar. Returns the value being chosen (0 to 1) and whether it is final.
pub fn bar(ui: &mut Ui, width: f32, value: f32, enabled: bool, name: &str) -> Option<(f32, bool)> {
    let sense = if enabled { Sense::click_and_drag() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 16.0), sense);
    response.widget_info(|| WidgetInfo::slider(enabled, f64::from(value), name));
    let mut chosen = None;
    if enabled {
        let held = response.is_pointer_button_down_on();
        if (held || response.clicked() || response.drag_stopped())
            && let Some(pos) = response.interact_pointer_pos()
        {
            chosen = Some((((pos.x - rect.left()) / width).clamp(0.0, 1.0), !held));
        }
        if response.has_focus() {
            let filter = egui::EventFilter { horizontal_arrows: true, ..Default::default() };
            ui.memory_mut(|m| m.set_focus_lock_filter(response.id, filter));
            let step = ui.input(|i| {
                i.num_presses(Key::ArrowRight) as f32 - i.num_presses(Key::ArrowLeft) as f32
            });
            if step != 0.0 {
                chosen = Some(((value + step * 0.05).clamp(0.0, 1.0), true));
            }
        }
    }
    let active = enabled && (response.hovered() || response.dragged() || response.has_focus());
    let value = chosen.map_or(value, |(v, _)| v).clamp(0.0, 1.0);
    let track = Rect::from_center_size(rect.center(), vec2(width, 4.0));
    let end = track.left() + width * value;
    ui.painter().rect_filled(track, 2.0, Color32::from_gray(77));
    let filled = Rect::from_min_max(track.min, pos2(end, track.bottom()));
    let shown = ease(ui, response.id.with("active"), active, 0.1);
    ui.painter().rect_filled(filled, 2.0, TEXT.lerp_to_gamma(ACCENT, shown));
    if shown > 0.0 {
        ui.painter().circle_filled(pos2(end, rect.center().y), 6.0 * shown, TEXT);
    }
    chosen
}

/// A cover, or a neutral tile while it loads. Returns its average colour once known.
/// A radius of 255 makes it round.
pub fn cover(ui: &Ui, covers: &mut Covers, rect: Rect, url: &str, radius: u8) -> Option<Color32> {
    let radius = CornerRadius::same(radius.min((rect.width() / 2.0) as u8));
    if let Some((texture, tint)) = covers.get(ui.ctx(), url, rect.width()) {
        egui::Image::new((texture.id(), rect.size())).corner_radius(radius).paint_at(ui, rect);
        return Some(tint);
    }
    ui.painter().rect_filled(rect, radius, HOVER);
    icon(ui.painter(), Icon::Library, rect.center(), rect.width() * 0.35, MUTED);
    None
}

pub fn underline(ui: &Ui, rect: Rect) {
    ui.painter().hline(rect.x_range(), rect.bottom() - 2.0, Stroke::new(1.0, TEXT));
}

/// Makes text that is already drawn at `rect` clickable.
pub fn text_link(ui: &Ui, rect: Rect, name: &str) -> Response {
    let response = ui.interact(rect, ui.scope_id().with(("link", name)), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, name));
    if response.hovered() {
        underline(ui, rect);
    }
    focus_ring(ui, &response, 2);
    response
}

/// The tile for the liked songs list, which has no cover of its own.
pub fn liked_cover(ui: &Ui, rect: Rect) {
    gradient(ui, rect, Color32::from_rgb(150, 52, 24), Color32::from_rgb(246, 178, 130));
    icon(ui.painter(), Icon::Heart, rect.center(), rect.width() * 0.4, TEXT);
}

pub fn gradient(ui: &Ui, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = egui::Mesh::default();
    for (pos, color) in [
        (rect.left_top(), top),
        (rect.right_top(), top),
        (rect.right_bottom(), bottom),
        (rect.left_bottom(), bottom),
    ] {
        mesh.colored_vertex(pos, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(Shape::mesh(mesh));
}

pub fn clock(ms: u32) -> String {
    let s = ms / 1000;
    format!("{}:{:02}", s / 60, s % 60)
}
