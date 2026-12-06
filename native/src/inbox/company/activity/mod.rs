//! Live Agent Thinking & Execution Steps UI + Persisted MessageActivity accordion.
//!
//! - `tracker`: per-agent/solo turn timer and live activity snapshot cache
//! - `accordion`: shared step rows, working badge, and persisted collapsible accordion
//! - `view`: compact live activity cards for Team and Solo working agents

mod accordion;
mod tracker;
mod view;

pub(in crate::inbox) use tracker::ActivityTracker;
pub(super) use accordion::{render_persisted_accordion, render_working_badge};
pub(super) use view::{render_live_activity_card, render_live_solo_card};
