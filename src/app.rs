use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::audio::Audio;
use crate::library::{self, Library, ScanResult};
use crate::model::TrackRef;
use crate::persist::{self, Settings};
use crate::model::{now_secs, tracks as n_tracks};
use crate::search::Query;
use crate::tree::{self, Model, parse_selection};
use crate::waveform::Waveforms;
use crate::widgets::{Confirm, ConfirmResult};
use crate::theme::ThemeSpec;
use crate::{migrate, theme};

/// One step of undo history (Ctrl+Z): removing/restoring tracks, renames,
/// and deleting a tag everywhere.
pub enum UndoStep {
    Removed(Vec<String>),
    Restored(Vec<String>),
    /// (old path, new path) per file. `by_claude` only changes the wording.
    Renamed { pairs: Vec<(PathBuf, PathBuf)>, by_claude: bool },
    /// A tag deleted from every song, and the songs that had it.
    TagDeleted { tag: String, tracks: Vec<String> },
    /// A tag renamed everywhere: each affected song's tags from before.
    TagsEdited { before: crate::tags::Before, what: String },
}

/// What a pending confirmation will do if accepted.
pub enum PendingConfirm {
    RemoveFolders(Vec<String>),
    DeleteTrack(TrackRef),
    /// Delete this tag from every song.
    DeleteTag(String),
    Update(crate::update::Release),
    /// Delete one of the user's own themes.
    DeleteTheme(String),
}

/// Sidebar-only UI state.
#[derive(Default)]
pub struct SidebarState {
    pub selected: HashSet<String>,
    pub anchor: Option<String>,
    /// (folder id, text being typed)
    pub editing: Option<(String, String)>,
    pub editing_focus_requested: bool,
    pub drag: Option<crate::ui_sidebar::TreeDrag>,
    /// Last known scroll position, and one to apply next frame (auto-scroll).
    pub scroll_offset: f32,
    pub scroll_to: Option<f32>,
    pub hover_expand: Option<(String, Instant)>,
    /// Whether the sidebar was the last thing clicked (gates Delete / Ctrl+A).
    pub focused: bool,
}

pub struct DiscApp {
    pub settings: Settings,
    pub expanded: HashSet<String>,
    pub favorites: HashSet<String>,
    /// Tracks removed from Disc (not from disk), and the undo history for that.
    pub hidden: HashSet<String>,
    undo: Vec<UndoStep>,

    pub folder_tracks: HashMap<String, Vec<TrackRef>>,
    pub missing: HashSet<String>,
    pub model: Model,
    model_dirty: bool,
    pub all_tracks: Vec<TrackRef>,
    pub removed_tracks: Vec<TrackRef>,
    pub view: Vec<TrackRef>,
    view_dirty: bool,

    /// "all" | "favorites" | "recent" | "removed" | a tree node key
    pub active: String,
    pub search: String,
    /// The search looks only in `active` instead of in everything.
    pub search_here: bool,
    pub search_focus_requested: bool,

    pub library: Library,
    pub waves: Waveforms,
    pub audio: Option<Audio>,
    pub current: Option<TrackRef>,
    pub queue: Vec<String>,
    pub queue_index: Option<usize>,
    pub pinned: bool,
    pub muted_volume: Option<f32>,

    pub sb: SidebarState,
    /// The theme picker popup in the folder column footer.
    pub theme_menu_open: bool,
    /// Where that popup was last drawn (None while closed).
    pub theme_menu_rect: Option<egui::Rect>,
    /// The theme being made or edited in that popup, if any.
    pub theme_editor: Option<crate::ui_theme::ThemeEditor>,
    /// The "Connect to Claude" popup, next to the theme icon.
    pub ai_menu_open: bool,
    /// The Settings panel, and where it was last drawn.
    pub settings_open: bool,
    pub settings_rect: Option<egui::Rect>,
    glide: crate::scroll::Glide,
    /// Songs in each folder of the tree, subfolders included.
    pub folder_counts: HashMap<String, usize>,
    pub ai_menu_rect: Option<egui::Rect>,
    /// The Claude apps found on this computer (refreshed when it opens).
    pub ai_targets: Vec<crate::claude_setup::Target>,
    /// The local bridge Claude reaches Disc through (see connector.rs).
    pub bridge: Option<crate::connector::Bridge>,
    /// The colors the native window frame was last given.
    titlebar_colors: Option<(egui::Color32, egui::Color32)>,
    /// (track id, text being typed)
    pub renaming: Option<(String, String)>,
    /// The Edit Tags dialog, while open.
    pub tag_editor: Option<crate::ui_tags::TagEditor>,
    /// The Rename Tag dialog, while open.
    pub tag_rename: Option<crate::ui_tags::TagRename>,
    /// Selected songs in the track list (by id), and where a Shift+click
    /// range starts.
    pub track_sel: HashSet<String>,
    pub track_anchor: Option<String>,
    /// The row the arrow keys move on from: the last one selected.
    pub track_lead: Option<String>,
    /// Scroll the track list to this song, or to the top, next frame.
    pub reveal: Option<String>,
    pub scroll_top: bool,
    /// Where the track list is scrolled to, and how tall it is.
    pub track_scroll: (f32, f32),
    /// Holding an arrow key: the song to play once it settles.
    play_soon: Option<(String, Instant)>,
    /// Songs that wouldn't play.
    pub unplayable: HashSet<String>,
    /// The Length sort is waiting for songs to be looked at.
    awaiting_lengths: bool,
    /// The order of the list changed; the queue should follow.
    queue_dirty: bool,
    /// Folders just linked to another place: id -> where they were.
    moved_from: HashMap<String, String>,
    was_focused: bool,
    pub renaming_focus_requested: bool,
    pub confirm: Option<(Confirm, PendingConfirm)>,
    pub toast: Option<(String, Instant)>,

    settings_dirty_at: Option<Instant>,
    last_cache_save: Instant,
    /// Our own drag-out can land back on our window; ignore that "drop".
    pub ignore_drops_until: Instant,
    /// After a native drag-out, the button release happened inside Windows'
    /// drag loop where egui couldn't see it; feed one in next frame.
    pub inject_release: bool,
    pub updater: crate::update::Updater,
    /// Set once an update is in place: started after we save and exit.
    restart_into: Option<PathBuf>,
    rng: u64,
}

impl DiscApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = cc.egui_ctx.clone();
        ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(egui::SystemTheme::Dark));

        // First launch: bring over the old Disc Lite's setup if it exists.
        let (settings, imported) = match persist::load() {
            Some(s) => (s, false),
            None => match migrate::import_from_electron() {
                Some(s) => (s, true),
                None => (Settings::default(), false),
            },
        };
        if imported {
            persist::save(&settings);
        }
        theme::install_fonts(&ctx);
        theme::apply(&ctx, &settings.theme_spec(&settings.theme));
        if let Some(place) = settings.window {
            crate::window::restore(cc, place);
            if place.maximized {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            }
        }
        let pinned = settings.pinned;

        let audio = Audio::new().ok();
        if let Some(a) = &audio {
            a.set_volume(settings.volume);
        }

        let mut app = Self {
            expanded: settings.expanded.iter().cloned().collect(),
            favorites: settings.favorites.iter().cloned().collect(),
            hidden: settings.hidden.iter().cloned().collect(),
            undo: Vec::new(),
            settings,
            folder_tracks: HashMap::new(),
            missing: HashSet::new(),
            model: Model::default(),
            model_dirty: true,
            all_tracks: Vec::new(),
            removed_tracks: Vec::new(),
            view: Vec::new(),
            view_dirty: true,
            active: "all".into(),
            search: String::new(),
            search_here: false,
            search_focus_requested: false,
            library: Library::new(ctx.clone()),
            waves: Waveforms::new(ctx.clone(), persist::waveform_cache_path()),
            audio,
            current: None,
            queue: Vec::new(),
            queue_index: None,
            pinned,
            muted_volume: None,
            sb: SidebarState::default(),
            theme_menu_open: false,
            theme_menu_rect: None,
            theme_editor: None,
            ai_menu_open: false,
            settings_open: false,
            settings_rect: None,
            glide: Default::default(),
            folder_counts: HashMap::new(),
            ai_menu_rect: None,
            ai_targets: Vec::new(),
            bridge: crate::connector::Bridge::start(ctx.clone()),
            titlebar_colors: None,
            renaming: None,
            tag_editor: None,
            tag_rename: None,
            track_sel: HashSet::new(),
            track_anchor: None,
            track_lead: None,
            reveal: None,
            scroll_top: false,
            track_scroll: (0.0, 0.0),
            play_soon: None,
            unplayable: HashSet::new(),
            awaiting_lengths: false,
            queue_dirty: false,
            moved_from: HashMap::new(),
            was_focused: true,
            renaming_focus_requested: false,
            confirm: None,
            toast: if imported {
                Some(("Imported your folders and favorites from the previous Disc Lite".into(), Instant::now()))
            } else {
                None
            },
            settings_dirty_at: None,
            last_cache_save: Instant::now(),
            ignore_drops_until: Instant::now(),
            inject_release: false,
            updater: crate::update::Updater::new(),
            restart_into: None,
            rng: seed(),
        };
        if app.audio.is_none() {
            app.show_toast("No audio output device found — playback is unavailable");
        }
        app.sync_folders();
        if app.pinned {
            app.apply_pin(&ctx);
        }
        // Quietly look for a newer release; the footer shows an Update
        // button only if there is one.
        app.updater.check(&ctx);
        app
    }

    // --- Bookkeeping ------------------------------------------------------

    pub fn mark_settings_dirty(&mut self) {
        self.settings.expanded = self.expanded.iter().cloned().collect();
        self.settings.favorites = self.favorites.iter().cloned().collect();
        self.settings.hidden = { let mut h: Vec<String> = self.hidden.iter().cloned().collect(); h.sort(); h };
        self.settings_dirty_at = Some(Instant::now());
    }

    #[cfg(test)]
    pub fn mark_view_dirty(&mut self) {
        self.view_dirty = true;
    }

    pub fn show_toast(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
    }

    /// Watches + scans every folder, stops watching removed ones.
    fn sync_folders(&mut self) {
        let pairs: Vec<(String, String)> =
            self.settings.folders.iter().map(|f| (f.id.clone(), f.folder_path.clone())).collect();
        for id in self.library.sync_watches(&pairs) {
            if let Some(f) = self.settings.folders.iter().find(|f| f.id == id) {
                self.library.scan(&f.id, &f.folder_path);
            }
        }
        let live: HashSet<&String> = self.settings.folders.iter().map(|f| &f.id).collect();
        self.folder_tracks.retain(|id, _| live.contains(id));
        self.missing.retain(|id| live.contains(id));
        self.model_dirty = true;
    }

    fn rescan(&self, folder_id: &str) {
        if let Some(f) = self.settings.folders.iter().find(|f| f.id == folder_id) {
            self.library.scan(&f.id, &f.folder_path);
        }
    }

    fn drain_scans(&mut self) {
        while let Ok(ScanResult::Scanned { folder_id, tracks }) = self.library.results.try_recv() {
            if !self.settings.folders.iter().any(|f| f.id == folder_id) {
                continue;
            }
            match tracks {
                // Unreachable: keep the last-known tracks, just flag it.
                None => {
                    self.missing.insert(folder_id);
                }
                Some(t) => {
                    if self.missing.remove(&folder_id) {
                        self.library.rewatch(&folder_id);
                    }
                    self.carry_over(&folder_id, &t);
                    // Files that were written to since: their waveform and
                    // length are out of date. (Ones that couldn't be read
                    // get another try too: they may have been mid-copy.)
                    let before: HashMap<&String, (u64, u64)> =
                        self.folder_tracks.get(&folder_id).into_iter().flatten().map(|t| (&t.id, (t.size, t.modified))).collect();
                    for t in &t {
                        let changed = before.get(&t.id).is_some_and(|b| *b != (t.size, t.modified));
                        if changed || self.waves.failed(&t.id) {
                            self.waves.forget(&t.id);
                            self.unplayable.remove(&t.id);
                        }
                    }
                    self.folder_tracks.insert(folder_id, t);
                }
            }
            self.model_dirty = true;
        }
    }

    /// The first scan of a folder that was linked to another place: hearts,
    /// tags, removed tracks and so on move along to the same files there.
    /// Whatever has no match keeps waiting under its old path.
    fn carry_over(&mut self, folder_id: &str, found: &[TrackRef]) {
        let Some(old_root) = self.moved_from.get(folder_id).cloned() else { return };
        let Some(new_root) = self.settings.folders.iter().find(|f| f.id == folder_id).map(|f| f.folder_path.clone()) else { return };
        let ids: Vec<String> = found.iter().map(|t| t.id.clone()).collect();
        let stored = self
            .favorites
            .iter()
            .chain(&self.hidden)
            .chain(self.settings.tags.keys())
            .chain(self.settings.recent.iter().map(|u| &u.id));
        let pairs = crate::folders::moved_files(&old_root, &new_root, stored, &ids);
        // Still in Disc through another folder: those keep theirs as well.
        let kept: HashSet<&String> = self.folder_tracks.values().flatten().map(|t| &t.id).collect();
        for (old, new) in &pairs {
            let keep = kept.contains(old);
            for set in [&mut self.favorites, &mut self.hidden] {
                if set.contains(old) {
                    set.insert(new.clone());
                    if !keep {
                        set.remove(old);
                    }
                }
            }
            if !self.settings.tags.contains_key(new) {
                if let Some(t) = self.settings.tags.get(old).cloned() {
                    self.settings.tags.insert(new.clone(), t);
                    if !keep {
                        self.settings.tags.remove(old);
                    }
                }
            }
            if !self.settings.recent.iter().any(|u| u.id == *new) {
                self.settings.recent.iter_mut().filter(|u| u.id == *old).for_each(|u| u.id = new.clone());
            }
        }
        // Nothing matched: probably the wrong folder. If it's linked again,
        // look from where the files really were.
        if !pairs.is_empty() {
            self.moved_from.remove(folder_id);
            self.mark_settings_dirty();
        }
    }

    /// Is `active` one of the built-in lists, not a folder?
    pub fn is_builtin_list(key: &str) -> bool {
        matches!(key, "all" | "favorites" | "recent" | "removed")
    }

    /// The songs in the list that's open on the left, in folder order.
    fn active_tracks(&self) -> Vec<TrackRef> {
        match self.active.as_str() {
            "all" => self.all_tracks.clone(),
            "favorites" => self.all_tracks.iter().filter(|t| self.favorites.contains(&t.id)).cloned().collect(),
            "removed" => self.removed_tracks.clone(),
            "recent" => {
                let by_id: HashMap<&String, &TrackRef> = self.all_tracks.iter().map(|t| (&t.id, t)).collect();
                self.settings.recent.iter().filter_map(|u| by_id.get(&u.id).map(|t| (*t).clone())).collect()
            }
            k => self.model.node_tracks(k),
        }
    }

    /// Sorts by the Sort menu's choice.
    fn sorted(&mut self, tracks: &mut [TrackRef]) {
        if self.settings.sort == "length" {
            // The ones not known yet go last, until they've all been read.
            self.awaiting_lengths = self.waves.find_lengths(tracks.iter().map(|t| (t.id.as_str(), t.path.as_path())));
        }
        sort_tracks(tracks, &self.settings.sort, self.settings.sort_desc, &|t| self.waves.duration(&t.id));
    }

    fn rebuild_if_needed(&mut self) {
        if self.awaiting_lengths && !self.waves.finding_lengths() {
            self.awaiting_lengths = false;
            self.queue_dirty = true;
            self.view_dirty = true;
        }
        if self.model_dirty {
            self.model_dirty = false;
            // Removed-from-Disc tracks are filtered out before anything sees them.
            let filtered: HashMap<String, Vec<TrackRef>>;
            let tracks = if self.hidden.is_empty() {
                &self.folder_tracks
            } else {
                filtered = self
                    .folder_tracks
                    .iter()
                    .map(|(id, ts)| (id.clone(), ts.iter().filter(|t| !self.hidden.contains(&t.id)).cloned().collect()))
                    .collect();
                &filtered
            };
            self.model = tree::build_model(
                &self.settings.folders,
                tracks,
                &self.settings.placement,
                &self.settings.order,
            );
            self.folder_counts = self.model.counts();
            let mut seen = HashSet::new();
            self.all_tracks.clear();
            for f in &self.settings.folders {
                for t in tracks.get(&f.id).into_iter().flatten() {
                    if seen.insert(t.id.clone()) {
                        self.all_tracks.push(t.clone());
                    }
                }
            }
            // Removed-from-Disc tracks, in folder order (for the Removed view).
            self.removed_tracks.clear();
            if !self.hidden.is_empty() {
                for f in &self.settings.folders {
                    for t in self.folder_tracks.get(&f.id).into_iter().flatten() {
                        if self.hidden.contains(&t.id) {
                            self.removed_tracks.push(t.clone());
                        }
                    }
                }
            }
            if self.active == "removed" && self.removed_tracks.is_empty() {
                self.active = "all".into();
            }
            // The view's folder may have just disappeared.
            if !Self::is_builtin_list(&self.active) && !self.model.nodes.contains_key(&self.active) {
                let folder_id = parse_selection(&self.active).0.to_string();
                if !self.settings.folders.iter().any(|f| f.id == folder_id) {
                    self.active = "all".into();
                }
            }
            self.view_dirty = true;
        }
        if self.view_dirty {
            self.view_dirty = false;
            let query = Query::parse(&self.search, &self.settings.tags);
            // A search spans the whole library unless it was narrowed to
            // the open list. Removed tracks are only ever found in Removed.
            let everywhere = query.is_some() && !self.search_here && self.active != "removed";
            let mut view = if everywhere { self.all_tracks.clone() } else { self.active_tracks() };
            let mut ranks: HashMap<String, u8> = HashMap::new();
            if let Some(q) = &query {
                let names: HashMap<&str, &str> = self.settings.folders.iter().map(|f| (f.id.as_str(), f.name.as_str())).collect();
                view.retain(|t| {
                    let rank = q.rank(t, names.get(t.folder_id.as_str()).unwrap_or(&""), &self.settings.tags);
                    rank.is_some_and(|r| {
                        ranks.insert(t.id.clone(), r);
                        true
                    })
                });
            }
            // Recently used has its own order: newest first.
            if everywhere || self.active != "recent" {
                self.sorted(&mut view);
            }
            // Unless they're sorted some way, name matches go first.
            if query.is_some() && self.settings.sort == "default" {
                view.sort_by_key(|t| ranks.get(&t.id).copied().unwrap_or(0));
            }
            self.view = view;
            // Selected songs that are no longer listed drop out of the selection.
            if !self.track_sel.is_empty() {
                let shown: HashSet<&String> = self.view.iter().map(|t| &t.id).collect();
                self.track_sel.retain(|id| shown.contains(id));
            }
            if std::mem::take(&mut self.queue_dirty) {
                self.reorder_queue();
            }
            self.publish_to_claude();
        }
    }

    /// Picks a sort from the Sort menu. Picking the current one again flips
    /// its direction; a new one starts in its natural direction (newest /
    /// largest first for date and size, A→Z otherwise).
    pub fn set_sort(&mut self, key: &str) {
        if self.settings.sort == key && key != "default" {
            self.settings.sort_desc = !self.settings.sort_desc;
        } else {
            self.settings.sort = key.to_string();
            self.settings.sort_desc = matches!(key, "modified" | "size");
        }
        self.mark_settings_dirty();
        self.view_dirty = true;
        self.queue_dirty = true;
        self.show_place();
    }

    /// With the list in a new order: stay on the selected song if there is
    /// one, otherwise start from the top.
    fn show_place(&mut self) {
        match self.track_lead.clone().filter(|id| self.track_sel.contains(id)) {
            Some(id) => self.reveal = Some(id),
            None => self.scroll_top = true,
        }
    }

    /// The search text (or where it looks) changed.
    pub fn search_changed(&mut self) {
        self.view_dirty = true;
        if self.search.trim().is_empty() {
            self.search_here = false;
            self.show_place();
        } else {
            self.scroll_top = true;
        }
    }

    pub fn clear_search(&mut self) {
        if !self.search.is_empty() {
            self.search.clear();
            self.search_changed();
        }
    }

    /// Hands the connector a fresh copy of what Claude can see.
    fn publish_to_claude(&mut self) {
        let Some(bridge) = &self.bridge else { return };
        let active_name = match self.active.as_str() {
            "all" => "All Music".to_string(),
            "favorites" => "Favorites".to_string(),
            "recent" => "Recently used".to_string(),
            "removed" => "Removed".to_string(),
            k => self.model.nodes.get(k).map(|n| n.name.clone()).unwrap_or_default(),
        };
        let scanning = self
            .settings
            .folders
            .iter()
            .any(|f| !self.folder_tracks.contains_key(&f.id) && !self.missing.contains(&f.id));
        bridge.publish(crate::connector::Snapshot {
            folders: self.settings.folders.clone(),
            model: std::sync::Arc::new(self.model.clone()),
            all: self.all_tracks.clone(),
            view: self.view.clone(),
            active: self.active.clone(),
            active_name,
            search: self.search.trim().to_string(),
            scanning,
            tags: self.settings.tags.clone(),
        });
    }

    /// Renames Claude made through the connector.
    fn drain_connector(&mut self) {
        let Some(bridge) = &self.bridge else { return };
        let events: Vec<_> = bridge.events.try_iter().collect();
        for ev in events {
            match ev {
                crate::connector::Event::Renamed(pairs) => {
                    self.apply_renames(&pairs);
                    let n = pairs.len();
                    self.show_toast(if n == 1 {
                        format!("Claude renamed \"{}\"  ·  Ctrl+Z to undo", stem_of(&pairs[0].1))
                    } else {
                        format!("Claude renamed {n} tracks  ·  Ctrl+Z to undo")
                    });
                    self.undo.push(UndoStep::Renamed { pairs, by_claude: true });
                }
            }
        }
    }

    /// Files were renamed on disk: carry everything Disc keys by path over
    /// to the new names right away (the rescan that follows confirms it).
    fn apply_renames(&mut self, pairs: &[(PathBuf, PathBuf)]) {
        use crate::model::Track;
        let map: HashMap<String, &PathBuf> = pairs.iter().map(|(o, n)| (o.to_string_lossy().into_owned(), n)).collect();
        let moved = |t: &TrackRef, new: &PathBuf| -> TrackRef {
            std::sync::Arc::new(Track {
                id: new.to_string_lossy().into_owned(),
                path: new.clone(),
                file_name: new.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
                stem: stem_of(new),
                rel_dir: t.rel_dir.clone(),
                size: t.size,
                modified: t.modified,
                is_video: t.is_video,
                folder_id: t.folder_id.clone(),
            })
        };
        let mut folders = HashSet::new();
        for tracks in self.folder_tracks.values_mut() {
            for t in tracks.iter_mut() {
                if let Some(new) = map.get(&t.id) {
                    folders.insert(t.folder_id.clone());
                    *t = moved(t, new);
                }
            }
        }
        for (old, new) in &map {
            let new_id = new.to_string_lossy().into_owned();
            if self.favorites.remove(old) {
                self.favorites.insert(new_id.clone());
            }
            if self.hidden.remove(old) {
                self.hidden.insert(new_id.clone());
            }
            crate::tags::rename(&mut self.settings.tags, old, &new_id);
            for u in self.settings.recent.iter_mut().filter(|u| u.id == *old) {
                u.id = new_id.clone();
            }
            if self.track_sel.remove(old) {
                self.track_sel.insert(new_id.clone());
            }
            for id in [&mut self.track_anchor, &mut self.track_lead].into_iter().flatten().filter(|id| *id == old) {
                *id = new_id.clone();
            }
            for q in self.queue.iter_mut().filter(|q| *q == old) {
                *q = new_id.clone();
            }
            self.waves.rename(old, &new_id);
        }
        if let Some(cur) = &self.current {
            if let Some(new) = map.get(&cur.id) {
                self.current = Some(moved(cur, new));
            }
        }
        if self.renaming.as_ref().is_some_and(|(id, _)| map.contains_key(id)) {
            self.renaming = None;
        }
        self.mark_settings_dirty();
        self.model_dirty = true;
        for id in folders {
            self.rescan(&id);
        }
    }

    pub fn track_by_id(&self, id: &str) -> Option<TrackRef> {
        self.all_tracks.iter().chain(&self.removed_tracks).find(|t| t.id == id).cloned()
    }

    pub fn is_missing(&self, t: &TrackRef) -> bool {
        self.missing.contains(&t.folder_id)
    }

    /// The real directory a view points at (for importing/dropping files).
    pub fn active_dir(&self) -> Option<(PathBuf, String)> {
        self.node_dir(&self.active)
    }

    /// The directory on disk behind a tree node, and its display name.
    pub fn node_dir(&self, key: &str) -> Option<(PathBuf, String)> {
        if key.is_empty() || Self::is_builtin_list(key) {
            return None;
        }
        let (folder_id, sub) = parse_selection(key);
        let folder = self.settings.folders.iter().find(|f| f.id == folder_id)?;
        let mut dir = PathBuf::from(&folder.folder_path);
        for part in sub.split('/').filter(|s| !s.is_empty()) {
            dir.push(part);
        }
        let name = self.model.nodes.get(key).map(|n| n.name.clone()).unwrap_or_else(|| folder.name.clone());
        Some((dir, name))
    }

    /// Opens a list from the left. A search ends: it was covering the list.
    pub fn set_active(&mut self, key: &str) {
        let searching = !self.search.is_empty();
        if self.active != key || searching {
            self.active = key.to_string();
            self.search.clear();
            self.search_here = false;
            self.view_dirty = true;
            self.scroll_top = true;
        }
    }

    /// The folder that files get added to: the open one, unless a search is
    /// covering it or it can't be reached.
    pub fn import_target(&self) -> Option<(PathBuf, String)> {
        let reachable = !self.missing.contains(parse_selection(&self.active).0);
        self.active_dir().filter(|_| reachable && self.search.trim().is_empty())
    }

    /// Goes to the song that's playing, in its own folder if it isn't in
    /// the list right now.
    pub fn show_current(&mut self) {
        let Some(t) = self.current.clone() else { return };
        if !self.view.iter().any(|v| v.id == t.id) {
            let key = if self.hidden.contains(&t.id) { "removed" } else { t.folder_id.as_str() };
            self.set_active(key);
        }
        self.select_track(&t.id, false, false);
        self.reveal = Some(t.id.clone());
        self.scroll_top = false;
    }

    // --- Folders ------------------------------------------------------------

    pub fn add_folders(&mut self) {
        self.add_folders_into("");
    }

    /// Picks directories and adds them to Disc nested under `parent` (a tree
    /// node key; "" = top level). A directory that's already in Disc is moved
    /// there instead of being added twice. The picker opens in the parent's
    /// own directory, and its "New folder" button makes a new one on disk.
    pub fn add_folders_into(&mut self, parent: &str) {
        let parent_name = self.node_dir(parent).map(|(_, n)| n);
        let mut dialog = rfd::FileDialog::new().set_title(match &parent_name {
            Some(name) => format!("Add folders inside \"{name}\""),
            None => "Add music folders".to_string(),
        });
        if let Some((dir, _)) = self.node_dir(parent).filter(|(d, _)| d.is_dir()) {
            dialog = dialog.set_directory(dir);
        }
        let Some(picked) = dialog.pick_folders() else { return };

        let paths = picked.into_iter().map(|p| p.to_string_lossy().into_owned()).collect();
        let msg = self.link_folders(paths, parent);
        self.show_toast(msg);
    }

    /// Adds these directories to Disc under `parent`. Returns what happened,
    /// for a message.
    fn link_folders(&mut self, paths: Vec<String>, parent: &str) -> String {
        let parent_name = self.node_dir(parent).map(|(_, n)| n);
        let result = crate::folders::nest_paths(&mut self.settings, &self.model, paths, parent);
        let (added, moved) = (result.added.len(), result.moved);
        if added + moved == 0 {
            return "Those folders can't go inside themselves".into();
        }
        if let [only] = result.added.as_slice() {
            self.set_active(only);
        }
        if !parent.is_empty() {
            self.expanded.insert(parent.to_string());
        }
        self.mark_settings_dirty();
        self.sync_folders();

        let where_ = parent_name.map(|n| format!(" inside \"{n}\"")).unwrap_or_default();
        match (added, moved) {
            (1, 0) => format!("Added 1 folder{where_}"),
            (n, 0) => format!("Added {n} folders{where_}"),
            (0, m) => format!("Moved {m} folder{}{where_} (already in Disc)", if m == 1 { "" } else { "s" }),
            (n, m) => format!("Added {n} and moved {m} folder{}{where_}", if n + m == 1 { "" } else { "s" }),
        }
    }

    /// Points a Disc folder at a different directory on disk, keeping its
    /// place in the tree. Its name follows the new directory unless it had
    /// been renamed in Disc.
    pub fn relink_folder(&mut self, id: &str) {
        let Some(folder) = self.settings.folders.iter().find(|f| f.id == id).cloned() else { return };
        let mut dialog = rfd::FileDialog::new().set_title(format!("Link \"{}\" to a folder", folder.name));
        let current = PathBuf::from(&folder.folder_path);
        if let Some(start) = [Some(current.as_path()), current.parent()].into_iter().flatten().find(|p| p.is_dir()) {
            dialog = dialog.set_directory(start);
        }
        let Some(picked) = dialog.pick_folder() else { return };
        self.link_to(id, &picked.to_string_lossy());
    }

    /// The part of `relink_folder` after picking the place.
    pub fn link_to(&mut self, id: &str, path: &str) {
        let Some(folder) = self.settings.folders.iter().find(|f| f.id == id).cloned() else { return };
        match crate::folders::relink(&mut self.settings, id, path) {
            Ok(true) => {}
            Ok(false) => return,
            Err(msg) => {
                self.show_toast(msg);
                return;
            }
        }
        // Its old tracks are stale; the rescan fills in the new ones, and
        // hands them the old ones' hearts and tags.
        self.moved_from.entry(id.to_string()).or_insert(folder.folder_path);
        self.folder_tracks.remove(id);
        self.missing.remove(id);
        self.mark_settings_dirty();
        self.sync_folders();
        let name = self.settings.folders.iter().find(|f| f.id == id).map(|f| f.name.clone()).unwrap_or_default();
        self.show_toast(format!("\"{name}\" is linked to its new place"));
    }

    pub fn remove_folders(&mut self, ids: &[String]) {
        let gone: HashSet<&String> = ids.iter().collect();
        let mentions_gone = |key: &str| !key.is_empty() && gone.contains(&parse_selection(key).0.to_string());
        self.settings.placement.retain(|k, v| !mentions_gone(k) && !mentions_gone(v));
        self.settings.order.retain(|k, _| !mentions_gone(k));
        for list in self.settings.order.values_mut() {
            list.retain(|k| !mentions_gone(k));
        }
        self.settings.folders.retain(|f| !gone.contains(&f.id));
        if mentions_gone(&self.active) {
            self.active = "all".into();
        }
        self.sb.selected.clear();
        self.mark_settings_dirty();
        self.sync_folders();
    }

    pub fn rename_folder(&mut self, id: &str, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if let Some(f) = self.settings.folders.iter_mut().find(|f| f.id == id) {
            f.name = name.to_string();
        }
        self.mark_settings_dirty();
        self.model_dirty = true;
    }

    pub fn move_nodes(&mut self, keys: &[String], parent: &str, before: Option<&str>) {
        if tree::move_nodes(&self.model, &mut self.settings.placement, &mut self.settings.order, keys, parent, before) {
            if !parent.is_empty() {
                self.expanded.insert(parent.to_string());
            }
            self.mark_settings_dirty();
            self.model_dirty = true;
        }
    }

    // --- Files ----------------------------------------------------------------

    /// Copies files into the folder currently being viewed, off the UI thread.
    /// Returns what happened, for a message.
    fn import_into_active(&mut self, files: Vec<PathBuf>) -> String {
        let total = files.len();
        let (files, other): (Vec<PathBuf>, Vec<PathBuf>) = files.into_iter().partition(|p| library::is_importable(p));
        if files.is_empty() {
            let mut exts: Vec<String> = other.iter().filter_map(|p| p.extension()).map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).collect();
            exts.sort();
            exts.dedup();
            return match exts.as_slice() {
                [one] => format!("Disc can't use {one} files"),
                _ => "Disc can't use those files".into(),
            };
        }
        let Some((dir, name)) = self.import_target() else {
            return if self.search.trim().is_empty() || Self::is_builtin_list(&self.active) {
                "Open a folder on the left first, then drop files onto it".into()
            } else {
                "Clear the search first, so you can see which folder the files go to".into()
            };
        };
        let folder_id = parse_selection(&self.active).0.to_string();
        let n = files.len();
        let tx_rescan = {
            let f = self.settings.folders.iter().find(|f| f.id == folder_id).cloned();
            f.map(|f| (f.id, f.folder_path))
        };
        let lib_scan = self.library_scan_handle();
        std::thread::spawn(move || {
            library::copy_into(&dir, &files);
            if let (Some((id, path)), Some(scan)) = (tx_rescan, lib_scan) {
                scan(id, path);
            }
        });
        let skipped = if n < total { format!(" ({} skipped: not audio Disc can use)", total - n) } else { String::new() };
        format!("Copying {n} file{} to {name}{skipped}", if n == 1 { "" } else { "s" })
    }

    fn library_scan_handle(&self) -> Option<Box<dyn Fn(String, String) + Send>> {
        let tx = self.library.scan_sender();
        Some(Box::new(move |id, path| {
            let _ = tx.send((id, PathBuf::from(path)));
        }))
    }

    pub fn pick_and_import(&mut self) {
        if let Some(files) = rfd::FileDialog::new()
            .set_title("Import files")
            .add_filter("Audio / video", &[&library::AUDIO[..], &["mov"]].concat())
            .pick_files()
        {
            let msg = self.import_into_active(files);
            self.show_toast(msg);
        }
    }

    pub fn rename_track(&mut self, track: &TrackRef, new_stem: &str) {
        match library::rename_track(&track.path, new_stem) {
            Ok(new_path) => {
                if new_path.to_string_lossy() != track.id {
                    let pairs = vec![(track.path.clone(), new_path)];
                    self.apply_renames(&pairs);
                    self.undo.push(UndoStep::Renamed { pairs, by_claude: false });
                }
            }
            Err(e) => self.show_toast(format!("Couldn't rename: {e}")),
        }
    }

    pub fn delete_track(&mut self, track: &TrackRef) {
        if self.current.as_ref().is_some_and(|c| c.id == track.id) {
            if let Some(a) = &mut self.audio {
                a.pause();
                a.mark_unloaded();
            }
        }
        match library::delete_to_trash(&track.path) {
            Ok(()) => self.rescan(&track.folder_id),
            Err(e) => self.show_toast(format!("Couldn't delete: {e}")),
        }
    }

    /// Hides tracks from Disc. The files stay where they are; Ctrl+Z brings
    /// them all back at once.
    pub fn remove_tracks_from_disc(&mut self, tracks: &[TrackRef]) {
        let ids: Vec<String> = tracks.iter().map(|t| t.id.clone()).filter(|id| !self.hidden.contains(id)).collect();
        let Some(first) = ids.first() else { return };
        // The selection moves on to the next track still in the list.
        let gone: HashSet<&String> = ids.iter().collect();
        if ids.iter().any(|id| self.track_sel.contains(id)) {
            let at = self.view.iter().position(|t| t.id == *first).unwrap_or(0);
            let next = self.view[at..].iter().find(|t| !gone.contains(&t.id)).or_else(|| self.view[..at].iter().rev().find(|t| !gone.contains(&t.id)));
            if let Some(next) = next.map(|t| t.id.clone()) {
                self.select_track(&next, false, false);
            }
        }
        let what = if ids.len() == 1 { format!("\"{}\"", self.track_name(first)) } else { n_tracks(ids.len()) };
        self.hidden.extend(ids.iter().cloned());
        self.undo.push(UndoStep::Removed(ids));
        self.hidden_changed();
        self.show_toast(format!("Removed {what} from Disc  ·  Ctrl+Z to undo"));
    }

    /// Puts removed tracks back in the library (Ctrl+Z undoes this too).
    pub fn restore_tracks(&mut self, ids: Vec<String>) {
        let ids: Vec<String> = ids.into_iter().filter(|id| self.hidden.remove(id)).collect();
        if ids.is_empty() {
            return;
        }
        let msg = if ids.len() == 1 {
            format!("Restored \"{}\"  ·  Ctrl+Z to undo", self.track_name(&ids[0]))
        } else {
            format!("Restored {} tracks  ·  Ctrl+Z to undo", ids.len())
        };
        self.undo.push(UndoStep::Restored(ids));
        self.hidden_changed();
        self.show_toast(msg);
    }

    /// Ctrl+Z: reverses the most recent remove, restore or rename.
    pub fn undo_last(&mut self) {
        let Some(change) = self.undo.pop() else { return };
        let msg = match change {
            UndoStep::TagsEdited { before, what } => {
                crate::tags::restore(&mut self.settings.tags, before);
                self.tags_changed();
                format!("Undid {what}")
            }
            UndoStep::TagDeleted { tag, tracks } => {
                crate::tags::add_many(&mut self.settings.tags, &tracks, &tag);
                self.tags_changed();
                format!("Put \"{tag}\" back on {}", n_tracks(tracks.len()))
            }
            UndoStep::Renamed { pairs, by_claude } => {
                // Newest first, so chains like A→B, B→C unwind cleanly.
                let mut back = Vec::new();
                let mut failed = 0;
                for (old, new) in pairs.iter().rev() {
                    let ok = new.exists()
                        && (!old.exists() || old.to_string_lossy().to_lowercase() == new.to_string_lossy().to_lowercase())
                        && std::fs::rename(new, old).is_ok();
                    if ok {
                        back.push((new.clone(), old.clone()));
                    } else {
                        failed += 1;
                    }
                }
                if !back.is_empty() {
                    self.apply_renames(&back);
                }
                let n = back.len();
                let what = if by_claude { "Claude's rename" } else { "the rename" };
                let msg = match (n, failed) {
                    (0, _) => format!("Couldn't undo {what} — the files have changed since"),
                    (1, 0) => format!("Undid {what}: \"{}\"", stem_of(&back[0].1)),
                    (n, 0) => format!("Undid {what} of {n} tracks"),
                    (n, f) => format!("Undid {what} of {n} tracks ({f} couldn't be changed back)"),
                };
                self.show_toast(msg);
                return;
            }
            UndoStep::Removed(ids) => {
                for id in &ids {
                    self.hidden.remove(id);
                }
                match ids.as_slice() {
                    [one] => format!("Restored \"{}\"", self.track_name(one)),
                    _ => format!("Restored {}", n_tracks(ids.len())),
                }
            }
            UndoStep::Restored(ids) => {
                let n = ids.len();
                let first = self.track_name(&ids[0]);
                self.hidden.extend(ids);
                if n == 1 { format!("Removed \"{first}\" again") } else { format!("Removed {n} tracks again") }
            }
        };
        self.hidden_changed();
        self.show_toast(msg);
    }

    fn hidden_changed(&mut self) {
        self.mark_settings_dirty();
        self.model_dirty = true;
    }

    fn track_name(&self, id: &str) -> String {
        self.folder_tracks.values().flatten().find(|t| t.id == id).map(|t| t.stem.clone()).unwrap_or_else(|| "track".into())
    }

    /// Tags changed: save, and rebuild the list (a search may match them
    /// now, and Claude's copy of the library is refreshed with the list).
    pub fn tags_changed(&mut self) {
        self.mark_settings_dirty();
        self.view_dirty = true;
    }

    pub fn add_tags(&mut self, ids: &[String], raw: &str) {
        if crate::tags::add_many(&mut self.settings.tags, ids, raw) > 0 {
            self.tags_changed();
        }
    }

    pub fn remove_tag(&mut self, ids: &[String], tag: &str) {
        crate::tags::remove_many(&mut self.settings.tags, ids, tag);
        self.tags_changed();
    }

    /// The selected songs, in list order.
    pub fn selected_tracks(&self) -> Vec<TrackRef> {
        self.view.iter().filter(|t| self.track_sel.contains(&t.id)).cloned().collect()
    }

    /// Clicking a row: plain = just this one, Ctrl = toggle it, Shift = the
    /// range from the last plain/Ctrl-clicked row.
    pub fn select_track(&mut self, id: &str, ctrl: bool, shift: bool) {
        let pos = |app: &Self, id: &str| app.view.iter().position(|t| t.id == id);
        if shift {
            if let (Some(a), Some(b)) = (self.track_anchor.as_deref().and_then(|a| pos(self, a)), pos(self, id)) {
                let (lo, hi) = (a.min(b), a.max(b));
                if !ctrl {
                    self.track_sel.clear();
                }
                for t in &self.view[lo..=hi] {
                    self.track_sel.insert(t.id.clone());
                }
                self.track_lead = Some(id.to_string());
                return;
            }
        }
        if ctrl {
            if !self.track_sel.remove(id) {
                self.track_sel.insert(id.to_string());
            }
        } else {
            self.track_sel.clear();
            self.track_sel.insert(id.to_string());
        }
        self.track_anchor = Some(id.to_string());
        self.track_lead = Some(id.to_string());
    }

    /// The song the keyboard acts on: the last one selected.
    pub fn lead_track(&self) -> Option<TrackRef> {
        let id = self.track_lead.as_ref().filter(|id| self.track_sel.contains(*id))?;
        self.view.iter().find(|t| t.id == *id).cloned()
    }

    /// Up / Down: selects the next row over (Shift: extends the selection).
    /// While music plays, it moves on to that song. `held`: the key is
    /// being held down.
    pub fn step_selection(&mut self, down: bool, extend: bool, held: bool) {
        let Some(last) = self.view.len().checked_sub(1) else { return };
        let from = self.lead_track().or_else(|| self.current.clone()).and_then(|t| self.view.iter().position(|v| v.id == t.id));
        let to = match from {
            None => 0,
            Some(i) if down => (i + 1).min(last),
            Some(i) => i.saturating_sub(1),
        };
        let t = self.view[to].clone();
        self.sb.focused = false;
        self.reveal = Some(t.id.clone());
        self.select_track(&t.id, false, extend);
        if from == Some(to) || extend || t.is_video {
            return;
        }
        if self.is_playing() || self.play_soon.is_some() {
            // Holding the key down shouldn't start every song it passes.
            let wait = Duration::from_millis(if held { 150 } else { 0 });
            self.play_soon = Some((t.id.clone(), Instant::now() + wait));
        }
    }

    /// Plays the song an arrow key landed on, once the key has settled.
    fn tick_play_soon(&mut self, ctx: &egui::Context) {
        let Some((id, at)) = &self.play_soon else { return };
        let now = Instant::now();
        if now < *at {
            ctx.request_repaint_after(*at - now);
            return;
        }
        let id = id.clone();
        self.play_soon = None;
        if let Some(t) = self.view.iter().find(|t| t.id == id).cloned() {
            self.play_from_list(&t);
        }
    }

    /// Selects the first song in the list (from the search box).
    pub fn select_first(&mut self) {
        if let Some(t) = self.view.first().cloned() {
            self.sb.focused = false;
            self.reveal = Some(t.id.clone());
            self.select_track(&t.id, false, false);
        }
    }

    pub fn start_rename(&mut self, t: &TrackRef) {
        self.renaming = Some((t.id.clone(), t.stem.clone()));
        self.renaming_focus_requested = false;
        self.reveal = Some(t.id.clone());
    }

    pub fn select_all_tracks(&mut self) {
        self.track_sel = self.view.iter().map(|t| t.id.clone()).collect();
    }

    /// Opens the Edit Tags dialog for these songs.
    pub fn edit_tags(&mut self, tracks: Vec<TrackRef>) {
        if !tracks.is_empty() {
            self.tag_editor = Some(crate::ui_tags::TagEditor::new(tracks));
        }
    }

    /// Right-click a tag → Rename…: opens the Rename Tag dialog.
    pub fn start_rename_tag(&mut self, tag: &str) {
        if crate::tags::count(&self.settings.tags, tag) > 0 {
            self.tag_rename = Some(crate::ui_tags::TagRename::new(tag));
        }
    }

    /// Renames a tag on every song (merging into an existing tag of that
    /// name). Ctrl+Z undoes it.
    pub fn rename_tag_everywhere(&mut self, old: &str, raw: &str) {
        let Some((new, merged)) = crate::tags::rename_target(&self.settings.tags, old, raw) else { return };
        let before = crate::tags::rename_everywhere(&mut self.settings.tags, old, raw);
        if before.is_empty() {
            return;
        }
        let n = before.len();
        let songs = n_tracks(n);
        let what = if merged { format!("merging \"{old}\" into \"{new}\"") } else { format!("renaming \"{old}\" to \"{new}\"") };
        self.undo.push(UndoStep::TagsEdited { before, what });
        // A search for the old name follows it.
        if self.search.trim().trim_start_matches('#').eq_ignore_ascii_case(old) {
            self.search = if self.search.trim().starts_with('#') { format!("#{new}") } else { new.clone() };
        }
        self.tags_changed();
        self.show_toast(if merged {
            format!("Merged \"{old}\" into \"{new}\" on {songs}  ·  Ctrl+Z to undo")
        } else {
            format!("Renamed \"{old}\" to \"{new}\" on {songs}  ·  Ctrl+Z to undo")
        });
    }

    /// Right-click a tag → Delete from All Songs…: asks first.
    pub fn ask_delete_tag(&mut self, tag: &str) {
        let n = crate::tags::count(&self.settings.tags, tag);
        if n == 0 {
            return;
        }
        let songs = if n == 1 { "the 1 track that has".to_string() } else { format!("all {n} tracks that have") };
        self.confirm = Some((
            Confirm {
                title: format!("Delete the tag \"{tag}\"?"),
                message: format!(
                    "It will be removed from {songs} it. The tracks themselves aren't touched, and Ctrl+Z brings the tag back."
                ),
                confirm_label: "Delete tag".into(),
                danger: true,
            },
            PendingConfirm::DeleteTag(tag.to_string()),
        ));
    }

    pub fn delete_tag_everywhere(&mut self, tag: &str) {
        let tracks = crate::tags::delete_everywhere(&mut self.settings.tags, tag);
        if tracks.is_empty() {
            return;
        }
        let n = tracks.len();
        self.undo.push(UndoStep::TagDeleted { tag: tag.to_string(), tracks });
        self.tags_changed();
        self.show_toast(format!("Deleted \"{tag}\" from {}  ·  Ctrl+Z to undo", n_tracks(n)));
    }

    /// Clicking a tag chip: search for exactly that tag.
    pub fn search_tag(&mut self, tag: &str) {
        self.search = format!("#{tag}");
        self.search_changed();
    }

    /// Hearts all of these, or takes the hearts off if they all have one.
    pub fn favorite_all(&mut self, ids: &[String], on: bool) {
        for id in ids {
            if on {
                self.favorites.insert(id.clone());
            } else {
                self.favorites.remove(id);
            }
        }
        self.mark_settings_dirty();
        self.view_dirty = true;
    }

    /// These were dropped into another program.
    pub fn dragged_out(&mut self, tracks: &[TrackRef]) {
        // The timeline is about to need the speakers.
        if let Some(a) = &self.audio {
            a.pause();
        }
        self.play_soon = None;
        let ids: Vec<String> = tracks.iter().map(|t| t.id.clone()).collect();
        self.settings.note_used(&ids, now_secs());
        self.mark_settings_dirty();
        if self.active == "recent" {
            self.view_dirty = true;
        }
    }

    pub fn forget_used(&mut self, ids: &[String]) {
        self.settings.recent.retain(|u| !ids.contains(&u.id));
        self.mark_settings_dirty();
        self.view_dirty = true;
    }

    pub fn toggle_favorite(&mut self, id: &str) {
        if !self.favorites.remove(id) {
            self.favorites.insert(id.to_string());
        }
        self.mark_settings_dirty();
        if self.active == "favorites" {
            self.view_dirty = true;
        }
    }

    /// How many recently used songs are in the library right now.
    pub fn recent_count(&self) -> usize {
        if self.settings.recent.is_empty() {
            return 0;
        }
        let ids: HashSet<&String> = self.settings.recent.iter().map(|u| &u.id).collect();
        self.all_tracks.iter().filter(|t| ids.contains(&t.id)).count()
    }

    // --- Playback ---------------------------------------------------------------

    pub fn is_playing(&self) -> bool {
        self.audio.as_ref().is_some_and(|a| a.is_active() && !a.is_paused()) && self.current.is_some()
    }

    pub fn current_duration(&self) -> f64 {
        let Some(t) = &self.current else { return 0.0 };
        self.audio
            .as_ref()
            .and_then(|a| a.duration)
            .or_else(|| self.waves.duration(&t.id))
            .unwrap_or(0.0)
    }

    pub fn position(&self) -> f64 {
        self.audio.as_ref().map(|a| a.position()).unwrap_or(0.0)
    }

    /// Returns whether it's playing now.
    pub fn play_track(&mut self, track: &TrackRef, start_fraction: f64) -> bool {
        if track.is_video || self.is_missing(track) {
            return false;
        }
        self.play_soon = None;
        let known = self.waves.duration(&track.id);
        let Some(audio) = &mut self.audio else { return false };
        match audio.load(&track.path, start_fraction, known) {
            Ok(()) => {
                self.current = Some(track.clone());
                self.unplayable.remove(&track.id);
                true
            }
            Err(e) => {
                self.unplayable.insert(track.id.clone());
                self.show_toast(format!("Couldn't play {}: {e}", track.stem));
                false
            }
        }
    }

    /// Plays a song from the list, from its beginning, with the rest of the
    /// list queued up behind it.
    pub fn play_from_list(&mut self, t: &TrackRef) {
        self.start_queue_at(t);
        self.play_track(t, 0.0);
    }

    /// Makes the visible list the queue, positioned at `t` (keeps the
    /// current queue if `t` is already in it and it was built from this
    /// same list).
    pub fn start_queue_at(&mut self, t: &TrackRef) {
        let ids: Vec<String> = self.view.iter().filter(|x| !x.is_video).map(|x| x.id.clone()).collect();
        if same_songs(&self.queue, &ids) {
            if let Some(i) = self.queue.iter().position(|id| *id == t.id) {
                self.queue_index = Some(i);
                return;
            }
        }
        if self.settings.shuffle {
            let rest: Vec<String> = ids.into_iter().filter(|id| *id != t.id).collect();
            let mut q = vec![t.id.clone()];
            q.extend(self.shuffled_ids(&rest));
            self.queue = q;
            self.queue_index = Some(0);
        } else {
            self.queue_index = ids.iter().position(|id| *id == t.id);
            self.queue = ids;
        }
    }

    /// Puts the queue in the order the list is in now, staying on the
    /// current song. With Shuffle on it's left as it is.
    fn reorder_queue(&mut self) {
        let Some(i) = self.queue_index.filter(|_| !self.settings.shuffle) else { return };
        let Some(now) = self.queue.get(i).cloned() else { return };
        let listed: Vec<String> = self.view.iter().filter(|t| !t.is_video).map(|t| t.id.clone()).collect();
        let queue = if same_songs(&self.queue, &listed) {
            listed
        } else {
            // It came from another list than the one that's open.
            let queued: HashSet<&String> = self.queue.iter().collect();
            let mut tracks: Vec<TrackRef> = self.all_tracks.iter().chain(&self.removed_tracks).filter(|t| queued.contains(&t.id)).cloned().collect();
            self.sorted(&mut tracks);
            tracks.iter().map(|t| t.id.clone()).collect()
        };
        if let Some(i) = queue.iter().position(|id| *id == now) {
            self.queue = queue;
            self.queue_index = Some(i);
        }
    }

    pub fn toggle_play(&mut self, track: &TrackRef, restart: bool) {
        let same = self.current.as_ref().is_some_and(|c| c.id == track.id);
        let Some(audio) = &mut self.audio else { return };
        if same && audio.is_active() {
            if restart {
                audio.restart();
            } else if audio.is_paused() {
                audio.play();
            } else {
                audio.pause();
            }
        } else {
            self.play_track(track, 0.0);
        }
    }

    pub fn seek_to(&mut self, track: &TrackRef, fraction: f64) {
        let same = self.current.as_ref().is_some_and(|c| c.id == track.id);
        if same && self.audio.as_ref().is_some_and(|a| a.is_active()) {
            if let Some(a) = &mut self.audio {
                if a.duration.is_none() {
                    a.duration = self.waves.duration(&track.id);
                }
                a.seek_fraction(fraction);
                a.play();
            }
        } else {
            self.play_track(track, fraction);
        }
    }

    pub fn shuffled_ids(&mut self, ids: &[String]) -> Vec<String> {
        let mut v = ids.to_vec();
        for i in (1..v.len()).rev() {
            let j = (next_rand(&mut self.rng) % (i as u64 + 1)) as usize;
            v.swap(i, j);
        }
        v
    }

    /// Starts a queue from whatever's in the list right now.
    pub fn play_all(&mut self, shuffle: bool) {
        let ids: Vec<String> = self.view.iter().filter(|t| !t.is_video).map(|t| t.id.clone()).collect();
        if ids.is_empty() {
            return;
        }
        let mut ordered = if shuffle { self.shuffled_ids(&ids) } else { ids };
        // A fresh shuffle shouldn't open on the track already playing.
        if shuffle && ordered.len() > 1 && self.current.as_ref().is_some_and(|c| c.id == ordered[0]) {
            ordered.swap(0, 1);
        }
        self.queue = ordered;
        self.queue_index = Some(0);
        if !self.play_queued(0) {
            self.play_next();
        }
    }

    /// Plays the queue's song number `i`. False if it's gone or won't play.
    fn play_queued(&mut self, i: usize) -> bool {
        self.track_by_id(&self.queue[i]).is_some_and(|t| self.play_track(&t, 0.0))
    }

    /// Moves on to the next song that plays, skipping any that don't (but
    /// going around once at most).
    pub fn play_next(&mut self) {
        let Some(mut i) = self.queue_index else { return };
        for _ in 0..self.queue.len() {
            if i + 1 < self.queue.len() {
                i += 1;
            } else if self.settings.shuffle {
                // End of the queue: with Shuffle on, reshuffle and keep going.
                let last = self.queue[i].clone();
                let ids = self.queue.clone();
                let mut next = self.shuffled_ids(&ids);
                if next.len() > 1 && next[0] == last {
                    next.swap(0, 1);
                }
                self.queue = next;
                i = 0;
            } else {
                break;
            }
            self.queue_index = Some(i);
            if self.play_queued(i) {
                return;
            }
        }
        self.queue.clear();
        self.queue_index = None;
    }

    pub fn play_prev(&mut self) {
        let Some(i) = self.queue_index else { return };
        for j in (0..i).rev() {
            if self.play_queued(j) {
                self.queue_index = Some(j);
                return;
            }
        }
    }

    pub fn toggle_shuffle(&mut self) {
        self.settings.shuffle = !self.settings.shuffle;
        if !self.settings.shuffle {
            self.reorder_queue();
        } else if let Some(i) = self.queue_index.filter(|i| *i < self.queue.len()) {
            // Mix up the songs still to come.
            let rest = self.queue.split_off(i + 1);
            let rest = self.shuffled_ids(&rest);
            self.queue.extend(rest);
        }
        self.mark_settings_dirty();
        self.show_toast(if self.settings.shuffle { "Shuffle on" } else { "Shuffle off" });
    }

    pub fn toggle_loop(&mut self) {
        self.settings.loop_one = !self.settings.loop_one;
        self.mark_settings_dirty();
        self.show_toast(if self.settings.loop_one { "Loop on — repeating this track" } else { "Loop off" });
    }

    pub fn set_volume(&mut self, v: f32) {
        let v = v.clamp(0.0, 1.0);
        self.settings.volume = v;
        self.muted_volume = None;
        if let Some(a) = &self.audio {
            a.set_volume(v);
        }
        self.mark_settings_dirty();
    }

    pub fn toggle_mute(&mut self) {
        match self.muted_volume.take() {
            Some(v) => self.set_volume(v),
            None => {
                let v = self.settings.volume;
                self.set_volume(0.0);
                self.muted_volume = Some(if v > 0.0 { v } else { 0.8 });
            }
        }
    }

    pub fn set_theme(&mut self, ctx: &egui::Context, id: &str) {
        let spec = self.settings.theme_spec(id);
        theme::apply(ctx, &spec);
        self.settings.theme = spec.id;
        self.mark_settings_dirty();
    }

    /// Opens the theme editor on `spec`, previewing it right away. If it's
    /// not an `existing` theme of the user's, saving adds a new one.
    pub fn edit_theme(&mut self, ctx: &egui::Context, spec: ThemeSpec, existing: bool) {
        theme::apply(ctx, &spec);
        self.theme_editor = Some(crate::ui_theme::ThemeEditor::new(spec, existing));
    }

    /// Back to the theme from before the editor was opened.
    pub fn cancel_theme_edit(&mut self, ctx: &egui::Context) {
        self.theme_editor = None;
        theme::apply(ctx, &self.settings.theme_spec(&self.settings.theme));
    }

    /// Keeps the edited theme and switches to it.
    pub fn save_theme_edit(&mut self, ctx: &egui::Context) {
        let Some(ed) = self.theme_editor.take() else { return };
        let id = self.settings.save_theme(ed.spec);
        self.set_theme(ctx, &id);
    }

    fn delete_theme(&mut self, ctx: &egui::Context, id: &str) {
        self.theme_editor = None;
        self.settings.custom_themes.retain(|t| t.id != id);
        // Falls back to the default if that was the theme in use.
        let now = self.settings.theme.clone();
        self.set_theme(ctx, &now);
    }

    /// Closes whatever is open above the bottom of the folder column.
    pub fn close_popups(&mut self, ctx: &egui::Context) {
        if self.theme_editor.is_some() {
            self.cancel_theme_edit(ctx);
        }
        self.theme_menu_open = false;
        self.ai_menu_open = false;
        self.settings_open = false;
    }

    /// Which list the mouse wheel would move right now.
    fn scroll_area_under_pointer(&self, ctx: &egui::Context) -> crate::scroll::Area {
        use crate::scroll::Area;
        let Some(p) = ctx.input(|i| i.pointer.latest_pos()) else { return Area::Other };
        let over_popup = [self.theme_menu_rect, self.ai_menu_rect, self.settings_rect].into_iter().flatten().any(|r| r.contains(p));
        if over_popup || p.y > ctx.content_rect().bottom() - crate::ui_player::HEIGHT {
            Area::Other
        } else if p.x < crate::ui_sidebar::WIDTH {
            Area::Folders
        } else {
            Area::Tracks
        }
    }

    /// A random number, 0..1.
    pub fn random(&mut self) -> f32 {
        (next_rand(&mut self.rng) >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn toggle_pin(&mut self, ctx: &egui::Context) {
        self.pinned = !self.pinned;
        self.settings.pinned = self.pinned;
        self.mark_settings_dirty();
        self.apply_pin(ctx);
    }

    fn apply_pin(&self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if self.pinned {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        }));
    }

    // --- Per-frame -----------------------------------------------------------------

    fn handle_keys(&mut self, ctx: &egui::Context) {
        // Behind a dialog, keys belong to the dialog.
        if self.confirm.is_some() || self.tag_editor.is_some() || self.tag_rename.is_some() {
            return;
        }
        let typing = ctx.egui_wants_keyboard_input();
        // A menu or panel is open: it uses the arrows and Esc.
        let menu = egui::Popup::is_any_open(ctx) || self.theme_menu_open || self.ai_menu_open || self.settings_open;
        // Ctrl+Z: undo the last remove / restore / rename (text boxes keep their own undo).
        let undo = ctx.input(|i| !typing && i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::Z));
        if undo {
            self.undo_last();
        }
        let l_key = ctx.input(|i| !typing && !i.modifiers.command && i.key_pressed(egui::Key::L));
        if l_key {
            self.toggle_loop();
        }
        // Track list selection (the folder column has its own Ctrl+A / Esc
        // while it was the last thing clicked).
        if !typing && !menu && self.sb.drag.is_none() {
            let (all, esc, enter, del, f2) = ctx.input(|i| {
                (
                    i.modifiers.command && i.key_pressed(egui::Key::A),
                    i.key_pressed(egui::Key::Escape),
                    i.key_pressed(egui::Key::Enter),
                    i.key_pressed(egui::Key::Delete),
                    i.key_pressed(egui::Key::F2),
                )
            });
            if esc && !self.search.is_empty() {
                // First the search, then (next time) the selection.
                self.clear_search();
            } else if !self.sb.focused {
                if all {
                    self.select_all_tracks();
                } else if esc {
                    self.track_sel.clear();
                } else if enter {
                    if let Some(t) = self.lead_track() {
                        self.play_from_list(&t);
                    }
                } else if del && self.active != "removed" {
                    // Only ever off Disc's list; files are deleted from the
                    // right-click menu, one at a time.
                    let sel = self.selected_tracks();
                    self.remove_tracks_from_disc(&sel);
                } else if f2 {
                    if let Some(t) = self.lead_track() {
                        self.start_rename(&t);
                    }
                }
            }
            // (held, down, modifiers) for each arrow press.
            let arrows: Vec<(bool, bool, egui::Modifiers)> = ctx.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Key { key: key @ (egui::Key::ArrowUp | egui::Key::ArrowDown), pressed: true, repeat, modifiers, .. } => {
                            Some((*repeat, *key == egui::Key::ArrowDown, *modifiers))
                        }
                        _ => None,
                    })
                    .collect()
            });
            for (held, down, m) in arrows {
                if m.command {
                    let step = if down { -0.05 } else { 0.05 };
                    self.set_volume(((self.settings.volume + step) * 100.0).round() / 100.0);
                } else {
                    self.step_selection(down, m.shift, held);
                }
            }
        }
        let (focus_search, space, left, right, s_key) = ctx.input(|i| {
            let ctrl_f = i.modifiers.command && i.key_pressed(egui::Key::F);
            (
                ctrl_f || (!typing && i.key_pressed(egui::Key::Slash)),
                !typing && i.key_pressed(egui::Key::Space),
                !typing && i.key_pressed(egui::Key::ArrowLeft),
                !typing && i.key_pressed(egui::Key::ArrowRight),
                !typing && !i.modifiers.command && i.key_pressed(egui::Key::S),
            )
        });
        if focus_search {
            self.search_focus_requested = true;
        }
        if space {
            // While something plays, Space always pauses it. Otherwise it
            // plays the selected song, or carries on with the paused one.
            let picked = self.lead_track().filter(|t| !t.is_video && self.current.as_ref().is_none_or(|c| c.id != t.id));
            match picked.filter(|_| !self.is_playing()) {
                Some(t) => self.play_from_list(&t),
                None => {
                    self.play_soon = None;
                    if let Some(t) = self.current.clone() {
                        self.toggle_play(&t, false);
                    }
                }
            }
        }
        if left || right {
            if let Some(a) = &mut self.audio {
                a.seek_relative(if left { -5.0 } else { 5.0 });
            }
        }

        if s_key {
            self.toggle_shuffle();
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> =
            ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if dropped.is_empty() || Instant::now() < self.ignore_drops_until {
            return;
        }
        self.drop_in(dropped);
    }

    /// Dropped onto the window: folders are added to Disc (where they are),
    /// files are copied into the open folder.
    pub fn drop_in(&mut self, dropped: Vec<PathBuf>) {
        let (dirs, files): (Vec<PathBuf>, Vec<PathBuf>) = dropped.into_iter().partition(|p| p.is_dir());
        // Files first: adding a folder opens it.
        let mut said = Vec::new();
        if !files.is_empty() {
            said.push(self.import_into_active(files));
        }
        if !dirs.is_empty() {
            let paths = dirs.into_iter().map(|p| p.to_string_lossy().into_owned()).collect();
            said.push(self.link_folders(paths, ""));
        }
        self.show_toast(said.join("  ·  "));
    }

    fn tick_playback(&mut self) {
        // A track that ran out on its own moves the queue along.
        let ended = self.current.is_some() && self.audio.as_ref().is_some_and(|a| a.finished());
        if ended {
            if let Some(a) = &mut self.audio {
                a.mark_unloaded();
            }
            // Loop: start the same track over instead of moving on.
            if self.settings.loop_one {
                if let Some(t) = self.current.clone() {
                    self.play_track(&t, 0.0);
                    return;
                }
            }
            if self.queue_index.is_some() {
                let was = self.current.as_ref().map(|t| t.id.clone());
                self.play_next();
                // The selection comes along if it was just this song.
                let now = self.current.as_ref().map(|t| t.id.clone());
                if let (Some(was), Some(now)) = (was, now) {
                    if was != now && self.track_sel.len() == 1 && self.track_sel.contains(&was) && self.view.iter().any(|t| t.id == now) {
                        self.select_track(&now, false, false);
                    }
                }
            }
        }
    }

    fn handle_confirm(&mut self, ctx: &egui::Context) {
        let Some((c, _)) = &self.confirm else { return };
        match crate::widgets::confirm_modal(ctx, c) {
            ConfirmResult::Open => {}
            ConfirmResult::Cancelled => self.confirm = None,
            ConfirmResult::Confirmed => {
                if let Some((_, action)) = self.confirm.take() {
                    match action {
                        PendingConfirm::RemoveFolders(ids) => self.remove_folders(&ids),
                        PendingConfirm::DeleteTrack(t) => self.delete_track(&t),
                        PendingConfirm::DeleteTag(tag) => self.delete_tag_everywhere(&tag),
                        PendingConfirm::Update(rel) => self.updater.install(ctx, rel),
                        PendingConfirm::DeleteTheme(id) => self.delete_theme(ctx, &id),
                    }
                }
            }
        }
    }

    fn handle_update(&mut self, ctx: &egui::Context) {
        match self.updater.status() {
            crate::update::Status::Failed(msg) => {
                self.show_toast(msg);
                self.updater.reset();
            }
            crate::update::Status::Ready(exe) if self.restart_into.is_none() => {
                self.restart_into = Some(exe);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            _ => {}
        }
    }

    fn draw_toast(&mut self, ctx: &egui::Context) {
        let Some((text, at)) = &self.toast else { return };
        if at.elapsed() > Duration::from_secs(4) {
            self.toast = None;
            return;
        }
        let text = text.clone();
        egui::Area::new(egui::Id::new("toast"))
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -(crate::ui_player::HEIGHT + 14.0)))
            .order(egui::Order::Foreground)
            .interactable(false)
            .show(ctx, |ui| {
                crate::widgets::popup_frame(0)
                    .corner_radius(egui::CornerRadius::same(theme::PANEL_RADIUS))
                    .inner_margin(egui::Margin::symmetric(12, 7))
                    .show(ui, |ui| {
                        ui.add(egui::Label::new(egui::RichText::new(text).font(theme::font(12.5)).color(theme::TEXT())).extend());
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(500));
    }

    fn save_if_due(&mut self) {
        if let Some(at) = self.settings_dirty_at {
            if at.elapsed() > Duration::from_millis(800) {
                self.settings_dirty_at = None;
                persist::save(&self.settings);
            }
        }
        if self.last_cache_save.elapsed() > Duration::from_secs(30) {
            self.last_cache_save = Instant::now();
            self.waves.save_cache();
        }
    }
}

impl eframe::App for DiscApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        crate::widgets::track_context_menu_clicks(&ctx);
        // Keep the Windows frame in the theme's colors.
        let now = theme::current();
        let colors = (now.top_edge(), now.border);
        if self.titlebar_colors != Some(colors) && crate::titlebar::apply(frame, &now) {
            self.titlebar_colors = Some(colors);
        }
        self.drain_scans();
        self.drain_connector();
        self.rebuild_if_needed();
        self.tick_playback();
        self.handle_keys(&ctx);
        self.tick_play_soon(&ctx);
        self.handle_dropped_files(&ctx);
        // Back in Disc: look again for folders that couldn't be found.
        let focused = ctx.input(|i| i.focused);
        if focused && !self.was_focused {
            for id in &self.missing {
                self.rescan(id);
            }
        }
        self.was_focused = focused;
        let place = crate::window::current(frame, self.settings.window);
        if place != self.settings.window {
            self.settings.window = place;
            self.mark_settings_dirty();
        }
        self.rebuild_if_needed();

        // One backdrop behind everything; the areas on top are see-through.
        now.paint_backdrop(ui.painter(), ctx.content_rect());
        crate::titlebar::show(ui, &ctx);
        crate::ui_player::show(self, ui, &ctx);
        crate::ui_sidebar::show(self, ui, &ctx);
        crate::ui_tracks::show(self, ui, &ctx, frame);

        // The tag dialog first, so a confirmation it asks for draws on top.
        crate::ui_tags::show(self, &ctx);
        crate::ui_tags::show_rename(self, &ctx);
        self.handle_confirm(&ctx);
        self.handle_update(&ctx);
        self.draw_toast(&ctx);
        self.rebuild_if_needed();

        // Only repaint on a timer while something is actually moving.
        // Unfocused, progress updates drop to 4/sec so Disc stays out of
        // the way of whatever app is in front.
        if self.is_playing() {
            let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
            ctx.request_repaint_after(Duration::from_millis(if focused { 33 } else { 250 }));
        }
        self.save_if_due();
    }

    /// Behind the backdrop; only visible for a moment while resizing.
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let area = self.scroll_area_under_pointer(ctx);
        if self.glide.filter(raw, &self.settings.scroll, area, ctx.content_rect().height() * 0.8) {
            ctx.request_repaint();
        }
        if std::mem::take(&mut self.inject_release) {
            let pos = raw
                .events
                .iter()
                .rev()
                .find_map(|e| if let egui::Event::PointerMoved(p) = e { Some(*p) } else { None })
                .unwrap_or(egui::Pos2::ZERO);
            raw.events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            });
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.settings.expanded = self.expanded.iter().cloned().collect();
        self.settings.favorites = self.favorites.iter().cloned().collect();
        self.settings.hidden = { let mut h: Vec<String> = self.hidden.iter().cloned().collect(); h.sort(); h };
        persist::save(&self.settings);
        self.waves.save_cache();
        if let Some(b) = &self.bridge {
            b.shutdown();
        }
        // Everything is saved; hand over to the freshly installed version.
        if let Some(exe) = self.restart_into.take() {
            let _ = std::process::Command::new(exe).spawn();
        }
    }
}

/// Orders a track list for the Sort menu. "default" keeps folder order.
/// Ties always fall back to the name (natural order: "2" before "10").
pub fn sort_tracks(tracks: &mut [TrackRef], key: &str, desc: bool, length: &dyn Fn(&TrackRef) -> Option<f64>) {
    use std::cmp::Ordering;
    if key == "length" {
        // Unknown lengths go last either way.
        tracks.sort_by_cached_key(|t| {
            let ms = length(t).map(|d| (d * 1000.0) as i64);
            (ms.is_none(), ms.map(|v| if desc { -v } else { v }), NaturalName(t.stem.clone()))
        });
        return;
    }
    let ext = |t: &TrackRef| t.path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let by_name = |a: &TrackRef, b: &TrackRef| tree::natural_cmp(&a.stem, &b.stem);
    let cmp: Box<dyn Fn(&TrackRef, &TrackRef) -> Ordering> = match key {
        "name" => Box::new(by_name),
        "modified" => Box::new(move |a, b| a.modified.cmp(&b.modified).then_with(|| by_name(a, b))),
        "size" => Box::new(move |a, b| a.size.cmp(&b.size).then_with(|| by_name(a, b))),
        "type" => Box::new(move |a, b| ext(a).cmp(&ext(b)).then_with(|| by_name(a, b))),
        _ => return,
    };
    tracks.sort_by(|a, b| if desc { cmp(b, a) } else { cmp(a, b) });
}

/// Sorts "2" before "10".
#[derive(PartialEq, Eq)]
struct NaturalName(String);

impl Ord for NaturalName {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        tree::natural_cmp(&self.0, &other.0)
    }
}

impl PartialOrd for NaturalName {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// The same songs, in any order?
fn same_songs(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && {
        let a: HashSet<&String> = a.iter().collect();
        b.iter().all(|id| a.contains(id))
    }
}

fn stem_of(p: &std::path::Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

fn seed() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0x9E3779B97F4A7C15) | 1
}

fn next_rand(state: &mut u64) -> u64 {
    // xorshift64*
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x.wrapping_mul(0x2545F4914F6CDD1D)
}

#[cfg(test)]
mod tests {
    use crate::model::{Track, TrackRef};
    use std::path::PathBuf;
    use std::sync::Arc;

    fn t(name: &str, size: u64, modified: u64) -> TrackRef {
        let path = PathBuf::from(format!(r"C:\m\{name}"));
        Arc::new(Track {
            id: path.to_string_lossy().into_owned(),
            stem: name.rsplit_once('.').map(|(s, _)| s.to_string()).unwrap_or_default(),
            file_name: name.into(),
            path,
            rel_dir: String::new(),
            size,
            modified,
            is_video: false,
            folder_id: "f".into(),
        })
    }

    fn names(v: &[TrackRef]) -> Vec<&str> {
        v.iter().map(|t| t.file_name.as_str()).collect()
    }

    fn sort_tracks(v: &mut [TrackRef], key: &str, desc: bool) {
        super::sort_tracks(v, key, desc, &|_| None);
    }

    #[test]
    fn sorts_by_each_key() {
        let base = vec![t("Track 10.mp3", 5, 300), t("b.wav", 9, 100), t("Track 2.mp3", 1, 200), t("a.mp3", 9, 400)];
        let mut v = base.clone();
        sort_tracks(&mut v, "default", false);
        assert_eq!(names(&v), names(&base));
        sort_tracks(&mut v, "name", false);
        assert_eq!(names(&v), ["a.mp3", "b.wav", "Track 2.mp3", "Track 10.mp3"]);
        sort_tracks(&mut v, "name", true);
        assert_eq!(names(&v), ["Track 10.mp3", "Track 2.mp3", "b.wav", "a.mp3"]);
        sort_tracks(&mut v, "modified", true);
        assert_eq!(names(&v), ["a.mp3", "Track 10.mp3", "Track 2.mp3", "b.wav"]);
        // Same size: falls back to name.
        sort_tracks(&mut v, "size", false);
        assert_eq!(names(&v), ["Track 2.mp3", "Track 10.mp3", "a.mp3", "b.wav"]);
        sort_tracks(&mut v, "type", false);
        assert_eq!(names(&v), ["a.mp3", "Track 2.mp3", "Track 10.mp3", "b.wav"]);
        // By length: unknown ones last, whichever way it goes.
        let len = |t: &TrackRef| match t.stem.as_str() {
            "a" => Some(9.0),
            "b" => None,
            _ => Some(60.0),
        };
        super::sort_tracks(&mut v, "length", false, &len);
        assert_eq!(names(&v), ["a.mp3", "Track 2.mp3", "Track 10.mp3", "b.wav"]);
        super::sort_tracks(&mut v, "length", true, &len);
        assert_eq!(names(&v), ["Track 2.mp3", "Track 10.mp3", "a.mp3", "b.wav"]);
    }
}
