//! Song texts from LRCLIB, a free community database. Off until the user turns them on, because
//! Spotify's developer policy does not allow lyrics from other services: see the README.
use crate::{api, engine::Emit, model::Track, worker::Event};
use serde::Deserialize;

const SERVICE: &str = "https://lrclib.net/api/get";
/// The service asks clients to identify themselves.
const CLIENT: &str = concat!("Rustify/", env!("CARGO_PKG_VERSION"));

#[derive(Debug, Clone, PartialEq)]
pub enum Lyrics {
    Loading,
    /// Each line with the time it starts at.
    Timed(Vec<(u32, String)>),
    Plain(Vec<String>),
    Instrumental,
    Missing,
    Failed,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    #[serde(default)]
    instrumental: bool,
    plain_lyrics: Option<String>,
    synced_lyrics: Option<String>,
}

impl From<Record> for Lyrics {
    fn from(record: Record) -> Self {
        let timed = record.synced_lyrics.as_deref().map(parse).unwrap_or_default();
        let plain = record.plain_lyrics.unwrap_or_default();
        if !timed.is_empty() {
            Self::Timed(timed)
        } else if !plain.trim().is_empty() {
            Self::Plain(plain.trim().lines().map(str::to_owned).collect())
        } else if record.instrumental {
            Self::Instrumental
        } else {
            Self::Missing
        }
    }
}

/// Reads LRC text: lines such as `[01:02.34]words`, where a line may carry several times.
fn parse(text: &str) -> Vec<(u32, String)> {
    let mut lines = Vec::new();
    for line in text.lines() {
        let mut rest = line.trim();
        let mut times = Vec::new();
        while let Some((stamp, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            let Some(ms) = time(stamp) else { break };
            times.push(ms);
            rest = after.trim_start();
        }
        lines.extend(times.into_iter().map(|ms| (ms, rest.to_owned())));
    }
    lines.sort_by_key(|(ms, _)| *ms);
    lines
}

fn time(stamp: &str) -> Option<u32> {
    let (minutes, seconds) = stamp.split_once(':')?;
    let seconds: f64 = seconds.parse().ok().filter(|s| (0.0..60.0).contains(s))?;
    let minutes: u32 = minutes.parse().ok().filter(|m| *m < 1000)?;
    Some(minutes * 60_000 + (seconds * 1000.0).round() as u32)
}

/// The line being sung at a position, if the first one has started.
pub fn current(lines: &[(u32, String)], position: u32) -> Option<usize> {
    lines.partition_point(|(start, _)| *start <= position).checked_sub(1)
}

/// Looks the song up on a thread of its own, so that a slow answer never delays playback.
pub fn request(track: &Track, emit: Emit, demo: bool) {
    let track = track.clone();
    let _ = std::thread::Builder::new().name("lyrics".into()).spawn(move || {
        let lyrics = if demo { invented() } else { fetch(&track) };
        emit(Event::Lyrics(track.uri.to_string(), lyrics));
    });
}

fn fetch(track: &Track) -> Lyrics {
    let artist = track.artists.split(", ").next().unwrap_or_default();
    let seconds = (track.duration_ms + 500) / 1000;
    let response = api::agent()
        .get(SERVICE)
        .header("User-Agent", CLIENT)
        .query("track_name", &*track.title)
        .query("artist_name", artist)
        .query("album_name", &*track.album)
        .query("duration", seconds.to_string())
        .call();
    match response {
        Ok(mut r) if r.status().as_u16() == 200 => {
            r.body_mut().read_json::<Record>().map_or(Lyrics::Failed, Into::into)
        }
        Ok(r) if r.status().as_u16() == 404 => Lyrics::Missing,
        Ok(r) => {
            log::warn!("lyrics: status {}", r.status());
            Lyrics::Failed
        }
        Err(e) => {
            log::warn!("lyrics: {e}");
            Lyrics::Failed
        }
    }
}

fn invented() -> Lyrics {
    let line = |i: u32| (i * 4000, format!("Demo için uydurulmuş {}. satır", i + 1));
    Lyrics::Timed((0..60).map(line).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(json: &str) -> Lyrics {
        serde_json::from_str::<Record>(json).unwrap().into()
    }

    #[test]
    fn reads_times_and_skips_headers() {
        let lines = parse("[ar:someone]\n[00:01.50] one\n[00:10.00][01:00.25]again\n[00:05.00]\nx");
        let expected = [(1500, "one"), (5000, ""), (10_000, "again"), (60_250, "again")];
        assert_eq!(lines, expected.map(|(ms, s)| (ms, s.to_owned())));
        assert_eq!(current(&lines, 0), None);
        assert_eq!(current(&lines, 5000), Some(1));
        assert_eq!(current(&lines, 99_999), Some(3));
    }

    #[test]
    fn prefers_timed_text_and_recognises_instrumentals() {
        let timed = r#"{"instrumental":false,"plainLyrics":"a","syncedLyrics":"[00:01.00]a"}"#;
        assert!(matches!(record(timed), Lyrics::Timed(_)));
        let plain = r#"{"plainLyrics":"a\nb","syncedLyrics":null}"#;
        assert_eq!(record(plain), Lyrics::Plain(vec!["a".into(), "b".into()]));
        let instrumental = r#"{"instrumental":true,"plainLyrics":null,"syncedLyrics":null}"#;
        assert_eq!(record(instrumental), Lyrics::Instrumental);
    }
}
