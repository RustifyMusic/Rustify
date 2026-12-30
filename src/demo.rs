//! `--demo`: invented data without an account, for UI work and memory measurements.
use crate::{
    api::{Control, PAGE, Source, TrackPage},
    model::*,
    worker::{Cmd, Emit, Event},
};
use crate::{home::Home, worker};
use std::{collections::HashSet, sync::mpsc::Receiver};

const TOTAL: usize = 5000;

fn track(i: usize) -> Track {
    Track {
        uri: format!("demo:track:{i}").into(),
        title: format!("Örnek Şarkı {}", i + 1).into(),
        artists: format!("Sanatçı {}", i % 120 + 1).into(),
        album: format!("Albüm {}", i % 30 + 1).into(),
        artist_id: format!("{}", i % 120 + 1).into(),
        album_id: format!("{}", i % 30 + 1).into(),
        cover: format!("demo:{}", i % 30 + 1).into(),
        duration_ms: 150_000 + (i as u32 * 7_919) % 150_000,
    }
}

fn card(kind: Kind, i: usize) -> Card {
    let (title, detail) = match kind {
        Kind::Artist => (format!("Sanatçı {i}"), String::new()),
        Kind::Album => (format!("Albüm {i}"), format!("20{:02} • Sanatçı {i}", i % 26)),
        _ => (format!("Çalma Listesi {i}"), "Demo".into()),
    };
    let (id, cover) = (i.to_string(), format!("demo:{}", i * 7));
    Card { kind, uri: format!("demo:{kind:?}:{i}"), id, title, detail, cover }
}

fn cards(kind: Kind, count: usize) -> Vec<Card> {
    (1..=count).map(|i| card(kind, i)).collect()
}

fn page(source: &Source, offset: usize) -> TrackPage {
    let total = match source {
        Source::Album { .. } => 12,
        Source::Artist { .. } => 10,
        _ => TOTAL,
    };
    let size = if source.endless() { PAGE } else { 10 };
    let tracks: Vec<_> = (offset..(offset + size).min(total)).map(track).collect();
    let number = |id: &str| id.parse().unwrap_or(1);
    let (about, sections) = match source {
        Source::Album { id, .. } => (Some(card(Kind::Album, number(id))), vec![]),
        Source::Artist { id } => (
            Some(card(Kind::Artist, number(id))),
            vec![Section {
                style: Style::Grid,
                title: "Albums and singles",
                cards: cards(Kind::Album, 9),
            }],
        ),
        Source::Search(_) => (
            None,
            vec![
                Section { style: Style::Grid, title: "Artists", cards: cards(Kind::Artist, 6) },
                Section { style: Style::Grid, title: "Albums", cards: cards(Kind::Album, 6) },
                Section { style: Style::Grid, title: "Playlists", cards: cards(Kind::Playlist, 6) },
            ],
        ),
        _ => (None, vec![]),
    };
    TrackPage { received: tracks.len(), total, tracks, about, sections }
}

pub fn run(commands: Receiver<Cmd>, emit: Emit) {
    let device = |volume| Device {
        id: Some("demo".into()),
        name: "Demo device".into(),
        is_active: true,
        volume_percent: Some(volume),
    };
    let mut state = Playback {
        is_playing: false,
        shuffle: false,
        repeat: "off".into(),
        progress_ms: 42_000,
        track: Some(track(0)),
        device: Some(device(60)),
    };
    let mut liked = HashSet::new();
    let home = Home::demo(track, cards);
    for cmd in commands {
        match cmd {
            Cmd::Restore(_) | Cmd::SignIn(..) => {
                emit(Event::SignedIn);
                emit(worker::describe(&home, None));
            }
            Cmd::SignOut(_) => emit(Event::SignedOut),
            Cmd::Tracks(source, offset) => {
                let page = match &source {
                    Source::Mix(id) => {
                        let tracks = home.known(id).unwrap_or_default().to_vec();
                        let count = tracks.len();
                        TrackPage { received: count, total: count, tracks, ..Default::default() }
                    }
                    _ => page(&source, offset),
                };
                emit(Event::Tracks(source, offset, Ok(page)));
                continue;
            }
            Cmd::Home(_) => continue,
            Cmd::HomeAgain => {
                emit(worker::describe(&home, None));
                continue;
            }
            Cmd::PlayMix(..) => {
                state.track = Some(track(0));
                state.progress_ms = 0;
                state.is_playing = true;
            }
            Cmd::PlayLiked(wanted) => {
                state.track = Some(track(wanted.songs.first().map_or(0, |u| index(u))));
                state.progress_ms = 0;
                state.is_playing = true;
            }
            Cmd::Jump(uri, _) => {
                state.track = Some(track(index(&uri)));
                state.progress_ms = 0;
                state.is_playing = true;
            }
            Cmd::Queue | Cmd::Enqueue(..) => {
                emit(Event::Queue((1..20).map(track).collect()));
                continue;
            }
            Cmd::IsLiked(uri) => {
                let known = liked.contains(&uri);
                emit(Event::Liked(uri, known));
                continue;
            }
            Cmd::SetLiked(uri, on) => {
                if on {
                    liked.insert(uri.clone());
                } else {
                    liked.remove(&uri);
                }
                emit(Event::Liked(uri, on));
                continue;
            }
            Cmd::Devices => emit(Event::Devices(vec![device(60)])),
            Cmd::Poll | Cmd::Token => continue,
            Cmd::Control(control, _) => {
                let current = state.track.as_ref().map_or(0, |t| index(&t.uri));
                let mut play = |i: usize| {
                    state.track = Some(track(i));
                    state.progress_ms = 0;
                    state.is_playing = true;
                };
                match control {
                    Control::Pause => state.is_playing = false,
                    Control::Resume => state.is_playing = true,
                    Control::Next => play((current + 1) % TOTAL),
                    Control::Previous => play(current.saturating_sub(1)),
                    Control::Seek(ms) => state.progress_ms = ms,
                    Control::Volume(v) => state.device = Some(device(v)),
                    Control::Shuffle(on) => state.shuffle = on,
                    Control::Repeat(mode) => state.repeat = mode.into(),
                    Control::Transfer(_) => {}
                    Control::PlayContext { track, .. } => play(index(&track)),
                    Control::PlayList(uri) => play(index(&uri)),
                    Control::PlayTracks(uris) => play(uris.first().map_or(0, |u| index(u))),
                }
            }
        }
        emit(Event::Playback(Some(state.clone())));
    }
}

fn index(uri: &str) -> usize {
    uri.rsplit(':').next().and_then(|n| n.parse().ok()).unwrap_or(0)
}
