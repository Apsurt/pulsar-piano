# Pulsar

A piano app: MIDI keyboard in, sound out. Tauri 2 shell, Rust engine, Svelte 5 UI.

## Architecture rule: audio never touches the webview

```
MIDI device ──midir──► lock-free queue ──► audio thread (cpal) ──► speakers
UI (webview) ◄── throttled note events ──┘
UI ──commands──► engine control (instrument, volume, …)
```

```
crates/engine/   MIDI, audio, instruments. Pure Rust, no Tauri dependency
crates/song/     Song model, MIDI import, song library (JSON in app data)
crates/score/    Sheet music: a song written out for LilyPond, and its drawing read back
src-tauri/       Tauri commands/events, thin shell around engine and songs
ui/              Svelte 5 + Vite + TS frontend
```

## Develop

Needs Rust (stable) and Node (LTS).

```bash
npm install
npm run dev        # runs "Pulsar (Dev)", id com.apsurt.pulsar.dev
```

Dev and release builds use different bundle identifiers, so they have separate app data
and settings and can be installed side by side. User content (sounds, settings) always lives
in `app_data_dir()`, never next to the binary.

Other scripts: `npm run check` (svelte-check), `npm run build:dev` (installable dev build).
`npm run build` produces a signed release build and needs the signing key env vars below.

## Sheet music

MIDI only says when keys go down and up. `crates/score` works out the rest (note values, bars, voices, clefs,
key signatures, note names), writes it as [LilyPond](https://lilypond.org) source and runs LilyPond on it.
Noteheads and bar lines are drawn in colours that are really numbers, which is how the app knows where each note
ended up and can follow the song across the page (`src/ink.rs`).

LilyPond (GPL, a separate program) ships inside the app as one archive, unpacked into the app's cache folder the
first time sheet music is opened. `npm run lilypond` downloads it for the platform being built; `npm run dev` and
the builds do that by themselves. To change its version, change it and the checksums in `scripts/lilypond.mjs`.

To see what a song turns into without the app:

```bash
cargo run -p pulsar-score --example engrave -- src-tauri/resources/lilypond.tar.gz out song.json
```

## Sounds and plugins

A new install has only the built-in synth. The Sound panel offers a grand piano to download (`src-tauri/src/piano.rs`:
[YDP Grand](https://freepats.zenvoid.org/Piano/acoustic-grand-piano.html) by FreePats, CC BY 3.0); any other `.sf2`
can go in the sounds folder.

CLAP and VST3 instruments are found in their standard folders, and remembered in the cache folder until their files
change. The Mac app is built without the hardened runtime: with it, macOS won't let an app that isn't notarized load
other companies' plugins.

## Release

```bash
npm version patch  # or minor / major: bumps package.json, commits, tags vX.Y.Z
git push --follow-tags
```

The `release` workflow builds Windows (NSIS, per-user), macOS (arm64 + x64) and Linux
(AppImage + deb) into a draft GitHub Release, then publishes it once every build has passed.
Installed apps poll `releases/latest/download/latest.json` for updates.

The app version comes from `package.json` only. The tag must match it, and CI checks that.
