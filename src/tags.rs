//! Song tags: free-form labels per track ("epic", "intro", "lofi"), kept in
//! settings as { track path: [tag, ...] }. Tags keep the capitalization they
//! were first typed with, but compare case-insensitively.

use std::collections::{BTreeMap, HashMap};

pub type Tags = BTreeMap<String, Vec<String>>;

const MAX_LEN: usize = 40;

/// What a typed tag becomes: trimmed, inner spaces collapsed, a leading "#"
/// dropped, at most 40 characters. None if nothing's left.
pub fn normalize(raw: &str) -> Option<String> {
    let s = raw.trim().trim_start_matches('#');
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s: String = s.chars().take(MAX_LEN).collect();
    let s = s.trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// The spelling a tag already has somewhere in the library, so "Epic" and
/// "epic" don't become two tags.
fn existing_spelling(tags: &Tags, tag: &str) -> Option<String> {
    let low = tag.to_lowercase();
    tags.values().flatten().find(|t| t.to_lowercase() == low).cloned()
}

/// Adds each comma-separated tag in `raw` to `track`. Returns how many were new.
pub fn add(tags: &mut Tags, track: &str, raw: &str) -> usize {
    let mut added = 0;
    for part in raw.split(',') {
        let Some(tag) = normalize(part) else { continue };
        let tag = existing_spelling(tags, &tag).unwrap_or(tag);
        let list = tags.entry(track.to_string()).or_default();
        if !list.iter().any(|t| t.to_lowercase() == tag.to_lowercase()) {
            list.push(tag);
            added += 1;
        }
    }
    if tags.get(track).is_some_and(|l| l.is_empty()) {
        tags.remove(track);
    }
    added
}

pub fn remove(tags: &mut Tags, track: &str, tag: &str) {
    let low = tag.to_lowercase();
    if let Some(list) = tags.get_mut(track) {
        list.retain(|t| t.to_lowercase() != low);
        if list.is_empty() {
            tags.remove(track);
        }
    }
}

/// Adds tags to several tracks. Returns how many (track, tag) pairs were new.
pub fn add_many(tags: &mut Tags, tracks: &[String], raw: &str) -> usize {
    tracks.iter().map(|t| add(tags, t, raw)).sum()
}

pub fn remove_many(tags: &mut Tags, tracks: &[String], tag: &str) {
    for t in tracks {
        remove(tags, t, tag);
    }
}

/// The tags on any of `tracks`, with how many of them have each (for the
/// multi-song editor: n == tracks.len() means "on all"). Most common first.
pub fn summary(tags: &Tags, tracks: &[String]) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for t in tracks {
        for tag in tags.get(t).into_iter().flatten() {
            match out.iter_mut().find(|(x, _)| x.to_lowercase() == tag.to_lowercase()) {
                Some(e) => e.1 += 1,
                None => out.push((tag.clone(), 1)),
            }
        }
    }
    // Stable: equal counts keep first-seen order.
    out.sort_by(|a, b| b.1.cmp(&a.1));
    out
}

/// How many songs have `tag`.
pub fn count(tags: &Tags, tag: &str) -> usize {
    let low = tag.to_lowercase();
    tags.values().filter(|l| l.iter().any(|t| t.to_lowercase() == low)).count()
}

/// Removes `tag` from every song. Returns the songs that had it (for undo).
pub fn delete_everywhere(tags: &mut Tags, tag: &str) -> Vec<String> {
    let low = tag.to_lowercase();
    let had: Vec<String> = tags.iter().filter(|(_, l)| l.iter().any(|t| t.to_lowercase() == low)).map(|(id, _)| id.clone()).collect();
    remove_many(tags, &had, tag);
    had
}

/// Each song's tag list before an edit, for undo.
pub type Before = Vec<(String, Vec<String>)>;

/// The name a tag would get if renamed to `raw`: tidied, and if another tag
/// already has that name (in any case), that tag's spelling — the two merge.
/// None if it's empty or wouldn't change anything.
pub fn rename_target(tags: &Tags, old: &str, raw: &str) -> Option<(String, bool)> {
    let new = normalize(raw)?;
    if new == old {
        return None;
    }
    let other = tags
        .values()
        .flatten()
        .find(|t| t.to_lowercase() == new.to_lowercase() && t.to_lowercase() != old.to_lowercase())
        .cloned();
    match other {
        Some(existing) => Some((existing, true)),
        None => Some((new, false)),
    }
}

/// Renames `old` to `raw` on every song (merging into an existing tag of
/// that name). Returns the songs' lists from before, for undo; empty if
/// nothing changed.
pub fn rename_everywhere(tags: &mut Tags, old: &str, raw: &str) -> Before {
    let Some((new, _)) = rename_target(tags, old, raw) else { return Vec::new() };
    let (old_l, new_l) = (old.to_lowercase(), new.to_lowercase());
    let mut before = Vec::new();
    for (id, list) in tags.iter_mut() {
        let Some(i) = list.iter().position(|t| t.to_lowercase() == old_l) else { continue };
        before.push((id.clone(), list.clone()));
        if list.iter().enumerate().any(|(j, t)| j != i && t.to_lowercase() == new_l) {
            // Already has the tag it's merging into.
            list.remove(i);
        } else {
            list[i] = new.clone();
        }
    }
    before
}

/// Puts songs' tag lists back as they were (undo).
pub fn restore(tags: &mut Tags, before: Before) {
    for (id, list) in before {
        if list.is_empty() {
            tags.remove(&id);
        } else {
            tags.insert(id, list);
        }
    }
}

/// A file was renamed: its tags go with it.
pub fn rename(tags: &mut Tags, old: &str, new: &str) {
    if let Some(list) = tags.remove(old) {
        tags.insert(new.to_string(), list);
    }
}

/// Does `track` have a tag containing the search text? (A leading "#" in
/// the search is ignored, so "#epic" works too.)
pub fn matches(tags: &Tags, track: &str, query_lower: &str) -> bool {
    let q = query_lower.trim().trim_start_matches('#').trim();
    !q.is_empty() && tags.get(track).is_some_and(|l| l.iter().any(|t| t.to_lowercase().contains(q)))
}

/// Every tag in use, most-used first (ties alphabetical), with counts.
pub fn all(tags: &Tags) -> Vec<(String, usize)> {
    let mut counts: HashMap<String, (String, usize)> = HashMap::new();
    for t in tags.values().flatten() {
        counts.entry(t.to_lowercase()).or_insert_with(|| (t.clone(), 0)).1 += 1;
    }
    let mut v: Vec<(String, usize)> = counts.into_values().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn several_songs_at_once() {
        let mut t = Tags::new();
        add(&mut t, "a", "Epic");
        let ids: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        assert_eq!(add_many(&mut t, &ids, "epic, Intro"), 5, "a already had Epic");
        add(&mut t, "b", "Lofi");
        assert_eq!(summary(&t, &ids), vec![("Epic".into(), 3), ("Intro".into(), 3), ("Lofi".into(), 1)]);
        remove_many(&mut t, &ids, "intro");
        assert_eq!(summary(&t, &ids), vec![("Epic".into(), 3), ("Lofi".into(), 1)]);
        assert_eq!(summary(&t, &["zzz".to_string()]), vec![]);
    }

    #[test]
    fn delete_everywhere_and_put_back() {
        let mut t = Tags::new();
        add(&mut t, "a", "Epic, Intro");
        add(&mut t, "b", "epic");
        add(&mut t, "c", "Lofi");
        assert_eq!(count(&t, "EPIC"), 2);
        let had = delete_everywhere(&mut t, "epic");
        assert_eq!(had, vec!["a".to_string(), "b".to_string()]);
        assert_eq!(count(&t, "epic"), 0);
        assert_eq!(t["a"], vec!["Intro".to_string()]);
        assert!(!t.contains_key("b"), "b had only that tag");
        assert_eq!(t["c"], vec!["Lofi".to_string()]);
        // Undo = add it back to those songs.
        add_many(&mut t, &had, "Epic");
        assert_eq!(count(&t, "epic"), 2);
    }

    #[test]
    fn rename_everywhere_renames_merges_and_undoes() {
        let mut t = Tags::new();
        add(&mut t, "a", "epic, Intro");
        add(&mut t, "b", "epic");
        add(&mut t, "c", "Big");
        add(&mut t, "d", "Big, epic");
        let original = t.clone();

        // Nothing to do.
        assert_eq!(rename_target(&t, "epic", " epic "), None);
        assert_eq!(rename_target(&t, "epic", "#"), None);
        // Case-only rename is a plain rename, not a merge with itself.
        assert_eq!(rename_target(&t, "epic", "Epic"), Some(("Epic".into(), false)));
        // Renaming to an existing tag (any case) merges into its spelling.
        assert_eq!(rename_target(&t, "epic", "big"), Some(("Big".into(), true)));

        let before = rename_everywhere(&mut t, "epic", "Epic");
        assert_eq!(before.len(), 3);
        assert_eq!(t["a"], vec!["Epic".to_string(), "Intro".to_string()], "keeps its position");

        let before2 = rename_everywhere(&mut t, "Epic", "big");
        assert_eq!(t["a"], vec!["Big".to_string(), "Intro".to_string()]);
        assert_eq!(t["b"], vec!["Big".to_string()]);
        assert_eq!(t["d"], vec!["Big".to_string()], "no duplicate after merging");
        assert_eq!(count(&t, "big"), 4);

        restore(&mut t, before2);
        restore(&mut t, before);
        assert_eq!(t, original);
    }

    #[test]
    fn normalizes_what_you_type() {
        assert_eq!(normalize("  #Epic   Build "), Some("Epic Build".into()));
        assert_eq!(normalize(" # "), None);
        assert_eq!(normalize(&"x".repeat(60)).unwrap().len(), 40);
    }

    #[test]
    fn add_remove_rename_and_match() {
        let mut t = Tags::new();
        assert_eq!(add(&mut t, "a.mp3", "Epic, intro ,, #Lofi"), 3);
        assert_eq!(add(&mut t, "a.mp3", "epic"), 0, "case-insensitive duplicate");
        // A second song reuses the library's spelling.
        assert_eq!(add(&mut t, "b.mp3", "EPIC"), 1);
        assert_eq!(t["b.mp3"], vec!["Epic".to_string()]);

        assert!(matches(&t, "a.mp3", "lo"));
        assert!(matches(&t, "b.mp3", "#epic"));
        assert!(!matches(&t, "b.mp3", "intro"));
        assert!(!matches(&t, "c.mp3", "epic"));
        assert!(!matches(&t, "a.mp3", "#"));

        assert_eq!(all(&t), vec![("Epic".into(), 2), ("intro".into(), 1), ("Lofi".into(), 1)]);

        rename(&mut t, "a.mp3", "A2.mp3");
        assert!(matches(&t, "A2.mp3", "intro") && !t.contains_key("a.mp3"));
        remove(&mut t, "b.mp3", "epic");
        assert!(!t.contains_key("b.mp3"), "empty lists are dropped");
    }
}
