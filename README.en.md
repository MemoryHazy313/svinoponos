# SvinoPonos

[Русский](README.md) · **English**

SvinoPonos is a free navigator and companion app for **Silver Palace**. It shows where the nearest chest,
lost package, safe or puzzle is, points you to it with an arrow drawn right over the game, and remembers what
you have already collected. It comes with an interactive city map holding every known point, and keeps a
separate progress log for each account.

I built it for myself, to finish the city to 100% without keeping a browser map open on the side. Feel free to
use it: the app is free and the source code is open.

## How it works, honestly

SvinoPonos simply looks at the screen the way you do: at the minimap, the UID in the corner and the reward
pop-ups. That is all it touches:

- it never reads the game's memory or interferes with its process;
- it never presses anything for you;
- it never saves screen frames — they stay in memory only;
- it only goes online to check for updates, and only if you allow it (see "Updates").

This is an unofficial fan project. The game and everything related to it belong to its developers, so please
read the game's rules yourself.

> The first versions (1.x) were written in Python. Since 2.0 the app has been completely rewritten in Rust: one
> fast exe with a new interface that barely loads your PC while you play.

## Installation

1. Download `SvinoPonos-2.1.5-windows-x64.zip` from **Releases**.
2. Extract the whole archive into any folder. Keep `onnxruntime.dll` and the `models` folder next to
   `svinoponos.exe` — UID reading and auto-marking need them.
3. Run `svinoponos.exe`.

Requires 64-bit Windows 10 (2004 or newer) or 11. Nothing else to install: the markers database (1566 points,
108 of them unconfirmed) and the city map are built into the app. On first launch it unpacks them into the `data`
folder next to `svinoponos.exe`, where your settings and progress logs live too.

### Where the data lives

Everything the app keeps is in the `data` folder next to the exe (next to `models`): `config.json` — settings,
`markers_merged.csv` — the markers database, `map` — map tiles (the app takes the map size from them, so the map can grow in any direction), `profiles` — your progress logs and their
backups, plus `exploration.json`, `merge_report.txt` and the app log. You can open and edit these files in any
text editor while the app is closed. Quick way to open the folder: "⋯" → "Open data folder".

- If you extract the app somewhere it can't write without admin rights (for example `Program Files`), the data
  goes to `%LOCALAPPDATA%\SvinoPonos` instead.
- On first launch the app looks for your previous data and asks whether to copy it into `data`. It first checks
  the `data` folder of the copy you played with last; its address is in `%LOCALAPPDATA%\SvinoPonos\ПЕРЕЕХАЛО.txt`
  ("moved"). If the data is no longer there, the app tells you and lets you choose: take the older data from
  `%LOCALAPPDATA%\SvinoPonos` (where versions before 2.1.5 kept it) or move nothing. The previous folder stays as it
  is, and the note now points to the new copy. "No" starts with clean settings.
- To move the app to another PC together with your progress, just copy the whole app folder.
- The `profiles` folder contains your UID (the file names are UIDs). Don't send it to anyone or share it
  together with the app.

## Usage

Switch the game to "Borderless window". On first launch a wizard helps you pick the screen areas.

Then it is simple: choose a route on the left, press **Start** and go back to the game. Your profile is picked
up automatically by UID. An arrow with the distance to the target appears over the game, and the minimap shows
the route points and a line to the nearest one. Pick up a chest or a package and the point is marked by itself,
even mid-flight. If the app gets it wrong, press **Undo** (Ctrl+Z) or mark the point as not collected again.

More things it can do:

- **Routes.** "Most efficient way to 100%" only leads you through what actually counts toward district
  progress. There are also "100% exploration", "Chests", "Chests and postboxes" and more.
- **Order.** "Efficient route" — a short path through all points, or "Nearest point".
- **Map layers.** "Surface", "Sewer" or both at once.
- **Collected points** can be hidden or shown, and a point marked by mistake can be returned.
- **The arrow** is yours to tune: style, size, colour, opacity and position on screen — for example right above
  your character. Right-click the arrow button in the header to open its settings.
- **Fresh points.** "⋯" → "Update points from browser cache…" picks up data from the community map sites you
  have already opened in your browser. The app itself downloads nothing. See how below.
- **Unconfirmed points.** Points that disappeared from the tracker or are disputed there are not deleted, but they
  stay out of the regular routes. Visit them separately with the "Unconfirmed" route.

### How to update the points

1. Open all three sites in a browser (Chrome, Yandex, Opera / Opera GX, Edge, Brave, Vivaldi or Firefox) and wait
   until the map on each one has fully loaded:
   - [silverpalacetracker.com/en/map](https://silverpalacetracker.com/en/map): the main database of points and chests;
   - [silverpalacegame.wiki/tools/interactive-map](https://silverpalacegame.wiki/tools/interactive-map): sewer
     floors and points;
   - [silverpalace.life/database/exploration](https://silverpalace.life/database/exploration): safe codes and the
     City Exploration table.
2. Back in the app: "⋯" → "Update points from browser cache…" → "Update".
3. The app shows what it found on each site. If a site is missing from the cache, it says what was not updated
   because of that: open that page again and retry. The previous database is kept as a backup, and your
   "collected" marks are kept.

### How to update the map

If the city grew in the game, take the new map from the tracker: "⋯" → "Update the map from the tracker…".

1. Open [silverpalacetracker.com/en/map](https://silverpalacetracker.com/en/map) in a browser (not in incognito
   mode), wait for it to load and zoom out so that the whole city is visible.
2. Press "Check cache". The app finds the map in the browser cache and compares it with its own. If something is
   missing, it tells you what and what to do.
3. "Move the map" replaces only the map tiles; the previous map is kept in `data\map.bak-…`. If the city grew to the
   left or up, the app finds the shift itself and offers to move the markers by it (the database is backed up,
   collected marks do not change).
4. Then the wizard offers to update the markers: from the browser cache or from a `markers.json` you saved, with
   separate tips for Chrome, Yandex Browser, Opera GX, Edge and Firefox.

Hotkeys (all with Ctrl+Alt): F8 — Collected, F9 — Postpone, F10 — Not there, F6 — Un-collect, F7 — Start / Stop,
F11 — arrow, F12 — minimap. Change them on the **Hotkeys** tab: F1–F24, the numpad and the side mouse buttons
all work. Hotkeys are only active while the game is focused, so they never get in the way of other apps.

The interface language — English or Russian — is switched in "⋯" → "Language / Язык".

Tip: don't share your profiles or screenshots where your UID is visible.

## Updates

Checking for updates is the only reason the app ever goes online, and it stays off until you allow it. On the
first start the app asks: "Check for updates on GitHub?".

- **If you allow it**, at startup and no more than once a day the app makes one request to `api.github.com`
  (the latest release of this repository). The request says nothing about you: only the app version in the
  `User-Agent` header.
- **If a new version is out**, a window shows its notes with "Update", "Later" and "Skip this version". Nothing
  is downloaded until you press "Update".
- **"Update"** downloads the release archive and its checksum file from `github.com` (GitHub serves files from
  its `*.githubusercontent.com` servers) into the `update` folder next to the app, verifies the SHA-256,
  replaces the program files and restarts. The `data` and `profiles` folders are left alone; in `models` only
  the files that came in the archive are replaced. If anything fails halfway, the old files are put back.
- **To turn it off**: "⋯" → "Check for updates at startup". "Check for updates now" is there too and works
  even with automatic checks off, because you press it yourself.

The choice is stored in `config.json` under `updates`: `"check": true` / `false` (`null` means not asked yet).

## Where the points come from

The points are gathered from open community maps:

- [silverpalacetracker.com](https://silverpalacetracker.com) — the base data;
- [silverpalace.gg](https://silverpalace.gg) — earlier: points, streets and map tiles. The app no longer reads it, but
  what was already taken from it stays in the database;
- [silverpalacegame.wiki](https://silverpalacegame.wiki) — points and sewer floors;
- [silverpalace.life](https://silverpalace.life) — safe codes and "City exploration" tasks.

Duplicate points from different sources are merged, and your "collected" marks move to the point that stays.
Many thanks to everyone who builds these maps.

## Building from source

The source code lives in the `rust` folder. You need Rust: `winget install -e --id Rustlang.Rustup`.

1. Take the models from the release archive and put them into `rust\models`, and put `onnxruntime.dll` and
   `onnxruntime_providers_shared.dll` into `rust\ort`.
2. Run `build_rust.bat`: it builds the app, runs the tests, puts everything into `rust_bin` and packs the
   release archive into `dist\SvinoPonos-<version>-windows-x64.zip`. The report goes to `rust_build_log.txt`.
3. `ui.bat` starts the window; `live.bat` checks screen reading in the game without writing to your log.

Tests also run on Linux: `cd rust && cargo test --release`.

**Publishing a release.** Next to the archive `build_rust.bat` writes `SvinoPonos-<version>-windows-x64.zip.sha256`
(a "hash  file_name" line). Attach **both files** to the GitHub release: without the `.sha256` the app will not
install the update by itself and will offer a manual download instead. The release tag is `v<version>` (as in
`rust/Cargo.toml`) and the archive name must end with `windows-x64.zip`. README.txt and component licenses for
the archive can be put into `rust\release\*.txt`; they are packed into the archive.

Where to start reading the code:

- `rust/src/locator.rs` — position from the minimap;
- `rust/src/ocr.rs` — UID and reward recognition;
- `rust/src/worker.rs`, `collect.rs` — background screen reading and auto-marking;
- `rust/src/navigation.rs`, `planner.rs` — target choice and route order;
- `rust/src/importer.rs`, `browser_cache.rs` — merging databases and reading the browser cache;
- `rust/src/updater.rs` — updates from GitHub Releases;
- `rust/src/ui/` — the window, the map and the in-game overlays.

## License

MIT — use it, change it and share it freely. Third-party components and their licenses are listed in
`THIRD-PARTY-NOTICES.txt` inside the release archive.
