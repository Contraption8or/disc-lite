//! What the search box finds. Every word has to turn up somewhere: in the
//! file name, a tag, or the folders the file is in. "#epic" means the tag
//! "epic" and nothing else.

use crate::model::Track;
use crate::tags::Tags;

pub enum Query {
    Words(Vec<String>),
    /// Exactly this tag.
    Tag(String),
    /// "#ep": no tag is called that (yet), so any tag containing it.
    PartOfTag(String),
}

/// Lowercase, with "_" and "-" as spaces, so "rising tide" finds
/// "Rising_Tide-Marlow".
fn plain(s: &str) -> String {
    s.to_lowercase().replace(['_', '-'], " ")
}

impl Query {
    /// None if there's nothing to search for.
    pub fn parse(raw: &str, tags: &Tags) -> Option<Query> {
        let raw = raw.trim();
        if let Some(tag) = raw.strip_prefix('#') {
            let tag = tag.trim().to_lowercase();
            let exists = tags.values().flatten().any(|t| t.to_lowercase() == tag);
            return Some(if exists { Query::Tag(tag) } else { Query::PartOfTag(tag) });
        }
        if raw.is_empty() {
            return None;
        }
        let words: Vec<String> = plain(raw).split_whitespace().map(String::from).collect();
        // Only dashes and such: look for them as typed.
        Some(Query::Words(if words.is_empty() { vec![raw.to_lowercase()] } else { words }))
    }

    /// Whether `t` matches, and how well: 0 when its name alone does, 1 when
    /// it took a tag or a folder. `folder_name` is the Disc folder it's in.
    pub fn rank(&self, t: &Track, folder_name: &str, tags: &Tags) -> Option<u8> {
        let own = tags.get(&t.id).map(|l| l.as_slice()).unwrap_or(&[]);
        let words = match self {
            Query::Tag(tag) => return own.iter().any(|x| x.to_lowercase() == *tag).then_some(0),
            Query::PartOfTag(part) => return own.iter().any(|x| x.to_lowercase().contains(part)).then_some(0),
            Query::Words(w) => w,
        };
        let raw = t.file_name.to_lowercase();
        let name = plain(&t.file_name);
        let in_name = |w: &String| name.contains(w) || raw.contains(w);
        if words.iter().all(in_name) {
            return Some(0);
        }
        let mut rest = plain(folder_name);
        rest.push('\n');
        rest.push_str(&plain(&t.rel_dir));
        for tag in own {
            rest.push('\n');
            rest.push_str(&plain(tag));
        }
        words.iter().all(|w| in_name(w) || rest.contains(w)).then_some(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(rel: &str, name: &str) -> Track {
        Track {
            id: name.into(),
            path: name.into(),
            file_name: name.into(),
            stem: name.into(),
            rel_dir: rel.into(),
            size: 0,
            modified: 0,
            is_video: false,
            folder_id: "f".into(),
        }
    }

    #[test]
    fn finds_words_tags_and_folders() {
        let mut tags = Tags::new();
        crate::tags::add(&mut tags, "Rising_Tide-Marlow.mp3", "Epic, slow burn");
        crate::tags::add(&mut tags, "other.wav", "epic fail");
        let t = track("Trailers/2024", "Rising_Tide-Marlow.mp3");
        let rank = |q: &str| Query::parse(q, &tags).unwrap().rank(&t, "Score", &tags);
        assert_eq!(rank("rising tide"), Some(0));
        assert_eq!(rank("marlow rising"), Some(0), "any order");
        assert_eq!(rank("Rising_Tide-Marlow.mp3"), Some(0), "as it's written");
        assert_eq!(rank("tide epic"), Some(1), "name and tag together");
        assert_eq!(rank("score trailers"), Some(1), "folders");
        assert_eq!(rank("tide jazz"), None, "every word counts");
        // Plain tag names still work without the #.
        assert_eq!(rank("epic"), Some(1));
        // # is that exact tag...
        assert_eq!(rank("#epic"), Some(0));
        assert_eq!(rank("#Slow Burn"), Some(0));
        let other = track("", "other.wav");
        assert_eq!(Query::parse("#epic", &tags).unwrap().rank(&other, "", &tags), None);
        // ...or, while it's still being typed, any tag containing it.
        assert_eq!(rank("#ep"), Some(0));
        assert_eq!(rank("#tide"), None);
        assert!(Query::parse("  ", &tags).is_none());
    }
}
