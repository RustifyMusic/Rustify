//! Plays audio on this computer with Spotify's Web Playback SDK, the official player for apps.
//! It needs a browser engine for decryption, so it runs in a WebView2 that is one pixel large.
//! Spotify lists it as a Connect device named Rustify.
use crate::{api::Control, error::Error, i18n::tr, model::RawPlayback, worker::Event};
use serde::Deserialize;
use std::sync::Arc;

pub type Emit = Arc<dyn Fn(Event) + Send + Sync>;

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Off,
    Connecting,
    /// Holds the device ID.
    Ready(String),
    /// The sign-in does not cover playback; the user must sign in again.
    NeedsPermission,
    Failed(String),
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Message {
    /// How far the player has started, for the log.
    Step {
        name: String,
    },
    Token,
    Ready {
        id: String,
    },
    Offline,
    State {
        state: Option<RawPlayback>,
    },
    Error {
        kind: String,
        message: String,
    },
}

fn event(message: &str) -> Option<Event> {
    Some(match serde_json::from_str(message) {
        Ok(Message::Step { name }) => {
            log::debug!("player step: {name}");
            return None;
        }
        Ok(Message::Token) => Event::TokenWanted,
        Ok(Message::Ready { id }) => Event::Engine(State::Ready(id)),
        Ok(Message::Offline) => Event::Engine(State::Connecting),
        Ok(Message::State { state }) => Event::LocalPlayback(state.map(Into::into)),
        Ok(Message::Error { kind, message }) => {
            log::warn!("player {kind}: {message}");
            match kind.as_str() {
                "authentication_error" => Event::Engine(State::NeedsPermission),
                "account_error" => {
                    Event::Engine(State::Failed(tr("Playback needs Spotify Premium.").into()))
                }
                "playback_error" => Event::Failed(Error::Other(format!(
                    "{}: {message}",
                    tr("This song could not be played")
                ))),
                _ => Event::Engine(State::Failed(format!(
                    "{}: {message}",
                    tr("The player could not start")
                ))),
            }
        }
        Err(e) => {
            log::warn!("unexpected player message: {e}");
            Event::Engine(State::Failed("The player sent an unexpected message.".into()))
        }
    })
}

/// The script for controls the player handles itself, without a Web API request.
fn script(control: &Control) -> Option<String> {
    let action = match control {
        Control::Pause => "pause()".into(),
        Control::Resume => "resume()".into(),
        Control::Next => "nextTrack()".into(),
        Control::Previous => "previousTrack()".into(),
        Control::Seek(ms) => format!("seek({ms})"),
        Control::Volume(percent) => format!("setVolume({})", f32::from(*percent) / 100.0),
        _ => return None,
    };
    Some(format!("run((player) => player.{action})"))
}

/// The page that hosts the player, which starts at this volume.
fn page(volume: u8) -> String {
    let volume = f32::from(volume.min(100)) / 100.0;
    include_str!("player.html").replace("START_VOLUME", &volume.to_string())
}

#[cfg(windows)]
pub use webview::Player;

#[cfg(windows)]
mod webview {
    use super::*;
    use std::borrow::Cow;
    use wry::{
        NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows,
        dpi::{PhysicalPosition, PhysicalSize},
        http::Response,
        raw_window_handle::HasWindowHandle,
    };

    /// Served by the app itself. Decryption is only available to secure origins.
    const ORIGIN: &str = "https://rustify.localhost/";

    pub struct Player {
        view: WebView,
        _context: WebContext,
    }

    impl Player {
        /// Must be called on the thread that owns the window.
        pub fn new(window: &impl HasWindowHandle, emit: Emit, volume: u8) -> Result<Self, String> {
            let page = page(volume);
            let data = directories::ProjectDirs::from("", "", "rustify")
                .map(|dirs| dirs.data_local_dir().join("webview"));
            let mut context = WebContext::new(data);
            let view = WebViewBuilder::new_with_web_context(&mut context)
                .with_custom_protocol("rustify".into(), move |_, _| {
                    Response::builder()
                        .header("Content-Type", "text/html; charset=utf-8")
                        .body(Cow::Owned(page.clone().into_bytes()))
                        .expect("the page response is valid")
                })
                .with_https_scheme(true)
                .with_url(ORIGIN)
                // WebView2 holds back all media, without an error, until a page has been visible.
                // One black pixel in the corner is enough.
                .with_bounds(Rect {
                    position: PhysicalPosition::new(0, 0).into(),
                    size: PhysicalSize::new(1, 1).into(),
                })
                .with_focused(false)
                // Nothing is drawn, so graphics acceleration would only cost memory. The disabled
                // features matter for a quick start. The first three are wry's defaults, which
                // this call replaces. AsyncDns is the browser's own DNS client: it also asks the
                // dead servers of virtual network adapters and waits twelve seconds for them.
                // Like the rest of the app, the player does not look for a proxy.
                .with_additional_browser_args(
                    "--autoplay-policy=no-user-gesture-required --disable-gpu --no-proxy-server \
                     --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,AsyncDns",
                )
                .with_navigation_handler(|url| {
                    url.starts_with(ORIGIN) || url.starts_with("https://sdk.scdn.co/")
                })
                .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
                .with_ipc_handler(move |request| {
                    if let Some(event) = event(request.body()) {
                        emit(event);
                    }
                })
                .build_as_child(window)
                .map_err(|e| format!("WebView2 could not start: {e}"))?;
            Ok(Self { view, _context: context })
        }

        pub fn give_token(&self, token: &str) {
            let token = serde_json::to_string(token).expect("strings serialise");
            let _ = self.view.evaluate_script(&format!("giveToken({token})"));
        }

        /// Returns false if the control has to go through the Web API.
        pub fn control(&self, control: &Control) -> bool {
            script(control).is_some_and(|js| self.view.evaluate_script(&js).is_ok())
        }
    }
}

/// The SDK needs Widevine, which the system web views of Linux and macOS do not offer.
#[cfg(not(windows))]
pub struct Player;

#[cfg(not(windows))]
impl Player {
    pub fn new<W>(_window: &W, _emit: Emit, volume: u8) -> Result<Self, String> {
        let _ = (event, page(volume));
        Err("Playback on this computer is only available on Windows for now.".into())
    }

    pub fn give_token(&self, _token: &str) {}

    pub fn control(&self, control: &Control) -> bool {
        let _ = script(control);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(message: &str) -> Event {
        super::event(message).unwrap()
    }

    #[test]
    fn reads_player_messages() {
        let ready = event(r#"{"type":"ready","id":"abc"}"#);
        assert!(matches!(ready, Event::Engine(State::Ready(id)) if id == "abc"));
        let state = event(
            r#"{"type":"state","state":{"is_playing":true,"progress_ms":5,"shuffle_state":true,
                "repeat_state":"context","device":{"id":"abc","name":"Rustify","is_active":true,
                "volume_percent":50},"item":{"uri":"spotify:track:1","name":"A","duration_ms":9,
                "artists":[{"name":"X"}],"album":{"name":"L","images":[{"url":"u","width":300}]}}}}"#,
        );
        let Event::LocalPlayback(Some(p)) = state else { panic!("not a state") };
        assert!(p.is_playing && p.shuffle);
        assert_eq!(&*p.track.unwrap().cover, "u");
        assert!(matches!(event(r#"{"type":"state","state":null}"#), Event::LocalPlayback(None)));
        assert!(matches!(
            event(r#"{"type":"error","kind":"authentication_error","message":"scopes"}"#),
            Event::Engine(State::NeedsPermission)
        ));
        assert!(matches!(event("nonsense"), Event::Engine(State::Failed(_))));
    }

    #[test]
    fn the_player_starts_at_the_saved_volume() {
        assert!(page(30).contains("volume: 0.3,"));
        assert!(page(0).contains("volume: 0,"));
    }

    #[test]
    fn simple_controls_stay_local() {
        let volume = script(&Control::Volume(25)).unwrap();
        assert_eq!(volume, "run((player) => player.setVolume(0.25))");
        assert!(script(&Control::Shuffle(true)).is_none());
        assert!(script(&Control::PlayTracks(vec![])).is_none());
    }
}
