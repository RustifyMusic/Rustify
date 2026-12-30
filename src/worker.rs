//! Two background threads do the network work: one loads pages, the other controls playback, so
//! that a slow page never holds back a click on pause. Both sleep until the UI asks for something.
use crate::{
    api::{self, Client, Control, Source, TrackPage},
    auth::{Cancel, Session},
    error::{Error, Result},
    home::Home,
    model::*,
};
use std::{
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{Receiver, Sender, channel},
    },
    time::Duration,
};

/// The most songs sent at once when a list has no address of its own. Spotify documents no limit,
/// but there are reports of trouble with long lists.
pub const SONGS: usize = 100;
/// A number of songs that has always worked.
const FEW_SONGS: usize = 50;
/// The player state lags slightly behind a command.
const LAG: Duration = Duration::from_millis(300);

pub enum Cmd {
    /// Use the stored authorisation, if there is one.
    Restore(String),
    SignIn(String, Cancel),
    SignOut(String),
    Tracks(Source, usize),
    /// The device is where playback starts; `None` means the active one.
    Control(Control, Option<String>),
    Poll,
    Devices,
    /// Get a token for the player.
    Token,
    /// One step of loading the home page.
    Home(usize),
    /// Describe the home page again, in the current language.
    HomeAgain,
    /// Play a mix from its start, on the given device or the active one.
    PlayMix(String, Option<String>),
    PlayLiked(PlayLiked),
    /// Skip ahead to a song in the queue, last seen at this position.
    Jump(String, usize),
    Queue,
    /// Add a song to the queue of the given device, or of the active one.
    Enqueue(String, Option<String>),
    IsLiked(String),
    SetLiked(String, bool),
}

pub struct PlayLiked {
    /// The user's ID, or empty if it is not known yet.
    pub user: String,
    /// The songs already loaded, from the one to start with. Empty means from the start.
    pub songs: Vec<String>,
    /// Where the songs after those begin.
    pub next: usize,
    pub device: Option<String>,
}

impl Cmd {
    /// Whether this belongs to the thread that must answer quickly.
    fn is_quick(&self) -> bool {
        match self {
            Self::Control(..)
            | Self::PlayLiked(_)
            | Self::Jump(..)
            | Self::Poll
            | Self::Devices
            | Self::Token
            | Self::Queue
            | Self::Enqueue(..)
            | Self::IsLiked(_)
            | Self::SetLiked(..) => true,
            Self::Restore(_)
            | Self::SignIn(..)
            | Self::SignOut(_)
            | Self::Tracks(..)
            | Self::Home(_)
            | Self::HomeAgain
            | Self::PlayMix(..) => false,
        }
    }
}

/// Hands each command to the thread it belongs to.
pub struct Commands {
    pages: Sender<Cmd>,
    playback: Sender<Cmd>,
}

impl Commands {
    pub fn send(&self, cmd: Cmd) {
        let thread = if cmd.is_quick() { &self.playback } else { &self.pages };
        let _ = thread.send(cmd);
    }
}

pub enum Event {
    SignedIn,
    SignedOut,
    /// The sign-in itself failed.
    SignInFailed(Error),
    /// There is a stored sign-in, but Spotify could not be reached with it.
    Unreachable(Error),
    Home(HomePage),
    Queue(Vec<Track>),
    Liked(String, bool),
    /// A feature needs the user to sign in again; without it the rest keeps working.
    PermissionWanted,
    Tracks(Source, usize, Result<TrackPage>),
    Playback(Option<Playback>),
    Devices(Vec<Device>),
    Engine(crate::engine::State),
    /// What the player on this computer is doing; `None` once another device took over.
    LocalPlayback(Option<Playback>),
    TokenWanted,
    Token(String),
    /// The text of the song with this URI.
    Lyrics(String, crate::lyrics::Lyrics),
    Failed(Error),
}

pub struct HomePage {
    pub sections: Vec<Section>,
    pub library: Vec<Card>,
    pub user: User,
    /// The step to ask for next.
    pub next: Option<usize>,
}

pub fn describe(home: &Home, next: Option<usize>) -> Event {
    let (sections, library) = (home.sections(), home.library());
    Event::Home(HomePage { sections, library, user: home.user.clone(), next })
}

pub type Emit = crate::engine::Emit;

/// The connection both threads use, while the user is signed in.
type Slot = Arc<Mutex<Option<Client>>>;

fn lock(slot: &Slot) -> MutexGuard<'_, Option<Client>> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `wake` is called after every event so that the UI can repaint.
pub fn spawn(
    wake: impl Fn() + Send + Sync + 'static,
    demo: bool,
) -> (Commands, Receiver<Event>, Emit) {
    let (event_tx, event_rx) = channel();
    let emit: Emit = Arc::new(move |event| {
        let _ = event_tx.send(event);
        wake();
    });
    let (pages, pages_rx) = channel();
    if demo {
        let shared = emit.clone();
        start_thread("demo", move || crate::demo::run(pages_rx, shared));
        return (Commands { playback: pages.clone(), pages }, event_rx, emit);
    }
    let (playback, playback_rx) = channel();
    let slot = Slot::default();
    let (shared, other) = (emit.clone(), slot.clone());
    start_thread("pages", move || run_pages(pages_rx, &slot, &shared));
    let shared = emit.clone();
    start_thread("playback", move || {
        for cmd in playback_rx {
            serve(&other, &shared, |client| control(cmd, client, &shared));
        }
    });
    (Commands { pages, playback }, event_rx, emit)
}

fn start_thread(name: &str, work: impl FnOnce() + Send + 'static) {
    let thread = std::thread::Builder::new().name(name.into());
    thread.spawn(work).expect("the network threads can start");
}

/// Runs `work` with the current connection and reports what goes wrong. Without a connection the
/// command is left over from before the user signed out, and nobody waits for it.
fn serve(slot: &Slot, emit: &Emit, work: impl FnOnce(&mut Client) -> Result<()>) {
    let Some(mut client) = lock(slot).clone() else { return };
    let Err(e) = work(&mut client) else { return };
    log::warn!("{e}");
    if e == Error::MissingPermission {
        emit(Event::PermissionWanted);
    }
    if e == Error::SignedOut {
        let mut current = lock(slot);
        // The user may have signed in again since, or the other thread was first to notice.
        if !current.as_ref().is_some_and(|c| c.shares_session(&client)) {
            return;
        }
        *current = None;
        emit(Event::SignedOut);
    }
    emit(Event::Failed(e));
}

fn run_pages(commands: Receiver<Cmd>, slot: &Slot, emit: &Emit) {
    let agent = api::agent();
    let mut home = Home::default();
    for cmd in commands {
        match cmd {
            Cmd::Restore(id) => match Session::restore(&id) {
                Ok(Some(session)) => {
                    start(slot, Client::new(agent.clone(), session), &mut home, emit);
                }
                Ok(None) => emit(Event::SignedOut),
                Err(e) => emit(Event::SignInFailed(e)),
            },
            Cmd::SignIn(id, cancel) => match Session::sign_in(&agent, &id, &cancel) {
                Ok(session) => start(slot, Client::new(agent.clone(), session), &mut home, emit),
                Err(Error::Cancelled) => log::info!("sign-in cancelled"),
                Err(e) => emit(Event::SignInFailed(e)),
            },
            Cmd::SignOut(id) => {
                *lock(slot) = None;
                home = Home::default();
                emit(Event::SignedOut);
                if let Err(e) = Session::forget(&id) {
                    emit(Event::Failed(e));
                }
            }
            Cmd::HomeAgain => emit(describe(&home, None)),
            cmd => serve(slot, emit, |client| page(cmd, client, &mut home, emit)),
        }
    }
}

fn start(slot: &Slot, mut client: Client, home: &mut Home, emit: &Emit) {
    log::debug!("loading playlists");
    let playlists = match client.playlists() {
        Ok(playlists) => playlists,
        Err(Error::SignedOut) => {
            *lock(slot) = None;
            emit(Event::SignedOut);
            emit(Event::Failed(Error::SignedOut));
            return;
        }
        Err(e) => {
            log::warn!("start: {e}");
            emit(Event::Unreachable(e));
            return;
        }
    };
    log::debug!("playlists loaded");
    *lock(slot) = Some(client);
    emit(Event::SignedIn);
    *home = Home::new(playlists);
    emit(describe(home, Some(0)));
    serve(slot, emit, |client| {
        emit(Event::Playback(client.playback()?));
        Ok(())
    });
}

/// Commands that load pages. They may take a while.
fn page(cmd: Cmd, client: &mut Client, home: &mut Home, emit: &Emit) -> Result<()> {
    match cmd {
        Cmd::Tracks(source, offset) => {
            let result = songs(&source, offset, client, home);
            if matches!(result, Err(Error::SignedOut)) {
                return result.map(drop);
            }
            emit(Event::Tracks(source, offset, result));
        }
        Cmd::Home(step) => {
            let (next, result) = home.load(step, client);
            emit(describe(home, next));
            match result {
                Err(Error::SignedOut) => return Err(Error::SignedOut),
                Err(Error::MissingPermission) => emit(Event::PermissionWanted),
                // The page is still useful without this part.
                Err(e) => log::warn!("home step {step}: {e}"),
                Ok(()) => log::debug!("home step {step} done"),
            }
        }
        Cmd::PlayMix(id, device) => {
            let uris: Vec<_> = home.songs(&id, client)?.iter().map(|t| t.uri.to_string()).collect();
            if !uris.is_empty() {
                play_songs(client, uris, device.as_deref())?;
                report(client, emit)?;
            }
        }
        _ => debug_assert!(false, "a command on the wrong thread"),
    }
    Ok(())
}

/// Commands around playback. They must not wait for pages.
fn control(cmd: Cmd, client: &mut Client, emit: &Emit) -> Result<()> {
    match cmd {
        Cmd::Control(control, device) => {
            log::info!(
                "control: {control:?} on {}",
                device.as_deref().unwrap_or("the active device")
            );
            match control {
                Control::PlayTracks(uris) => play_songs(client, uris, device.as_deref())?,
                control => client.control(&control, device.as_deref())?,
            }
            report(client, emit)?;
        }
        Cmd::PlayLiked(wanted) => {
            play_liked(client, wanted, LAG)?;
            emit(Event::Playback(client.playback()?));
        }
        Cmd::Jump(uri, index) => {
            // The queue may have moved on since it was shown.
            let queue = client.queue()?;
            let found = queue.iter().enumerate().filter(|(_, track)| *track.uri == *uri);
            if let Some((at, _)) = found.min_by_key(|(i, _)| i.abs_diff(index)) {
                for _ in 0..=at {
                    client.control(&Control::Next, None)?;
                }
                report(client, emit)?;
            } else {
                emit(Event::Queue(queue));
            }
        }
        Cmd::Poll => emit(Event::Playback(client.playback()?)),
        Cmd::Queue => emit(Event::Queue(client.queue()?)),
        Cmd::Enqueue(uri, device) => {
            client.enqueue(&uri, device.as_deref())?;
            emit(Event::Queue(client.queue()?));
        }
        Cmd::IsLiked(uri) => match client.is_liked(&uri) {
            Ok(liked) => emit(Event::Liked(uri, liked)),
            Err(Error::SignedOut) => return Err(Error::SignedOut),
            Err(e) => log::warn!("liked state: {e}"),
        },
        Cmd::SetLiked(uri, liked) => {
            client.set_liked(&uri, liked)?;
            emit(Event::Liked(uri, liked));
        }
        Cmd::Token => emit(match client.playback_token()? {
            Some(token) => Event::Token(token),
            None => Event::Engine(crate::engine::State::NeedsPermission),
        }),
        Cmd::Devices => emit(Event::Devices(client.devices()?)),
        _ => debug_assert!(false, "a command on the wrong thread"),
    }
    Ok(())
}

/// Tells the UI what is playing after a command.
fn report(client: &mut Client, emit: &Emit) -> Result<()> {
    std::thread::sleep(LAG);
    let playback = client.playback()?;
    if let Some(device) = playback.as_ref().and_then(|p| p.device.as_ref()) {
        log::info!(
            "now on {:?}, active: {}, volume: {:?}",
            device.name,
            device.is_active,
            device.volume_percent
        );
    }
    emit(Event::Playback(playback));
    Ok(())
}

fn play_songs(client: &mut Client, mut uris: Vec<String>, device: Option<&str>) -> Result<()> {
    uris.truncate(SONGS);
    match client.control(&Control::PlayTracks(uris.clone()), device) {
        Err(Error::Api { status: 400 | 413, .. }) if uris.len() > FEW_SONGS => {
            uris.truncate(FEW_SONGS);
            client.control(&Control::PlayTracks(uris), device)
        }
        result => result,
    }
}

/// Loads the page of liked songs at `next`. Returns whether there are more.
fn more_liked(client: &mut Client, songs: &mut Vec<String>, next: &mut usize) -> Result<bool> {
    let page = client.tracks(&Source::Liked, *next)?;
    *next += page.received;
    songs.extend(page.tracks.iter().map(|t| t.uri.to_string()));
    Ok(page.received > 0 && *next < page.total)
}

/// Plays the liked songs as one list, so that they neither end early nor shuffle only in part.
/// Spotify's documentation does not mention the address of that list. If it does not work, the
/// songs are sent one by one.
fn play_liked(client: &mut Client, wanted: PlayLiked, lag: Duration) -> Result<()> {
    let PlayLiked { mut user, mut songs, mut next, device } = wanted;
    let device = device.as_deref();
    if songs.is_empty() {
        next = 0;
        more_liked(client, &mut songs, &mut next)?;
    }
    let Some(first) = songs.first().cloned() else { return Ok(()) };
    if user.is_empty() {
        user = client.user()?.id;
    }
    let list = Control::PlayContext {
        context: format!("spotify:user:{user}:collection"),
        track: first.clone(),
    };
    match client.control(&list, device) {
        Ok(()) => {
            for _ in 0..5 {
                std::thread::sleep(lag);
                let now = client.playback()?.filter(|p| p.is_playing).and_then(|p| p.track);
                if now.is_some_and(|t| *t.uri == *first) {
                    return Ok(());
                }
            }
            log::warn!("the liked songs did not start as a list");
        }
        Err(Error::Api { status, message }) => {
            log::warn!("the liked songs cannot play as a list ({status}): {message}");
        }
        Err(e) => return Err(e),
    }
    while songs.len() < SONGS && more_liked(client, &mut songs, &mut next)? {}
    play_songs(client, songs, device)?;
    std::thread::sleep(lag);
    Ok(())
}

/// A page of songs, from Spotify or from a mix.
fn songs(
    source: &Source,
    offset: usize,
    client: &mut Client,
    home: &mut Home,
) -> Result<TrackPage> {
    let Source::Mix(id) = source else { return client.tracks(source, offset) };
    let tracks = home.songs(id, client)?;
    Ok(TrackPage { received: tracks.len(), total: tracks.len(), tracks, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::tests::{TOKEN, serve as answer};

    const PLAYING: &str = r#"{"is_playing":true,"item":{"uri":"spotify:track:7","name":"A"}}"#;

    /// Without the spaces of the JSON body.
    fn dense(request: &str) -> String {
        request.split_whitespace().collect()
    }

    fn from_seven() -> PlayLiked {
        let songs = vec!["spotify:track:7".into(), "spotify:track:8".into()];
        PlayLiked { user: "me".into(), songs, next: 50, device: None }
    }

    #[test]
    fn liked_songs_play_as_one_list() {
        let (mut client, h) =
            answer(vec![("200 OK", TOKEN), ("204 No Content", ""), ("200 OK", PLAYING)]);
        play_liked(&mut client, from_seven(), Duration::ZERO).unwrap();
        let seen = h.join().unwrap();
        assert!(dense(&seen[1]).contains(r#""context_uri":"spotify:user:me:collection""#));
        assert!(seen[1].contains("spotify:track:7"));
    }

    #[test]
    fn liked_songs_are_sent_one_by_one_when_the_list_is_refused() {
        let (mut client, h) = answer(vec![
            ("200 OK", TOKEN),
            ("400 Bad Request", r#"{"error":{"status":400,"message":"Unsupported context"}}"#),
            ("200 OK", r#"{"total":51,"items":[{"track":{"uri":"spotify:track:9","name":"C"}}]}"#),
            ("204 No Content", ""),
        ]);
        play_liked(&mut client, from_seven(), Duration::ZERO).unwrap();
        let seen = h.join().unwrap();
        assert!(seen[2].starts_with("get /me/tracks?limit=50&offset=50 "));
        assert!(
            dense(&seen[3]).contains(r#"["spotify:track:7","spotify:track:8","spotify:track:9"]"#)
        );
    }

    #[test]
    fn a_jump_finds_the_song_after_the_queue_moved() {
        let queue = r#"{"queue":[{"uri":"a","name":"A"},{"uri":"b","name":"B"}]}"#;
        let (mut client, h) = answer(vec![
            ("200 OK", TOKEN),
            ("200 OK", queue),
            ("204 No Content", ""),
            ("204 No Content", ""),
            ("204 No Content", ""),
        ]);
        let emit: Emit = Arc::new(|_| {});
        control(Cmd::Jump("b".into(), 2), &mut client, &emit).unwrap();
        let seen = h.join().unwrap();
        assert!(seen[2..4].iter().all(|r| r.starts_with("post /me/player/next ")));
        assert!(seen[4].starts_with("get /me/player "));
    }

    #[test]
    fn a_slow_page_does_not_hold_back_playback() {
        let quick = [Cmd::Control(Control::Pause, None), Cmd::Poll, Cmd::Token];
        assert!(quick.iter().all(Cmd::is_quick));
        assert!(!Cmd::Tracks(Source::Liked, 0).is_quick());
    }

    #[test]
    fn only_the_current_session_can_sign_out() {
        let refused = || answer(vec![("400 Bad Request", "{}")]).0;
        let events = Arc::new(Mutex::new(0));
        let count = events.clone();
        let emit: Emit = Arc::new(move |_| *count.lock().unwrap() += 1);
        let slot: Slot = Arc::new(Mutex::new(Some(refused())));
        // Another sign-in replaces the connection while a request is under way.
        serve(&slot, &emit, |client| {
            *lock(&slot) = Some(refused());
            client.devices().map(drop)
        });
        assert!(lock(&slot).is_some() && *events.lock().unwrap() == 0);
        serve(&slot, &emit, |client| client.devices().map(drop));
        assert!(lock(&slot).is_none());
        assert_eq!(*events.lock().unwrap(), 2, "signed out, and why");
    }
}
