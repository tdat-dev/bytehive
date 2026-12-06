//! Dynamic custom group channels (`ch-<slug>`) persisted in `<company_root>/channels.json`.
//! Each channel defines its own explicit `members` roster so `@mentions` and `@channel` wakes
//! stay strictly scoped to channel participants.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::roles::write_new;

pub const CHANNELS_FILE: &str = "channels.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub topic: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor: Option<String>,
    #[serde(default)]
    pub members: Vec<String>,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub created_at: u64,
}

/// Normalizes a human channel title into a URL/room-safe lowercase slug (`a-z0-9-`).
pub fn channel_slug(name: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = true;
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && (ch.is_whitespace() || matches!(ch, '-' | '_' | '/' | '.')) {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_end_matches('-');
    trimmed.chars().take(36).collect::<String>().trim_end_matches('-').to_string()
}

pub fn channel_room_id(slug: &str) -> String {
    let s = channel_slug(slug);
    if s.is_empty() { String::new() } else { format!("ch-{s}") }
}

pub fn channels_path(root: &Path) -> PathBuf {
    root.join(CHANNELS_FILE)
}

fn dedup_members(members: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for m in members {
        let clean = m.trim();
        if !clean.is_empty() && !out.iter().any(|x: &String| x == clean) {
            out.push(clean.to_string());
        }
    }
    out
}

/// Cohesive collection managing custom channel CRUD and disk persistence.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelBook {
    items: Vec<ChannelDef>,
}

impl ChannelBook {
    pub fn load(root: &Path) -> Self {
        let path = channels_path(root);
        let raw = match fs::read_to_string(&path) {
            Ok(s) => s,
            Err(_) => return Self::default(),
        };
        let clean = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
        let items = serde_json::from_str::<Vec<ChannelDef>>(clean).unwrap_or_default();
        Self { items }
    }

    pub fn save(&self, root: &Path) -> io::Result<()> {
        fs::create_dir_all(root)?;
        let json = serde_json::to_string_pretty(&self.items)?;
        write_new(&channels_path(root), &json)
    }

    pub fn all(&self) -> &[ChannelDef] {
        &self.items
    }

    pub fn get(&self, id: &str) -> Option<&ChannelDef> {
        self.items.iter().find(|c| c.id == id)
    }

    pub fn members_of(&self, room_id: &str) -> Option<&[String]> {
        self.get(room_id).map(|c| c.members.as_slice())
    }

    pub fn create_channel(
        &mut self,
        name: &str,
        topic: &str,
        floor: Option<String>,
        members: Vec<String>,
        created_at: u64,
    ) -> Result<ChannelDef, String> {
        let display = name.trim();
        let slug = channel_slug(display);
        if slug.is_empty() {
            return Err("Channel name must include at least one letter or number.".into());
        }
        let mut id = channel_room_id(&slug);
        if self.items.iter().any(|c| c.id == id && !c.archived) {
            return Err(format!("Channel #{slug} already exists."));
        }
        if self.items.iter().any(|c| c.id == id) {
            let mut n = 2u32;
            while self.items.iter().any(|c| c.id == format!("ch-{slug}-{n}")) {
                n += 1;
            }
            id = format!("ch-{slug}-{n}");
        }
        let def = ChannelDef {
            id,
            name: display.to_string(),
            topic: topic.trim().to_string(),
            floor,
            members: dedup_members(members),
            archived: false,
            created_at,
        };
        self.items.push(def.clone());
        Ok(def)
    }

    pub fn update_members(&mut self, id: &str, members: Vec<String>) -> Result<ChannelDef, String> {
        let ch = self.items.iter_mut().find(|c| c.id == id).ok_or_else(|| format!("Channel {id} not found."))?;
        ch.members = dedup_members(members);
        Ok(ch.clone())
    }

    pub fn rename_channel(&mut self, id: &str, name: &str, topic: Option<&str>) -> Result<ChannelDef, String> {
        let display = name.trim();
        if channel_slug(display).is_empty() {
            return Err("Channel name must include at least one letter or number.".into());
        }
        let ch = self.items.iter_mut().find(|c| c.id == id).ok_or_else(|| format!("Channel {id} not found."))?;
        ch.name = display.to_string();
        if let Some(t) = topic {
            ch.topic = t.trim().to_string();
        }
        Ok(ch.clone())
    }

    pub fn archive_channel(&mut self, id: &str, archived: bool) -> Result<ChannelDef, String> {
        let ch = self.items.iter_mut().find(|c| c.id == id).ok_or_else(|| format!("Channel {id} not found."))?;
        ch.archived = archived;
        Ok(ch.clone())
    }

    pub fn delete_channel(&mut self, id: &str) -> bool {
        let before = self.items.len();
        self.items.retain(|c| c.id != id);
        self.items.len() != before
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::{ChannelBook, channel_room_id, channel_slug};

    #[test]
    fn slug_validation_and_crud_roundtrip_persist_cleanly() {
        assert_eq!(channel_slug("  Design Review / v2 "), "design-review-v2");
        assert_eq!(channel_room_id("Backend Ops"), "ch-backend-ops");
        assert!(channel_slug("!!!").is_empty());

        let tmp = tempfile::tempdir().unwrap();
        let mut book = ChannelBook::default();
        assert!(book.create_channel("   ", "", None, vec![], 1).is_err());

        let created = book
            .create_channel("Design Sync", "UI polish", Some("app".into()), vec!["founder".into(), "p-nam".into(), "p-nam".into()], 100)
            .unwrap();
        assert_eq!(created.id, "ch-design-sync");
        assert_eq!(created.members, vec!["founder", "p-nam"]);
        assert!(book.create_channel("design-sync", "", None, vec![], 101).is_err());

        book.rename_channel(&created.id, "Design & UX", Some("Phase 2A")).unwrap();
        book.update_members(&created.id, vec!["p-nam".into(), "p-an".into()]).unwrap();
        book.save(tmp.path()).unwrap();

        let mut loaded = ChannelBook::load(tmp.path());
        let got = loaded.get("ch-design-sync").expect("reloaded channel");
        assert_eq!(got.name, "Design & UX");
        assert_eq!(got.topic, "Phase 2A");
        assert_eq!(got.members, vec!["p-nam", "p-an"]);
        assert!(!got.archived);

        loaded.archive_channel("ch-design-sync", true).unwrap();
        assert!(loaded.get("ch-design-sync").unwrap().archived);
        let re = loaded.create_channel("Design Sync", "", None, vec!["founder".into()], 200).unwrap();
        assert_eq!(re.id, "ch-design-sync-2");
        assert!(loaded.delete_channel("ch-design-sync-2"));
        assert!(loaded.get("ch-design-sync-2").is_none());
    }
}
