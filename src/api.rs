//! The few Web API calls the client needs. Blocking: it runs on the worker thread.
use crate::{
    auth::Session,
    error::{Error, Result},
    home::{Period, Recent},
    model::*,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};
use ureq::{Agent, Body, http::Response};

pub const PAGE: usize = 50;
/// The largest page the Web API allows for searches and artists' albums.
const SMALL_PAGE: usize = 10;

#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    Liked,
    Playlist { id: String, uri: String },
    Album { id: String, uri: String },
    Artist { id: String },
    Mix(String),
    Search(String),
}

impl Source {
    /// Whether scrolling loads more songs. The others show further sections below them.
    pub fn endless(&self) -> bool {
        !matches!(self, Self::Artist { .. } | Self::Search(_))
    }
}

#[derive(Default)]
pub struct TrackPage {
    pub tracks: Vec<Track>,
    /// Entries received, including unavailable ones, so that paging stays aligned.
    pub received: usize,
    pub total: usize,
    /// Title, detail and cover, when the page knows better than the link that led to it.
    pub about: Option<Card>,
    pub sections: Vec<Section>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Control {
    Pause,
    Resume,
    Next,
    Previous,
    Seek(u32),
    Volume(u8),
    Shuffle(bool),
    /// "off", "context" or "track".
    Repeat(&'static str),
    /// Move playback to another device.
    Transfer(String),
    /// Play a track inside its playlist.
    PlayContext {
        context: String,
        track: String,
    },
    /// Play a playlist, album or artist from the start.
    PlayList(String),
    PlayTracks(Vec<String>),
}

enum Method {
    Get,
    Put(Option<Value>),
    Post,
    Delete,
}

pub fn agent() -> Agent {
    Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .build()
        .into()
}

/// Copies share one session, so that they never renew the same token twice.
#[derive(Clone)]
pub struct Client {
    agent: Agent,
    base: String,
    session: Arc<Mutex<Session>>,
}

impl Client {
    pub fn new(agent: Agent, session: Session) -> Self {
        Self {
            agent,
            base: "https://api.spotify.com/v1".into(),
            session: Arc::new(Mutex::new(session)),
        }
    }

    pub fn shares_session(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.session, &other.session)
    }

    fn session(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A token for the player, or `None` if the user has to sign in again to allow playback.
    pub fn playback_token(&mut self) -> Result<Option<String>> {
        let mut session = self.session();
        let token = session.access_token(&self.agent)?.to_owned();
        Ok(session.covers_playback().then_some(token))
    }

    pub fn playlists(&mut self) -> Result<Vec<Card>> {
        let mut all = Vec::new();
        let mut offset = 0;
        loop {
            let page: Page<RawPlaylist> = self.get("/me/playlists", &paging(PAGE, offset))?;
            offset += page.items.len();
            let done = page.next.is_none() || page.items.is_empty();
            all.extend(page.items.into_iter().flatten().map(Card::from));
            if done {
                return Ok(all);
            }
        }
    }

    pub fn tracks(&mut self, source: &Source, offset: usize) -> Result<TrackPage> {
        let page = match source {
            Source::Liked => self.get("/me/tracks", &paging(PAGE, offset))?,
            Source::Playlist { id, .. } => {
                self.get(&format!("/playlists/{id}/items"), &paging(PAGE, offset))?
            }
            Source::Album { id, .. } => return self.album(id, offset),
            Source::Artist { id } => return self.artist(id),
            Source::Search(query) => return self.search(query, offset),
            // Mixes exist only in `home.rs`.
            Source::Mix(_) => return Ok(TrackPage::default()),
        };
        Ok(compact(page, Entry::compact))
    }

    fn album(&mut self, id: &str, offset: usize) -> Result<TrackPage> {
        if offset > 0 {
            let page = self.get(&format!("/albums/{id}/tracks"), &paging(PAGE, offset))?;
            return Ok(compact(page, RawTrack::compact));
        }
        let full: FullAlbum = self.get(&format!("/albums/{id}"), &[])?;
        let about = Card::from(full.album);
        let mut page = compact(full.tracks, RawTrack::compact);
        // Songs inside an album response do not repeat the album.
        for track in &mut page.tracks {
            track.album = about.title.as_str().into();
            track.album_id = id.into();
            track.cover = about.cover.as_str().into();
        }
        page.about = Some(about);
        Ok(page)
    }

    /// Personal apps have no "top tracks" request, so the songs come from a search.
    fn artist(&mut self, id: &str) -> Result<TrackPage> {
        let about: RawArtist = self.get(&format!("/artists/{id}"), &[])?;
        let tracks = self.songs_by(id, &about.name)?;
        let mut page = TrackPage { received: tracks.len(), tracks, ..Default::default() };
        page.total = page.received;
        let mut albums = Vec::new();
        for offset in [0, SMALL_PAGE] {
            let mut params = paging(SMALL_PAGE, offset);
            params.push(("include_groups", "album,single".into()));
            let found: Page<RawAlbum> = self.get(&format!("/artists/{id}/albums"), &params)?;
            let last = found.next.is_none();
            albums.extend(cards(Some(found)));
            if last {
                break;
            }
        }
        page.about = Some(about.into());
        page.sections = sections([("Albums and singles", albums)]);
        Ok(page)
    }

    fn search(&mut self, query: &str, offset: usize) -> Result<TrackPage> {
        let kinds = if offset == 0 { "track,artist,album,playlist" } else { "track" };
        let (mut page, sections) = self.find(query, kinds, offset)?;
        page.sections = sections;
        Ok(page)
    }

    fn find(&mut self, q: &str, kinds: &str, offset: usize) -> Result<(TrackPage, Vec<Section>)> {
        let mut params = paging(SMALL_PAGE, offset);
        params.extend([("q", q.to_owned()), ("type", kinds.to_owned())]);
        let found: Search = self.get("/search", &params)?;
        let sections = sections([
            ("Artists", cards(found.artists)),
            ("Albums", cards(found.albums)),
            ("Playlists", cards(found.playlists)),
        ]);
        Ok((compact(found.tracks, RawTrack::compact), sections))
    }

    /// One page of the saved albums, and whether there are more.
    pub fn saved_albums(&mut self, offset: usize) -> Result<(Vec<Card>, bool)> {
        let page: Page<SavedAlbum> = self.get("/me/albums", &paging(PAGE, offset))?;
        let more = page.next.is_some() && !page.items.is_empty();
        Ok((page.items.into_iter().flatten().map(|a| a.album.into()).collect(), more))
    }

    pub fn recent(&mut self) -> Result<Vec<Recent>> {
        let limit = [("limit", PAGE.to_string())];
        let page: Page<Played> = self.get("/me/player/recently-played", &limit)?;
        let songs = page.items.into_iter().flatten().filter_map(|played| {
            let context = played.context.and_then(|c| c.uri);
            Some(Recent { track: played.track.compact()?, context })
        });
        Ok(songs.collect())
    }

    pub fn user(&mut self) -> Result<User> {
        Ok(self.get::<Profile>("/me", &[])?.into())
    }

    pub fn top_songs(&mut self, period: Period) -> Result<Vec<Track>> {
        let range = match period {
            Period::Weeks => "short_term",
            Period::Months => "medium_term",
            Period::Year => "long_term",
        };
        let query = [("limit", PAGE.to_string()), ("time_range", range.to_owned())];
        let page = self.get("/me/top/tracks", &query)?;
        Ok(compact(page, RawTrack::compact).tracks)
    }

    pub fn top_artists(&mut self) -> Result<Vec<Card>> {
        let page: Page<RawArtist> = self.get("/me/top/artists", &[("limit", "20".to_owned())])?;
        Ok(cards(Some(page)))
    }

    pub fn songs_by(&mut self, id: &str, name: &str) -> Result<Vec<Track>> {
        let mut page = self.find(&format!("artist:\"{name}\""), "track", 0)?.0;
        page.tracks.retain(|t| &*t.artist_id == id);
        Ok(page.tracks)
    }

    pub fn queue(&mut self) -> Result<Vec<Track>> {
        let queue: Queue = self.get("/me/player/queue", &[])?;
        Ok(queue.queue.into_iter().flatten().filter_map(RawTrack::compact).collect())
    }

    pub fn enqueue(&mut self, uri: &str, device: Option<&str>) -> Result<()> {
        let mut query = vec![("uri", uri.to_owned())];
        query.extend(device.map(|id| ("device_id", id.to_owned())));
        self.send("/me/player/queue", &query, &Method::Post).map(drop)
    }

    pub fn is_liked(&mut self, uri: &str) -> Result<bool> {
        let found: Vec<bool> = self.get("/me/library/contains", &[("uris", uri.to_owned())])?;
        Ok(found.first().copied().unwrap_or(false))
    }

    pub fn set_liked(&mut self, uri: &str, liked: bool) -> Result<()> {
        let method = if liked { Method::Put(None) } else { Method::Delete };
        self.send("/me/library", &[("uris", uri.to_owned())], &method).map(drop)
    }

    pub fn playback(&mut self) -> Result<Option<Playback>> {
        let mut res = self.send("/me/player", &[], &Method::Get)?;
        if res.status().as_u16() == 204 {
            return Ok(None);
        }
        let raw: RawPlayback = res.body_mut().read_json()?;
        Ok(Some(raw.into()))
    }

    pub fn devices(&mut self) -> Result<Vec<Device>> {
        Ok(self.get::<Devices>("/me/player/devices", &[])?.devices)
    }

    /// `device` chooses where playback starts; `None` means the active device.
    pub fn control(&mut self, control: &Control, device: Option<&str>) -> Result<()> {
        let put = |body| Method::Put(body);
        let (path, query, method) = match control {
            Control::Pause => ("/me/player/pause", None, put(None)),
            Control::Resume => ("/me/player/play", None, put(None)),
            Control::Next => ("/me/player/next", None, Method::Post),
            Control::Previous => ("/me/player/previous", None, Method::Post),
            Control::Seek(ms) => {
                ("/me/player/seek", Some(("position_ms", ms.to_string())), put(None))
            }
            Control::Volume(v) => {
                ("/me/player/volume", Some(("volume_percent", v.to_string())), put(None))
            }
            Control::Shuffle(on) => {
                ("/me/player/shuffle", Some(("state", on.to_string())), put(None))
            }
            Control::Repeat(mode) => {
                ("/me/player/repeat", Some(("state", (*mode).to_owned())), put(None))
            }
            Control::Transfer(id) => ("/me/player", None, put(Some(json!({"device_ids": [id]})))),
            Control::PlayContext { context, track } => (
                "/me/player/play",
                None,
                put(Some(json!({"context_uri": context, "offset": {"uri": track}}))),
            ),
            Control::PlayList(uri) => {
                ("/me/player/play", None, put(Some(json!({"context_uri": uri}))))
            }
            Control::PlayTracks(uris) => {
                ("/me/player/play", None, put(Some(json!({"uris": uris}))))
            }
        };
        let mut query: Vec<_> = query.into_iter().collect();
        if let (Some(id), "/me/player/play") = (device, path) {
            query.push(("device_id", id.to_owned()));
        }
        self.send(path, &query, &method).map(drop)
    }

    fn get<T: DeserializeOwned>(&mut self, path: &str, query: &[(&str, String)]) -> Result<T> {
        Ok(self.send(path, query, &Method::Get)?.body_mut().read_json()?)
    }

    fn send(
        &mut self,
        path: &str,
        query: &[(&str, String)],
        method: &Method,
    ) -> Result<Response<Body>> {
        let mut retried = false;
        loop {
            let token = self.session().access_token(&self.agent)?.to_owned();
            let auth = format!("Bearer {token}");
            let url = format!("{}{path}", self.base);
            let query = query.iter().map(|(k, v)| (*k, v.as_str()));
            let mut res = match method {
                Method::Get => {
                    self.agent.get(&url).header("Authorization", &auth).query_pairs(query).call()
                }
                Method::Delete => {
                    self.agent.delete(&url).header("Authorization", &auth).query_pairs(query).call()
                }
                Method::Post => self
                    .agent
                    .post(&url)
                    .header("Authorization", &auth)
                    .query_pairs(query)
                    .send_empty(),
                Method::Put(body) => {
                    let req =
                        self.agent.put(&url).header("Authorization", &auth).query_pairs(query);
                    match body {
                        Some(json) => req.send_json(json),
                        None => req.send_empty(),
                    }
                }
            }?;
            let status = res.status().as_u16();
            if (200..300).contains(&status) {
                return Ok(res);
            }
            if status == 401 && !retried {
                retried = true;
                self.session().expire(&token);
                continue;
            }
            return Err(failure(status, &mut res));
        }
    }
}

fn failure(status: u16, res: &mut Response<Body>) -> Error {
    if status == 429 {
        let wait = res.headers().get("retry-after").and_then(|v| v.to_str().ok()?.parse().ok());
        return Error::RateLimited(wait.unwrap_or(30));
    }
    let body: Value = res.body_mut().read_json().unwrap_or_default();
    let error = &body["error"];
    if status == 401 {
        Error::SignedOut
    } else if status == 403
        && error["message"].as_str().is_some_and(|m| m.to_lowercase().contains("scope"))
    {
        Error::MissingPermission
    } else if error["reason"] == "NO_ACTIVE_DEVICE" {
        Error::NoDevice
    } else {
        let message = error["message"].as_str().unwrap_or("no details given").into();
        Error::Api { status, message }
    }
}

fn paging(limit: usize, offset: usize) -> Vec<(&'static str, String)> {
    vec![("limit", limit.to_string()), ("offset", offset.to_string())]
}

fn compact<T>(page: Page<T>, f: impl Fn(T) -> Option<Track>) -> TrackPage {
    TrackPage {
        received: page.items.len(),
        total: page.total,
        tracks: page.items.into_iter().flatten().filter_map(f).collect(),
        ..Default::default()
    }
}

fn cards<T: Into<Card>>(page: Option<Page<T>>) -> Vec<Card> {
    page.into_iter().flat_map(|p| p.items).flatten().map(Into::into).collect()
}

fn sections<const N: usize>(sections: [(&'static str, Vec<Card>); N]) -> Vec<Section> {
    let sections = sections.into_iter().filter(|(_, cards)| !cards.is_empty());
    sections.map(|(title, cards)| Section { title, style: Style::Grid, cards }).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread::JoinHandle,
    };

    pub const TOKEN: &str = r#"{"access_token":"t","expires_in":3600}"#;

    /// Serves the given responses in order and returns the requests it received.
    pub fn serve(
        responses: Vec<(&'static str, &'static str)>,
    ) -> (Client, JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for (head, body) in responses {
                let (mut s, _) = listener.accept().unwrap();
                s.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
                let (mut req, mut buf) = (Vec::new(), [0; 4096]);
                while let Ok(n @ 1..) = s.read(&mut buf) {
                    req.extend_from_slice(&buf[..n]);
                }
                seen.push(String::from_utf8(req).unwrap().to_lowercase());
                write!(
                    s,
                    "HTTP/1.1 {head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
            seen
        });
        let session = Session::from_refresh_token("id", "refresh".into(), &format!("{base}/token"));
        (Client { base, ..Client::new(agent(), session) }, handle)
    }

    #[test]
    fn renews_the_token_once_after_401() {
        let (mut c, h) = serve(vec![
            ("200 OK", TOKEN),
            ("401 Unauthorized", "{}"),
            ("200 OK", TOKEN),
            ("200 OK", r#"{"items":[],"total":0}"#),
        ]);
        assert_eq!(c.tracks(&Source::Liked, 50).unwrap().total, 0);
        let seen = h.join().unwrap();
        assert!(seen[0].contains("grant_type=refresh_token"));
        assert!(seen[3].starts_with("get /me/tracks?limit=50&offset=50 "));
        assert!(seen[3].contains("authorization: bearer t"));
    }

    #[test]
    fn saved_albums_come_in_pages() {
        let (mut c, h) = serve(vec![
            ("200 OK", TOKEN),
            (
                "200 OK",
                r#"{"items":[{"album":{"id":"l","name":"L","uri":"u"}}],"total":60,"next":"n"}"#,
            ),
            ("200 OK", r#"{"items":[],"total":60,"next":null}"#),
        ]);
        let (albums, more) = c.saved_albums(0).unwrap();
        assert!(albums.len() == 1 && more);
        assert!(!c.saved_albums(50).unwrap().1);
        assert!(h.join().unwrap()[2].starts_with("get /me/albums?limit=50&offset=50 "));
    }

    #[test]
    fn a_rejected_refresh_token_signs_out() {
        let (mut c, _h) = serve(vec![("400 Bad Request", r#"{"error":"invalid_grant"}"#)]);
        assert_eq!(c.devices().unwrap_err(), Error::SignedOut);
    }

    #[test]
    fn no_content_means_nothing_is_playing() {
        let (mut c, _h) = serve(vec![("200 OK", TOKEN), ("204 No Content", "")]);
        assert_eq!(c.playback().unwrap(), None);
    }

    #[test]
    fn reports_rate_limit_and_missing_device() {
        let (mut c, _h) = serve(vec![
            ("200 OK", TOKEN),
            ("429 Too Many Requests\r\nRetry-After: 7", ""),
            (
                "404 Not Found",
                r#"{"error":{"status":404,"message":"x","reason":"NO_ACTIVE_DEVICE"}}"#,
            ),
        ]);
        assert_eq!(c.control(&Control::Next, Some("dev")).unwrap_err(), Error::RateLimited(7));
        assert_eq!(c.control(&Control::Resume, None).unwrap_err(), Error::NoDevice);
    }

    #[test]
    fn an_album_fills_in_what_its_songs_leave_out() {
        let (mut c, _h) = serve(vec![
            ("200 OK", TOKEN),
            (
                "200 OK",
                r#"{"id":"l","name":"Album","uri":"spotify:album:l","images":[{"url":"c","width":300}],
                    "tracks":{"total":1,"items":[{"uri":"spotify:track:1","name":"A"}]}}"#,
            ),
        ]);
        let page = c.album("l", 0).unwrap();
        assert_eq!((&*page.tracks[0].album, &*page.tracks[0].cover), ("Album", "c"));
        assert_eq!(page.about.unwrap().title, "Album");
    }

    #[test]
    fn an_artist_page_drops_songs_by_others() {
        let (mut c, h) = serve(vec![
            ("200 OK", TOKEN),
            ("200 OK", r#"{"id":"x","name":"X","uri":"spotify:artist:x"}"#),
            (
                "200 OK",
                r#"{"tracks":{"total":90,"items":[
                    {"uri":"1","name":"A","artists":[{"name":"X","uri":"spotify:artist:x"}]},
                    {"uri":"2","name":"B","artists":[{"name":"Y","uri":"spotify:artist:y"}]}]}}"#,
            ),
            ("200 OK", r#"{"total":1,"items":[{"id":"l","name":"L","uri":"u"}]}"#),
        ]);
        let page = c.artist("x").unwrap();
        assert_eq!((page.tracks.len(), page.total), (1, 1));
        assert_eq!(page.sections[0].cards[0].title, "L");
        assert!(h.join().unwrap()[3].contains("include_groups=album%2csingle"));
    }

    #[test]
    fn liking_uses_the_library_requests() {
        let (mut c, h) = serve(vec![
            ("200 OK", TOKEN),
            ("200 OK", ""),
            ("200 OK", ""),
            ("403 Forbidden", r#"{"error":{"status":403,"message":"Insufficient client scope"}}"#),
        ]);
        c.set_liked("spotify:track:1", true).unwrap();
        c.set_liked("spotify:track:1", false).unwrap();
        assert_eq!(c.recent().map(drop).unwrap_err(), Error::MissingPermission);
        let seen = h.join().unwrap();
        assert!(seen[1].starts_with("put /me/library?uris=spotify%3atrack%3a1 "));
        assert!(seen[2].starts_with("delete /me/library?uris="));
    }

    #[test]
    fn control_requests_have_the_expected_shape() {
        let (mut c, h) = serve(vec![
            ("200 OK", TOKEN),
            ("204 No Content", ""),
            ("204 No Content", ""),
            ("200 OK", r#"{"tracks":{"items":[],"total":0}}"#),
        ]);
        c.control(&Control::Pause, Some("dev")).unwrap();
        c.control(
            &Control::PlayContext { context: "ctx".into(), track: "trk".into() },
            Some("dev"),
        )
        .unwrap();
        c.tracks(&Source::Search("a & b".into()), 0).unwrap();
        let seen = h.join().unwrap();
        // The service answers 411 to a PUT without a length.
        assert!(
            seen[1].starts_with("put /me/player/pause ") && seen[1].contains("content-length: 0")
        );
        assert!(seen[2].starts_with("put /me/player/play?device_id=dev "));
        let (_, body) = seen[2].split_once("\r\n\r\n").unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(body).unwrap(),
            json!({"context_uri": "ctx", "offset": {"uri": "trk"}})
        );
        assert!(seen[3].contains("limit=10") && seen[3].contains("%26"));
    }
}
