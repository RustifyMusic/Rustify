//! Draws the pages. What they show and do is in `app.rs`.
use crate::{
    api::{Control, Source},
    app::{App, Place, Screen},
    config::is_client_id,
    covers::Covers,
    engine,
    i18n::{is_turkish, tr},
    lyrics::{self, Lyrics},
    model::*,
    widgets::*,
    worker::Cmd,
};
use eframe::egui::{
    self, Align, Align2, Color32, Frame, Id, Key, Layout, Rect, RichText, Sense, Ui, UiBuilder,
    Vec2, pos2, vec2,
};
use std::time::{Duration, Instant};

const GAP: f32 = 8.0;
const ROW: f32 = 56.0;
/// Height of the cover, title and play button above the songs.
const HEADER: f32 = 372.0;
/// Height of the row with the column labels, the last part of the header.
const LABELS: f32 = 36.0;
const MORE: f32 = 52.0;
const SECTION_TITLE: f32 = 64.0;
const POLL: Duration = Duration::from_secs(5);

/// What the user asked for on a page, carried out after drawing it.
#[derive(Default)]
struct Wish {
    go: Option<Place>,
    card: Option<Card>,
    play: Option<usize>,
    select: Option<usize>,
    link: Option<String>,
    enqueue: Option<String>,
    like: Option<(String, bool)>,
    /// The song whose menu was opened, which shows whether the song is liked.
    ask: Option<String>,
    toggle: bool,
    more: bool,
}

impl App {
    pub fn show(&mut self, ui: &mut Ui) {
        self.covers.begin_frame(ui.ctx());
        if self.screen != Screen::Library {
            self.sign_in(ui);
            return;
        }
        self.shortcuts(ui.ctx());
        let area = ui.max_rect();
        ui.painter().rect_filled(area, 0.0, BLACK);
        let top = area.with_max_y(area.top() + 60.0);
        let bottom = area.with_min_y(area.bottom() - 80.0);
        let body = Rect::from_min_max(
            pos2(area.left() + GAP, top.bottom()),
            pos2(area.right() - GAP, bottom.top()),
        );
        let library_width = (body.width() * 0.26).clamp(220.0, 340.0);
        let library = body.with_max_x(body.left() + library_width);
        let mut main = body.with_min_x(library.right() + GAP);
        let roomy = main.width() - 308.0 >= 480.0;
        self.queue_covers = !roomy;
        if roomy && (self.queue_open || (self.current().is_some() && body.width() > 1100.0)) {
            let side = body.with_min_x(body.right() - 300.0);
            main.max.x = side.left() - GAP;
            panel(ui, side, "side", 16.0, |ui| {
                if self.queue_open { self.queue_panel(ui) } else { self.now_playing(ui) }
            });
        }
        section(ui, top, "top", |ui| self.top_bar(ui));
        panel(ui, library, "library", 8.0, |ui| self.sidebar(ui));
        let shown = (self.opened_at.elapsed().as_secs_f32() / 0.14).min(1.0);
        if shown < 1.0 {
            ui.ctx().request_repaint();
        }
        let covered = self.queue_open && self.queue_covers;
        panel(ui, main, "main", if covered { 16.0 } else { 0.0 }, |ui| {
            ui.set_opacity(egui::emath::easing::cubic_out(shown));
            match self.place() {
                _ if covered => self.queue_panel(ui),
                _ if self.lyrics_open => self.lyrics_page(ui),
                Place::Home => self.home_page(ui),
                Place::Settings => self.settings_page(ui),
                Place::List(..) => self.list_page(ui),
            }
        });
        section(ui, bottom, "player", |ui| self.player_bar(ui));
        self.schedule(ui.ctx());
    }

    /// The keys of Spotify's own app. Text fields and focused buttons come first.
    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.text_edit_focused() {
            return;
        }
        let space = |e: &egui::Event| {
            matches!(e, egui::Event::Key { key: Key::Space, pressed: true, repeat: false, modifiers, .. }
                if modifiers.is_none())
        };
        let focused = ctx.memory(|m| m.focused().is_some());
        if !focused && self.current().is_some() && ctx.input(|i| i.events.iter().any(space)) {
            self.control(if self.is_playing() { Control::Pause } else { Control::Resume });
        }
        let pressed = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key));
        if pressed(Key::ArrowRight) {
            self.control(Control::Next);
        }
        if pressed(Key::ArrowLeft) {
            self.control(Control::Previous);
        }
        if pressed(Key::ArrowUp) {
            self.nudge_volume(5);
        }
        if pressed(Key::ArrowDown) {
            self.nudge_volume(-5);
        }
    }

    /// Repaints and polls only while the window can be seen and something is playing.
    fn schedule(&mut self, ctx: &egui::Context) {
        let hidden = ctx.input(|i| i.viewport().minimized == Some(true));
        if hidden || !self.is_playing() {
            // Catch changes made on another device when the user comes back.
            if ctx.input(|i| i.events.contains(&egui::Event::WindowFocused(true))) {
                self.send(Cmd::Poll);
            }
            return;
        }
        if self.polled_at.elapsed() >= POLL && !self.playing_here() {
            self.polled_at = Instant::now();
            self.send(Cmd::Poll);
        }
        // Repaint when the progress bar has moved by a pixel: smooth, but far from every frame.
        let duration = self.current().map_or(0, |t| t.duration_ms);
        let step = (duration / 500).clamp(100, 1000);
        ctx.request_repaint_after(Duration::from_millis(step.into()));
    }

    fn fulfil(&mut self, wish: Wish) {
        self.selected = wish.select.or(self.selected);
        if wish.toggle {
            if !self.list_is_current() {
                self.play(0);
            } else if self.is_playing() {
                self.control(Control::Pause);
            } else {
                self.control(Control::Resume);
            }
        }
        if let Some(i) = wish.play {
            self.play(i);
        }
        if let Some(uri) = wish.enqueue {
            self.enqueue(&uri);
        }
        if let Some((uri, liked)) = wish.like {
            self.send(Cmd::SetLiked(uri, liked));
        }
        if let Some(uri) = wish.ask {
            self.send(Cmd::IsLiked(uri));
        }
        if let Some(url) = wish.link {
            self.browse(&url);
        }
        if wish.more && !self.loading {
            self.load_more();
        }
        if let Some(place) = wish.go {
            self.go(place);
        }
        if let Some(card) = wish.card {
            self.play_card(&card);
        }
    }

    fn sign_in(&mut self, ui: &mut Ui) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() * 0.16);
                ui.set_max_width(460.0);
                ui.label(RichText::new("Rustify").font(bold(40.0)));
                ui.add_space(16.0);
                if self.screen == Screen::Waiting {
                    ui.spinner();
                    ui.label(tr("Connecting. If a browser window opened, approve access there."));
                    ui.add_space(8.0);
                    if self.can_cancel() && ui.button(tr("Cancel")).clicked() {
                        self.cancel_sign_in();
                    }
                    return;
                }
                if self.screen == Screen::Offline {
                    ui.label(tr("Spotify could not be reached. You are still signed in."));
                    ui.add_space(8.0);
                    let text = RichText::new(tr("Try again")).font(bold(15.0)).color(BLACK);
                    if ui.add(egui::Button::new(text).fill(ACCENT).corner_radius(20)).clicked() {
                        self.reconnect();
                    }
                    ui.add_space(8.0);
                    if ui.button(tr("Sign in again")).clicked() {
                        self.begin_sign_in();
                    }
                    self.error_line(ui);
                    return;
                }
                ui.label(tr("Rustify uses your own Spotify developer app. Premium is required."));
                ui.add_space(8.0);
                if ui.button(tr("Open the developer dashboard")).clicked() {
                    self.browse("https://developer.spotify.com/dashboard");
                }
                ui.add_space(8.0);
                ui.label(tr("Create an app there and add this redirect URI:"));
                ui.monospace("http://127.0.0.1:8000/callback");
                ui.add_space(16.0);
                let label = ui.label("Client ID");
                let field = egui::TextEdit::singleline(&mut self.config.client_id)
                    .desired_width(320.0)
                    .hint_text(tr("32 letters and digits"));
                ui.add(field).labelled_by(label.id);
                ui.add_space(8.0);
                let id = self.config.client_id.trim().to_owned();
                let text = RichText::new(tr("Sign in")).font(bold(15.0)).color(BLACK);
                let button = egui::Button::new(text).fill(ACCENT).corner_radius(20);
                if ui.add_enabled(is_client_id(&id), button).clicked() {
                    self.config.client_id = id;
                    self.begin_sign_in();
                    self.error = self.config.save().err().map(|e| e.to_string());
                }
                self.error_line(ui);
            });
        });
    }

    fn error_line(&mut self, ui: &mut Ui) {
        let Some(error) = &self.error else { return };
        let mut dismiss = false;
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(Color32::from_rgb(255, 150, 135), error);
            dismiss = ui.small_button(tr("Dismiss")).clicked();
        });
        if dismiss {
            self.error = None;
        }
    }

    fn browse(&mut self, url: &str) {
        if let Err(e) = open::that_detached(url) {
            self.error = Some(format!("Could not open the browser: {e}"));
        }
    }

    fn top_bar(&mut self, ui: &mut Ui) {
        let area = ui.max_rect();
        let y = area.center().y;
        let width = (area.width() * 0.36).clamp(240.0, 460.0);
        let pill = Rect::from_center_size(area.center() + vec2(26.0, 0.0), vec2(width, 44.0));
        let home = Rect::from_center_size(pos2(pill.left() - 30.0, y), Vec2::splat(44.0));

        let mark = Rect::from_center_size(pos2(area.left() + 26.0, y), Vec2::splat(34.0));
        egui::Image::new((self.mark.id(), mark.size())).paint_at(ui, mark);
        let name = line(ui, pos2(mark.right(), y), 120.0, "Rustify", bold(18.0), TEXT);
        let left = mark.right() + 14.0 + name;
        let forward = Some(self.at + 1).filter(|i| *i < self.history.len());
        for (x, what, label, target) in [
            (left, Icon::Back, "Back", self.at.checked_sub(1)),
            (left + 34.0, Icon::Forward, "Forward", forward),
        ] {
            let rect = Rect::from_min_size(pos2(x, y - 16.0), Vec2::splat(32.0));
            let builder = UiBuilder::new().max_rect(rect).id_salt(label);
            let button = |ui: &mut Ui| icon_button(ui, what, tr(label), false).clicked();
            let clicked = ui
                .scope_builder(builder, |ui| ui.add_enabled_ui(target.is_some(), button).inner)
                .inner;
            if let (true, Some(target)) = (clicked, target) {
                self.go_to(target);
            }
        }

        let response = ui.interact(home, Id::unique("home"), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Home")));
        let fill = if response.hovered() { HOVER } else { RAISED };
        ui.painter().circle_filled(home.center(), 22.0, fill);
        let color = if *self.place() == Place::Home { TEXT } else { MUTED };
        icon(ui.painter(), Icon::Home, home.center(), 19.0, color);
        focus_ring(ui, &response, 22);
        if response.clicked() {
            self.go(Place::Home);
        }

        ui.painter().rect_filled(pill, 22.0, RAISED);
        icon(ui.painter(), Icon::Search, pill.left_center() + vec2(22.0, 0.0), 17.0, MUTED);
        let inner = Rect::from_min_max(pill.min + vec2(42.0, 9.0), pill.max - vec2(16.0, 9.0));
        let field = egui::TextEdit::singleline(&mut self.search)
            .hint_text(tr("What do you want to play?"))
            .font(regular(15.0))
            .align(Align2::LEFT_CENTER)
            .frame(Frame::NONE);
        let response = ui.put(inner, field);
        if response.has_focus() {
            let stroke = egui::Stroke::new(2.0, TEXT);
            ui.painter().rect_stroke(pill, 22.0, stroke, egui::StrokeKind::Inside);
        }
        let shortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::K);
        if ui.input_mut(|i| i.consume_shortcut(&shortcut)) {
            response.request_focus();
        }
        let query = self.search.trim();
        if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !query.is_empty() {
            self.go(Place::search(query));
        }

        let right = Rect::from_min_max(pos2(pill.right() + 8.0, area.top()), area.max);
        ui.scope_builder(
            UiBuilder::new().max_rect(right).layout(Layout::right_to_left(Align::Center)),
            |ui| {
                ui.add_space(16.0);
                self.account_menu(ui);
                ui.add_space(12.0);
                self.player_state(ui);
            },
        );
    }

    fn account_menu(&mut self, ui: &mut Ui) {
        let (_, rect) = ui.allocate_space(Vec2::splat(40.0));
        let button = ui.interact(rect, Id::unique("account"), Sense::click());
        button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Account")));
        let open = egui::Popup::menu(&button).is_open();
        let lit = ease(ui, button.id.with("lit"), button.hovered() || open, 0.12);
        ui.painter().circle_filled(rect.center(), 20.0, RAISED.lerp_to_gamma(HOVER, lit));
        let photo = Rect::from_center_size(rect.center(), Vec2::splat(28.0));
        if self.covers.get(ui.ctx(), &self.user.photo, 28.0).is_some() {
            cover(ui, &mut self.covers, photo, &self.user.photo, 255);
        } else {
            ui.painter().circle_filled(photo.center(), 14.0, Color32::from_rgb(85, 65, 57));
            match self.user.name.chars().next() {
                Some(first) => {
                    let first = first.to_uppercase().to_string();
                    let align = Align2::CENTER_CENTER;
                    ui.painter().text(photo.center(), align, first, bold(14.0), TEXT);
                }
                None => icon(ui.painter(), Icon::Person, photo.center(), 15.0, TEXT),
            }
        }
        focus_ring(ui, &button, 20);

        let shown = ease(ui, button.id.with("open"), open, 0.12);
        let frame = Frame::menu(ui.style()).inner_margin(4).fill(MENU);
        let menu = egui::Popup::menu(&button).align(egui::RectAlign::BOTTOM_END).gap(8.0);
        menu.frame(frame).show(|ui| {
            ui.set_opacity(shown);
            ui.set_width(212.0);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let item = |ui: &mut Ui, id: &str, text: &'static str, outside: bool| {
                menu_item(ui, Id::unique(id), tr(text), outside).clicked()
            };
            let mut chosen = false;
            if item(ui, "menu account", "Account", true) {
                chosen = true;
                self.browse("https://www.spotify.com/account/");
            }
            if !self.user.id.is_empty() && item(ui, "menu profile", "Public profile", true) {
                chosen = true;
                let mut url = url::Url::parse("https://open.spotify.com/user/").expect("valid");
                if let Ok(mut path) = url.path_segments_mut() {
                    path.pop_if_empty().push(&self.user.id);
                }
                self.browse(url.as_str());
            }
            if item(ui, "menu settings", "Settings", false) {
                chosen = true;
                self.go(Place::Settings);
            }
            ui.add_space(4.0);
            let (_, rule) = ui.allocate_space(vec2(ui.available_width(), 1.0));
            let stroke = egui::Stroke::new(1.0, Color32::from_gray(74));
            ui.painter().hline(rule.shrink2(vec2(8.0, 0.0)).x_range(), rule.center().y, stroke);
            ui.add_space(4.0);
            if item(ui, "menu sign out", "Sign out", false) {
                chosen = true;
                self.send(Cmd::SignOut(self.config.client_id.clone()));
            }
            if chosen {
                ui.close();
            }
        });
        if !open {
            button.on_hover_text(tr("Account"));
        }
    }

    fn settings_page(&mut self, ui: &mut Ui) {
        let area = ui.max_rect();
        let width = (area.width() - 48.0).min(720.0);
        let scroll = egui::ScrollArea::vertical().id_salt("settings").auto_shrink(false);
        scroll.show(ui, |ui| {
            let column = Rect::from_min_size(
                pos2(area.center().x - width / 2.0, ui.max_rect().top()),
                vec2(width, 0.0),
            );
            ui.scope_builder(UiBuilder::new().max_rect(column), |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(28.0);
                ui.label(RichText::new(tr("Settings")).font(bold(28.0)));

                group(ui, tr("General"));
                setting(ui, tr("Language"), "", |ui| self.language_choice(ui));
                let note = tr(
                    "From LRCLIB. Spotify's policy does not allow this and could block your app.",
                );
                setting(ui, tr("Show the lyrics button"), note, |ui| {
                    let on = self.config.lyrics;
                    let name = tr("Show the lyrics button");
                    if switch(ui, Id::unique("lyrics switch"), on, name) {
                        self.allow_lyrics(!on);
                    }
                });

                group(ui, tr("About"));
                let value = |text: &str| RichText::new(text).font(regular(14.0)).color(MUTED);
                setting(ui, tr("Client ID in use"), "", |ui| {
                    ui.add(egui::Label::new(value(&self.config.client_id)).selectable(true));
                });
                setting(ui, tr("Version"), "", |ui| {
                    ui.label(value(env!("CARGO_PKG_VERSION")));
                });
                setting(ui, tr("Licence"), "", |ui| {
                    if ui.link(RichText::new("MIT").font(regular(14.0))).clicked() {
                        self.browse("https://opensource.org/license/mit");
                    }
                });
                ui.add_space(32.0);
            });
        });
        self.error_overlay(ui, area);
    }

    fn language_choice(&mut self, ui: &mut Ui) {
        let choices = [("tr", "Türkçe"), ("en", "English")];
        let current = usize::from(!is_turkish());
        ui.visuals_mut().widgets.inactive.weak_bg_fill = HOVER;
        let list = egui::ComboBox::from_id_salt("language").width(160.0);
        list.selected_text(choices[current].1).show_ui(ui, |ui| {
            for (i, (code, name)) in choices.into_iter().enumerate() {
                if ui.selectable_label(i == current, name).clicked() {
                    self.set_language(code);
                }
            }
        });
    }

    /// Shows what keeps the player on this computer from working, and how to fix it.
    fn player_state(&mut self, ui: &mut Ui) {
        let action = match self.engine_state {
            engine::State::NeedsPermission => "Allow playback here",
            engine::State::Failed(_) => "Retry playback here",
            engine::State::Connecting => {
                ui.spinner().on_hover_text(tr("Starting playback on this computer"));
                return;
            }
            _ if self.wants_permission => "Allow new features",
            engine::State::Off | engine::State::Ready(_) => return,
        };
        let text = RichText::new(tr(action)).font(bold(14.0)).color(BLACK);
        if ui.add(egui::Button::new(text).fill(ACCENT).corner_radius(16)).clicked() {
            self.error = None;
            self.player = None;
            if matches!(self.engine_state, engine::State::Failed(_)) {
                self.engine_state = engine::State::Connecting;
            } else {
                self.begin_sign_in();
            }
        }
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let mut go = None;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
            icon(ui.painter(), Icon::Library, rect.center(), 18.0, MUTED);
            ui.label(RichText::new(tr("Your Library")).font(bold(16.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let sorted = self.config.sort_library;
                if icon_button(ui, Icon::Sort, tr("Sort by title"), sorted).clicked() {
                    self.config.sort_library = !sorted;
                }
            });
        });
        ui.horizontal(|ui| {
            for (kind, name) in [(Kind::Playlist, "Playlists"), (Kind::Album, "Albums")] {
                let on = self.only == Some(kind);
                if ui.selectable_label(on, RichText::new(tr(name)).font(regular(13.0))).clicked() {
                    self.only = (!on).then_some(kind);
                }
            }
        });
        let field = egui::TextEdit::singleline(&mut self.filter)
            .id(Id::unique("library filter"))
            .hint_text(tr("Search your library"))
            .desired_width(f32::INFINITY);
        ui.add(field);
        ui.add_space(6.0);
        let open = match self.place() {
            Place::List(source, _) => Some(source.clone()),
            Place::Home | Place::Settings => None,
        };
        let cards = std::mem::take(&mut self.library);
        let shown = shown_cards(&cards, &self.filter, self.only, self.config.sort_library);
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            let note = tr("Content from Spotify");
            ui.label(RichText::new(note).font(regular(11.0)).color(MUTED));
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if shown.is_empty() && !cards.is_empty() {
                    ui.label(RichText::new(tr("Nothing found")).color(MUTED));
                }
                let scroll = egui::ScrollArea::vertical().auto_shrink(false);
                scroll.show_rows(ui, 64.0, shown.len(), |ui, rows| {
                    for card in shown[rows].iter().map(|i| &cards[*i]) {
                        let place = Place::card(card);
                        let on = matches!(&place, Place::List(s, _) if open.as_ref() == Some(s));
                        if library_row(ui, &mut self.covers, card, on).clicked() {
                            go = Some(place);
                        }
                    }
                });
            });
        });
        self.library = cards;
        if let Some(place) = go {
            self.go(place);
        }
    }

    fn home_page(&mut self, ui: &mut Ui) {
        let area = ui.max_rect();
        let glow = Rect::from_min_size(area.min, vec2(area.width(), 220.0));
        gradient(ui, glow, Color32::from_rgb(74, 38, 24), PANEL);
        let sections = std::mem::take(&mut self.home);
        let mut wish = Wish::default();
        let scroll = egui::ScrollArea::vertical().id_salt("home").auto_shrink(false);
        scroll.show_viewport(ui, |ui, _| {
            ui.set_height(sections_height(&sections, area.width()) + 24.0);
            let origin = ui.max_rect().min;
            let on = self.sounding();
            let covers = &mut self.covers;
            let shared =
                Shared { width: area.width(), playing: on.as_ref(), user: &self.user.name };
            draw_sections(ui, covers, &sections, origin, shared, &mut wish);
        });
        self.home = sections;
        self.error_overlay(ui, area);
        self.fulfil(wish);
    }

    /// The list that is sounding now.
    fn sounding(&self) -> Option<Source> {
        self.is_playing().then(|| self.playing_from().cloned()).flatten()
    }

    fn error_overlay(&mut self, ui: &mut Ui, area: Rect) {
        if self.error.is_some() {
            let size = vec2(area.width() - 32.0, 44.0);
            let rect = Rect::from_min_size(area.min + vec2(16.0, 12.0), size);
            ui.painter().rect_filled(rect, 6.0, RAISED);
            ui.scope_builder(UiBuilder::new().max_rect(rect.shrink(6.0)), |ui| self.error_line(ui));
        }
    }

    fn list_page(&mut self, ui: &mut Ui) {
        let Place::List(source, about) = self.place().clone() else { return };
        let mut wish = Wish::default();
        let clip = ui.max_rect();
        let count = self.tracks.len();
        let songs_end = HEADER + count as f32 * ROW;
        let more = self.stalled || (!source.endless() && self.offset < self.total && count > 0);
        let sections_top = songs_end + if more { MORE } else { 0.0 } + 8.0;
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let scroll = egui::ScrollArea::vertical().id_salt(("list", self.opened));
        let mut scrolled = 0.0;
        scroll.auto_shrink(false).show_viewport(ui, |ui, view| {
            scrolled = view.min.y;
            let area = ui.max_rect();
            let width = area.width();
            ui.set_height(sections_top + sections_height(&self.sections, width) + 24.0);
            let header = Rect::from_min_size(area.min, vec2(width, HEADER));
            if view.min.y < HEADER {
                wish.toggle = self.list_header(ui, header, &source, &about);
            }
            let row = |y: f32| ((y - HEADER) / ROW).max(0.0) as usize;
            let last = (row(view.max.y) + 1).min(count);
            for i in row(view.min.y).min(count)..last {
                let top = header.bottom() + i as f32 * ROW;
                let rect = Rect::from_min_max(
                    pos2(area.left() + 16.0, top),
                    pos2(area.right() - 16.0, top + ROW),
                );
                self.track(ui, i, rect, &mut wish);
            }
            let ahead = source.endless() && !self.stalled && self.offset < self.total;
            if ahead && last + 20 >= count {
                wish.more = true;
            }
            if more {
                let at = pos2(area.left() + 24.0, area.top() + songs_end + 8.0);
                let text = if self.stalled { "Try again" } else { "Show more songs" };
                let text = RichText::new(tr(text)).font(bold(14.0)).color(MUTED);
                let button = egui::Button::new(text).frame(false);
                wish.more |= ui.put(Rect::from_min_size(at, vec2(260.0, 34.0)), button).clicked();
            }
            if count == 0 {
                let center = header.center_bottom() + vec2(0.0, 40.0);
                if self.loading {
                    skeleton(ui, header.bottom(), area.x_range());
                } else if self.sections.is_empty() && !self.stalled {
                    let (text, align) = (tr("No songs to show"), Align2::CENTER_CENTER);
                    ui.painter().text(center, align, text, regular(15.0), MUTED);
                }
            }
            let origin = area.min + vec2(0.0, sections_top);
            let on = self.sounding();
            let (covers, sections) = (&mut self.covers, &self.sections);
            let shared = Shared { width, playing: on.as_ref(), user: &self.user.name };
            draw_sections(ui, covers, sections, origin, shared, &mut wish);
        });
        // Keep the column labels in sight once the header has scrolled away.
        if scrolled > HEADER - LABELS && scrolled < songs_end - LABELS {
            let strip = clip.with_max_y(clip.top() + LABELS);
            ui.painter().rect_filled(strip, 0.0, PANEL);
            column_labels(ui, strip);
        }
        self.error_overlay(ui, clip);
        self.fulfil(wish);
    }

    fn track(&mut self, ui: &mut Ui, i: usize, rect: Rect, wish: &mut Wish) {
        let track = &self.tracks[i];
        let response = ui.interact(rect, ui.scope_id().with(i), Sense::click());
        let on = self.current().is_some_and(|t| t.uri == track.uri);
        let selected = self.selected == Some(i);
        let links = track_row(ui, &mut self.covers, rect, &response, i, track, on, selected);
        let artist = (!track.artist_id.is_empty())
            .then(|| Place::link(Kind::Artist, &track.artist_id, first(&track.artists)));
        let album = (!track.album_id.is_empty())
            .then(|| Place::link(Kind::Album, &track.album_id, &track.album));
        if response.clicked() {
            wish.select = Some(i);
            // Parts of a row lead elsewhere: the number plays, artist and album open.
            if let Some(pos) = response.interact_pointer_pos() {
                if pos.x < rect.left() + 44.0 {
                    wish.play = Some(i);
                } else if links.artist.contains(pos) {
                    wish.go = artist.clone();
                } else if links.album.contains(pos) {
                    wish.go = album.clone();
                }
            }
        }
        let enter = response.has_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if response.double_clicked() || enter {
            wish.play = Some(i);
        }
        if response.secondary_clicked() {
            wish.ask = Some(track.uri.to_string());
        }
        let in_liked = matches!(self.place(), Place::List(Source::Liked, _));
        let liked = self.is_liked(&track.uri).unwrap_or(in_liked);
        response.context_menu(|ui| {
            if ui.button(tr("Play")).clicked() {
                wish.play = Some(i);
            }
            if ui.button(tr("Add to queue")).clicked() {
                wish.enqueue = Some(track.uri.to_string());
            }
            let name = if liked { "Remove from Liked Songs" } else { "Save to Liked Songs" };
            if ui.button(tr(name)).clicked() {
                wish.like = Some((track.uri.to_string(), !liked));
            }
            ui.separator();
            if artist.is_some() && ui.button(tr("Go to artist")).clicked() {
                wish.go = artist.clone();
            }
            if album.is_some() && ui.button(tr("Go to album")).clicked() {
                wish.go = album.clone();
            }
            if ui.button(tr("Open in Spotify")).clicked() {
                wish.link = web_link(&track.uri);
            }
        });
    }

    /// Returns true when the large play button was pressed.
    fn list_header(&mut self, ui: &mut Ui, rect: Rect, source: &Source, about: &Card) -> bool {
        // The tint needs the cover, and the cover goes on top of the tint.
        let backdrop = ui.painter().add(egui::Shape::Noop);
        let tile = Rect::from_min_size(rect.min + vec2(24.0, 36.0), Vec2::splat(192.0));
        let tint = if let Source::Search(_) = source {
            let url = self.tracks.first().map(|t| t.cover.to_string()).unwrap_or_default();
            cover(ui, &mut self.covers, tile, &url, 4)
        } else {
            card_cover(ui, &mut self.covers, tile, about)
        };
        ui.painter().set(backdrop, tint_shape(rect, tint.unwrap_or(Color32::from_gray(80))));

        let (x, width) = (tile.right() + 24.0, rect.right() - tile.right() - 48.0);
        let kind = match source {
            Source::Search(_) => tr("Search results"),
            _ => kind_name(about.kind),
        };
        line(ui, pos2(x, tile.bottom() - 128.0), width, kind, regular(14.0), TEXT);
        let fits = |size: f32| {
            let galley = ui.painter().layout_no_wrap(about.title.clone(), bold(size), TEXT);
            galley.size().x <= width
        };
        match [64.0, 52.0, 42.0, 34.0].into_iter().find(|size| fits(*size)) {
            Some(size) => {
                line(ui, pos2(x, tile.bottom() - 74.0), width, &about.title, bold(size), TEXT);
            }
            None => {
                let mut job =
                    egui::text::LayoutJob::simple(about.title.clone(), bold(32.0), TEXT, width);
                job.wrap.max_rows = 2;
                let galley = ui.painter().layout_job(job);
                let top = tile.bottom() - 74.0 - galley.size().y / 2.0;
                ui.painter().galley(pos2(x, top), galley, TEXT);
            }
        }
        // The number of search matches is an estimate that says little.
        let songs = source.endless().then(|| format!("{} {}", self.total, tr("songs")));
        let detail = Some(about.detail.clone()).filter(|d| !d.is_empty());
        let detail: Vec<String> = detail.into_iter().chain(songs).collect();
        line(ui, pos2(x, tile.bottom() - 14.0), width, &detail.join(" • "), regular(14.0), TEXT);

        let playing = self.is_playing() && self.list_is_current();
        let (what, name) =
            if playing { (Icon::Pause, tr("Pause")) } else { (Icon::Play, tr("Play this list")) };
        let center = pos2(rect.left() + 52.0, tile.bottom() + 54.0);
        let button = Rect::from_center_size(center, Vec2::splat(56.0));
        let pressed =
            round_button(ui, button, Id::unique("play list"), what, name, ACCENT).clicked();

        column_labels(ui, rect.with_min_y(rect.bottom() - LABELS));
        pressed
    }

    fn now_playing(&mut self, ui: &mut Ui) {
        let Some(track) = self.playback.as_ref().and_then(|p| p.track.as_ref()) else { return };
        let width = ui.available_width();
        line(ui, ui.max_rect().min + vec2(0.0, 14.0), width, &track.album, bold(15.0), TEXT);
        ui.add_space(38.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(width), Sense::hover());
        cover(ui, &mut self.covers, rect, &track.cover, 6);
        line(ui, rect.left_bottom() + vec2(0.0, 30.0), width, &track.title, bold(22.0), TEXT);
        line(ui, rect.left_bottom() + vec2(0.0, 56.0), width, &track.artists, regular(15.0), MUTED);
    }

    fn lyrics_page(&mut self, ui: &mut Ui) {
        let area = ui.max_rect();
        let url = self.current().map(|t| t.cover.to_string()).unwrap_or_default();
        let tint = self.covers.get(ui.ctx(), &url, 56.0).map(|(_, tint)| tint);
        // Dark enough for white text on any cover colour.
        let back = PANEL.lerp_to_gamma(tint.unwrap_or(Color32::from_gray(80)), 0.45);
        ui.painter().rect_filled(area, 8.0, back);
        let lyrics = self.lyrics().cloned();
        let (timed, lines): (_, Vec<String>) = match lyrics {
            Some(Lyrics::Timed(lines)) => {
                let (times, text) = lines.iter().cloned().unzip();
                self.follow(ui.ctx(), &lines);
                (Some::<Vec<u32>>(times), text)
            }
            Some(Lyrics::Plain(lines)) => (None, lines),
            other => {
                let text = match other {
                    Some(Lyrics::Instrumental) => "This song is instrumental",
                    Some(Lyrics::Missing) => "No lyrics found for this song",
                    Some(Lyrics::Failed) => "The lyrics could not be loaded",
                    Some(_) => {
                        ui.put(area, egui::Spinner::new().size(28.0));
                        return;
                    }
                    None => "Play a song to see its lyrics",
                };
                let (align, font) = (Align2::CENTER_CENTER, bold(24.0));
                ui.painter().text(area.center(), align, tr(text), font, TEXT);
                return;
            }
        };
        let now = timed.as_ref().and_then(|times| {
            times.partition_point(|start| *start <= self.position()).checked_sub(1)
        });
        let hovered = ui.rect_contains_pointer(area);
        if hovered && ui.input(|i| i.smooth_scroll_delta().y != 0.0) {
            self.browse_until = Instant::now() + Duration::from_secs(5);
        }
        let following = Instant::now() >= self.browse_until;
        let mut seek = None;
        let scroll = egui::ScrollArea::vertical().id_salt(("lyrics", url)).auto_shrink(false);
        scroll.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 18.0;
            ui.add_space(48.0);
            for (i, text) in lines.iter().enumerate() {
                let text = if text.is_empty() { "♪" } else { text };
                let color = match now {
                    Some(now) if i <= now => Color32::from_white_alpha(75),
                    _ if timed.is_some() => Color32::from_white_alpha(140),
                    _ => TEXT,
                };
                let width = ui.available_width() - 96.0;
                let galley = ui.painter().layout(text.into(), bold(28.0), color, width);
                let size = vec2(ui.available_width(), galley.size().y);
                let sense = if timed.is_some() { Sense::click() } else { Sense::hover() };
                let (rect, response) = ui.allocate_exact_size(size, sense);
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, timed.is_some(), text)
                });
                let lit = now == Some(i) || (response.hovered() && timed.is_some());
                let color = color.lerp_to_gamma(TEXT, ease(ui, response.id, lit, 0.2));
                ui.painter().galley_with_override_text_color(
                    rect.min + vec2(48.0, 0.0),
                    galley,
                    color,
                );
                focus_ring(ui, &response, 4);
                if response.clicked() {
                    seek = timed.as_ref().map(|times| times[i]);
                }
                if now == Some(i) && following && self.sung != now {
                    self.sung = now;
                    let glide = egui::style::ScrollAnimation::duration(0.4);
                    ui.scroll_to_rect_animation(rect, Some(Align::Center), glide);
                }
            }
            ui.add_space(24.0);
            ui.horizontal(|ui| {
                ui.add_space(48.0);
                let credit = RichText::new(tr("Lyrics by LRCLIB")).font(regular(12.0));
                ui.label(credit.color(Color32::from_white_alpha(170)));
            });
            ui.add_space(area.height() * 0.4);
        });
        if let Some(ms) = seek {
            self.browse_until = Instant::now();
            self.control(Control::Seek(ms));
        }
    }

    /// Wakes up exactly when the next line starts.
    fn follow(&self, ctx: &egui::Context, lines: &[(u32, String)]) {
        let position = self.position();
        let next = lyrics::current(lines, position).map_or(0, |i| i + 1);
        if let (true, Some((start, _))) = (self.is_playing(), lines.get(next)) {
            let wait = u64::from(start.saturating_sub(position)) + 10;
            ctx.request_repaint_after(Duration::from_millis(wait));
        }
    }

    fn queue_panel(&mut self, ui: &mut Ui) {
        ui.label(RichText::new(tr("Queue")).font(bold(16.0)));
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut jump = None;
        egui::ScrollArea::vertical().id_salt("queue").auto_shrink(false).show(ui, |ui| {
            let covers = &mut self.covers;
            if let Some(track) = self.playback.as_ref().and_then(|p| p.track.as_ref()) {
                ui.label(RichText::new(tr("Now playing")).font(bold(14.0)));
                small_row(ui, covers, track, ACCENT, None);
                ui.add_space(14.0);
            }
            let title = if self.queue.is_empty() { "The queue is empty" } else { "Next up" };
            ui.label(RichText::new(tr(title)).font(bold(14.0)));
            for (i, track) in self.queue.iter().enumerate() {
                if small_row(ui, covers, track, TEXT, Some(Id::unique(("queue", i)))) {
                    jump = Some(i);
                }
            }
        });
        if let Some(i) = jump {
            self.jump(i);
        }
    }

    fn player_bar(&mut self, ui: &mut Ui) {
        let area = ui.max_rect();
        let side = (area.width() * 0.3).min(360.0);
        let mut control = None;
        let mut go = None;

        if let Some(track) = self.current().cloned() {
            let y = area.center().y;
            let tile = Rect::from_center_size(pos2(area.left() + 40.0, y), Vec2::splat(56.0));
            cover(ui, &mut self.covers, tile, &track.cover, 4);
            let (x, width) = (tile.right() + 12.0, side - 124.0);
            let title = line(ui, pos2(x, y - 10.0), width, &track.title, regular(14.5), TEXT);
            let artist = line(ui, pos2(x, y + 10.0), width, &track.artists, regular(12.5), MUTED);
            for (y, width, kind, id, name) in [
                (y - 10.0, title, Kind::Album, &track.album_id, &*track.album),
                (y + 10.0, artist, Kind::Artist, &track.artist_id, first(&track.artists)),
            ] {
                let rect = Rect::from_min_size(pos2(x, y - 9.0), vec2(width, 18.0));
                if !id.is_empty() && text_link(ui, rect, name).clicked() {
                    go = Some(Place::link(kind, id, name));
                }
            }
            let at = pos2(x + title.max(artist) + 22.0, y);
            let builder = UiBuilder::new().max_rect(Rect::from_center_size(at, Vec2::splat(32.0)));
            let on = self.is_liked(&track.uri) == Some(true);
            let name = if on { "Remove from Liked Songs" } else { "Save to Liked Songs" };
            let heart =
                ui.scope_builder(builder, |ui| icon_button(ui, Icon::Heart, tr(name), on)).inner;
            if heart.clicked() {
                self.send(Cmd::SetLiked(track.uri.to_string(), !on));
            }
        }

        let middle = Rect::from_center_size(
            area.center(),
            vec2((area.width() - 2.0 * side - 24.0).min(720.0), area.height()),
        );
        self.transport(ui, middle, &mut control);

        let right = Rect::from_min_max(pos2(area.right() - side, area.top()), area.max);
        ui.scope_builder(
            UiBuilder::new().max_rect(right).layout(Layout::right_to_left(Align::Center)),
            |ui| {
                ui.add_space(12.0);
                self.volume_bar(ui, &mut control);
                self.device_menu(ui, &mut control);
                if icon_button(ui, Icon::Queue, tr("Queue"), self.queue_open).clicked() {
                    self.toggle_queue();
                }
                if self.config.lyrics
                    && icon_button(ui, Icon::Lyrics, tr("Lyrics"), self.lyrics_open).clicked()
                {
                    self.toggle_lyrics();
                }
            },
        );
        if let Some(control) = control {
            self.control(control);
        }
        if let Some(place) = go {
            self.go(place);
        }
    }

    fn transport(&mut self, ui: &mut Ui, area: Rect, control: &mut Option<Control>) {
        let playing = self.is_playing();
        let (shuffle, repeat) =
            self.playback.as_ref().map_or((false, "off"), |p| (p.shuffle, p.repeat.as_str()));
        let y = area.top() + 28.0;
        let slot = |step: f32| {
            Rect::from_center_size(pos2(area.center().x + step * 40.0, y), Vec2::splat(32.0))
        };
        let next_repeat = match repeat {
            "context" => "track",
            "track" => "off",
            _ => "context",
        };
        let repeat_icon = if repeat == "track" { Icon::RepeatOne } else { Icon::Repeat };
        for (step, what, name, on, action) in [
            (-2.0, Icon::Shuffle, tr("Shuffle"), shuffle, Control::Shuffle(!shuffle)),
            (-1.0, Icon::Previous, tr("Previous"), false, Control::Previous),
            (1.0, Icon::Next, tr("Next"), false, Control::Next),
            (
                2.0,
                repeat_icon,
                tr("Repeat"),
                matches!(repeat, "context" | "track"),
                Control::Repeat(next_repeat),
            ),
        ] {
            let builder = UiBuilder::new().max_rect(slot(step)).id_salt(name);
            let response = ui.scope_builder(builder, |ui| icon_button(ui, what, name, on)).inner;
            if response.clicked() {
                *control = Some(action);
            }
        }
        let (what, name, action) = if playing {
            (Icon::Pause, tr("Pause"), Control::Pause)
        } else {
            (Icon::Play, tr("Play"), Control::Resume)
        };
        if round_button(ui, slot(0.0), Id::unique("play"), what, name, TEXT).clicked() {
            *control = Some(action);
        }

        let position = self.position();
        let duration =
            self.playback.as_ref().and_then(|p| p.track.as_ref()).map_or(0, |t| t.duration_ms);
        let y = area.top() + 58.0;
        let painter = ui.painter();
        let (left, right) = (pos2(area.left() + 40.0, y), pos2(area.right() - 40.0, y));
        painter.text(left, Align2::RIGHT_CENTER, clock(position), regular(12.0), MUTED);
        painter.text(right, Align2::LEFT_CENTER, clock(duration), regular(12.0), MUTED);
        let width = area.width() - 96.0;
        let rect = Rect::from_center_size(pos2(area.center().x, y), vec2(width, 16.0));
        let value = position as f32 / duration.max(1) as f32;
        let chosen = ui
            .scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                bar(ui, width, value, duration > 0, tr("Position"))
            })
            .inner;
        if let Some((value, done)) = chosen {
            let ms = value * duration as f32;
            self.seek = (!done).then_some(ms);
            if done {
                *control = Some(Control::Seek(ms as u32));
                if let Some(p) = &mut self.playback {
                    p.progress_ms = ms as u32;
                    self.playback_at = Instant::now();
                }
            }
        }
    }

    fn volume_bar(&mut self, ui: &mut Ui, control: &mut Option<Control>) {
        let device = self.playback.as_mut().and_then(|p| p.device.as_mut());
        let current = device.as_ref().and_then(|d| d.volume_percent);
        let value = self.volume.unwrap_or(f32::from(current.unwrap_or(0)) / 100.0);
        if let Some((value, done)) = bar(ui, 96.0, value, current.is_some(), tr("Volume")) {
            self.volume = (!done).then_some(value);
            if done {
                let percent = (value * 100.0).round() as u8;
                *control = Some(Control::Volume(percent));
                if let Some(device) = device {
                    device.volume_percent = Some(percent);
                }
            }
        }
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
        icon(ui.painter(), Icon::Volume, rect.center(), 16.0, MUTED);
    }

    fn device_menu(&self, ui: &mut Ui, control: &mut Option<Control>) {
        let active = self.playback.as_ref().and_then(|p| p.device.as_ref());
        let button = icon_button(ui, Icon::Device, tr("Connect to a device"), active.is_some());
        if button.clicked() {
            self.send(Cmd::Devices);
        }
        egui::Popup::menu(&button).show(|ui| {
            ui.set_min_width(240.0);
            ui.label(RichText::new(tr("Connect to a device")).font(bold(15.0)));
            if self.devices.is_empty() {
                ui.label(tr("No devices found. Open Spotify on a phone, speaker or computer."));
            }
            for device in &self.devices {
                let Some(id) = &device.id else { continue };
                let here = self.here() == Some(id);
                let name = if here { tr("This computer") } else { &device.name };
                if ui.selectable_label(device.is_active, name).clicked() {
                    *control = Some(Control::Transfer(id.clone()));
                }
            }
        });
    }
}

fn group(ui: &mut Ui, title: &str) {
    ui.add_space(32.0);
    ui.label(RichText::new(title).font(bold(18.0)));
    ui.add_space(4.0);
}

/// A row of the settings page: a label with an optional note, and a control at the right.
fn setting(ui: &mut Ui, label: &str, note: &str, control: impl FnOnce(&mut Ui)) {
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 56.0));
    let y = rect.center().y - if note.is_empty() { 0.0 } else { 10.0 };
    let width = rect.width() * 0.5;
    line(ui, pos2(rect.left(), y), width, label, regular(14.0), TEXT);
    if !note.is_empty() {
        let width = rect.width() - 80.0;
        line(ui, pos2(rect.left(), y + 20.0), width, note, regular(12.5), MUTED);
    }
    let right = rect.with_min_x(rect.left() + width + 16.0);
    let layout = Layout::right_to_left(Align::Center);
    ui.scope_builder(UiBuilder::new().max_rect(right).layout(layout), control);
}

fn column_labels(ui: &Ui, rect: Rect) {
    let columns = Columns::new(rect.shrink2(vec2(16.0, 0.0)));
    for (x, text) in [
        (columns.number, "#"),
        (columns.title, tr("Title")),
        (columns.album, tr("Album")),
        (columns.time, tr("Time")),
    ] {
        line(ui, pos2(x, rect.center().y), 200.0, text, regular(13.0), MUTED);
    }
    let rule = egui::Stroke::new(1.0, Color32::from_white_alpha(25));
    ui.painter().hline(rect.shrink2(vec2(16.0, 0.0)).x_range(), rect.bottom() - 4.0, rule);
}

/// Still outlines of song rows while a list loads. Without movement they cost nothing.
fn skeleton(ui: &Ui, top: f32, x: egui::Rangef) {
    let block = |x: f32, y: f32, width: f32, height: f32| {
        let rect = Rect::from_min_size(pos2(x, y), vec2(width, height));
        ui.painter().rect_filled(rect, 4.0, RAISED);
    };
    for i in 0..8 {
        let y = top + i as f32 * ROW;
        let title = 120.0 + ((i * 53) % 110) as f32;
        block(x.min + 64.0, y + 8.0, 40.0, 40.0);
        block(x.min + 116.0, y + 13.0, title, 12.0);
        block(x.min + 116.0, y + 33.0, title * 0.6, 10.0);
    }
}

fn kind_name(kind: Kind) -> &'static str {
    tr(match kind {
        Kind::Liked | Kind::Playlist => "Playlist",
        Kind::Album => "Album",
        Kind::Mix => "Mix",
        Kind::Artist => "Artist",
    })
}

/// The first of several artists in a joined list.
fn first(artists: &str) -> &str {
    artists.split(", ").next().unwrap_or(artists)
}

fn card_cover(ui: &Ui, covers: &mut Covers, rect: Rect, card: &Card) -> Option<Color32> {
    match card.kind {
        Kind::Liked => {
            liked_cover(ui, rect);
            Some(Color32::from_rgb(176, 78, 42))
        }
        Kind::Artist => cover(ui, covers, rect, &card.cover, 255),
        _ => cover(ui, covers, rect, &card.cover, 4),
    }
}

/// Letters as they are compared in the library: "sarki" finds "Şarkı".
fn plain(text: &str) -> String {
    let lower = text.chars().flat_map(char::to_lowercase);
    // The dot that is left over from a lower-case "İ".
    let letters = lower.filter(|c| *c != '\u{307}').map(|c| match c {
        'ı' | 'î' => 'i',
        'ş' => 's',
        'ğ' => 'g',
        'ç' => 'c',
        'ü' | 'û' => 'u',
        'ö' => 'o',
        'â' => 'a',
        c => c,
    });
    letters.collect()
}

/// Positions of the library's cards that match, in the order to show them. The liked songs stay
/// at the top and count as a playlist.
fn shown_cards(cards: &[Card], filter: &str, only: Option<Kind>, sorted: bool) -> Vec<usize> {
    let filter = plain(filter.trim());
    let kind = |c: &Card| if c.kind == Kind::Liked { Kind::Playlist } else { c.kind };
    let matches = |c: &Card| {
        only.is_none_or(|only| kind(c) == only)
            && (filter.is_empty()
                || plain(&c.title).contains(&filter)
                || plain(&c.detail).contains(&filter))
    };
    let mut shown: Vec<usize> = (0..cards.len()).filter(|i| matches(&cards[*i])).collect();
    if sorted {
        shown.sort_by_cached_key(|i| (cards[*i].kind != Kind::Liked, plain(&cards[*i].title)));
    }
    shown
}

fn library_row(ui: &mut Ui, covers: &mut Covers, card: &Card, on: bool) -> egui::Response {
    let size = vec2(ui.available_width(), 64.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &card.title));
    if on {
        ui.painter().rect_filled(rect, 6.0, HOVER);
    } else {
        hover_fill(ui, &response, 6.0, 16);
    }
    let tile = Rect::from_min_size(rect.min + Vec2::splat(8.0), Vec2::splat(48.0));
    card_cover(ui, covers, tile, card);
    let (x, y, width) = (tile.right() + 12.0, rect.top(), rect.right() - tile.right() - 20.0);
    let color = if on { ACCENT } else { TEXT };
    line(ui, pos2(x, y + 22.0), width, &card.title, regular(15.5), color);
    let detail = match (kind_name(card.kind), card.detail.as_str()) {
        (kind, "") => kind.to_owned(),
        (kind, detail) => format!("{kind} • {detail}"),
    };
    line(ui, pos2(x, y + 43.0), width, &detail, regular(13.0), MUTED);
    focus_ring(ui, &response, 6);
    response
}

/// Number of columns and the width of a card.
fn grid(width: f32) -> (usize, f32) {
    let width = width - 24.0;
    let columns = (width / 185.0).floor().max(1.0);
    (columns as usize, (width / columns).floor())
}

const TILE: f32 = 56.0;
/// Width of a card on a shelf, with its margin.
const CARD: f32 = 184.0;
/// Height of the text below a cover.
const TEXTS: f32 = 48.0;

fn tile_columns(width: f32) -> usize {
    ((width - 40.0) / 230.0).floor().clamp(1.0, 4.0) as usize
}

fn section_height(section: &Section, width: f32) -> f32 {
    let count = section.cards.len();
    SECTION_TITLE
        + match section.style {
            Style::Tiles => count.div_ceil(tile_columns(width)) as f32 * (TILE + 8.0),
            Style::Shelf => CARD + TEXTS,
            Style::Grid => {
                let (columns, card) = grid(width);
                count.div_ceil(columns) as f32 * (card + TEXTS)
            }
        }
}

fn sections_height(sections: &[Section], width: f32) -> f32 {
    sections.iter().map(|s| section_height(s, width)).sum()
}

/// What all sections of a page have in common.
#[derive(Clone, Copy)]
struct Shared<'a> {
    width: f32,
    /// The list that is sounding, if any.
    playing: Option<&'a Source>,
    user: &'a str,
}

/// Draws sections at a fixed position, skipping what is scrolled away.
fn draw_sections(
    ui: &mut Ui,
    covers: &mut Covers,
    sections: &[Section],
    origin: egui::Pos2,
    shared: Shared,
    wish: &mut Wish,
) {
    let width = shared.width;
    let mut top = origin.y;
    for (s, section) in sections.iter().enumerate() {
        let height = section_height(section, width);
        let area = Rect::from_min_size(pos2(origin.x, top), vec2(width, height));
        top += height;
        if !ui.is_rect_visible(area) {
            continue;
        }
        let title = tr(section.title).replace("{}", shared.user);
        let at = pos2(origin.x + 24.0, area.top() + 38.0);
        line(ui, at, width - 130.0, &title, bold(23.0), TEXT);
        let body = area.with_min_y(area.top() + SECTION_TITLE);
        let id = ui.scope_id().with(("card", s));
        match section.style {
            Style::Tiles => {
                let columns = tile_columns(width);
                let wide = (width - 48.0 - 8.0 * (columns - 1) as f32) / columns as f32;
                for (i, card) in section.cards.iter().enumerate() {
                    let (column, row) = ((i % columns) as f32, (i / columns) as f32);
                    let min = pos2(
                        body.left() + 24.0 + column * (wide + 8.0),
                        body.top() + row * (TILE + 8.0),
                    );
                    let rect = Rect::from_min_size(min, vec2(wide, TILE));
                    if ui.is_rect_visible(rect) {
                        quick_tile(ui, covers, rect, id.with(i), card, shared.playing, wish);
                    }
                }
            }
            Style::Shelf => shelf(ui, covers, body, id, &section.cards, shared.playing, wish),
            Style::Grid => {
                let (columns, size) = grid(width);
                for (i, card) in section.cards.iter().enumerate() {
                    let (column, row) = ((i % columns) as f32, (i / columns) as f32);
                    let min =
                        pos2(body.left() + 12.0 + column * size, body.top() + row * (size + TEXTS));
                    let rect = Rect::from_min_size(min, vec2(size, size + TEXTS));
                    if ui.is_rect_visible(rect) {
                        cover_card(ui, covers, rect, id.with(i), card, shared.playing, wish);
                    }
                }
            }
        }
    }
}

/// One row of cards. Only cards in sight are drawn, and only their covers are loaded.
fn shelf(
    ui: &mut Ui,
    covers: &mut Covers,
    area: Rect,
    id: Id,
    cards: &[Card],
    playing: Option<&Source>,
    wish: &mut Wish,
) {
    let full = cards.len() as f32 * CARD + 24.0;
    let mut turn = 0.0;
    if full > area.width() {
        let y = area.top() - SECTION_TITLE + 38.0;
        for (x, what, name, by) in [
            (area.right() - 76.0, Icon::Back, "Scroll left", 1.0),
            (area.right() - 40.0, Icon::Forward, "Scroll right", -1.0),
        ] {
            let rect = Rect::from_center_size(pos2(x, y), Vec2::splat(32.0));
            let builder = UiBuilder::new().max_rect(rect).id_salt((id, name));
            let button = ui.scope_builder(builder, |ui| icon_button(ui, what, tr(name), false));
            if button.inner.clicked() {
                turn = by * (area.width() - CARD).max(CARD);
            }
        }
    }
    ui.scope_builder(UiBuilder::new().max_rect(area).id_salt(id), |ui| {
        let scroll = egui::ScrollArea::horizontal().id_salt(id).auto_shrink(false);
        scroll.show_viewport(ui, |ui, view| {
            ui.set_width(full);
            ui.set_height(area.height());
            if turn != 0.0 {
                let glide = egui::style::ScrollAnimation::duration(0.3);
                ui.scroll_with_delta_animation(vec2(turn, 0.0), glide);
            }
            let origin = ui.max_rect().min;
            let first = ((view.min.x - 12.0) / CARD).max(0.0) as usize;
            let last = ((view.max.x / CARD).ceil().max(0.0) as usize + 1).min(cards.len());
            for (i, card) in cards.iter().enumerate().take(last).skip(first) {
                let min = origin + vec2(12.0 + i as f32 * CARD, 0.0);
                let rect = Rect::from_min_size(min, vec2(CARD, CARD + TEXTS));
                cover_card(ui, covers, rect, id.with(i), card, playing, wish);
            }
        });
    });
}

/// Fades a play or pause button in at `center` while a card is hovered, focused or playing.
fn card_button(
    ui: &Ui,
    response: &egui::Response,
    center: egui::Pos2,
    on: bool,
    shown: f32,
) -> bool {
    if shown <= 0.0 {
        return false;
    }
    let button = Rect::from_center_size(center, Vec2::splat(38.0));
    let (what, name) = if on { (Icon::Pause, tr("Pause")) } else { (Icon::Play, tr("Play")) };
    let id = response.id.with("play button");
    round_button(ui, button, id, what, name, ACCENT.gamma_multiply(shown)).clicked()
}

fn card_state(ui: &Ui, response: &egui::Response, on: bool) -> f32 {
    let over = ui.rect_contains_pointer(response.rect) || response.has_focus() || on;
    ease(ui, response.id.with("play"), over, 0.18)
}

fn is_on(place: &Place, playing: Option<&Source>) -> bool {
    matches!(place, Place::List(source, _) if playing == Some(source))
}

fn cover_card(
    ui: &Ui,
    covers: &mut Covers,
    rect: Rect,
    id: Id,
    card: &Card,
    playing: Option<&Source>,
    wish: &mut Wish,
) {
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &card.title));
    hover_fill(ui, &response, 8.0, 18);
    let inner = rect.width() - 24.0;
    let tile = Rect::from_min_size(rect.min + Vec2::splat(12.0), Vec2::splat(inner));
    card_cover(ui, covers, tile, card);
    let (x, y) = (tile.left(), tile.bottom());
    // The play button appears beside the text, because covers must stay uncovered.
    let place = Place::card(card);
    let on = is_on(&place, playing);
    let shown = card_state(ui, &response, on);
    let text = inner - 46.0 * shown;
    line(ui, pos2(x, y + 18.0), text, &card.title, regular(15.0), TEXT);
    let kind = kind_name(card.kind);
    let detail = if card.detail.is_empty() { kind } else { &card.detail };
    line(ui, pos2(x, y + 38.0), text, detail, regular(13.0), MUTED);
    let center = pos2(tile.right() - 20.0, y + 28.0 + 8.0 * (1.0 - shown));
    if card_button(ui, &response, center, on, shown) {
        wish.card = Some(card.clone());
    }
    focus_ring(ui, &response, 8);
    if response.clicked() {
        wish.go = Some(place);
    }
}

fn quick_tile(
    ui: &Ui,
    covers: &mut Covers,
    rect: Rect,
    id: Id,
    card: &Card,
    playing: Option<&Source>,
    wish: &mut Wish,
) {
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &card.title));
    ui.painter().rect_filled(rect, 4.0, Color32::from_white_alpha(18));
    hover_fill(ui, &response, 4.0, 22);
    let tile = rect.with_max_x(rect.left() + TILE);
    card_cover(ui, covers, tile, card);
    let place = Place::card(card);
    let on = is_on(&place, playing);
    let shown = card_state(ui, &response, on);
    let width = rect.right() - tile.right() - 20.0 - 40.0 * shown;
    let at = pos2(tile.right() + 12.0, rect.center().y);
    line(ui, at, width, &card.title, bold(14.0), if on { ACCENT } else { TEXT });
    let center = pos2(rect.right() - 26.0, rect.center().y);
    if card_button(ui, &response, center, on, shown) {
        wish.card = Some(card.clone());
    }
    focus_ring(ui, &response, 4);
    if response.clicked() {
        wish.go = Some(place);
    }
}

/// A song in the queue. With an ID it is a button; returns whether it was clicked.
fn small_row(
    ui: &mut Ui,
    covers: &mut Covers,
    track: &Track,
    color: Color32,
    button: Option<Id>,
) -> bool {
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 56.0));
    if !ui.is_rect_visible(rect) {
        return false;
    }
    let (id, sense, role) = match button {
        Some(id) => (id, Sense::click(), egui::Role::Button),
        None => (ui.scope_id().with("now playing"), Sense::hover(), egui::Role::Label),
    };
    let response = ui.interact(rect, id, sense);
    response.widget_info(|| {
        let label = format!("{}, {}", track.title, track.artists);
        egui::WidgetInfo::labeled(role, true, label)
    });
    if button.is_some() {
        hover_fill(ui, &response, 4.0, 25);
        focus_ring(ui, &response, 4);
    }
    let tile = Rect::from_min_size(rect.min + vec2(0.0, 8.0), Vec2::splat(40.0));
    cover(ui, covers, tile, &track.cover, 4);
    let (x, y) = (tile.right() + 12.0, rect.center().y);
    let width = rect.right() - x;
    line(ui, pos2(x, y - 10.0), width, &track.title, regular(14.5), color);
    line(ui, pos2(x, y + 10.0), width, &track.artists, regular(12.5), MUTED);
    response.clicked()
}

fn section(ui: &mut Ui, rect: Rect, id: &str, add: impl FnOnce(&mut Ui)) {
    ui.scope_builder(UiBuilder::new().max_rect(rect).id_salt(id), |ui| {
        ui.shrink_clip_rect(rect);
        add(ui);
    });
}

fn panel(ui: &mut Ui, rect: Rect, id: &str, margin: f32, add: impl FnOnce(&mut Ui)) {
    ui.painter().rect_filled(rect, 8.0, PANEL);
    section(ui, rect.shrink(margin), id, add);
}

/// The coloured area behind a list header, fading into the panel.
fn tint_shape(rect: Rect, tint: Color32) -> egui::Shape {
    let mut mesh = egui::Mesh::default();
    let top = PANEL.lerp_to_gamma(tint, 0.75);
    for (y, color) in [
        (rect.top(), top),
        (rect.top() + 252.0, PANEL.lerp_to_gamma(tint, 0.3)),
        (rect.bottom(), PANEL),
    ] {
        mesh.colored_vertex(pos2(rect.left(), y), color);
        mesh.colored_vertex(pos2(rect.right(), y), color);
    }
    for i in [0, 2] {
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i + 1, i + 2, i + 3);
    }
    egui::Shape::mesh(mesh)
}

/// Left edges of the song table columns.
struct Columns {
    number: f32,
    title: f32,
    album: f32,
    time: f32,
}

impl Columns {
    fn new(rect: Rect) -> Self {
        Self {
            number: rect.left() + 16.0,
            title: rect.left() + 48.0,
            album: rect.left() + rect.width() * 0.6,
            time: rect.right() - 56.0,
        }
    }
}

/// Where the parts of a song row that open another page are.
struct Links {
    artist: Rect,
    album: Rect,
}

#[allow(clippy::too_many_arguments)]
fn track_row(
    ui: &Ui,
    covers: &mut Covers,
    rect: Rect,
    response: &egui::Response,
    index: usize,
    track: &Track,
    playing: bool,
    selected: bool,
) -> Links {
    response.widget_info(|| {
        let label = format!("{}, {}, {}", track.title, track.artists, track.album);
        egui::WidgetInfo::selected(egui::Role::Button, true, selected, label)
    });
    let hovered = response.hovered();
    if selected {
        ui.painter().rect_filled(rect, 4.0, Color32::from_white_alpha(50));
    } else {
        hover_fill(ui, response, 4.0, 25);
    }
    focus_ring(ui, response, 4);
    let columns = Columns::new(rect);
    let y = rect.center().y;
    if hovered {
        icon(ui.painter(), Icon::Play, pos2(columns.number + 6.0, y), 13.0, TEXT);
    } else {
        let color = if playing { ACCENT } else { MUTED };
        let number = (index + 1).to_string();
        line(ui, pos2(columns.number, y), 32.0, &number, regular(14.0), color);
    }
    let tile = Rect::from_center_size(pos2(columns.title + 20.0, y), Vec2::splat(40.0));
    cover(ui, covers, tile, &track.cover, 4);
    let (x, width) = (tile.right() + 12.0, columns.album - tile.right() - 28.0);
    let color = if playing { ACCENT } else { TEXT };
    line(ui, pos2(x, y - 10.0), width, &track.title, regular(15.0), color);

    let pointer = response.hover_pos();
    let linked = |at: egui::Pos2, width: f32, text: &str, size: f32, id: &str| {
        let used = line(ui, at, width, text, regular(size), MUTED);
        let area = Rect::from_min_size(at - vec2(0.0, 10.0), vec2(used, 20.0));
        if !id.is_empty() && pointer.is_some_and(|p| area.contains(p)) {
            line(ui, at, width, text, regular(size), TEXT);
            underline(ui, area);
        }
        area
    };
    let artist = linked(pos2(x, y + 11.0), width, &track.artists, 13.0, &track.artist_id);
    let width = columns.time - columns.album - 16.0;
    let album = linked(pos2(columns.album, y), width, &track.album, 13.5, &track.album_id);
    line(ui, pos2(columns.time, y), 56.0, &clock(track.duration_ms), regular(13.5), MUTED);
    Links { artist, album }
}

fn web_link(uri: &str) -> Option<String> {
    let mut parts = uri.strip_prefix("spotify:")?.split(':');
    let (kind, id) = (parts.next()?, parts.next()?);
    let known =
        matches!(kind, "track" | "episode") && id.bytes().all(|b| b.is_ascii_alphanumeric());
    known.then(|| format!("https://open.spotify.com/{kind}/{id}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_library_can_be_narrowed_and_sorted() {
        let card = |kind, title: &str| Card { kind, title: title.into(), ..Card::liked() };
        let cards = [
            card(Kind::Liked, "Zzz"),
            card(Kind::Playlist, "Şarkılar"),
            card(Kind::Album, "Işık"),
            card(Kind::Playlist, "İyi günler"),
            card(Kind::Album, "Çocuk"),
        ];
        assert_eq!(shown_cards(&cards, "", None, false), [0, 1, 2, 3, 4]);
        assert_eq!(shown_cards(&cards, "", None, true), [0, 4, 2, 3, 1]);
        assert_eq!(shown_cards(&cards, " SARKI ", None, false), [1]);
        assert_eq!(shown_cards(&cards, "iyi", None, false), [3]);
        assert_eq!(shown_cards(&cards, "", Some(Kind::Playlist), false), [0, 1, 3]);
        assert_eq!(shown_cards(&cards, "x", None, true), [0usize; 0]);
    }

    #[test]
    fn clock_pads_seconds() {
        assert_eq!(clock(61_999), "1:01");
        assert_eq!(clock(3_600_000), "60:00");
    }

    #[test]
    fn only_catalogue_uris_become_links() {
        assert_eq!(web_link("spotify:track:abc").unwrap(), "https://open.spotify.com/track/abc");
        assert_eq!(web_link("spotify:local:a:b:c:1"), None);
        assert_eq!(web_link("spotify:track:../x"), None);
    }
}
