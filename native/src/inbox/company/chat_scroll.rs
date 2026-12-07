//! Smart Auto-Scroll controller, message grouping rules, and transient Copy feedback
//! for ByteHive team chat rooms.

use std::collections::HashMap;

use gpui_kit::*;

use crate::company::chat::ChatMessage;

/// Threshold (px from bottom) within which incoming messages auto-scroll to bottom.
pub(super) const NEAR_BOTTOM_PX: f32 = 72.0;
/// Distance scrolled up before showing a subtle "Jump to latest" pill even with 0 unread.
pub(super) const JUMP_PILL_PX: f32 = 240.0;
/// Consecutive messages from the same sender within 3 minutes merge visually.
pub(super) const GROUP_WINDOW_MS: u64 = 3 * 60 * 1000;
/// Duration to display transient "Copied ✓" state on Copy buttons.
pub(super) const COPY_FEEDBACK_MS: u64 = 1800;

/// Distance from the bottom of a GPUI scroll container.
/// GPUI `ScrollHandle::offset().y` is `<= 0.0` (`-max_offset.y` at the very bottom).
pub(super) fn distance_from_bottom(offset_y: f32, max_offset_y: f32) -> f32 {
    if max_offset_y <= 1.0 {
        return 0.0;
    }
    (max_offset_y + offset_y).max(0.0)
}

/// Pure stickiness predicate: returns true if scroll is within `threshold` px of bottom.
pub(super) fn is_near_bottom(offset_y: f32, max_offset_y: f32, threshold: f32) -> bool {
    distance_from_bottom(offset_y, max_offset_y) <= threshold
}

/// Visual grouping flags for one message inside a timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct GroupPosition {
    /// True when this message continues immediately after the same sender within 3 minutes.
    pub grouped_with_prev: bool,
    /// True when the next message continues immediately from this same sender within 3 minutes.
    pub grouped_with_next: bool,
}

/// Pure grouping predicate: same non-system sender, same day, same kind, within 3 minutes.
pub(super) fn should_group(prev: &ChatMessage, curr: &ChatMessage, same_day: bool) -> bool {
    if !same_day || prev.from_id == "system" || curr.from_id == "system" {
        return false;
    }
    if prev.from_id != curr.from_id || prev.kind != curr.kind {
        return false;
    }
    if prev.ts == 0 || curr.ts < prev.ts {
        return false;
    }
    curr.ts - prev.ts <= GROUP_WINDOW_MS
}

/// Computes `GroupPosition` for message `idx` in `msgs` given per-message day labels.
pub(super) fn group_position(msgs: &[ChatMessage], days: &[Option<String>], idx: usize) -> GroupPosition {
    let curr = &msgs[idx];
    let grouped_with_prev = idx > 0 && should_group(&msgs[idx - 1], curr, days[idx - 1] == days[idx]);
    let grouped_with_next = idx + 1 < msgs.len() && should_group(curr, &msgs[idx + 1], days[idx] == days[idx + 1]);
    GroupPosition { grouped_with_prev, grouped_with_next }
}

/// Per-room smart scroll state.
#[derive(Default)]
struct RoomScrollState {
    handle: ScrollHandle,
    initialized: bool,
    last_count: usize,
    unread_below: usize,
    scrolled_up: bool,
    seq_indices: HashMap<u64, usize>,
}

impl RoomScrollState {
    fn sync(&mut self, msg_count: usize) -> (ScrollHandle, usize, bool) {
        let offset_y = self.handle.offset().y.as_f32();
        let max_y = self.handle.max_offset().y.as_f32();
        let near = is_near_bottom(offset_y, max_y, NEAR_BOTTOM_PX);
        let dist = distance_from_bottom(offset_y, max_y);

        if !self.initialized {
            self.initialized = true;
            self.last_count = msg_count;
            self.unread_below = 0;
            self.scrolled_up = false;
            self.handle.scroll_to_bottom();
            return (self.handle.clone(), 0, false);
        }

        if near {
            self.unread_below = 0;
            self.scrolled_up = false;
        } else {
            self.scrolled_up = dist > JUMP_PILL_PX;
        }

        if msg_count > self.last_count {
            let added = msg_count - self.last_count;
            let was_empty = self.last_count == 0;
            self.last_count = msg_count;
            if near || was_empty {
                self.handle.scroll_to_bottom();
                self.unread_below = 0;
                self.scrolled_up = false;
            } else {
                self.unread_below = self.unread_below.saturating_add(added);
            }
        } else if msg_count < self.last_count {
            self.last_count = msg_count;
            self.unread_below = 0;
        }

        (self.handle.clone(), self.unread_below, self.scrolled_up)
    }

    fn on_scroll(&mut self) {
        let dist = distance_from_bottom(self.handle.offset().y.as_f32(), self.handle.max_offset().y.as_f32());
        if dist <= NEAR_BOTTOM_PX {
            self.unread_below = 0;
            self.scrolled_up = false;
        } else {
            self.scrolled_up = dist > JUMP_PILL_PX;
        }
    }

    fn jump_to_bottom(&mut self) {
        self.handle.scroll_to_bottom();
        self.unread_below = 0;
        self.scrolled_up = false;
    }
}

/// Manages per-room `ScrollHandle`s and stickiness across HQ, Project, Mission, DM, and Solo rooms.
#[derive(Default)]
pub(in crate::inbox) struct ChatScrollBook {
    rooms: HashMap<String, RoomScrollState>,
}

impl ChatScrollBook {
    pub(super) fn sync_room(&mut self, room_id: &str, msg_count: usize) -> (ScrollHandle, usize, bool) {
        self.rooms.entry(room_id.to_string()).or_default().sync(msg_count)
    }

    pub(super) fn on_scroll(&mut self, room_id: &str) {
        if let Some(st) = self.rooms.get_mut(room_id) {
            st.on_scroll();
        }
    }

    pub(super) fn jump_to_bottom(&mut self, room_id: &str) {
        self.rooms.entry(room_id.to_string()).or_default().jump_to_bottom();
    }

    /// Records the scroll child index for each message `seq` in `room_id` so Jump-to-Quote & Search scroll accurately.
    pub(super) fn set_seq_indices(&mut self, room_id: &str, map: HashMap<u64, usize>) {
        self.rooms.entry(room_id.to_string()).or_default().seq_indices = map;
    }

    /// Scrolls `room_id` directly to message `#seq` if indexed.
    pub(super) fn scroll_to_seq(&self, room_id: &str, seq: u64) -> bool {
        let Some(st) = self.rooms.get(room_id) else { return false };
        let Some(&idx) = st.seq_indices.get(&seq) else { return false };
        st.handle.scroll_to_item(idx);
        true
    }
}

/// Transient "Copied ✓" state for message and code-block Copy buttons.
#[derive(Default)]
pub(in crate::inbox) struct CopyFeedback {
    key: Option<String>,
    at_ms: u64,
}

impl CopyFeedback {
    pub(super) fn mark(&mut self, key: String, now_ms: u64) {
        self.key = Some(key);
        self.at_ms = now_ms;
    }

    pub(super) fn active_key(&self, now_ms: u64) -> Option<String> {
        let k = self.key.as_ref()?;
        (now_ms.saturating_sub(self.at_ms) < COPY_FEEDBACK_MS).then(|| k.clone())
    }

    pub(super) fn is_copied(&self, key: &str, now_ms: u64) -> bool {
        self.key.as_deref() == Some(key) && now_ms.saturating_sub(self.at_ms) < COPY_FEEDBACK_MS
    }

    pub(super) fn clear_if(&mut self, key: &str, stamp: u64) -> bool {
        if self.key.as_deref() == Some(key) && self.at_ms == stamp {
            self.key = None;
            return true;
        }
        false
    }
}

/// Counts unread visible non-owner, non-system messages in `room` with `seq > seen_seq`
/// (excluding legacy `role == "kanban"` logs in 1-1 DMs).
pub(super) fn owner_unread_count(room: &crate::company::chat::ChatRoom, seen_seq: u64) -> usize {
    room.visible_iter()
        .filter(|m| m.seq > seen_seq && m.from_id != "owner" && m.from_id != "system")
        .count()
}

/// Computes effective Owner unread count for `room` using `seen_seq` when recorded,
/// or falling back to the Owner's latest sent message seq so historical answered threads
/// do not falsely light up on cold start while new replies still surface immediately.
pub(super) fn effective_owner_unread(room: &crate::company::chat::ChatRoom, seen_seq: Option<u64>) -> usize {
    let baseline = seen_seq.unwrap_or_else(|| {
        room.visible_iter()
            .rev()
            .find(|m| m.from_id == "owner")
            .map(|m| m.seq)
            .unwrap_or(0)
    });
    owner_unread_count(room, baseline)
}

/// Formats an unread count for sidebar badge pills (`1..=99`, `"99+"`, or `None` when 0).
pub(super) fn unread_badge_label(count: usize) -> Option<String> {
    if count == 0 {
        None
    } else if count > 99 {
        Some("99+".into())
    } else {
        Some(count.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        GROUP_WINDOW_MS, NEAR_BOTTOM_PX, distance_from_bottom, group_position, is_near_bottom,
        owner_unread_count, should_group, unread_badge_label,
    };
    use crate::company::chat::{ChatMessage, ChatRoom};

    fn msg(seq: u64, from: &str, kind: &str, ts: u64) -> ChatMessage {
        ChatMessage {
            seq,
            ts,
            from_id: from.into(),
            from_name: from.into(),
            role: kind.into(),
            kind: kind.into(),
            text: format!("m{seq}"),
            mentions: Vec::new(),
            artifact: None,
            pin_id: None,
            activity: None,
        }
    }

    #[test]
    fn scroll_stickiness_math_respects_threshold_and_short_content() {
        // Short content (no overflow) is always considered near bottom
        assert!(is_near_bottom(0.0, 0.0, NEAR_BOTTOM_PX));
        assert_eq!(distance_from_bottom(0.0, 0.0), 0.0);

        // At bottom: offset = -max_offset
        assert_eq!(distance_from_bottom(-500.0, 500.0), 0.0);
        assert!(is_near_bottom(-500.0, 500.0, NEAR_BOTTOM_PX));

        // Slightly scrolled up (50px <= 72px): still sticky
        assert_eq!(distance_from_bottom(-450.0, 500.0), 50.0);
        assert!(is_near_bottom(-450.0, 500.0, NEAR_BOTTOM_PX));

        // Scrolled up reading older history (200px > 72px): not sticky
        assert_eq!(distance_from_bottom(-300.0, 500.0), 200.0);
        assert!(!is_near_bottom(-300.0, 500.0, NEAR_BOTTOM_PX));
    }

    #[test]
    fn message_grouping_merges_same_sender_within_three_minutes() {
        let base = 1_700_000_000_000u64;
        let m1 = msg(1, "nam", "chat", base);
        let m2 = msg(2, "nam", "chat", base + 60_000);
        let m3 = msg(3, "nam", "chat", base + GROUP_WINDOW_MS);
        let m4 = msg(4, "nam", "chat", base + GROUP_WINDOW_MS + 1);
        let m5 = msg(5, "an", "chat", base + 65_000);
        let sys = msg(6, "system", "system", base + 66_000);

        assert!(should_group(&m1, &m2, true));
        assert!(!should_group(&m1, &m2, false)); // cross-day never groups
        assert!(should_group(&m1, &m3, true)); // exact 3-min boundary groups
        assert!(!should_group(&m1, &m4, true)); // >3 min breaks group
        assert!(!should_group(&m2, &m5, true)); // different sender breaks group
        assert!(!should_group(&m2, &sys, true)); // system message never groups

        let timeline = vec![m1, m2, msg(3, "nam", "chat", base + 120_000), m5];
        let days = vec![Some("Today".into()); 4];
        let p0 = group_position(&timeline, &days, 0);
        let p1 = group_position(&timeline, &days, 1);
        let p2 = group_position(&timeline, &days, 2);
        let p3 = group_position(&timeline, &days, 3);
        assert!(!p0.grouped_with_prev && p0.grouped_with_next);
        assert!(p1.grouped_with_prev && p1.grouped_with_next);
        assert!(p2.grouped_with_prev && !p2.grouped_with_next);
        assert!(!p3.grouped_with_prev && !p3.grouped_with_next);
    }

    #[test]
    fn owner_unread_count_skips_owner_and_system_messages() {
        let mut room = ChatRoom::new("dm-founder", "@CEO", None);
        room.append(1, "owner", "You", "owner", "owner", "Hi CEO", vec![], None, None);
        room.append(2, "system", "ByteHive", "system", "system", "Note", vec![], None, None);
        room.append(3, "founder", "CEO", "founder", "ceo", "Reply 1", vec![], None, None);
        room.append(4, "founder", "CEO", "founder", "ceo", "Reply 2", vec![], None, None);
        assert_eq!(owner_unread_count(&room, 0), 2);
        assert_eq!(owner_unread_count(&room, 3), 1);
        assert_eq!(owner_unread_count(&room, 4), 0);
        // Unseen room falls back to Owner's latest sent message (seq 1) -> 2 unread replies
        assert_eq!(super::effective_owner_unread(&room, None), 2);
        assert_eq!(super::effective_owner_unread(&room, Some(4)), 0);
        // Owner sends a newer message -> unseen baseline advances to seq 5 -> 0 unread
        room.append(5, "owner", "You", "owner", "owner", "Thanks", vec![], None, None);
        assert_eq!(super::effective_owner_unread(&room, None), 0);
        assert_eq!(unread_badge_label(0), None);
        assert_eq!(unread_badge_label(3), Some("3".into()));
        assert_eq!(unread_badge_label(120), Some("99+".into()));
    }

    #[test]
    fn dm_unread_count_ignores_legacy_kanban_entries() {
        let mut dm = ChatRoom::new("dm-p-nam", "@Nam", Some("bytehive".into()));
        dm.append(1, "p-qa", "An", "kanban", "handoff", "[Kanban Review Needed · T-0012] check", vec![], None, None);
        dm.append(2, "p-qa", "An", "kanban", "verdict", "[Kanban Approved · T-0012] ok", vec![], None, None);
        assert_eq!(owner_unread_count(&dm, 0), 0);
        assert_eq!(super::effective_owner_unread(&dm, None), 0);

        dm.append(3, "owner", "You", "owner", "owner", "Hi Nam", vec![], None, None);
        dm.append(4, "p-qa", "An", "kanban", "verdict", "[Kanban Changes Requested · T-0013]", vec![], None, None);
        assert_eq!(owner_unread_count(&dm, 0), 0);
        assert_eq!(super::effective_owner_unread(&dm, None), 0);

        dm.append(5, "p-nam", "Nam", "developer", "specialist", "Chao sep, minh xong roi", vec![], None, None);
        assert_eq!(owner_unread_count(&dm, 0), 1);
        assert_eq!(super::effective_owner_unread(&dm, None), 1);
        assert_eq!(super::effective_owner_unread(&dm, Some(5)), 0);
    }
}
