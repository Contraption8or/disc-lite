use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::model::Folder;
use crate::theme::{self, ThemeSpec};

fn default_volume() -> f32 {
    0.8
}

fn yes() -> bool {
    true
}

fn default_sort() -> String {
    "default".into()
}

fn default_theme() -> String {
    "mono".into()
}

/// Everything Disc Lite remembers between launches.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub folders: Vec<Folder>,
    pub favorites: Vec<String>,
    /// Tracks removed from Disc (by path). The files themselves are untouched.
    pub hidden: Vec<String>,
    #[serde(default = "default_volume")]
    pub volume: f32,
    pub shuffle: bool,
    /// Repeat the current track instead of moving on.
    pub loop_one: bool,
    /// Color theme id: a built-in one or one of `custom_themes`.
    #[serde(default = "default_theme")]
    pub theme: String,
    /// Themes the user made in the theme editor.
    pub custom_themes: Vec<ThemeSpec>,
    /// Mouse wheel speed and drift.
    pub scroll: crate::scroll::ScrollSettings,
    /// The dot pattern behind the track list.
    #[serde(default = "yes")]
    pub dots: bool,
    /// Track list order: "default" (folder order), "name", "length",
    /// "modified", "size", "type".
    #[serde(default = "default_sort")]
    pub sort: String,
    pub sort_desc: bool,
    /// Song tags: { track path: [tag, ...] } (see tags.rs).
    pub tags: crate::tags::Tags,
    pub expanded: Vec<String>,
    pub placement: HashMap<String, String>,
    pub order: HashMap<String, Vec<String>>,
    /// Tracks dragged out of Disc, newest first.
    pub recent: Vec<Used>,
    /// Where the window was, and whether it stays on top.
    pub window: Option<crate::window::Place>,
    pub pinned: bool,
}

/// A track that was dragged out, and when (seconds since 1970).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Used {
    pub id: String,
    #[serde(default)]
    pub at: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            folders: Vec::new(),
            favorites: Vec::new(),
            hidden: Vec::new(),
            volume: default_volume(),
            shuffle: false,
            loop_one: false,
            theme: default_theme(),
            custom_themes: Vec::new(),
            scroll: Default::default(),
            dots: true,
            sort: default_sort(),
            sort_desc: false,
            tags: Default::default(),
            expanded: Vec::new(),
            placement: HashMap::new(),
            order: HashMap::new(),
            recent: Vec::new(),
            window: None,
            pinned: false,
        }
    }
}

impl Settings {
    /// The theme with this id; the default one if there's no such theme.
    pub fn theme_spec(&self, id: &str) -> ThemeSpec {
        let mut all = theme::builtins();
        all.extend(self.custom_themes.iter().cloned());
        let i = all.iter().position(|t| t.id == id).unwrap_or(0);
        all.swap_remove(i)
    }

    /// Notes that these tracks were just used (newest first, 50 at most).
    pub fn note_used(&mut self, ids: &[String], at: u64) {
        self.recent.retain(|u| !ids.contains(&u.id));
        self.recent.splice(0..0, ids.iter().map(|id| Used { id: id.clone(), at }));
        self.recent.truncate(50);
    }

    /// Adds a theme of the user's, or updates it if it's one of theirs
    /// already. Built-in themes are never changed. Returns its id.
    pub fn save_theme(&mut self, mut spec: ThemeSpec) -> String {
        spec.name = spec.name.trim().to_string();
        if spec.name.is_empty() {
            spec.name = "My theme".into();
        }
        if let Some(t) = self.custom_themes.iter_mut().find(|t| t.id == spec.id) {
            *t = spec.clone();
            return spec.id;
        }
        // "My theme", "My theme 2", ...
        let base = spec.name.clone();
        let mut n = 1;
        while self.custom_themes.iter().any(|t| t.name == spec.name) {
            n += 1;
            spec.name = format!("{base} {n}");
        }
        let mut k = 1;
        while self.custom_themes.iter().any(|t| t.id == format!("custom-{k}")) {
            k += 1;
        }
        spec.id = format!("custom-{k}");
        self.custom_themes.push(spec.clone());
        spec.id
    }
}

/// %APPDATA%\Disc Lite — the same folder the Electron build used, so the
/// two live side by side (this file is new; nothing of the old app's is
/// modified).
pub fn data_dir() -> PathBuf {
    // Override for testing against a throwaway profile.
    if let Some(dir) = std::env::var_os("DISC_LITE_DATA") {
        return PathBuf::from(dir);
    }
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Disc Lite")
}

fn settings_path() -> PathBuf {
    data_dir().join("disc-lite-settings.json")
}

pub fn waveform_cache_path() -> PathBuf {
    data_dir().join("waveforms.cache")
}

/// None means "first launch" (no settings file yet).
pub fn load() -> Option<Settings> {
    let text = std::fs::read_to_string(settings_path()).ok()?;
    serde_json::from_str(&text).ok()
}

/// Written to a temp file then renamed, so a crash mid-write can't leave a
/// half-written settings file behind.
pub fn save(settings: &Settings) {
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let Ok(json) = serde_json::to_string_pretty(settings) else { return };
    let tmp = dir.join("disc-lite-settings.json.tmp");
    if std::fs::write(&tmp, json).is_ok() {
        let _ = std::fs::rename(&tmp, settings_path());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recently_used_is_newest_first_without_repeats() {
        let mut s = Settings::default();
        s.note_used(&["a".into(), "b".into()], 1);
        s.note_used(&["b".into(), "c".into()], 2);
        let ids: Vec<&str> = s.recent.iter().map(|u| u.id.as_str()).collect();
        assert_eq!(ids, ["b", "c", "a"]);
        for i in 0..80 {
            s.note_used(&[i.to_string()], 3);
        }
        assert_eq!((s.recent.len(), s.recent[0].id.as_str()), (50, "79"));
    }

    #[test]
    fn saving_themes() {
        let mut s = Settings::default();
        let velvet = s.theme_spec("velvet");
        // A copy of a built-in becomes the user's own; the built-in stays.
        let id = s.save_theme(ThemeSpec { name: "  My Velvet ".into(), light: true, ..velvet.clone() });
        assert_eq!(s.theme_spec(&id).name, "My Velvet");
        assert_eq!(s.theme_spec("velvet"), velvet);
        // Saving it again updates it rather than adding another.
        let again = s.save_theme(ThemeSpec { name: "Renamed".into(), ..s.theme_spec(&id) });
        assert_eq!((again, s.custom_themes.len()), (id.clone(), 1));
        // Same name twice gets a number; no name gets one.
        let b = s.save_theme(ThemeSpec { name: "Renamed".into(), ..Default::default() });
        assert_eq!(s.theme_spec(&b).name, "Renamed 2");
        let c = s.save_theme(ThemeSpec { name: " ".into(), ..Default::default() });
        assert_eq!(s.theme_spec(&c).name, "My theme");
        assert!(id != b && b != c);
        // They survive a restart, and an unknown theme means the default.
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.custom_themes, s.custom_themes);
        assert_eq!(back.theme_spec("gone").id, "mono");
        // Settings from before custom themes still load.
        assert!(serde_json::from_str::<Settings>(r#"{"theme":"plum"}"#).unwrap().custom_themes.is_empty());
    }
}
