//! One background thread does all network work. It sleeps until the UI asks for something.
use crate::{
    api::{self, Client, Control, Source, TrackPage},
    auth::Session,
    error::{Error, Result},
    home::Home,
    model::*,
};
use std::{
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    time::Duration,
};

pub enum Cmd {
    /// Use the stored authorisation, if there is one.
    Restore(String),
    SignIn(String),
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
    /// Play a list that has no address of its own, on the given device or the active one.
    PlaySource(Source, Option<String>),
    Queue,
    /// Add a song to the queue of the given device, or of the active one.
    Enqueue(String, Option<String>),
    IsLiked(String),
    SetLiked(String, bool),
}

pub enum Event {
    SignedIn,
    SignedOut,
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

/// `wake` is called after every event so that the UI can repaint.
pub fn spawn(
    wake: impl Fn() + Send + Sync + 'static,
    demo: bool,
) -> (Sender<Cmd>, Receiver<Event>, Emit) {
    let (cmd_tx, cmd_rx) = channel();
    let (event_tx, event_rx) = channel();
    let emit: Emit = Arc::new(move |event| {
        let _ = event_tx.send(event);
        wake();
    });
    let shared = emit.clone();
    std::thread::Builder::new()
        .name("network".into())
        .spawn(move || if demo { crate::demo::run(cmd_rx, emit) } else { run(cmd_rx, emit) })
        .expect("the network thread can start");
    (cmd_tx, event_rx, shared)
}

fn run(commands: Receiver<Cmd>, emit: Emit) {
    let agent = api::agent();
    let mut client: Option<Client> = None;
    let mut home = Home::default();
    for cmd in commands {
        if let Err(e) = handle(cmd, &agent, &mut client, &mut home, &emit) {
            log::warn!("{e}");
            if e == Error::MissingPermission {
                emit(Event::PermissionWanted);
            }
            if e == Error::SignedOut {
                client = None;
                emit(Event::SignedOut);
            }
            emit(Event::Failed(e));
        }
    }
}

fn handle(
    cmd: Cmd,
    agent: &ureq::Agent,
    client: &mut Option<Client>,
    home: &mut Home,
    emit: &Emit,
) -> Result<()> {
    match cmd {
        Cmd::Restore(id) => match Session::restore(&id)? {
            Some(session) => return start(client, Client::new(agent.clone(), session), home, emit),
            None => emit(Event::SignedOut),
        },
        Cmd::SignIn(id) => {
            let session = Session::sign_in(agent, &id)?;
            return start(client, Client::new(agent.clone(), session), home, emit);
        }
        Cmd::SignOut(id) => {
            *client = None;
            *home = Home::default();
            emit(Event::SignedOut);
            Session::forget(&id)?;
        }
        Cmd::Tracks(source, offset) => {
            let result = songs(&source, offset, connected(client)?, home);
            if matches!(result, Err(Error::SignedOut)) {
                return result.map(drop);
            }
            emit(Event::Tracks(source, offset, result));
        }
        Cmd::Control(control, device) => {
            let client = connected(client)?;
            log::info!(
                "control: {control:?} on {}",
                device.as_deref().unwrap_or("the active device")
            );
            client.control(&control, device.as_deref())?;
            // The player state lags slightly behind a command.
            std::thread::sleep(Duration::from_millis(300));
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
        }
        Cmd::Poll => emit(Event::Playback(connected(client)?.playback()?)),
        Cmd::Home(step) => {
            let (next, result) = home.load(step, connected(client)?);
            emit(describe(home, next));
            match result {
                Err(Error::SignedOut) => return Err(Error::SignedOut),
                Err(Error::MissingPermission) => emit(Event::PermissionWanted),
                // The page is still useful without this part.
                Err(e) => log::warn!("home step {step}: {e}"),
                Ok(()) => log::debug!("home step {step} done"),
            }
        }
        Cmd::HomeAgain => emit(describe(home, None)),
        Cmd::PlaySource(source, device) => {
            let client = connected(client)?;
            let songs = songs(&source, 0, client, home)?.tracks;
            let uris: Vec<_> = songs.iter().take(50).map(|t| t.uri.to_string()).collect();
            if !uris.is_empty() {
                client.control(&Control::PlayTracks(uris), device.as_deref())?;
                std::thread::sleep(Duration::from_millis(300));
                emit(Event::Playback(client.playback()?));
            }
        }
        Cmd::Queue => emit(Event::Queue(connected(client)?.queue()?)),
        Cmd::Enqueue(uri, device) => {
            let client = connected(client)?;
            client.enqueue(&uri, device.as_deref())?;
            emit(Event::Queue(client.queue()?));
        }
        Cmd::IsLiked(uri) => match connected(client)?.is_liked(&uri) {
            Ok(liked) => emit(Event::Liked(uri, liked)),
            Err(Error::SignedOut) => return Err(Error::SignedOut),
            Err(e) => log::warn!("liked state: {e}"),
        },
        Cmd::SetLiked(uri, liked) => {
            connected(client)?.set_liked(&uri, liked)?;
            emit(Event::Liked(uri, liked));
        }
        Cmd::Token => emit(match connected(client)?.playback_token()? {
            Some(token) => Event::Token(token),
            None => Event::Engine(crate::engine::State::NeedsPermission),
        }),
        Cmd::Devices => emit(Event::Devices(connected(client)?.devices()?)),
    }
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

fn start(slot: &mut Option<Client>, new: Client, home: &mut Home, emit: &Emit) -> Result<()> {
    let client = slot.insert(new);
    log::debug!("loading playlists");
    let playlists = client.playlists()?;
    log::debug!("playlists loaded");
    emit(Event::SignedIn);
    *home = Home::new(playlists);
    emit(describe(home, Some(0)));
    emit(Event::Playback(client.playback()?));
    Ok(())
}

fn connected(client: &mut Option<Client>) -> Result<&mut Client> {
    client.as_mut().ok_or(Error::SignedOut)
}
