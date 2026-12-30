//! JSON shapes from the Web API, and the compact types the UI keeps in memory.
use serde::{Deserialize, Deserializer, de::DeserializeOwned};

/// Spotify sends null for details it does not know, such as the names of removed songs.
fn or_default<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(
    from: D,
) -> Result<T, D::Error> {
    Option::deserialize(from).map(Option::unwrap_or_default)
}

/// Reads a list in which one unusable entry does not spoil the others. It becomes `None`, as do
/// the nulls that Spotify returns for entries that are no longer available.
fn entries<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    from: D,
) -> Result<Vec<Option<T>>, D::Error> {
    let values = Vec::<serde_json::Value>::deserialize(from)?;
    let read = |value| {
        serde_json::from_value(value).unwrap_or_else(|e| {
            log::warn!("skipped an entry: {e}");
            None
        })
    };
    Ok(values.into_iter().map(read).collect())
}

#[derive(Deserialize)]
#[serde(bound = "T: DeserializeOwned")]
pub struct Page<T> {
    #[serde(deserialize_with = "entries")]
    pub items: Vec<Option<T>>,
    #[serde(default)]
    pub total: usize,
    #[serde(default)]
    pub next: Option<String>,
}

/// Playlist entries carry `item` (older responses: `track`); saved tracks carry `track`.
#[derive(Deserialize)]
pub struct Entry {
    item: Option<RawTrack>,
    track: Option<RawTrack>,
}

#[derive(Deserialize)]
pub struct Search {
    pub tracks: Page<RawTrack>,
    pub artists: Option<Page<RawArtist>>,
    pub albums: Option<Page<RawAlbum>>,
    pub playlists: Option<Page<RawPlaylist>>,
}

/// Something with a page of its own, as shown in the library and in grids.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub kind: Kind,
    pub id: String,
    pub uri: String,
    pub title: String,
    pub detail: String,
    pub cover: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Liked,
    /// Built by Rustify; its ID is only known to `home.rs`.
    Mix,
    Playlist,
    Album,
    Artist,
}

impl Card {
    pub fn liked() -> Self {
        Self {
            kind: Kind::Liked,
            id: String::new(),
            uri: String::new(),
            title: crate::i18n::tr("Liked Songs").into(),
            detail: String::new(),
            cover: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Style {
    /// Small tiles in several columns.
    Tiles,
    /// One row that scrolls sideways.
    Shelf,
    /// As many rows as needed.
    Grid,
}

/// A titled row of cards. The title is translated when drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    /// `{}` stands for the user's name.
    pub title: &'static str,
    pub style: Style,
    pub cards: Vec<Card>,
}

#[derive(Deserialize)]
pub struct RawArtist {
    id: String,
    #[serde(default, deserialize_with = "or_default")]
    pub name: String,
    uri: String,
    images: Option<Vec<Image>>,
}

impl From<RawArtist> for Card {
    fn from(a: RawArtist) -> Self {
        Self {
            kind: Kind::Artist,
            id: a.id,
            uri: a.uri,
            title: a.name,
            detail: String::new(),
            cover: cover(a.images, 300),
        }
    }
}

#[derive(Deserialize)]
pub struct RawAlbum {
    id: String,
    #[serde(default, deserialize_with = "or_default")]
    name: String,
    uri: String,
    images: Option<Vec<Image>>,
    #[serde(default, deserialize_with = "or_default")]
    artists: Vec<Named>,
    release_date: Option<String>,
}

impl From<RawAlbum> for Card {
    fn from(a: RawAlbum) -> Self {
        let year: String = a.release_date.unwrap_or_default().chars().take(4).collect();
        let parts = [year, names(&a.artists)];
        let detail: Vec<_> = parts.iter().filter(|p| !p.is_empty()).map(String::as_str).collect();
        Self {
            kind: Kind::Album,
            id: a.id,
            uri: a.uri,
            title: a.name,
            detail: detail.join(" • "),
            cover: cover(a.images, 300),
        }
    }
}

#[derive(Deserialize)]
pub struct FullAlbum {
    #[serde(flatten)]
    pub album: RawAlbum,
    pub tracks: Page<RawTrack>,
}

#[derive(Deserialize)]
pub struct SavedAlbum {
    pub album: RawAlbum,
}

#[derive(Deserialize)]
pub struct Played {
    pub track: RawTrack,
    pub context: Option<Context>,
}

#[derive(Deserialize)]
pub struct Context {
    pub uri: Option<String>,
}

#[derive(Deserialize)]
pub struct Profile {
    display_name: Option<String>,
    uri: Option<String>,
    images: Option<Vec<Image>>,
}

#[derive(Debug, Clone, Default)]
pub struct User {
    /// The name shown to others, or empty.
    pub name: String,
    pub id: String,
    pub photo: String,
}

impl From<Profile> for User {
    fn from(p: Profile) -> Self {
        Self {
            name: p.display_name.unwrap_or_default(),
            id: id(p.uri.as_deref()).into(),
            photo: cover(p.images, 64),
        }
    }
}

#[derive(Deserialize)]
pub struct Queue {
    #[serde(deserialize_with = "entries")]
    pub queue: Vec<Option<RawTrack>>,
}

#[derive(Deserialize)]
pub struct RawTrack {
    uri: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    name: String,
    #[serde(default, deserialize_with = "or_default")]
    duration_ms: u32,
    #[serde(default, deserialize_with = "or_default")]
    artists: Vec<Named>,
    album: Option<Album>,
}

#[derive(Deserialize)]
struct Album {
    #[serde(default, deserialize_with = "or_default")]
    name: String,
    uri: Option<String>,
    images: Option<Vec<Image>>,
}

/// The last part of a Spotify URI.
fn id(uri: Option<&str>) -> Box<str> {
    uri.and_then(|uri| uri.rsplit(':').next()).unwrap_or_default().into()
}

#[derive(Deserialize)]
struct Image {
    #[serde(default, deserialize_with = "or_default")]
    url: String,
    width: Option<u32>,
}

/// The smallest image that still looks sharp, to save memory and traffic.
fn cover(images: Option<Vec<Image>>, wanted: u32) -> String {
    let mut images = images.unwrap_or_default();
    images.sort_by_key(|i| i.width.unwrap_or(u32::MAX));
    let index = images.iter().position(|i| i.width.is_none_or(|w| w >= wanted));
    let index = index.unwrap_or(images.len().saturating_sub(1));
    images.into_iter().nth(index).map(|i| i.url).unwrap_or_default()
}

#[derive(Deserialize)]
struct Named {
    #[serde(default, deserialize_with = "or_default")]
    name: String,
    uri: Option<String>,
}

fn names(artists: &[Named]) -> String {
    artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ")
}

#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub uri: Box<str>,
    pub title: Box<str>,
    pub artists: Box<str>,
    pub album: Box<str>,
    /// IDs of the first artist and the album, or empty.
    pub artist_id: Box<str>,
    pub album_id: Box<str>,
    /// Cover address, or empty.
    pub cover: Box<str>,
    pub duration_ms: u32,
}

impl RawTrack {
    pub fn compact(self) -> Option<Track> {
        let artist_id = id(self.artists.first().and_then(|a| a.uri.as_deref()));
        let album_id = id(self.album.as_ref().and_then(|a| a.uri.as_deref()));
        let (album, images) = self.album.map(|a| (a.name, a.images)).unwrap_or_default();
        Some(Track {
            uri: self.uri?.into(),
            title: self.name.into(),
            artists: names(&self.artists).into(),
            artist_id,
            album_id,
            album: album.into(),
            cover: cover(images, 300).into(),
            duration_ms: self.duration_ms,
        })
    }
}

impl Entry {
    pub fn compact(self) -> Option<Track> {
        self.item.or(self.track)?.compact()
    }
}

#[derive(Deserialize)]
pub struct RawPlaylist {
    id: String,
    #[serde(default, deserialize_with = "or_default")]
    name: String,
    uri: String,
    images: Option<Vec<Image>>,
    owner: Option<Owner>,
}

#[derive(Deserialize)]
struct Owner {
    display_name: Option<String>,
}

impl From<RawPlaylist> for Card {
    fn from(p: RawPlaylist) -> Self {
        Self {
            kind: Kind::Playlist,
            id: p.id,
            uri: p.uri,
            title: p.name,
            detail: p.owner.and_then(|o| o.display_name).unwrap_or_default(),
            cover: cover(p.images, 300),
        }
    }
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct Device {
    pub id: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub name: String,
    #[serde(default)]
    pub is_active: bool,
    pub volume_percent: Option<u8>,
}

#[derive(Deserialize)]
pub struct Devices {
    pub devices: Vec<Device>,
}

#[derive(Deserialize)]
pub struct RawPlayback {
    is_playing: bool,
    progress_ms: Option<u32>,
    #[serde(default)]
    shuffle_state: bool,
    #[serde(default, deserialize_with = "or_default")]
    repeat_state: String,
    item: Option<RawTrack>,
    device: Option<Device>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Playback {
    pub is_playing: bool,
    pub progress_ms: u32,
    pub shuffle: bool,
    pub repeat: String,
    pub track: Option<Track>,
    pub device: Option<Device>,
}

impl From<RawPlayback> for Playback {
    fn from(p: RawPlayback) -> Self {
        Self {
            is_playing: p.is_playing,
            progress_ms: p.progress_ms.unwrap_or(0),
            shuffle: p.shuffle_state,
            repeat: p.repeat_state,
            track: p.item.and_then(RawTrack::compact),
            device: p.device,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_both_entry_names_and_skips_unavailable_items() {
        let json = r#"{"total":4,"next":null,"items":[
            {"item":{"uri":"spotify:track:1","name":"A","duration_ms":1000,
                     "artists":[{"name":"X"},{"name":"Y"}],"album":{"name":"L"}}},
            {"track":{"uri":"spotify:track:2","name":"B"}},
            {"item":null},
            null]}"#;
        let page: Page<Entry> = serde_json::from_str(json).unwrap();
        assert_eq!(page.items.len(), 4);
        let tracks: Vec<_> = page.items.into_iter().flatten().filter_map(Entry::compact).collect();
        assert_eq!(tracks.len(), 2);
        assert_eq!(&*tracks[0].artists, "X, Y");
        assert_eq!(&*tracks[1].title, "B");
    }

    #[test]
    fn missing_details_do_not_spoil_a_page() {
        let json = r#"{"items":[
            {"track":{"uri":"spotify:local:1","name":null,"duration_ms":null,
                      "artists":[{"name":null,"uri":null}],
                      "album":{"name":null,"uri":null,"images":[{"url":null,"width":null}]}}},
            {"track":{"uri":"spotify:track:2","name":"B","artists":null,"album":null}},
            {"track":{"uri":"spotify:track:3","name":["unexpected"]}},
            {"track":{"uri":"spotify:track:4","name":"D"}}]}"#;
        let page: Page<Entry> = serde_json::from_str(json).unwrap();
        assert_eq!(page.items.len(), 4, "paging stays aligned");
        let tracks: Vec<_> = page.items.into_iter().flatten().filter_map(Entry::compact).collect();
        let titles: Vec<_> = tracks.iter().map(|t| &*t.title).collect();
        assert_eq!(titles, ["", "B", "D"]);

        let json = r#"{"items":[{"id":"p","name":null,"uri":"u","images":null,"owner":null},
            {"id":null,"name":"no address","uri":null}]}"#;
        let page: Page<RawPlaylist> = serde_json::from_str(json).unwrap();
        assert_eq!(page.items.into_iter().flatten().count(), 1);
    }

    #[test]
    fn links_and_details_come_from_the_response() {
        let track: RawTrack = serde_json::from_str(
            r#"{"uri":"spotify:track:1","name":"A","artists":[{"name":"X","uri":"spotify:artist:x"}],
                "album":{"name":"L","uri":"spotify:album:l"}}"#,
        )
        .unwrap();
        let track = track.compact().unwrap();
        assert_eq!((&*track.artist_id, &*track.album_id), ("x", "l"));
        let album: RawAlbum = serde_json::from_str(
            r#"{"id":"l","name":"L","uri":"u","images":[],"artists":[{"name":"X"}],
                "release_date":"2009-08-25"}"#,
        )
        .unwrap();
        assert_eq!(Card::from(album).detail, "2009 • X");
    }

    #[test]
    fn picks_the_smallest_sufficient_cover() {
        let images = |json: &str| serde_json::from_str::<Option<Vec<Image>>>(json).unwrap();
        let three = r#"[{"url":"l","width":640},{"url":"m","width":300},{"url":"s","width":64}]"#;
        assert_eq!(cover(images(three), 300), "m");
        assert_eq!(cover(images(three), 9000), "l");
        assert_eq!(cover(images(r#"[{"url":"x","width":null}]"#), 300), "x");
        assert_eq!(cover(images("null"), 300), "");
    }

    #[test]
    fn playback_without_item_or_progress() {
        let raw: RawPlayback =
            serde_json::from_str(r#"{"is_playing":true,"progress_ms":null,"item":null}"#).unwrap();
        let p = Playback::from(raw);
        assert!(p.is_playing && p.track.is_none() && p.progress_ms == 0);
    }
}
