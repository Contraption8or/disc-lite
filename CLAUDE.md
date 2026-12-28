# CLAUDE.md

Disc Lite: a deliberately minimal fork of Disc, rewritten in Rust with a
native egui UI (eframe 0.37, glow renderer). Read `README.md` for what's in
it and the file layout. Keep it simple — resist adding panels, settings,
or other features unless asked; that's what regular Disc is for.

## Commands
- `cargo build` — the check to run after changes
- `cargo build --release` — the shipped exe (`target/release/disc-lite.exe`;
  fat LTO, takes a few minutes)
- `DISC_LITE_DATA=<dir>` runs against a throwaway settings folder
`cargo test` runs the unit tests (folders, connector, Claude setup, updater, waveform).

`DISC_LITE_DATA=<empty dir> cargo test shots -- --ignored` runs the real app
headless on a made-up library, clicks through it, and writes PNGs of every
theme and dialog to `<dir>/shots` (`src/shots.rs`). Look at them after any UI
change; it needs no window and never touches the real settings.

`DISC_LITE_DATA=<another empty dir> cargo test shots_behaviour -- --ignored`
uses the app with fake keys and clicks (selection, queue, search, drops,
re-linking) and checks what happens. It changes settings and files, so it
needs a folder of its own: skip it (`--skip behaviour`) in the command above.

## Things that aren't obvious
- A fill on a track row means selected; the accent (bar, name, waveform)
  means playing. `track_lead` is the row the keyboard acts on.
- Space always pauses while something plays, even with another row selected.
- `rebuild_if_needed` is the only place the list is built. To move it, set
  `reveal` (a track id) or `scroll_top`; a changed order sets `queue_dirty`
  so the queue follows.
- The waveform sits on top of the row, so anything the row reacts to (menu,
  drag) has to be hooked to both responses.
- `folders::moved_files` pairs up files after a folder is re-linked;
  `moved_from` holds the old place until something matches.
- FLAC is left out on purpose: Adobe doesn't list it as a Premiere import
  format, and dragging into Premiere is the point.
- `window.rs` works in physical pixels through Win32, because egui's points
  mean different things on monitors with different scaling.
- Outline icons share a 16×16 grid and one line weight (`icons::Grid`); draw
  them at 16 unless there's no room. `shots_icons` draws them all.
- All state lives in `DiscApp` (`src/app.rs`); the `ui_*` modules collect
  clicks into an `Action` list and apply them after drawing, which keeps the
  borrow checker out of the way.
- Scanning, watching, and waveform decoding all run on background threads and
  report back over channels; the UI thread never touches the disk in a frame
  except for small settings writes (debounced).
- The app only repaints on input or while something moves; during playback
  it's ~30fps focused, 4fps unfocused. Keep it that way.
- Drag-out (`dragout.rs`) runs Windows' blocking OLE drag loop inside a
  frame. egui never sees the mouse release, so `raw_input_hook` injects one.
- Row hover uses `ui.rect_contains_pointer(rect)`, not `resp.hovered()`:
  hovered() goes false over a child button (×, heart), which made those
  buttons flicker out from under the click.
- Removing or moving folders must only change Disc's own list — never files
  on disk.
- The eframe `wgpu` default renderer doubled memory use; it's `glow` on
  purpose.
- Updates (`update.rs`) are checked once at launch (silently; a failed
  check shows nothing). They read GitHub's latest disc-lite release and pick
  its first `.exe` asset, so every release must attach the exe. Version
  comes from `Cargo.toml` — bump it before building a release. The swap
  renames the running exe to `.old` (Windows allows renaming, not
  overwriting), or `.old2`, `.old3`... when an older copy is still
  running from `.old` (Claude keeps `disc-lite --mcp` alive across
  updates). Each launch deletes whichever leftovers are no longer running.
- A theme is a `ThemeSpec` (background colors, angle, strength, accent,
  dark/light); `Palette::derive` works out every other color and guarantees
  contrast (tests cover extreme picks). A new built-in theme is one line in
  `theme::builtins()`; a new color is a field on `Palette`, set in `derive`,
  plus its accessor fn. Colors are functions (`theme::TEXT()`), not
  constants, so a switch applies next frame.
- The backdrop (solid or gradient) is painted once in `DiscApp::ui`, behind
  everything. Panels have no fill; surfaces (`CARD`, `FIELD`, `HOVER`,
  `ACTIVE`, `BORDER`) are see-through layers over it. Only `POPUP` is solid.
  Filling a panel with a solid color would cut a hole in the gradient.
- Wheel events never reach egui directly: `scroll::Glide` swaps them for its
  own movement in `raw_input_hook`. A new scrolling list needs a case in
  `scroll_area_under_pointer`, and a new popup its rect there and in the
  sidebar's `over_menu`.
- The look is squared-off and dense on purpose: `theme::RADIUS` (4) for
  controls, `PANEL_RADIUS` for panels, hairlines between rows, sentence-case
  labels, and the accent only on the primary button and the playing track.
- The theme editor (`ui_theme.rs`) previews by calling `theme::apply` without
  touching settings; only Save writes to `settings.custom_themes`. A bad
  color in the settings file loads as gray — an error there would make
  `persist::load` return None and look like a first launch.
- The window is undecorated; `titlebar.rs` draws the title bar. Moving
  goes through `ViewportCommand::StartDrag` (Windows' own move loop, so
  edge-snapping works), edges resize via `BeginResize`, and maximized
  windows need no extra inset (checked against a real screen capture —
  `GetWindowRect` includes the invisible shadow, which is misleading).
- winit leaves a 1px non-client strip at the top of frameless-with-shadow
  windows (its shadow hack). `titlebar::no_top_gap` swaps in a window proc
  that answers WM_NCCALCSIZE with "client = whole window" (except when
  maximized) and gets the shadow via a 1px *bottom* DWM frame extension
  instead (a top one would make DWM draw a caption).
- The Claude connector has three parts. `connector.rs` is in the app: a
  127.0.0.1 listener (random port + token, advertised in `connector.json` in
  the data folder) answering from a `Snapshot` the app publishes on every
  view rebuild, so Claude still gets answers while Disc is minimized (eframe
  may not run frames then). Renames happen on the bridge thread, which then
  sends `Event::Renamed` so the app carries favorites, removed tracks, the
  queue and waveforms over to the new paths, and records an undo step.
  `mcp.rs` is `disc-lite --mcp`, the stdio MCP server Claude launches. It
  proxies to the bridge, starts Disc if it isn't open, and reads tags
  (lofty) in its own process. `claude_setup.rs` writes only our
  `mcpServers.disc-lite` entry into the Claude app's config (the
  Microsoft Store build reads it from `Packages\Claude_*\LocalCache\Roaming\Claude`)
  and Claude Code's `~/.claude.json`, keeping key order (serde_json
  `preserve_order`) and making a one-time `.before-disc-lite` backup.
  Claude can only rename tracks that are already in Disc.
- Ctrl+Z is one stack (`UndoStep`) covering remove, restore and rename
  (rename undo includes Claude's whole batch).
- A directory can be both an added folder and a scanned subfolder of
  another added folder (Add folder inside… on a real subdirectory). The
  deepest added folder owns those tracks; `tree::build_model` drops them
  from the outer folder (`nested_added_dirs`) so the tree doesn't show the
  directory twice.
- Song tags live in `settings.tags` ({ track path: [tag] }, logic in
  `tags.rs`, dialog and row chips in `ui_tags.rs`). Like favorites they're
  keyed by path, so `apply_renames` moves them. Search (`search.rs`)
  matches names, tags and folders, and the connector's `list_tracks` includes them as `disc_tags`.
