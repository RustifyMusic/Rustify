use crate::i18n::tr;
use std::fmt;

#[derive(Debug, PartialEq)]
pub enum Error {
    /// The stored authorisation is no longer valid; the user must sign in again.
    SignedOut,
    /// The user stopped the sign-in.
    Cancelled,
    NoDevice,
    /// The sign-in predates a feature that needs a further permission.
    MissingPermission,
    RateLimited(u64),
    Api {
        status: u16,
        message: String,
    },
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SignedOut => f.write_str(tr("Your session has ended. Sign in again.")),
            Self::Cancelled => f.write_str(tr("Sign-in was cancelled.")),
            Self::NoDevice => f.write_str(tr(
                "No active playback device. Wait for playback here to start, or pick another device.",
            )),
            Self::MissingPermission => {
                f.write_str(tr("Allow the new features first, with the button at the top."))
            }
            Self::RateLimited(s) => {
                write!(f, "{} {s}", tr("Request limit reached. Seconds to wait:"))
            }
            Self::Api { status, message } => write!(f, "Request failed ({status}): {message}"),
            Self::Other(m) => f.write_str(m),
        }
    }
}

impl From<ureq::Error> for Error {
    fn from(e: ureq::Error) -> Self {
        Self::Other(format!("{}: {e}", tr("Network error")))
    }
}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::Other(e.to_string())
    }
}
impl From<keyring::Error> for Error {
    fn from(e: keyring::Error) -> Self {
        Self::Other(format!("Credential store error: {e}"))
    }
}
