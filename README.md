<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.svg">
    <img alt="Rustify" src="assets/logo-light.svg" width="360">
  </picture>
</p>

<p align="center">
  A lightweight native desktop client for Spotify Premium, written in Rust.<br>
  <b><a href="https://github.com/RustifyMusic/Rustify/releases/latest">Download for Windows</a></b>
  &nbsp;·&nbsp; <a href="#first-start">First start</a>
  &nbsp;·&nbsp; <a href="#build-it-yourself">Build it yourself</a>
</p>

> Unofficial. Not made, approved or supported by Spotify.

![Rustify's home page, with invented demo data](assets/screenshots/home.png)

| An artist | Search and the queue |
| --- | --- |
| ![An artist's page](assets/screenshots/artist.png) | ![Search results next to the queue](assets/screenshots/search.png) |

The pictures show invented demo data.

## What it does

- Plays music on this Windows computer and controls your other Spotify Connect devices
- Your library, playlists, albums, artists, search, the queue and liked songs
- A home page with mixes built on your computer from your own listening
- A native interface that draws only what is in sight and rests while nothing happens
- Optional lyrics, off until you turn them on
- English and Turkish

| Keys | What they do |
| --- | --- |
| Space | Play or pause |
| Ctrl + → / ← | Next or previous song |
| Ctrl + ↑ / ↓ | Louder or quieter |
| Ctrl + K | Search |

Not there yet: podcasts, editing playlists, friends' activity.

## First start

You need 64-bit Windows 10 (version 1809 or newer) or Windows 11, and Spotify Premium.

1. [Download the installer](https://github.com/RustifyMusic/Rustify/releases/latest) and run it. It
   is not signed, so Windows may warn about an unknown publisher; the release notes contain its
   checksum.
2. Create an app on the [Spotify developer dashboard](https://developer.spotify.com/dashboard) with
   the redirect URI `http://127.0.0.1:8000/callback`.
3. Paste the app's Client ID into Rustify and approve access in your browser. Rustify never needs
   the client secret.

You need an app of your own because Spotify limits each personal app to its owner and five other
people.

## What Spotify does not offer

Spotify gives personal apps neither its own mixes, such as the daily ones, nor a list of an artist's
popular songs. Rustify builds its own mixes from your top songs, top artists and recent songs, and
finds an artist's songs with a search. Loading the home page takes six small requests; artist mixes
make theirs only when you open them.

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

## Build it yourself

```sh
cargo run --release            # needs the setup from "First start"
cargo run --release -- --demo  # invented data, no account
```

`rustify --log rustify.log` writes a log for bug reports.

On Windows, the default Rust toolchain needs the Visual Studio C++ tools and a Windows SDK.
Builds with the GNU toolchain need `WebView2Loader.dll` next to `rustify.exe`. The repository uses
Git's SHA-256 format, so very old versions of Git cannot clone it.

### Windows installer

With [Inno Setup 6](https://jrsoftware.org/isinfo.php) and Python installed:

```powershell
cargo build --release
python packaging/licenses.py target/release/THIRD-PARTY.txt
iscc /DVersion=0.1.0 /DFiles=..\target\release packaging\rustify.iss
```

The installer appears in `dist`. It installs for the current user, without administrator rights.
It is not signed, so Windows SmartScreen warns about it.

### How it works

| File | Job |
| --- | --- |
| `auth.rs` | Browser sign-in with PKCE; the refresh token goes to the system credential store |
| `api.rs` | The Web API calls, blocking |
| `engine.rs` | Plays audio with the Web Playback SDK, as a Connect device named Rustify |
| `worker.rs` | Two network threads, for pages and for playback, that sleep until the UI asks for something |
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

## Licence

[MIT](LICENSE)
