# Disc Lite

A stripped-down version of [Disc](https://github.com/Contraption8or/Disc): just your music
folders, waveform rows, and drag-to-Premiere. No panels, collections,
or timers.

Version 2 is a ground-up rewrite in Rust with a fully native UI (egui), so
there's no browser engine inside: one ~7.5 MB `.exe`, a window in about a
quarter of a second, and a fraction of the Electron version's memory.

## What's in it

- **One fixed-width folder column** on the left (260px, never resizes with the
  window): *All Music*, *Favorites*, then a VS Code-style folder tree. The
  folder icon with `+` adds folders (multi-select); double-click a folder to
  rename it; hover for `×` to remove it (files on disk are never touched).
  Right-click a folder → *Add Folder Inside…* to pick folders on disk that
  show nested under it (the picker opens in that folder, and its "New folder"
  button makes a fresh one), or *Change Linked Folder…* to point a folder at a
  different directory while keeping its place in the tree.
- **Move folders around** by dragging: drop on the top/bottom edge of a row to
  put it before/after, on the middle to nest it inside. Hovering a collapsed
  folder opens it; `Esc` cancels. Shift/Ctrl-click to select several, then
  drag them together or remove them all from Disc. Moves only change Disc's
  list — nothing on disk moves.
- **Track list** with a waveform per row. Click the waveform to seek, **drag
  it out onto Premiere's timeline** (or Explorer, a DAW, ...), heart to
  favorite, right-click for Rename / Copy File Path / Reveal in Explorer /
  Remove from Disc (hides it; the file stays put, `Ctrl+Z` brings it back) /
  Delete (to the Recycle Bin). Removed tracks are listed under *Removed* in
  the sidebar, with Restore per track or *Restore all*. Shift+click a play
  button to start the song from the beginning. *Sort* (next to Import)
  orders the list by name, date modified, size or type; pick the same one
  again to reverse it. The choice is remembered.
- **Play** whatever's shown, with a bottom bar (prev, play, next, loop,
  shuffle, volume, pin on top). Play follows the Shuffle toggle; with it on,
  the queue reshuffles and keeps going at the end. Loop repeats the current
  track.
- **Tags**: right-click a song → *Edit Tags…* to label it ("epic", "intro",
  ...). Tags show as small chips on the row; click one to see everything
  with that tag. Tags follow a file when it is renamed. To tag several
  songs at once, select them (click, Ctrl+click, Shift+click, or Ctrl+A)
  and use *Tag N Songs* in the toolbar or right-click → *Edit Tags for N
  Songs…*; tags only some of them have show a count, and clicking one adds
  it to the rest. Right-click any tag chip → *Rename…* to rename it on
  every song (renaming it to a tag that already exists merges the two), or
  *Delete "tag" from All
  Songs…* to get rid of a tag everywhere (`Ctrl+Z` brings it back).
- **Search** across all music, by file name or tag. Drop audio files onto the window (or use
  *Import*) to copy them into the folder you're viewing.
- Keys: `Space` play/pause · `←`/`→` seek 5s · `↑`/`↓` volume · `S` shuffle · `L` loop · `Ctrl+Z` undo (remove, restore, rename, tag rename/delete) ·
  `Ctrl+F` or `/` search · in the track list: `Ctrl+A` select all, `Esc` clear selection · in the folder column: `Delete` remove selected,
  `Ctrl+A` select all, `Esc` clear selection.

**Settings** (bottom of the folder column): how far the mouse wheel moves the
track list and the folder list, how long they drift afterwards, an optional
boost for spinning the wheel fast, and the dot pattern behind the track list.
The panel stays open while you scroll, so changes can be tried right away.

**Themes**: the palette icon at the bottom of the folder column opens the
theme gallery: five solid themes (*Mono*, *Ink*, *Plum*, *Slate*, *Paper*) and
eight gradients that run behind the whole window. Click one to use it.

To make your own, click *New theme*, or point at any theme and click its
pencil to start from that one. The whole app previews your changes as you
make them:
- up to five background colors (two or more make a gradient), its
  direction, and how strong the colors are
- an accent color for buttons, the playing track and the waveform
- the eyedropper next to the color code picks a color from anywhere on the
  screen, in any app: click to take it, `Esc` or right-click to cancel
- *Dark* or *Light*, and *Surprise me* for a random set that goes together

Text always stays readable: Disc works out every other color from your
picks and adjusts them where needed. *Cancel* or `Esc` goes back to how it
was; *Save* keeps the theme under *Your themes*, where the pencil edits or
deletes it.

**Claude**: the sparkle icon next to the palette connects Disc Lite to
Claude (the Claude app and/or Claude Code, whichever are installed). Once
connected and Claude has been restarted, you can ask Claude things like
*"rename every song in this folder to Title - Artist"*. Claude sees your
folders and each song's title/artist/album tags, and renames the files.
"This folder" means whatever Disc is showing. Favorites and waveforms
follow the renamed files, and `Ctrl+Z` in Disc undoes Claude's whole batch.
Claude can only rename tracks that are in Disc, and it can't delete
anything. If Disc isn't open when Claude asks, it opens itself. Under the
hood, Claude starts `disc-lite.exe --mcp` (an MCP server), which talks to the
running app over a local-only connection.

**Updates**: Disc Lite quietly checks GitHub for a newer release when it
launches. If there is one, an *Update to X* button appears at the bottom of
the folder column: one click downloads it,
swaps it in for the running exe, and restarts Disc Lite (if the exe's folder
isn't writable, it opens the download page instead).

On first launch it imports folders, favorites, the folder arrangement,
volume, and shuffle from the old Electron Disc Lite (read-only — the old app's
data is left as it was).

## Build

Needs a Rust toolchain (`rustup`, stable).

```
cargo run              # debug build
cargo build --release  # target/release/disc-lite.exe — the whole app
```

Settings live in `%APPDATA%\Disc Lite\disc-lite-settings.json`, waveform
peaks in `waveforms.cache` next to it. Set `DISC_LITE_DATA` to a folder to
run against a throwaway profile instead.

## Layout

- `src/main.rs` — window setup
- `src/app.rs` — all app state and behavior (library, playback queue,
  folders, files, shortcuts, saving)
- `src/ui_sidebar.rs`, `src/ui_tracks.rs`, `src/ui_player.rs` — the three
  areas of the window
- `src/tree.rs` — the folder tree model and moves (same `placement`/`order`
  format the Electron version used)
- `src/library.rs` — background scanning, file watching, file operations
- `src/waveform.rs` — background waveform decoding + disk cache
- `src/audio.rs` — playback (rodio); `src/dragout.rs` — native drag-out
- `src/migrate.rs` — one-time import from the Electron version
- `src/update.rs` — update check at launch and the in-place exe swap
- `src/connector.rs` — the app's local bridge for Claude; `src/mcp.rs` —
  the `--mcp` server Claude runs; `src/claude_setup.rs` — the Connect button
- `src/tags.rs`, `src/ui_tags.rs` — song tags and the Edit Tags dialog
- `src/scroll.rs` — mouse wheel speed, drift and boost;
  `src/ui_settings.rs` — the Settings panel
- `src/eyedropper.rs` — picking a color off the screen
- `src/theme.rs` — themes and the colors worked out from them;
  `src/ui_theme.rs` — the theme gallery and editor
- `examples/icon.rs` — draws the app icon (`cargo run --example icon`)
- `src/icons.rs`, `src/widgets.rs` — painted icons, shared widgets
- `src/shots.rs` — test only: draws the app into PNGs without a window
