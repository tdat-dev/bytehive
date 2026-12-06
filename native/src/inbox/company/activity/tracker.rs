//! Tracks active agent turn timers and caches latest parsed `LiveAgentActivity`
//! snapshots so steps survive transient screen clears between tool invocations.

use std::collections::HashMap;

use crate::company::activity::{LiveAgentActivity, MessageActivity, parse_live_activity};

#[derive(Default)]
pub(in crate::inbox) struct ActivityTracker {
    turn_started: HashMap<String, u64>,
    snapshots: HashMap<String, LiveAgentActivity>,
}

impl ActivityTracker {
    /// Stamps the start of a newly delivered turn (from `Effect::Deliver`) if not already active.
    pub(in crate::inbox::company) fn mark_started(&mut self, key: &str, now_ms: u64) {
        self.turn_started.entry(key.to_string()).or_insert(now_ms);
    }

    /// Updates and returns the live activity snapshot for a working agent or solo seat.
    pub(in crate::inbox::company) fn observe_working(&mut self, key: &str, screen: &str, cli: &str, now_ms: u64) -> LiveAgentActivity {
        let started = *self.turn_started.entry(key.to_string()).or_insert(now_ms);
        let elapsed = now_ms.saturating_sub(started) / 1000;
        let mut fresh = parse_live_activity(screen, cli, elapsed);

        // Preserve richer prior steps/thinking if the terminal momentarily cleared mid-turn.
        if let Some(prev) = self.snapshots.get(key) {
            if fresh.steps.is_empty() && !prev.steps.is_empty() {
                fresh.steps = prev.steps.clone();
            }
            if fresh.thinking_preview.is_none() && prev.thinking_preview.is_some() {
                fresh.thinking_preview = prev.thinking_preview.clone();
            }
            if fresh.elapsed_secs == 0 {
                fresh.elapsed_secs = prev.elapsed_secs;
            }
        }
        self.snapshots.insert(key.to_string(), fresh.clone());
        fresh
    }

    /// Snapshots all cached persisted `MessageActivity` entries (with live elapsed secs) for `FleetHost`.
    pub(in crate::inbox::company) fn snapshot_persisted_map(&self, now_ms: u64) -> HashMap<String, MessageActivity> {
        let mut out = HashMap::with_capacity(self.snapshots.len());
        for (k, live) in &self.snapshots {
            let mut copy = live.clone();
            if let Some(&started) = self.turn_started.get(k) {
                copy.elapsed_secs = copy.elapsed_secs.max(now_ms.saturating_sub(started) / 1000);
            }
            if let Some(act) = copy.to_persisted() {
                out.insert(k.clone(), act);
            }
        }
        out
    }

    /// Snapshots per-agent turn start timestamps (ms) for `FleetHost` fallback duration math.
    pub(in crate::inbox::company) fn snapshot_started_map(&self) -> HashMap<String, u64> {
        self.turn_started.clone()
    }

    /// Completes tracking for `key` and returns the persisted `MessageActivity`, if any.
    pub(in crate::inbox::company) fn finish(&mut self, key: &str) -> Option<MessageActivity> {
        self.turn_started.remove(key);
        self.snapshots.remove(key).and_then(|live| live.to_persisted())
    }

    /// Clears stale state for an agent no longer working (called AFTER `engine.tick` drains replies).
    pub(in crate::inbox::company) fn clear_idle(&mut self, key: &str) {
        self.turn_started.remove(key);
        self.snapshots.remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::ActivityTracker;

    #[test]
    fn tracker_preserves_steps_across_screen_clear_and_computes_duration() {
        let mut tr = ActivityTracker::default();
        tr.mark_started("nam", 10_000);
        tr.observe_working("nam", "• Edited chat_view.rs\n⠋ Ran cargo test", "agy", 16_000);
        // Simulate terminal clearing right before room_post at t = 28_000
        tr.observe_working("nam", "", "agy", 28_000);
        let map = tr.snapshot_persisted_map(28_000);
        let act = map.get("nam").expect("persisted snapshot");
        assert_eq!(act.duration_secs, 18);
        assert_eq!(act.steps.len(), 2);
        assert_eq!(act.files_touched, 1);
        assert_eq!(act.tools_used, 1);
    }
}
