<div align="center">

# MovieBox

**A minimalist desktop app to find, stream, and download movies, series, and live TV, with a built-in player and watch parties.**

[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg?style=flat)](#license)

</div>

MovieBox is a desktop interface for [MovieBox-TUI](https://github.com/mesamirh/MovieBox-Tui), built with Tauri, Svelte, and libmpv. It shares the same Rust core and content providers.

> **Status:** early. No releases are published yet, so you build it from source. It has only been tested on Windows 11.

## Features

- **Browse and search** across MovieBox, 4KHDHub, Dramachi, BDIX servers, Stremio addons, and YouTube (search only).
- **Built-in player** powered by libmpv, with audio and subtitle track selection and resume.
- **Watch parties:** host or join a room and keep play, pause, and seek in sync.
- **Downloads** with pause and resume.
- **Live TV** from M3U playlists.
- **History and favorites**, stored on your computer.

## Run from source

### Requirements

- [Rust](https://rustup.rs/) (stable)
- [Node.js](https://nodejs.org/) with npm
- [Tauri's system prerequisites](https://tauri.app/start/prerequisites/) for your platform
- libmpv (see below)
- `ffmpeg`, only for downloading YouTube videos and MovieBox DASH streams
- On Windows, [`yt-dlp.exe`](https://github.com/yt-dlp/yt-dlp/releases/latest) and [`deno.exe`](https://github.com/denoland/deno/releases/latest) in `app/src-tauri/lib/`, for YouTube. Elsewhere, install both so they are on `PATH`.

### libmpv

| Platform | Setup |
| :--- | :--- |
| Windows | Get `libmpv-2.dll` from the `mpv-dev-x86_64` archive of an [mpv Windows build](https://github.com/shinchiro/mpv-winbuild-cmake/releases) and put it in `app/src-tauri/lib/`. |
| macOS | `brew install mpv` (untested) |
| Linux | Install your distribution's libmpv package, such as `libmpv2` (untested) |

If the library lives somewhere else, set `MOVIEBOX_LIBMPV` to its full path.

### Start the app

```bash
cd app
npm install
npm run tauri dev
```

In Windows PowerShell, use `npm.cmd` if script execution is blocked.

## Build the Windows installer

With `libmpv-2.dll`, `yt-dlp.exe`, and `deno.exe` in place:

```bash
cd app
npm install
npm run tauri build
```

The installer is written to `target/release/bundle/nsis/`. It includes libmpv, yt-dlp, and Deno, so people who install it don't need to set anything up. YouTube changes often: if it stops working, update `yt-dlp.exe` and rebuild, or run `yt-dlp -U` in the install folder. It is not code-signed, so Windows SmartScreen may warn: choose **More info**, then **Run anyway**.

## Watch parties

1. Open **Watch party**, enter a name, and choose **Create a room**.
2. Send the room code to your friends. They enter it and choose **Join room**.
3. Play something. The others are invited to open the same title and pick their own source.

Everyone needs this app. Rooms run over the [Syncplay](https://syncplay.pl/) protocol, using the public server `syncplay.pl:8999` by default; you can enter another server on the same page.

- The server, and anyone with your room code, can see your chosen name and what you are playing. Stream links are not sent.
- Sources of different lengths may not line up. The app warns you when it sees this.
- Live TV is not synced.

## Player shortcuts

| Key | Action |
| :--- | :--- |
| `Space` | Play or pause |
| `←` / `→` | Seek 10 seconds |
| `↑` / `↓` | Volume |
| `M` | Mute |
| `F` | Fullscreen |
| `Esc` | Leave fullscreen |

## Development

```text
src/              shared Rust core (providers, downloads, history, watch party)
src/engine/       logic used by the desktop app
app/src/          Svelte interface
app/src-tauri/    Tauri backend and libmpv player
```

```bash
cargo test                                   # core tests
cargo clippy --workspace --all-targets
cargo test --test party_live -- --ignored    # connects to a public Syncplay server
cd app && npm run check && npm run build
```

The original terminal interface is still in the repository and runs with `cargo run`. The guides in [`docs/`](docs/) describe that version; the pages on [providers](docs/providers.md) and [Stremio addons](docs/addons-mode.md) are also useful background for the app.

## Sponsors

Want to feature your brand or product here? Contact [et6253013@gmail.com](mailto:et6253013@gmail.com).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## Privacy

No telemetry, analytics, or tracking. History, favorites, and settings stay on your computer. The app connects to the content providers and addons you use, and to a sync server only while you are in a watch party.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE).

## Disclaimer

MovieBox does not host or store media. It plays publicly available streams. Users must comply with local laws.
