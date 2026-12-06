//! Composer keyboard navigation (`Up`/`Down`/`Tab`/`Enter`/`Esc` in `@mention` & `/slash` popups),
//! `Ctrl+V` clipboard image/file paste, Drag & Drop file staging, and live `"Will wake: ..."` preview.

use std::path::PathBuf;

use gpui_kit::*;

use crate::company::chat::parse_mentions;
use crate::company::store;
use crate::company::types::Rank;
use crate::fleet::now_ms;

use super::composer_popups::SLASH_COMMANDS;
use super::model::OfficeModel;
use super::state::{CenterView, ComposerMode, ComposerPopup, MAX_STAGED_ATTACHMENTS, StagedAttachment, extract_trigger_query, format_file_size};
use super::*;

/// Tracks keyboard highlight index inside `@mention` and `/slash` autocomplete popups.
#[derive(Default, Clone, Debug)]
pub(in crate::inbox) struct PopupNavState {
    pub active_idx: usize,
    last_key: String,
}

impl PopupNavState {
    /// Syncs index with current `(popup_kind, query)` and clamps to `0..count`.
    pub(super) fn sync(&mut self, key: &str, count: usize) -> usize {
        if self.last_key != key {
            self.last_key = key.to_string();
            self.active_idx = 0;
        }
        if count == 0 {
            self.active_idx = 0;
        } else if self.active_idx >= count {
            self.active_idx = count - 1;
        }
        self.active_idx
    }

    pub(super) fn move_up(&mut self, count: usize) {
        if count == 0 {
            return;
        }
        self.active_idx = if self.active_idx == 0 { count - 1 } else { self.active_idx - 1 };
    }

    pub(super) fn move_down(&mut self, count: usize) {
        if count == 0 {
            return;
        }
        self.active_idx = (self.active_idx + 1) % count;
    }

    pub(super) fn reset(&mut self) {
        self.active_idx = 0;
        self.last_key.clear();
    }
}

/// Ordered candidate names matching the `@mention` autocomplete popup.
/// When `allowed_members` is `Some` (custom `ch-*` channel), strictly scopes candidates to channel members + `@channel`.
pub(super) fn mention_candidates(m: &OfficeModel, query: &str, allowed_members: Option<&[String]>) -> Vec<String> {
    let q = query.to_ascii_lowercase();
    let in_scope = |pid: &str| allowed_members.is_none_or(|list| list.iter().any(|x| x == pid));
    let mut out = Vec::new();
    for p in m.everyone().filter(|p| in_scope(&p.id)) {
        let is_ceo = p.rank == Rank::Founder;
        let name = if is_ceo { "CEO".to_string() } else { p.name.clone() };
        let role = if is_ceo { "Team Lead" } else { p.title.as_str() };
        if !q.is_empty() && !name.to_ascii_lowercase().contains(&q) && !role.to_ascii_lowercase().contains(&q) {
            continue;
        }
        out.push(name);
    }
    if allowed_members.is_some() {
        if q.is_empty() || "channel".contains(&q) || "all".contains(&q) || "team".contains(&q) {
            out.push("channel".into());
        }
    } else if q.is_empty() || "team".contains(&q) || "all".contains(&q) {
        out.push("team".into());
    }
    out
}

/// Ordered command names matching the `/slash` autocomplete popup.
pub(super) fn slash_candidates(query: &str) -> Vec<&'static str> {
    let q = query.to_ascii_lowercase();
    SLASH_COMMANDS
        .iter()
        .filter(|s| q.is_empty() || s.cmd.contains(&q) || s.desc.to_ascii_lowercase().contains(&q))
        .map(|s| s.cmd)
        .collect()
}

/// Pure preview badge showing who will wake when the Owner submits the current composer draft.
pub(super) fn will_wake_preview(
    center: &CenterView,
    mode: ComposerMode,
    draft: &str,
    m: &OfficeModel,
    solo_label: Option<&str>,
    channel_members: Option<&[String]>,
) -> String {
    if mode == ComposerMode::Solo {
        return format!("Will wake: {}", solo_label.unwrap_or("1 AI"));
    }
    if mode == ComposerMode::Mission {
        return "Will start: Mission Plan (CEO)".into();
    }
    if let CenterView::Agent(pid) = center {
        let name = m
            .person(pid)
            .map(|p| if p.rank == Rank::Founder { "CEO".into() } else { p.name.clone() })
            .unwrap_or_else(|| if pid == crate::company::types::FOUNDER_ID { "CEO".into() } else { pid.clone() });
        return format!("Will wake: {name} (Private DM)");
    }
    let in_scope = |pid: &str| channel_members.is_none_or(|list| list.iter().any(|x| x == pid));
    let fmt_names = |names: &[String]| -> String {
        if names.len() <= 4 {
            format!("Will wake: {}", names.join(", "))
        } else {
            format!("Will wake: {} +{} more", names[..3].join(", "), names.len() - 3)
        }
    };
    let default_target = || -> String {
        if let Some(members) = channel_members {
            if members.iter().any(|id| id == crate::company::types::FOUNDER_ID) {
                return "Will wake: CEO".into();
            }
            let labels: Vec<String> = members
                .iter()
                .filter_map(|id| m.person(id))
                .map(|p| if p.rank == Rank::Founder { "CEO".into() } else { p.name.clone() })
                .collect();
            if !labels.is_empty() {
                return fmt_names(&labels);
            }
        }
        "Will wake: CEO".into()
    };
    let mentions = parse_mentions(draft);
    if mentions.is_empty() {
        return default_target();
    }
    let active_floor = match center {
        CenterView::ProjectRoom(fid) => Some(fid.as_str()),
        _ => m.floors.first().map(|f| f.id.as_str()),
    };
    let mut names: Vec<String> = Vec::new();
    for tok in mentions {
        let lower = tok.to_ascii_lowercase();
        if lower == "team" || lower == "all" || lower == "channel" {
            for p in m.everyone().filter(|p| in_scope(&p.id)) {
                let on_floor = channel_members.is_some()
                    || p.rank == Rank::Founder
                    || active_floor.is_none_or(|f| p.floor_id.as_deref() == Some(f));
                if on_floor {
                    let label = if p.rank == Rank::Founder { "CEO".into() } else { p.name.clone() };
                    if !names.contains(&label) {
                        names.push(label);
                    }
                }
            }
        } else if lower == "ceo" || lower == "founder" {
            if in_scope(crate::company::types::FOUNDER_ID) && !names.iter().any(|n| n == "CEO") {
                names.push("CEO".into());
            }
        } else if let Some(p) = m
            .everyone()
            .filter(|p| in_scope(&p.id))
            .find(|p| p.name.eq_ignore_ascii_case(&tok) || p.title.eq_ignore_ascii_case(&tok))
        {
            let label = if p.rank == Rank::Founder { "CEO".into() } else { p.name.clone() };
            if !names.contains(&label) {
                names.push(label);
            }
        }
    }
    if names.is_empty() {
        default_target()
    } else {
        fmt_names(&names)
    }
}

impl Inbox {
    /// Stages file paths (from Drag & Drop, clipboard paste, or file picker) into `staged_files`.
    pub(super) fn co_stage_paths(&mut self, paths: &[PathBuf], window: Option<&mut Window>, cx: &mut Context<Self>) -> usize {
        let mut added = 0usize;
        for p in paths {
            if self.company.staged_files.len() >= MAX_STAGED_ATTACHMENTS {
                break;
            }
            if !p.is_file() {
                continue;
            }
            let full = p.display().to_string();
            if self.company.staged_files.iter().any(|s| s.path.eq_ignore_ascii_case(&full)) {
                continue;
            }
            let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| full.clone());
            let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_uppercase()).unwrap_or_else(|| "FILE".into());
            let size_label = std::fs::metadata(p).map(|m| format_file_size(m.len())).unwrap_or_else(|_| "File".into());
            self.company.staged_files.push(StagedAttachment { path: full, name, ext, size_label });
            added += 1;
        }
        if added > 0 {
            if let (Some(w), Some(ask)) = (window, self.company.ask.clone()) {
                ask.update(cx, |a, cx| a.focus(w, cx));
            }
            cx.notify();
        }
        added
    }

    /// Saves a clipboard PNG/image into `<company_root>/uploads/` and stages it in the composer.
    pub(super) fn co_try_paste_clipboard_media(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(item) = cx.read_from_clipboard() else { return false };
        for entry in item.entries() {
            match entry {
                ClipboardEntry::ExternalPaths(ext) => {
                    if self.co_stage_paths(ext.paths(), Some(window), cx) > 0 {
                        return true;
                    }
                }
                ClipboardEntry::Image(img) => {
                    if let Some(saved) = self.save_clipboard_png(img) {
                        self.co_stage_paths(&[saved], Some(window), cx);
                        return true;
                    }
                }
                ClipboardEntry::String(_) => {}
            }
        }
        false
    }

    fn save_clipboard_png(&self, img: &Image) -> Option<PathBuf> {
        let base = store::root()?;
        let root = self.co_active_dir().map(|d| store::project_root(&base, &d)).unwrap_or(base);
        let dir = root.join("uploads");
        std::fs::create_dir_all(&dir).ok()?;
        let path = dir.join(format!("paste-{}.png", now_ms()));
        if img.format == ImageFormat::Png {
            std::fs::write(&path, img.bytes()).ok()?;
        } else {
            let decoded = image::load_from_memory(img.bytes()).ok()?;
            decoded.save_with_format(&path, image::ImageFormat::Png).ok()?;
        }
        Some(path)
    }

    /// Handles `Up`/`Down`/`Tab`/`Enter`/`Esc` inside open `@mention` or `/slash` composer popups.
    pub(super) fn co_handle_popup_key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(ask) = self.company.ask.clone() else { return false };
        let draft = ask.read(cx).value().to_string();
        let live_mention = extract_trigger_query(&draft, '@').map(|(_, q)| q.to_string());
        let live_slash = if live_mention.is_none() { extract_trigger_query(&draft, '/').map(|(_, q)| q.to_string()) } else { None };
        let popup = self.company.composer_popup.or_else(|| {
            if live_mention.is_some() { Some(ComposerPopup::Mention) }
            else if live_slash.is_some() { Some(ComposerPopup::Slash) }
            else { None }
        });
        let Some(kind) = popup else { return false };
        if !matches!(kind, ComposerPopup::Mention | ComposerPopup::Slash) {
            return false;
        }
        let key = k.key.as_str();
        let m = k.modifiers;
        if m.control || m.alt || m.platform {
            return false;
        }
        match kind {
            ComposerPopup::Mention => {
                let Some(model) = self.company_snapshot(cx).model else { return false };
                let q = live_mention.as_deref().unwrap_or("");
                let ch_members: Option<Vec<String>> = match &self.company.center {
                    CenterView::Channel(cid) => self
                        .co_active_engine()
                        .and_then(|e| e.view().channels.into_iter().find(|c| &c.id == cid).map(|c| c.members)),
                    _ => None,
                };
                let items = mention_candidates(&model, q, ch_members.as_deref());
                if items.is_empty() { return false; }
                let idx = self.company.popup_nav.sync(&format!("@:{q}"), items.len());
                match key {
                    "up" => { self.company.popup_nav.move_up(items.len()); cx.notify(); true }
                    "down" => { self.company.popup_nav.move_down(items.len()); cx.notify(); true }
                    "tab" | "enter" if !m.shift => {
                        let chosen = items[idx].clone();
                        self.company.popup_nav.reset();
                        self.co_insert_mention(&chosen, window, cx);
                        true
                    }
                    "escape" => { self.company.composer_popup = None; self.company.popup_nav.reset(); cx.notify(); true }
                    _ => false,
                }
            }
            ComposerPopup::Slash => {
                let q = live_slash.as_deref().unwrap_or("");
                let items = slash_candidates(q);
                if items.is_empty() { return false; }
                let idx = self.company.popup_nav.sync(&format!("/:{q}"), items.len());
                match key {
                    "up" => { self.company.popup_nav.move_up(items.len()); cx.notify(); true }
                    "down" => { self.company.popup_nav.move_down(items.len()); cx.notify(); true }
                    "tab" | "enter" if !m.shift => {
                        let cmd = items[idx];
                        self.company.popup_nav.reset();
                        self.co_apply_slash_command(cmd, window, cx);
                        true
                    }
                    "escape" => { self.company.composer_popup = None; self.company.popup_nav.reset(); cx.notify(); true }
                    _ => false,
                }
            }
            ComposerPopup::Tools => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PopupNavState, slash_candidates, will_wake_preview};
    use crate::company::types::Rank;
    use crate::inbox::company::model::{Counts, OfficeFloor, OfficeModel, OfficePerson, OfficeState};
    use crate::inbox::company::state::{CenterView, ComposerMode};

    fn person(id: &str, name: &str, rank: Rank, floor: Option<&str>) -> OfficePerson {
        OfficePerson {
            id: id.into(), name: name.into(), rank, title: "Dev".into(), state: OfficeState::Idle,
            doing: None, floor_id: floor.map(str::to_string), seated: true, cli: "agy".into(),
            model: None, effort: None,
            shirt: "#111".into(), hair: "#111".into(), prop: "laptop".into(), seat: 0, printing: false, active_room: None,
        }
    }

    fn model() -> OfficeModel {
        OfficeModel {
            founder: Some(person("founder", "CEO", Rank::Founder, None)),
            floors: vec![OfficeFloor {
                id: "app".into(), name: "app".into(), dir: "D:\\app".into(), open: true, lit: true,
                people: vec![person("p-nam", "Nam", Rank::Staff, Some("app")), person("p-an", "An", Rank::Staff, Some("app"))],
                needs: 0, lead: None, papers: 0, board: None,
            }],
            needs: vec![], jobs: vec![], counts: Counts::default(), flights: vec![],
        }
    }

    #[test]
    fn popup_nav_wraps_and_resets_on_query_change() {
        let mut nav = PopupNavState::default();
        assert_eq!(nav.sync("@:", 3), 0);
        nav.move_up(3);
        assert_eq!(nav.active_idx, 2);
        nav.move_down(3);
        assert_eq!(nav.active_idx, 0);
        nav.move_down(3);
        assert_eq!(nav.active_idx, 1);
        assert_eq!(nav.sync("@:an", 1), 0);
        assert!(slash_candidates("fix").contains(&"fix"));
    }

    #[test]
    fn will_wake_preview_resolves_dm_mentions_team_channel_mission_and_solo() {
        let m = model();
        assert_eq!(will_wake_preview(&CenterView::Hq, ComposerMode::Chat, "hello", &m, None, None), "Will wake: CEO");
        assert_eq!(will_wake_preview(&CenterView::Hq, ComposerMode::Chat, "@Nam @An check this", &m, None, None), "Will wake: Nam, An");
        assert_eq!(will_wake_preview(&CenterView::ProjectRoom("app".into()), ComposerMode::Chat, "@team sync", &m, None, None), "Will wake: CEO, Nam, An");
        assert_eq!(will_wake_preview(&CenterView::Agent("founder".into()), ComposerMode::Chat, "private @Nam", &m, None, None), "Will wake: CEO (Private DM)");
        assert_eq!(will_wake_preview(&CenterView::Agent("p-an".into()), ComposerMode::Chat, "hi", &m, None, None), "Will wake: An (Private DM)");
        let members = vec!["p-nam".to_string(), "p-an".to_string()];
        assert_eq!(will_wake_preview(&CenterView::Channel("ch-eng".into()), ComposerMode::Chat, "@channel go", &m, None, Some(&members)), "Will wake: Nam, An");
        assert_eq!(will_wake_preview(&CenterView::Channel("ch-eng".into()), ComposerMode::Chat, "@CEO outside", &m, None, Some(&members)), "Will wake: Nam, An");
        assert_eq!(super::mention_candidates(&m, "", Some(&members)), vec!["Nam", "An", "channel"]);
        assert_eq!(will_wake_preview(&CenterView::Hq, ComposerMode::Mission, "build X", &m, None, None), "Will start: Mission Plan (CEO)");
        assert_eq!(will_wake_preview(&CenterView::Solo(0), ComposerMode::Solo, "hi", &m, Some("Claude"), None), "Will wake: Claude");
    }
}
