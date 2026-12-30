//! Authorization Code with PKCE. There is no client secret, and only the refresh
//! token is stored, in the operating system's credential store.
use crate::{
    error::{Error, Result},
    i18n::tr,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use url::Url;

const AUTHORIZE: &str = "https://accounts.spotify.com/authorize";
pub const TOKEN: &str = "https://accounts.spotify.com/api/token";
const SCOPES: &str = "playlist-read-private playlist-read-collaborative user-library-read \
                      user-read-playback-state user-modify-playback-state \
                      streaming user-read-email user-read-private \
                      user-library-modify user-read-recently-played user-top-read";
const KEYRING_SERVICE: &str = "rustify";
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(180);

/// Set to true to stop waiting for the browser.
pub type Cancel = Arc<AtomicBool>;

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: u64,
    refresh_token: Option<String>,
    #[serde(default)]
    scope: String,
}

pub struct Session {
    client_id: String,
    token_url: String,
    refresh_token: String,
    access_token: String,
    expires: Instant,
    scope: String,
}

impl Session {
    pub fn from_refresh_token(client_id: &str, refresh_token: String, token_url: &str) -> Self {
        Self {
            client_id: client_id.into(),
            token_url: token_url.into(),
            refresh_token,
            access_token: String::new(),
            expires: Instant::now(),
            scope: String::new(),
        }
    }

    pub fn restore(client_id: &str) -> Result<Option<Self>> {
        match entry(client_id)?.get_password() {
            Ok(token) => Ok(Some(Self::from_refresh_token(client_id, token, TOKEN))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn sign_in(agent: &ureq::Agent, client_id: &str, cancel: &AtomicBool) -> Result<Self> {
        let mut session = Self::from_refresh_token(client_id, String::new(), TOKEN);
        session.authorize(agent, "/callback", SCOPES, cancel)?;
        entry(client_id)?.set_password(&session.refresh_token)?;
        Ok(session)
    }

    /// Opens the browser and waits for the redirect back to this computer.
    fn authorize(
        &mut self,
        agent: &ureq::Agent,
        path: &str,
        scopes: &str,
        cancel: &AtomicBool,
    ) -> Result<()> {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let client_id = self.client_id.clone();
        let listener = TcpListener::bind("127.0.0.1:0")?;
        // With PKCE any loopback port matches the registered URI as long as the path does.
        let redirect = format!("http://127.0.0.1:{}{path}", listener.local_addr()?.port());
        let verifier = random_token()?;
        let state = random_token()?;
        let url = Url::parse_with_params(
            AUTHORIZE,
            [
                ("client_id", client_id.as_str()),
                ("response_type", "code"),
                ("redirect_uri", &redirect),
                ("scope", scopes),
                ("state", &state),
                ("code_challenge_method", "S256"),
                ("code_challenge", &challenge(&verifier)),
            ],
        )
        .expect("the authorize URL is valid");
        open::that_detached(url.as_str())?;
        let code = wait_for_code(&listener, path, &state, SIGN_IN_TIMEOUT, cancel)?;
        self.request(
            agent,
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", &redirect),
                ("client_id", &client_id),
                ("code_verifier", &verifier),
            ],
        )
    }

    pub fn forget(client_id: &str) -> Result<()> {
        match entry(client_id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    /// Sign-ins from before Rustify could play audio lack this. Valid after `access_token`.
    pub fn covers_playback(&self) -> bool {
        self.scope.split(' ').any(|scope| scope == "streaming")
    }

    /// Forgets a token that Spotify refused, unless it has been renewed in the meantime.
    pub fn expire(&mut self, token: &str) {
        if self.access_token == token {
            self.expires = Instant::now();
        }
    }

    pub fn access_token(&mut self, agent: &ureq::Agent) -> Result<&str> {
        if Instant::now() >= self.expires {
            let (old, id) = (self.refresh_token.clone(), self.client_id.clone());
            self.request(
                agent,
                &[("grant_type", "refresh_token"), ("refresh_token", &old), ("client_id", &id)],
            )?;
            if self.refresh_token != old {
                entry(&id)?.set_password(&self.refresh_token)?;
            }
        }
        Ok(&self.access_token)
    }

    fn request(&mut self, agent: &ureq::Agent, form: &[(&str, &str)]) -> Result<()> {
        let mut res = agent.post(&self.token_url).send_form(form.iter().copied())?;
        match res.status().as_u16() {
            200 => {}
            400 | 401 => return Err(Error::SignedOut),
            status => {
                return Err(Error::Api { status, message: "the sign-in service refused".into() });
            }
        }
        let token: TokenResponse = res.body_mut().read_json()?;
        self.access_token = token.access_token;
        self.scope = token.scope;
        // Renew a minute early so that a request never starts with a token about to lapse.
        self.expires = Instant::now() + Duration::from_secs(token.expires_in.saturating_sub(60));
        if let Some(refresh) = token.refresh_token {
            self.refresh_token = refresh;
        }
        Ok(())
    }
}

fn entry(client_id: &str) -> Result<keyring::Entry> {
    Ok(keyring::Entry::new(KEYRING_SERVICE, client_id)?)
}

fn random_token() -> Result<String> {
    let mut bytes = [0u8; 48];
    getrandom::fill(&mut bytes).map_err(|e| Error::Other(format!("No secure randomness: {e}")))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn wait_for_code(
    listener: &TcpListener,
    path: &str,
    state: &str,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<String> {
    listener.set_nonblocking(true)?;
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        match listener.accept() {
            Ok((stream, _)) => {
                // Unrelated requests (favicon, port scans) must not end the sign-in.
                if let Some(result) = answer(stream, path, state) {
                    return result;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => return Err(e.into()),
        }
    }
    Err(Error::Other(tr("Sign-in timed out. Try again.").into()))
}

fn answer(mut stream: TcpStream, path: &str, state: &str) -> Option<Result<String>> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let mut request = Vec::new();
    let mut buf = [0u8; 2048];
    while request.len() < 16 * 1024 && !request.windows(4).any(|w| w == b"\r\n\r\n") {
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => request.extend_from_slice(&buf[..n]),
        }
    }
    let result = parse_callback(&String::from_utf8_lossy(&request), path, state);
    let (status, text) = match &result {
        Some(Ok(_)) => ("200 OK", "Signed in. You can close this tab and return to Rustify."),
        Some(Err(_)) => ("200 OK", "Sign-in was not completed. Return to Rustify and try again."),
        None => ("404 Not Found", "Not found."),
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
    result
}

/// `None` means the request is not our redirect and should be ignored.
fn parse_callback(request: &str, path: &str, state: &str) -> Option<Result<String>> {
    let target = request.strip_prefix("GET ")?.split(' ').next()?;
    let url = Url::parse("http://127.0.0.1").ok()?.join(target).ok()?;
    let get = |key: &str| url.query_pairs().find(|(k, _)| k == key).map(|(_, v)| v.into_owned());
    if url.path() != path || get("state")? != state {
        return None;
    }
    Some(match get("code") {
        Some(code) => Ok(code),
        None => Err(Error::Other(format!(
            "Sign-in was declined ({}).",
            get("error").unwrap_or_else(|| "no reason given".into())
        ))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn challenge_matches_rfc_7636_example() {
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn verifier_length_is_within_the_allowed_range() {
        assert!((43..=128).contains(&random_token().unwrap().len()));
    }

    #[test]
    fn callback_requires_path_and_state() {
        let req = |t: &str| format!("GET {t} HTTP/1.1\r\n\r\n");
        assert_eq!(
            parse_callback(&req("/callback?code=a%2Fb&state=s"), "/callback", "s"),
            Some(Ok("a/b".into()))
        );
        assert_eq!(parse_callback(&req("/callback?code=a&state=wrong"), "/callback", "s"), None);
        assert_eq!(parse_callback(&req("/favicon.ico"), "/callback", "s"), None);
        assert!(matches!(
            parse_callback(&req("/callback?error=access_denied&state=s"), "/callback", "s"),
            Some(Err(_))
        ));
    }

    #[test]
    fn waiting_for_the_browser_can_be_cancelled() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let cancelled = AtomicBool::new(true);
        let result =
            wait_for_code(&listener, "/callback", "s", Duration::from_secs(60), &cancelled);
        assert_eq!(result, Err(Error::Cancelled));
    }

    #[test]
    fn loopback_ignores_stray_requests_then_returns_the_code() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let browser = std::thread::spawn(move || {
            for target in ["/favicon.ico", "/callback?code=ok&state=s"] {
                let mut s = TcpStream::connect(addr).unwrap();
                write!(s, "GET {target} HTTP/1.1\r\n\r\n").unwrap();
                s.read_to_string(&mut String::new()).unwrap();
            }
        });
        assert_eq!(
            wait_for_code(
                &listener,
                "/callback",
                "s",
                Duration::from_secs(5),
                &AtomicBool::new(false)
            ),
            Ok("ok".into())
        );
        browser.join().unwrap();
    }
}
