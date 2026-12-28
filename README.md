<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.svg">
  <img alt="Rustify" src="assets/logo-light.svg" width="360">
</picture>

A small, native desktop client for your Spotify Premium library, written in Rust.
The interface uses no browser engine.

> Unofficial. Not made, approved or supported by Spotify.

## Status

Early. Rustify plays music on this computer and controls your other Spotify Connect devices.
It has your library, playlists, albums, artists, search, the queue and liked songs, in English
and Turkish.

Not there yet: podcasts, editing playlists, friends' activity.

An artist's page shows songs found by search, because Spotify offers personal apps no list of an
artist's popular songs.

## Home page

Spotify does not give personal apps its own mixes, such as the daily ones. Rustify builds its own
from your top songs, top artists and recent songs, on your computer. Loading the page takes six small
requests; artist mixes make theirs only when you open them.

## Playback on this computer

Audio comes from Spotify's official [Web Playback SDK](https://developer.spotify.com/documentation/web-playback-sdk),
signed in with your own developer app. The SDK needs a browser engine for decryption, so Rustify
runs it in a WebView2 of one pixel. Everything you see is native. The player costs
about 200 MB of memory; without it Rustify can still control your other devices.

This works on Windows only for now: the system web views of Linux and macOS lack Widevine.

librespot was tried and removed: Spotify refuses its audio keys to many newer accounts
(`error audio key 0 1`).

## Lyrics

Lyrics are off until you turn on **Show the lyrics button** in the settings. The microphone button
then shows lyrics from [LRCLIB](https://lrclib.net), a free community database. While that page is
open, Rustify sends LRCLIB the title, artist, album and length of the song that is playing, and
nothing about you or your account.

Spotify's developer policy (section III.5) does not allow apps to add lyrics from other services.
Spotify could block your developer app if you use them.

## Set up

You need Spotify Premium and your own developer app, because Spotify limits each
personal app to its owner and five other people.

1. Create an app at <https://developer.spotify.com/dashboard> and tick **Web API**.
2. Add the redirect URI `http://127.0.0.1:8000/callback`.
3. Run `cargo run --release` and paste the app's Client ID.

`cargo run --release -- --demo` shows invented data without an account.

`rustify --log rustify.log` writes a log for bug reports.

On Windows, the default Rust toolchain needs the Visual Studio C++ tools and a Windows SDK.
Builds with the GNU toolchain need `WebView2Loader.dll` next to `rustify.exe`.

## Windows installer

With [Inno Setup 6](https://jrsoftware.org/isinfo.php) and Python installed:

```powershell
cargo build --release
python packaging/licenses.py target/release/THIRD-PARTY.txt
iscc /DVersion=0.1.0 /DFiles=..\target\release packaging\rustify.iss
```

The installer appears in `dist`. It installs for the current user, without administrator rights.
It is not signed, so Windows SmartScreen warns about it.

## How it works

| File | Job |
| --- | --- |
| `auth.rs` | Browser sign-in with PKCE; the refresh token goes to the system credential store |
| `api.rs` | The Web API calls, blocking |
| `engine.rs` | Plays audio with the Web Playback SDK, as a Connect device named Rustify |
| `worker.rs` | One network thread that sleeps until the UI asks for something |
| `app.rs` | What the app knows and does |
| `view.rs` | The egui pages; only visible rows and cards are drawn |
| `home.rs` | The home page and the mixes |
| `lyrics.rs` | Optional lyrics from LRCLIB |
| `logo.rs` | The Rustify mark for the window icon and the interface |
| `i18n.rs` | Translations |
| `covers.rs` | Loads, shrinks and caches cover images |
| `widgets.rs` | Icons, bars and text drawing |
| `model.rs` | JSON shapes, and the compact types kept in memory |
| `demo.rs` | Invented data for `--demo` |

## Contributing

- Use only public documentation. Do not submit code or findings from decompiling
  Spotify's software.
- Keep idle work at zero: no timers while nothing is playing or the window is minimised.
- Run `cargo fmt`, `cargo clippy` and `cargo test`.

MIT licensed.
