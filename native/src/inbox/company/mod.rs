//! The Company in the Inbox: Needs you, the job box, Jobs and the floors in 2D,
//! ported from src/company/office/rail.ts, model.ts and office.css. A person's
//! desk is their seat on the stage, with a crumb back here.

mod activity;
mod channel_modal;
mod chat_actions;
mod chat_cards;
mod chat_header;
mod chat_media;
mod chat_menu;
mod chat_scroll;
mod chat_search;
mod chat_view;
mod composer_nav;
mod composer_popups;
mod composer_strips;
mod composer_toolbar;
mod composer_view;
mod delivery;
mod demo;
mod floors;
mod jobs;
mod kanban_view;
mod look;
mod looks;
mod markdown;
mod model;
mod model_picker;
mod office;
mod project_picker;
mod rail;
mod rows;
mod source;
mod state;
mod studio;
mod studio_skills;
mod tags3d;
mod tidy;
mod top_bar;
mod view;
mod words;
mod workspace;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod doing_tests;

// Named, not the Inbox's glob: its colours would clash with the Company's own (look.rs).
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::style::{icon, tip};
use super::{Inbox, chrome};
use crate::fleet::now_ms;

pub(in crate::inbox) use state::CompanyUi;

/// What the page shows this frame: the office, or a line saying why there is none.
struct Snapshot {
    pub model: Option<model::OfficeModel>,
    /// Starting, or the Company runs in another window.
    pub note: Option<String>,
    /// The company could not be loaded.
    pub error: Option<String>,
}
