//! What the home page shows. Spotify does not give personal apps its own mixes, so Rustify builds
//! some from the user's top songs, top artists and recent songs. Everything is loaded in small
//! steps, and mixes that need further requests make them only when opened.
use crate::{
    api::{Client, PAGE},
    error::Result,
    i18n::tr,
    model::{Card, Kind, Section, Style, Track, User},
};
use std::collections::HashMap;

/// Requests that fill the home page, one per step so that opening a page fits in between. The last
/// step continues with further ones until all saved albums are known.
pub const STEPS: usize = 6;
const MIXES: usize = 6;
const MIX_SONGS: usize = 30;
/// A mix with fewer songs than this would repeat too soon.
const MIX_MINIMUM: usize = 8;
const SHELF: usize = 12;
const PICKS: usize = 8;

#[derive(Clone, Copy, PartialEq)]
pub enum Period {
    Weeks,
    Months,
    Year,
}

/// A recently played song and the address of the list it was played from.
pub struct Recent {
    pub track: Track,
    pub context: Option<String>,
}

enum Mix {
    Songs(Vec<Track>),
    /// Songs by these artists (ID and name), looked up when the mix is opened.
    Artists(Vec<(String, String)>),
    /// The top songs of a period, loaded when the mix is opened.
    Top(Period),
}

#[derive(Default)]
pub struct Home {
    pub user: User,
    playlists: Vec<Card>,
    recent: Vec<Recent>,
    weeks: Vec<Track>,
    months: Vec<Track>,
    artists: Vec<Card>,
    albums: Vec<Card>,
    mixes: HashMap<String, Mix>,
    /// Number of steps done, whether or not they succeeded.
    done: usize,
}

impl Home {
    pub fn new(playlists: Vec<Card>) -> Self {
        Self { playlists, ..Self::default() }
    }

    /// Makes one request. Returns the step to continue with.
    pub fn load(&mut self, step: usize, client: &mut Client) -> (Option<usize>, Result<()>) {
        let result = self.request(step, client);
        let more = step + 1 < STEPS || matches!(result, Ok(true));
        let next = (step == self.done && more).then_some(step + 1);
        self.done = self.done.max(step + 1);
        if step == 4 {
            self.mix();
        }
        (next, result.map(drop))
    }

    /// Returns whether there are more saved albums.
    fn request(&mut self, step: usize, client: &mut Client) -> Result<bool> {
        match step {
            0 => self.recent = client.recent()?,
            1 => self.user = client.user()?,
            2 => self.weeks = client.top_songs(Period::Weeks)?,
            3 => self.months = client.top_songs(Period::Months)?,
            4 => self.artists = client.top_artists()?,
            _ => {
                let page = step + 1 - STEPS;
                let (albums, more) = client.saved_albums(page * PAGE)?;
                if page == 0 {
                    self.albums.clear();
                }
                self.albums.extend(albums);
                return Ok(more);
            }
        }
        Ok(false)
    }

    /// The songs of a mix, if they are already known.
    pub fn known(&self, id: &str) -> Option<&[Track]> {
        match self.mixes.get(id)? {
            Mix::Songs(songs) => Some(songs),
            _ => None,
        }
    }

    pub fn songs(&mut self, id: &str, client: &mut Client) -> Result<Vec<Track>> {
        let songs = match self.mixes.get(id) {
            None => return Ok(Vec::new()),
            Some(Mix::Songs(songs)) => return Ok(songs.clone()),
            Some(Mix::Top(period)) => client.top_songs(*period)?,
            Some(Mix::Artists(artists)) => {
                let mut each = Vec::new();
                for (id, name) in artists {
                    each.push(client.songs_by(id, name)?);
                }
                alternate(each)
            }
        };
        self.mixes.insert(id.into(), Mix::Songs(songs.clone()));
        Ok(songs)
    }

    fn mix(&mut self) {
        self.mixes.clear();
        let recent = self.recent.iter().map(|r| &r.track);
        let pool = distinct(alternate_refs(&self.weeks, &self.months).chain(recent));
        for (i, songs) in split(pool, &self.artists).into_iter().enumerate() {
            self.mixes.insert(format!("own{i}"), Mix::Songs(songs));
        }
        for (id, songs) in [("weeks", &self.weeks), ("months", &self.months)] {
            if songs.len() >= MIX_MINIMUM {
                self.mixes.insert(id.into(), Mix::Songs(songs.clone()));
            }
        }
        if self.months.len() >= MIX_MINIMUM {
            self.mixes.insert("year".into(), Mix::Top(Period::Year));
        }
        for i in 0..4.min(self.artists.len()) {
            let group = self.artists.iter().skip(i).step_by(4).take(3);
            let group = group.map(|a| (a.id.clone(), a.title.clone())).collect();
            self.mixes.insert(format!("artist{i}"), Mix::Artists(group));
        }
    }

    fn mix_card(&self, id: &str, title: String) -> Option<Card> {
        let (detail, cover) = match self.mixes.get(id)? {
            Mix::Songs(songs) => (credits(songs), songs.first()?.cover.to_string()),
            Mix::Top(_) => (credits(&self.months), self.months.get(1)?.cover.to_string()),
            Mix::Artists(group) => {
                let names: Vec<_> = group.iter().map(|(_, name)| name.as_str()).collect();
                let picture = self.artists.iter().find(|a| a.id == group[0].0)?.cover.clone();
                (names.join(", "), picture)
            }
        };
        Some(Card { kind: Kind::Mix, id: id.into(), uri: String::new(), title, detail, cover })
    }

    /// The lists the user played from last, then their library.
    fn picks(&self) -> Vec<Card> {
        let played = self.recent.iter().filter_map(|r| {
            let context = r.context.as_deref()?;
            if context == album_card(&r.track).uri {
                Some(album_card(&r.track))
            } else if context.ends_with(":collection") {
                Some(Card::liked())
            } else {
                self.playlists.iter().find(|p| p.uri == context).cloned()
            }
        });
        let library = std::iter::once(Card::liked()).chain(self.playlists.iter().cloned());
        unique(played.chain(library).chain(self.albums.iter().cloned()), PICKS)
    }

    pub fn sections(&self) -> Vec<Section> {
        let welcome = if self.user.name.is_empty() { "Welcome back" } else { "Welcome back, {}" };
        let made = if self.user.name.is_empty() { "Made for you" } else { "Made for {}" };
        let own = (0..MIXES)
            .filter_map(|i| self.mix_card(&format!("own{i}"), format!("{} {}", tr("Mix"), i + 1)));
        let periods =
            [("weeks", "Last 4 weeks"), ("months", "Last 6 months"), ("year", "Last year")];
        let periods =
            periods.into_iter().filter_map(|(id, title)| self.mix_card(id, tr(title).into()));
        let by_artist = (0..4).filter_map(|i| {
            let title = tr("{} Mix").replace("{}", &self.artists.get(i)?.title);
            self.mix_card(&format!("artist{i}"), title)
        });
        let recent = self.recent.iter().map(|r| album_card(&r.track));
        [
            (welcome, Style::Tiles, self.picks()),
            (made, Style::Shelf, own.collect()),
            ("Your top mixes", Style::Shelf, periods.chain(by_artist).collect()),
            ("Recents", Style::Shelf, unique(recent, SHELF)),
            ("Your top artists", Style::Shelf, unique(self.artists.iter().cloned(), SHELF)),
            ("Your playlists", Style::Shelf, unique(self.playlists.iter().cloned(), 2 * SHELF)),
            ("Your albums", Style::Shelf, unique(self.albums.iter().cloned(), SHELF)),
        ]
        .into_iter()
        .filter(|(_, _, cards)| !cards.is_empty())
        .map(|(title, style, cards)| Section { title, style, cards })
        .collect()
    }

    pub fn library(&self) -> Vec<Card> {
        let liked = std::iter::once(Card::liked());
        liked.chain(self.playlists.iter().cloned()).chain(self.albums.iter().cloned()).collect()
    }

    /// Invented data for the demo and the tests.
    pub fn demo(tracks: impl Fn(usize) -> Track, cards: impl Fn(Kind, usize) -> Vec<Card>) -> Self {
        let some = |range: std::ops::Range<usize>| range.map(&tracks).collect::<Vec<_>>();
        let recent = some(0..40).into_iter().map(|track| Recent { track, context: None });
        let mut home = Self {
            user: User { name: "Demo".into(), ..User::default() },
            playlists: cards(Kind::Playlist, 40),
            recent: recent.collect(),
            weeks: some(0..50),
            months: some(35..85),
            artists: cards(Kind::Artist, 20),
            albums: cards(Kind::Album, 5),
            done: STEPS,
            ..Self::default()
        };
        home.mix();
        home
    }
}

fn album_card(track: &Track) -> Card {
    Card {
        kind: Kind::Album,
        id: track.album_id.to_string(),
        uri: format!("spotify:album:{}", track.album_id),
        title: track.album.to_string(),
        detail: track.artists.to_string(),
        cover: track.cover.to_string(),
    }
}

fn unique(cards: impl Iterator<Item = Card>, most: usize) -> Vec<Card> {
    let mut kept: Vec<Card> = Vec::new();
    for card in cards {
        if kept.len() == most {
            break;
        }
        if kept.iter().all(|k| (k.kind, &k.id) != (card.kind, &card.id)) {
            kept.push(card);
        }
    }
    kept
}

/// The first three artists of a mix.
fn credits(songs: &[Track]) -> String {
    let mut names: Vec<&str> = Vec::new();
    for song in songs {
        let name = song.artists.split(", ").next().unwrap_or_default();
        if names.len() < 3 && !names.contains(&name) {
            names.push(name);
        }
    }
    names.join(", ")
}

fn alternate_refs<'a>(a: &'a [Track], b: &'a [Track]) -> impl Iterator<Item = &'a Track> {
    (0..a.len().max(b.len())).flat_map(move |i| a.get(i).into_iter().chain(b.get(i)))
}

/// Takes one song of each list in turn.
fn alternate(lists: Vec<Vec<Track>>) -> Vec<Track> {
    let longest = lists.iter().map(Vec::len).max().unwrap_or(0);
    let turns = (0..longest).flat_map(|i| lists.iter().filter_map(move |list| list.get(i)));
    distinct(turns)
}

/// Drops repeated songs, also when the same song comes from another release.
fn distinct<'a>(songs: impl Iterator<Item = &'a Track>) -> Vec<Track> {
    let mut seen = std::collections::HashSet::new();
    songs.filter(|s| seen.insert((s.title.to_lowercase(), &s.artist_id))).cloned().collect()
}

/// Deals the pool into mixes. Every song is used once, so no two mixes are alike. Each mix starts
/// from one top artist and is filled with the best remaining songs.
fn split(pool: Vec<Track>, artists: &[Card]) -> Vec<Vec<Track>> {
    let count = (pool.len() / MIX_MINIMUM).min(MIXES);
    let mut mixes: Vec<Vec<Track>> = vec![Vec::new(); count];
    if count == 0 {
        return mixes;
    }
    let anchors: Vec<&str> = artists
        .iter()
        .map(|a| a.id.as_str())
        .filter(|id| pool.iter().any(|t| &*t.artist_id == *id))
        .take(count)
        .collect();
    let mut rest = Vec::new();
    for song in pool {
        let home = anchors.iter().position(|id| **id == *song.artist_id);
        match home {
            Some(i) if mixes[i].len() < 5 => mixes[i].push(song),
            _ => rest.push(song),
        }
    }
    let own: Vec<usize> = mixes.iter().map(Vec::len).collect();
    for song in rest {
        let smallest = mixes.iter_mut().min_by_key(|m| m.len()).expect("there is a mix");
        if smallest.len() < MIX_SONGS {
            smallest.push(song);
        }
    }
    // Spread the anchor's songs over the mix, keeping one of them first.
    for (mix, own) in mixes.iter_mut().zip(own) {
        let others = mix.split_off(own);
        let mut others = others.into_iter();
        let anchor = std::mem::take(mix);
        for song in anchor {
            mix.push(song);
            mix.extend(others.by_ref().take(3));
        }
        mix.extend(others);
    }
    mixes.retain(|m| m.len() >= MIX_MINIMUM);
    mixes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(i: usize, artist: usize) -> Track {
        Track {
            uri: format!("u{i}").into(),
            title: format!("t{i}").into(),
            artists: format!("a{artist}").into(),
            album: "".into(),
            artist_id: format!("{artist}").into(),
            album_id: "".into(),
            cover: "".into(),
            duration_ms: 0,
        }
    }

    fn artist(i: usize) -> Card {
        Card { kind: Kind::Artist, id: format!("{i}"), title: format!("a{i}"), ..Card::liked() }
    }

    #[test]
    fn mixes_share_no_song_and_start_with_their_artist() {
        let pool: Vec<_> = (0..100).map(|i| song(i, i % 25)).collect();
        let mixes = split(pool, &(0..10).map(artist).collect::<Vec<_>>());
        assert_eq!(mixes.len(), MIXES);
        let mut all: Vec<_> = mixes.iter().flatten().map(|t| t.uri.clone()).collect();
        assert_eq!(all.len(), 100);
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 100);
        for (i, mix) in mixes.iter().enumerate() {
            assert_eq!(*mix[0].artist_id, *i.to_string());
            assert!((MIX_MINIMUM..=MIX_SONGS).contains(&mix.len()));
        }
    }

    #[test]
    fn little_listening_gives_few_or_no_mixes() {
        assert!(split((0..5).map(|i| song(i, i)).collect(), &[]).is_empty());
        assert_eq!(split((0..20).map(|i| song(i, i)).collect(), &[]).len(), 2);
        let sections = Home::default().sections();
        assert_eq!(sections.len(), 1, "only the liked songs are left");
    }

    #[test]
    fn the_same_song_from_two_releases_counts_once() {
        let mut twin = song(1, 1);
        twin.uri = "other".into();
        twin.title = "T1".into();
        assert_eq!(distinct([song(1, 1), twin, song(2, 1)].iter()).len(), 2);
    }
}
