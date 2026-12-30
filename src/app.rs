//! What the app knows and what it does. Drawing is in `view.rs`.
use crate::{
    api::{Control, Source},
    auth::Cancel,
    config::Config,
    covers::Covers,
    engine, i18n,
    lyrics::{self, Lyrics},
    model::*,
    worker::{self, Cmd, Commands, Event, PlayLiked},
};
use eframe::egui::{self, TextureHandle, TextureOptions};
use std::{
    collections::HashMap,
    sync::{atomic::Ordering, mpsc::Receiver},
    time::Instant,
};

#[derive(PartialEq)]
pub enum Screen {
    SignIn,
    Waiting,
    /// Signed in, but Spotify cannot be reached.
    Offline,
    Library,
}

/// A page the user can go back to.
#[derive(Clone, PartialEq)]
pub enum Place {
    Home,
    Settings,
    /// Songs, with what is known about them before they load.
    List(Source, Card),
}

impl Place {
    pub fn card(card: &Card) -> Self {
        let (id, uri) = (card.id.clone(), card.uri.clone());
        let source = match card.kind {
            Kind::Liked => Source::Liked,
            Kind::Playlist => Source::Playlist { id, uri },
            Kind::Album => Source::Album { id, uri },
            Kind::Artist => Source::Artist { id },
            Kind::Mix => Source::Mix(id),
        };
        Self::List(source, card.clone())
    }

    /// A page of which only the ID and name are known, such as a song's artist.
    pub fn link(kind: Kind, id: &str, title: &str) -> Self {
        let kind_name = if kind == Kind::Album { "album" } else { "artist" };
        Self::card(&Card {
            kind,
            id: id.into(),
            uri: format!("spotify:{kind_name}:{id}"),
            title: title.into(),
            detail: String::new(),
            cover: String::new(),
        })
    }

    pub fn search(query: &str) -> Self {
        let card = Card { title: format!("“{query}”"), ..Card::liked() };
        Self::List(Source::Search(query.into()), card)
    }
}

pub struct App {
    commands: Commands,
    events: Receiver<Event>,
    pub covers: Covers,
    pub mark: TextureHandle,
    pub config: Config,
    pub screen: Screen,
    pub error: Option<String>,
    /// Whether there is a library to go back to when a further sign-in is given up.
    signed_in: bool,
    /// Stops the sign-in that waits for the browser.
    cancel: Option<Cancel>,

    /// Visited pages and the position of the current one.
    pub history: Vec<Place>,
    pub at: usize,
    pub search: String,
    /// Taken out while it is drawn, so that nothing is copied for each frame.
    pub home: Vec<Section>,
    pub library: Vec<Card>,
    /// What the library is narrowed down to.
    pub filter: String,
    pub only: Option<Kind>,
    pub user: User,
    home_at: Instant,

    /// The open list.
    pub tracks: Vec<Track>,
    pub sections: Vec<Section>,
    /// Entries requested so far; larger than `tracks` when some are unavailable.
    pub offset: usize,
    pub total: usize,
    pub loading: bool,
    /// Loading failed; the user can try again.
    pub stalled: bool,
    pub selected: Option<usize>,
    /// Counts opened lists, so that each starts scrolled to the top.
    pub opened: u64,
    pub opened_at: Instant,

    pub devices: Vec<Device>,
    pub playback: Option<Playback>,
    pub playback_at: Instant,
    pub polled_at: Instant,
    /// The list that playback was started from.
    playing_from: Option<Source>,
    pub queue: Vec<Track>,
    pub queue_open: bool,
    /// Whether the window is too narrow to show the queue beside the page.
    pub queue_covers: bool,
    /// The songs whose liked state is known.
    liked: HashMap<String, bool>,
    pub lyrics_open: bool,
    /// The song whose text is loaded or loading.
    lyrics: Option<(String, Lyrics)>,
    /// The line last scrolled to, and until when the user's own scrolling has priority.
    pub sung: Option<usize>,
    pub browse_until: Instant,
    /// Positions while the user is dragging.
    pub seek: Option<f32>,
    pub volume: Option<f32>,

    emit: engine::Emit,
    pub player: Option<engine::Player>,
    pub engine_state: engine::State,
    /// A newer feature needs the user to sign in again.
    pub wants_permission: bool,
    demo: bool,
}

impl App {
    pub fn new(ctx: &egui::Context, demo: bool) -> Self {
        crate::widgets::setup(ctx);
        let covers = Covers::new(ctx);
        let mark = ctx.load_texture("mark", crate::logo::image(64, false), TextureOptions::LINEAR);
        let ctx = ctx.clone();
        let (commands, events, emit) = worker::spawn(move || ctx.request_repaint(), demo);
        let config = Config::load();
        i18n::set(&config.language);
        let restore = demo || !config.client_id.is_empty();
        if restore {
            commands.send(Cmd::Restore(config.client_id.clone()));
        }
        Self {
            commands,
            events,
            covers,
            mark,
            config,
            screen: if restore { Screen::Waiting } else { Screen::SignIn },
            error: None,
            signed_in: false,
            cancel: None,
            history: vec![Place::Home],
            at: 0,
            search: String::new(),
            home: Vec::new(),
            library: Vec::new(),
            filter: String::new(),
            only: None,
            user: User::default(),
            home_at: Instant::now(),
            tracks: Vec::new(),
            sections: Vec::new(),
            offset: 0,
            total: 0,
            loading: false,
            stalled: false,
            selected: None,
            opened: 0,
            opened_at: Instant::now(),
            devices: Vec::new(),
            playback: None,
            playback_at: Instant::now(),
            polled_at: Instant::now(),
            playing_from: None,
            queue: Vec::new(),
            queue_open: false,
            queue_covers: false,
            liked: HashMap::new(),
            lyrics_open: false,
            lyrics: None,
            sung: None,
            browse_until: Instant::now(),
            seek: None,
            volume: None,
            emit,
            player: None,
            engine_state: engine::State::Off,
            wants_permission: false,
            demo,
        }
    }

    pub fn send(&self, cmd: Cmd) {
        self.commands.send(cmd);
    }

    /// Opens the browser to sign in. An earlier attempt that still waits for it ends.
    pub fn begin_sign_in(&mut self) {
        self.stop_waiting();
        let cancel = Cancel::default();
        self.cancel = Some(cancel.clone());
        self.error = None;
        self.screen = Screen::Waiting;
        self.send(Cmd::SignIn(self.config.client_id.clone(), cancel));
    }

    fn stop_waiting(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn can_cancel(&self) -> bool {
        self.cancel.is_some()
    }

    pub fn cancel_sign_in(&mut self) {
        self.stop_waiting();
        self.leave_waiting();
    }

    /// Goes back to where a sign-in that came to nothing was started.
    fn leave_waiting(&mut self) {
        if self.screen != Screen::Waiting {
            return;
        }
        self.screen = if self.signed_in { Screen::Library } else { Screen::SignIn };
        // The player was closed for the sign-in.
        if self.signed_in && matches!(self.engine_state, engine::State::Ready(_)) {
            self.engine_state = engine::State::Connecting;
        }
    }

    /// Uses the stored sign-in again after Spotify could not be reached.
    pub fn reconnect(&mut self) {
        self.error = None;
        self.screen = Screen::Waiting;
        self.send(Cmd::Restore(self.config.client_id.clone()));
    }

    pub fn place(&self) -> &Place {
        &self.history[self.at]
    }

    /// Opens a page and forgets the ones that "forward" led to.
    pub fn go(&mut self, place: Place) {
        if *self.place() != place {
            self.at += 1;
            self.history.drain(self.at..);
            self.history.push(place);
        }
        self.load();
    }

    /// Opens the page at another position in the history.
    pub fn go_to(&mut self, at: usize) {
        self.at = at.min(self.history.len() - 1);
        self.load();
    }

    fn load(&mut self) {
        // What was played last changes; the rest of the home page hardly does.
        if *self.place() == Place::Home && self.home_at.elapsed().as_secs() > 300 {
            self.home_at = Instant::now();
            self.send(Cmd::Home(0));
        }
        self.lyrics_open = false;
        self.queue_open &= !self.queue_covers;
        self.tracks = Vec::new();
        self.sections = Vec::new();
        self.offset = 0;
        self.total = 0;
        self.selected = None;
        self.loading = false;
        self.stalled = false;
        self.opened += 1;
        self.opened_at = Instant::now();
        self.load_more();
    }

    pub fn load_more(&mut self) {
        if let Place::List(source, _) = self.place() {
            let source = source.clone();
            self.loading = true;
            self.stalled = false;
            self.send(Cmd::Tracks(source, self.offset));
        }
    }

    pub fn set_language(&mut self, code: &str) {
        self.config.language = code.into();
        i18n::set(code);
        self.send(Cmd::HomeAgain);
        self.error = self.config.save().err().map(|e| e.to_string());
    }

    pub fn is_playing(&self) -> bool {
        self.playback.as_ref().is_some_and(|p| p.is_playing)
    }

    pub fn current(&self) -> Option<&Track> {
        self.playback.as_ref()?.track.as_ref()
    }

    pub fn is_liked(&self, uri: &str) -> Option<bool> {
        self.liked.get(uri).copied()
    }

    pub fn toggle_queue(&mut self) {
        self.queue_open = !self.queue_open;
        if self.queue_open {
            self.send(Cmd::Queue);
        }
    }

    pub fn toggle_lyrics(&mut self) {
        self.lyrics_open = !self.lyrics_open;
        self.queue_open &= !self.queue_covers;
        self.load_lyrics();
    }

    pub fn allow_lyrics(&mut self, allow: bool) {
        self.config.lyrics = allow;
        self.lyrics = None;
        self.error = self.config.save().err().map(|e| e.to_string());
        self.load_lyrics();
    }

    /// Asks for the current song's text, only while the user can see it.
    fn load_lyrics(&mut self) {
        let Some(track) = self.current().cloned() else { return };
        let known = self.lyrics.as_ref().is_some_and(|(uri, _)| **uri == *track.uri);
        if self.lyrics_open && self.config.lyrics && !known {
            self.lyrics = Some((track.uri.to_string(), Lyrics::Loading));
            self.sung = None;
            self.browse_until = Instant::now();
            lyrics::request(&track, self.emit.clone(), self.demo);
        }
    }

    pub fn lyrics(&self) -> Option<&Lyrics> {
        let track = self.current()?;
        self.lyrics.as_ref().filter(|(uri, _)| **uri == *track.uri).map(|(_, lyrics)| lyrics)
    }

    pub fn enqueue(&self, uri: &str) {
        self.send(Cmd::Enqueue(uri.into(), self.target()));
    }

    /// Skips ahead to a song in the queue.
    pub fn jump(&self, index: usize) {
        if let Some(track) = self.queue.get(index) {
            self.send(Cmd::Jump(track.uri.to_string(), index));
        }
    }

    /// Changes the volume by some percent, if the device allows it.
    pub fn nudge_volume(&mut self, by: i8) {
        let device = self.playback.as_mut().and_then(|p| p.device.as_mut());
        let Some(volume) = device.and_then(|d| d.volume_percent.as_mut()) else { return };
        *volume = volume.saturating_add_signed(by).min(100);
        let control = Control::Volume(*volume);
        self.control(control);
    }

    /// Remembers the window for the next start.
    fn note_window(&mut self, ctx: &egui::Context) {
        ctx.input(|i| {
            let window = i.viewport();
            if window.minimized == Some(true) {
                return;
            }
            self.config.maximized = window.maximized == Some(true);
            if let (false, Some(rect)) = (self.config.maximized, window.inner_rect) {
                self.config.window = Some(rect.size().into());
            }
        });
    }

    fn set_playback(&mut self, playback: Option<Playback>) {
        let before = self.current().map(|t| t.uri.clone());
        self.playback = playback;
        self.playback_at = Instant::now();
        let now = self.current().map(|t| t.uri.to_string());
        if now.as_deref() != before.as_deref() {
            if let Some(uri) = now {
                self.send(Cmd::IsLiked(uri));
            }
            if self.queue_open {
                self.send(Cmd::Queue);
            }
            self.load_lyrics();
        }
    }

    pub fn receive(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::SignedIn => {
                    self.screen = Screen::Library;
                    self.signed_in = true;
                    self.cancel = None;
                    self.error = None;
                    self.send(Cmd::Devices);
                    self.wants_permission = false;
                    self.history = vec![Place::Home];
                    self.at = 0;
                    self.player = None;
                    if !self.demo {
                        self.engine_state = engine::State::Connecting;
                    }
                }
                Event::SignedOut => {
                    self.screen = Screen::SignIn;
                    self.signed_in = false;
                    self.home = Vec::new();
                    self.library = Vec::new();
                    self.queue = Vec::new();
                    self.liked.clear();
                    self.user = User::default();
                    self.tracks = Vec::new();
                    self.playback = None;
                    self.player = None;
                    self.engine_state = engine::State::Off;
                    self.devices = Vec::new();
                }
                Event::SignInFailed(e) => {
                    self.cancel = None;
                    self.leave_waiting();
                    self.error = Some(e.to_string());
                }
                Event::Unreachable(e) => {
                    self.cancel = None;
                    self.screen = Screen::Offline;
                    self.error = Some(e.to_string());
                }
                Event::Home(page) => {
                    self.home = page.sections;
                    self.library = page.library;
                    self.user = page.user;
                    if let Some(step) = page.next {
                        self.send(Cmd::Home(step));
                    }
                }
                Event::Queue(queue) => self.queue = queue,
                Event::Liked(uri, liked) => {
                    self.liked.insert(uri, liked);
                }
                Event::Lyrics(uri, lyrics) => {
                    if self.lyrics.as_ref().is_some_and(|(wanted, _)| *wanted == uri) {
                        self.lyrics = Some((uri, lyrics));
                    }
                }
                Event::PermissionWanted => self.wants_permission = true,
                Event::Tracks(source, offset, result) => {
                    // Ignore answers for a list the user has already left.
                    let open = matches!(self.place(), Place::List(open, _) if *open == source);
                    if !open || offset != self.offset || !self.loading {
                        continue;
                    }
                    self.loading = false;
                    match result {
                        Ok(page) => {
                            self.tracks.extend(page.tracks);
                            if offset == 0 {
                                self.sections = page.sections;
                            }
                            if let (Some(about), Place::List(_, card)) =
                                (page.about, &mut self.history[self.at])
                            {
                                *card = about;
                            }
                            self.offset += page.received;
                            // An empty page ends the list, whatever total was announced.
                            self.total = if page.received == 0 { self.offset } else { page.total };
                        }
                        Err(e) => {
                            self.stalled = true;
                            self.error = Some(e.to_string());
                        }
                    }
                }
                // An answer that was under way while the user signed out.
                Event::Playback(_) if !self.signed_in => {}
                Event::Playback(playback) => {
                    // The local player reports sooner and more precisely than the Web API.
                    let device = playback.as_ref().and_then(|p| p.device.as_ref());
                    let id = device.and_then(|d| d.id.as_deref());
                    if self.playing_here() && id == self.here() {
                        continue;
                    }
                    self.set_playback(playback);
                }
                Event::TokenWanted => {
                    log::debug!("token wanted");
                    self.send(Cmd::Token);
                }
                Event::Token(token) => {
                    log::debug!("token ready");
                    if let Some(player) = &self.player {
                        player.give_token(&token);
                    }
                }
                Event::LocalPlayback(Some(playback)) => {
                    let volume = playback.device.as_ref().and_then(|d| d.volume_percent);
                    self.config.volume = volume.or(self.config.volume);
                    self.set_playback(Some(playback));
                }
                Event::LocalPlayback(None) => {
                    if self.playing_here() {
                        self.playback = None;
                        self.send(Cmd::Poll);
                    }
                }
                Event::Engine(state) => {
                    log::info!("player: {state:?}");
                    if let engine::State::Failed(reason) = &state {
                        self.error = Some(reason.clone());
                    }
                    self.engine_state = state;
                }
                Event::Devices(devices) => self.devices = devices,
                Event::Failed(e) => self.error = Some(e.to_string()),
            }
        }
    }

    /// The device ID of the player on this computer, once it is ready.
    pub fn here(&self) -> Option<&str> {
        match &self.engine_state {
            engine::State::Ready(id) => Some(id),
            _ => None,
        }
    }

    pub fn playing_here(&self) -> bool {
        let active = self.playback.as_ref().and_then(|p| p.device.as_ref());
        self.here().is_some() && active.and_then(|d| d.id.as_deref()) == self.here()
    }

    /// Where new playback should start: here when nothing else is active, else the active device.
    fn target(&self) -> Option<String> {
        let active = self.playback.as_ref().and_then(|p| p.device.as_ref());
        let idle = active.is_none_or(|d| !d.is_active) || self.playing_here();
        self.here().filter(|_| idle).map(str::to_owned)
    }

    /// Sends a playback command, to the player on this computer if it can handle it.
    pub fn control(&self, control: Control) {
        if self.playing_here() && self.player.as_ref().is_some_and(|p| p.control(&control)) {
            return;
        }
        self.send(Cmd::Control(control, self.target()));
    }

    pub fn play(&mut self, index: usize) {
        let Place::List(source, _) = self.place().clone() else { return };
        let Some(track) = self.tracks.get(index) else { return };
        let onwards = self.tracks[index..].iter().take(worker::SONGS);
        let onwards = onwards.map(|t| t.uri.to_string());
        match &source {
            Source::Playlist { uri, .. } | Source::Album { uri, .. } => {
                let track = track.uri.to_string();
                self.control(Control::PlayContext { context: uri.clone(), track });
            }
            Source::Liked => self.play_liked(onwards.collect(), self.offset),
            _ => self.control(Control::PlayTracks(onwards.collect())),
        }
        self.playing_from = Some(source);
    }

    /// Plays the liked songs from the first of `songs`, or from the start if there are none.
    fn play_liked(&self, songs: Vec<String>, next: usize) {
        let (user, device) = (self.user.id.clone(), self.target());
        self.send(Cmd::PlayLiked(PlayLiked { user, songs, next, device }));
    }

    /// Starts, pauses or resumes what a card stands for.
    pub fn play_card(&mut self, card: &Card) {
        let place = Place::card(card);
        let Place::List(source, _) = &place else { return };
        if self.is_current(source) {
            self.control(if self.is_playing() { Control::Pause } else { Control::Resume });
        } else {
            self.playing_from = Some(source.clone());
            match card.kind {
                Kind::Liked => self.play_liked(Vec::new(), 0),
                // A mix has no address, so its songs are played one by one.
                Kind::Mix => self.send(Cmd::PlayMix(card.id.clone(), self.target())),
                _ => self.control(Control::PlayList(card.uri.clone())),
            }
        }
    }

    pub fn playing_from(&self) -> Option<&Source> {
        self.playing_from.as_ref()
    }

    pub fn is_current(&self, source: &Source) -> bool {
        self.current().is_some() && self.playing_from.as_ref() == Some(source)
    }

    /// Whether the open list is the one that is playing or paused.
    pub fn list_is_current(&self) -> bool {
        matches!(self.place(), Place::List(source, _) if self.is_current(source))
    }

    fn start_player(&mut self, frame: &eframe::Frame) {
        match engine::Player::new(frame, self.emit.clone(), self.config.volume.unwrap_or(50)) {
            Ok(player) => self.player = Some(player),
            Err(e) => self.engine_state = engine::State::Failed(e),
        }
    }

    pub fn position(&self) -> u32 {
        if let Some(ms) = self.seek {
            return ms as u32;
        }
        let Some(p) = &self.playback else { return 0 };
        let elapsed = if p.is_playing { self.playback_at.elapsed().as_millis() as u32 } else { 0 };
        let end = p.track.as_ref().map_or(u32::MAX, |t| t.duration_ms);
        p.progress_ms.saturating_add(elapsed).min(end)
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.receive();
        self.note_window(ctx);
        if self.player.is_none() && self.engine_state == engine::State::Connecting {
            self.start_player(frame);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.demo {
            return;
        }
        if let Err(e) = self.config.save() {
            log::warn!("settings: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Error;
    use egui::{Id, Vec2};
    use std::time::Duration;

    /// Runs the real UI on demo data without a window.
    struct Harness {
        ctx: egui::Context,
        app: App,
        /// How soon the interface wants to be drawn again.
        next_frame: Duration,
    }

    impl Harness {
        fn frame(&mut self, events: Vec<egui::Event>) {
            // Let the worker thread answer first.
            std::thread::sleep(Duration::from_millis(2));
            self.app.receive();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(1000.0, 660.0),
                )),
                events,
                ..Default::default()
            };
            let mut output = self.ctx.run_ui(input, |ui| self.app.show(ui));
            output.textures_delta.clear();
            self.next_frame = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        }

        fn click(&mut self, x: f32, y: f32) {
            let pos = egui::pos2(x, y);
            self.frame(vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                self.frame(vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }]);
            }
            self.frame(vec![]);
        }
    }

    #[test]
    fn scrolling_loads_every_page_and_buttons_control_playback() {
        let ctx = egui::Context::default();
        let app = App::new(&ctx, true);
        let mut h = Harness { ctx, app, next_frame: Duration::ZERO };
        for _ in 0..50 {
            h.frame(vec![]);
        }
        assert!(h.app.screen == Screen::Library);
        h.app.go(Place::card(&Card::liked()));
        for _ in 0..50 {
            h.frame(vec![]);
        }
        assert_eq!(h.app.tracks.len(), 50, "only the first page loads by itself");

        h.frame(vec![egui::Event::PointerMoved(egui::pos2(600.0, 300.0))]);
        for _ in 0..3000 {
            if h.app.offset == h.app.total {
                break;
            }
            h.frame(vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -2000.0),
                source: egui::MouseWheelSource::Wheel,
                phase: egui::TouchPhase::Move,
                modifiers: egui::Modifiers::NONE,
            }]);
        }
        assert_eq!(h.app.tracks.len(), 5000);
        assert!(h.app.tracks.iter().enumerate().all(|(i, t)| *t.uri == *format!("demo:track:{i}")));

        let playing = |h: &Harness| h.app.playback.as_ref().is_some_and(|p| p.is_playing);
        assert!(!playing(&h));
        let play = h.ctx.read_response(Id::unique("play")).unwrap().rect.center();
        h.click(play.x, play.y);
        for _ in 0..20 {
            h.frame(vec![]);
        }
        assert!(playing(&h));
    }

    #[test]
    fn nothing_is_drawn_again_while_idle() {
        let ctx = egui::Context::default();
        let app = App::new(&ctx, true);
        let mut h = Harness { ctx, app, next_frame: Duration::ZERO };
        // Hover a card, so that its animations run and end.
        h.frame(vec![egui::Event::PointerMoved(egui::pos2(600.0, 300.0))]);
        let rest = |h: &mut Harness| {
            for _ in 0..400 {
                h.frame(vec![]);
            }
            h.next_frame
        };
        let idle = Duration::from_secs(3600);
        assert!(rest(&mut h) > idle, "home");
        h.app.go(Place::Settings);
        assert!(rest(&mut h) > idle, "settings");
        h.app.go(Place::card(&Card::liked()));
        assert!(rest(&mut h) > idle, "list");
        h.app.config.lyrics = true;
        h.app.lyrics_open = true;
        assert!(rest(&mut h) > idle, "lyrics while paused");
        h.app.lyrics_open = false;
        h.app.control(Control::Resume);
        let playing = rest(&mut h);
        assert!(playing >= Duration::from_millis(100) && playing < idle, "{playing:?}");
    }

    fn ready() -> Harness {
        let ctx = egui::Context::default();
        let app = App::new(&ctx, true);
        let mut h = Harness { ctx, app, next_frame: Duration::ZERO };
        (0..50).for_each(|_| h.frame(vec![]));
        h
    }

    fn press(h: &mut Harness, key: egui::Key, modifiers: egui::Modifiers) {
        let key = |pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        h.frame(vec![key(true)]);
        h.frame(vec![key(false)]);
        (0..10).for_each(|_| h.frame(vec![]));
    }

    fn offline() -> Error {
        Error::Other("offline".into())
    }

    #[test]
    fn a_failed_page_can_be_loaded_again() {
        let mut h = ready();
        h.app.go(Place::card(&Card::liked()));
        (0..20).for_each(|_| h.frame(vec![]));
        assert_eq!(h.app.offset, 50);
        h.app.loading = true;
        (h.app.emit)(Event::Tracks(Source::Liked, 50, Err(offline())));
        (0..20).for_each(|_| h.frame(vec![]));
        assert!(h.app.stalled && h.app.offset < h.app.total, "the list has not ended");
        assert_eq!(h.app.offset, 50, "it does not try again by itself");
        h.app.load_more();
        (0..20).for_each(|_| h.frame(vec![]));
        assert_eq!((h.app.stalled, h.app.offset), (false, 100));
    }

    #[test]
    fn being_offline_does_not_ask_for_a_new_sign_in() {
        let mut h = ready();
        h.app.screen = Screen::Waiting;
        (h.app.emit)(Event::Unreachable(offline()));
        h.frame(vec![]);
        assert!(h.app.screen == Screen::Offline);
        h.app.reconnect();
        (0..10).for_each(|_| h.frame(vec![]));
        assert!(h.app.screen == Screen::Library);
    }

    #[test]
    fn giving_up_a_sign_in_leads_back() {
        let mut h = ready();
        for (signed_in, screen) in [(true, Screen::Library), (false, Screen::SignIn)] {
            let cancel = Cancel::default();
            h.app.cancel = Some(cancel.clone());
            (h.app.signed_in, h.app.screen) = (signed_in, Screen::Waiting);
            h.app.cancel_sign_in();
            assert!(h.app.screen == screen && cancel.load(Ordering::Relaxed));
        }
    }

    #[test]
    fn keys_control_playback_but_not_while_typing() {
        use egui::{Key, Modifiers};
        let mut h = ready();
        assert!(!h.app.is_playing());
        press(&mut h, Key::Space, Modifiers::NONE);
        assert!(h.app.is_playing());
        press(&mut h, Key::ArrowRight, Modifiers::COMMAND);
        assert_eq!(&*h.app.current().unwrap().uri, "demo:track:1");
        press(&mut h, Key::ArrowUp, Modifiers::COMMAND);
        let device = h.app.playback.as_ref().unwrap().device.as_ref().unwrap();
        assert_eq!(device.volume_percent, Some(65));
        press(&mut h, Key::K, Modifiers::COMMAND);
        press(&mut h, Key::Space, Modifiers::NONE);
        press(&mut h, Key::ArrowRight, Modifiers::COMMAND);
        assert!(h.app.is_playing(), "a space in the search field is only a space");
        assert_eq!(&*h.app.current().unwrap().uri, "demo:track:1");
    }

    #[test]
    fn a_click_in_the_queue_plays_the_song() {
        let mut h = ready();
        h.app.toggle_queue();
        (0..20).for_each(|_| h.frame(vec![]));
        let id = Id::unique(("queue", 2usize));
        let at = h.ctx.read_response(id).unwrap().rect.center();
        h.click(at.x, at.y);
        (0..10).for_each(|_| h.frame(vec![]));
        assert_eq!(&*h.app.current().unwrap().uri, "demo:track:3");
        assert!(h.app.queue_covers, "this window has no room beside the page");
        h.app.go(Place::Settings);
        assert!(!h.app.queue_open, "a new page is not hidden by the queue");
    }

    #[test]
    fn a_new_installation_offers_no_lyrics() {
        assert!(!Config::default().lyrics);
        let older: Config = serde_json::from_str(r#"{"client_id":"x"}"#).unwrap();
        assert!(!older.lyrics);
        let chosen: Config = serde_json::from_str(r#"{"client_id":"x","lyrics":true}"#).unwrap();
        assert!(chosen.lyrics, "a saved choice stays");
    }

    #[test]
    fn the_account_menu_leads_to_the_settings() {
        let ctx = egui::Context::default();
        let app = App::new(&ctx, true);
        let mut h = Harness { ctx, app, next_frame: Duration::ZERO };
        (0..50).for_each(|_| h.frame(vec![]));
        for id in ["account", "menu settings"] {
            let at = h.ctx.read_response(Id::unique(id)).expect(id).rect.center();
            h.click(at.x, at.y);
            // Let the menu open.
            (0..20).for_each(|_| h.frame(vec![]));
        }
        assert!(*h.app.place() == Place::Settings);
        assert!(h.ctx.read_response(Id::unique("menu settings")).is_none(), "the menu closed");
    }

    #[test]
    fn pages_open_and_the_history_leads_back() {
        let ctx = egui::Context::default();
        let app = App::new(&ctx, true);
        let mut h = Harness { ctx, app, next_frame: Duration::ZERO };
        let settle = |h: &mut Harness| (0..50).for_each(|_| h.frame(vec![]));
        settle(&mut h);
        h.app.go(Place::search("a"));
        settle(&mut h);
        assert_eq!(h.app.sections.len(), 3);
        h.app.go(Place::link(Kind::Artist, "7", "?"));
        settle(&mut h);
        let Place::List(_, about) = h.app.place() else { panic!("not a list") };
        assert_eq!(about.title, "Sanatçı 7", "the page corrects the title of the link");
        h.app.go_to(1);
        settle(&mut h);
        assert!(matches!(h.app.place(), Place::List(Source::Search(_), _)));
        h.app.go(Place::Home);
        assert_eq!(h.app.history.len(), 3, "a new page replaces the forward history");
        h.app.toggle_queue();
        settle(&mut h);
        assert!(!h.app.queue.is_empty());
        assert!(!h.app.is_playing());
        h.app.play_card(&Card::liked());
        settle(&mut h);
        assert!(h.app.is_playing() && h.app.is_current(&Source::Liked));
        assert!(*h.app.place() == Place::Home, "playing a card stays on the page");
        h.app.play_card(&Card::liked());
        settle(&mut h);
        assert!(!h.app.is_playing(), "a second click pauses");
    }
}
