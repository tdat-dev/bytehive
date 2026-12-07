//! What the Company page holds between frames (rail.ts's sets and the job box),
//! opening and closing it, and what the owner's clicks do.

use std::collections::{HashMap, HashSet};

use crate::company::types::FOUNDER_ID;
use crate::inbox::Launch;
use crate::presets::PRESETS;
use super::rows::Target;
use super::words::*;
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::inbox) enum TeamTab {
    #[default]
    Workspace,
    Studio,
    Brain,
    Office3d,
}

/// Dual-surface Right Rail mode (Linear/Devin pattern):
/// Executive Decisions by default, or slide-in Artifact/Trace Inspector when clicking a handoff card.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::inbox) enum RightPanel {
    #[default]
    Decisions,
    Artifact {
        title: String,
        author: String,
        path: String,
        floor_dir: Option<String>,
        verdict: Option<String>,
    },
    Trace {
        person_id: String,
    },
}

/// What the Center Stage of the Team Agents Workspace is currently showing.
/// Clicking the CEO, a mission, a specialist, or a Quick Solo agent stays inside
/// the Team Workspace instead of jumping to a raw terminal screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::inbox) enum CenterView {
    #[default]
    Hq,
    ProjectRoom(String),
    Channel(String),
    Mission(String),
    Agent(String),
    Solo(usize),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::inbox) enum ComposerMode {
    #[default]
    Chat,
    Mission,
    Solo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::inbox) enum ComposerPopup {
    Mention,
    Slash,
    Tools,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::inbox) struct ReplyTarget {
    pub room_id: String,
    pub seq: u64,
    pub author: String,
    pub excerpt: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::inbox) struct StagedAttachment {
    pub path: String,
    pub name: String,
    pub ext: String,
    pub size_label: String,
}

pub(super) const MAX_STAGED_ATTACHMENTS: usize = 6;

pub(super) fn format_file_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{} KB", (bytes + 512) / 1024)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// Extracts an active `@query` or `/query` token at the very end of the draft for live autocomplete.
pub(super) fn extract_trigger_query(draft: &str, trigger: char) -> Option<(usize, &str)> {
    let bytes = draft.as_bytes();
    let mut i = bytes.len();
    while i > 0 {
        let ch = draft[..i].chars().next_back()?;
        if ch == trigger {
            let start = i - ch.len_utf8();
            let boundary_ok = start == 0 || draft[..start].chars().next_back().is_some_and(|c| c.is_whitespace());
            if boundary_ok {
                return Some((start, &draft[i..]));
            }
            return None;
        }
        if ch.is_whitespace() {
            return None;
        }
        i -= ch.len_utf8();
    }
    None
}

/// Assembles a clean outgoing prompt combining optional reply quote, active directives, body, and attached files.
pub(super) fn compose_outgoing_payload(
    raw_text: &str,
    reply: Option<&ReplyTarget>,
    tags: &[String],
    attachments: &[StagedAttachment],
) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(r) = reply {
        parts.push(format!("> Replying to {} (#{}): \"{}\"", r.author, r.seq, r.excerpt));
    }
    if !tags.is_empty() {
        parts.push(format!("[Style/Tools: {}]", tags.join(", ")));
    }
    let body = raw_text.trim();
    if !body.is_empty() {
        parts.push(body.to_string());
    }
    if !attachments.is_empty() {
        let mut lines = vec!["[Attached files]".to_string()];
        for a in attachments {
            lines.push(format!("- {}", a.path));
        }
        parts.push(lines.join("\n"));
    }
    parts.join("\n\n")
}

#[derive(Clone, Debug)]
pub(in crate::inbox) struct OwnerNote {
    /// Canonical project key so notes never bleed across isolated projects.
    pub project: String,
    /// "founder", a specialist person id, or "solo:<seat_id>".
    pub target: String,
    pub text: String,
}

#[derive(Default)]
pub(in crate::inbox) struct CompanyUi {
    /// The Team Workspace is up as the default home of ByteHive.
    pub open: bool,
    /// Active top-level tab: Workspace (CEO + Missions), Team Studio, or Office 3D.
    pub page_tab: TeamTab,
    /// Active room inside the Center Stage (CEO, Project Group, Mission, Specialist, or Quick Solo).
    pub center: CenterView,
    /// Currently selected project folder (each project owns an isolated Team Engine).
    pub active_project: Option<String>,
    /// Ordered list of opened project workspaces shown on the far-left Project Rail.
    pub project_list: Vec<String>,
    /// Whether `project_list` has been seeded from saved prefs once.
    pub projects_booted: bool,
    /// Whether the inline Project Switcher dropdown is open.
    pub project_menu: bool,
    /// Composer submission mode: Chat (room discussion, no Job), Mission (CEO DAG), or Solo (1 Agent).
    pub composer_mode: ComposerMode,
    /// Active floating composer menu (`@` Mention, `/` Slash commands, or `Tools` directives/MCP).
    pub composer_popup: Option<ComposerPopup>,
    /// Optional quoted message banner ("In reply to ...") shown above the composer input.
    pub reply_to: Option<ReplyTarget>,
    /// Files staged via the composer's `+` Attach picker (up to `MAX_STAGED_ATTACHMENTS`).
    pub staged_files: Vec<StagedAttachment>,
    /// Active Grok-style prompt modifier chips ("Deep think", "Concise", "Write tests", etc.).
    pub composer_tags: Vec<String>,
    /// Cached host MCP server names for the composer's Tools popover.
    pub host_mcps_cache: Option<Vec<String>>,
    /// Optional lossless KeyPoint pin type attached to the owner's next chat message.
    pub pin_next: Option<crate::company::chat::KeyPointKind>,
    /// Whether the collapsible Pinned Key Points bar is temporarily hidden.
    pub pins_hidden: bool,
    /// Currently selected Mission/Job id in the Workspace center stage.
    pub selected_mission: Option<String>,
    /// Unified composer mode: false = Team (CEO / direct specialist), true = Quick Solo (1 Agent).
    pub solo_mode: bool,
    /// Selected CLI when launching a Quick Solo agent.
    pub solo_cli: String,
    /// Optional model & effort override for Quick Solo launches.
    pub solo_model: Option<String>,
    pub solo_effort: Option<String>,
    /// Inline "+ Add Specialist" picker state in the Team Roster sidebar.
    pub adding_specialist: bool,
    /// Selected AI CLI for the next manually hired specialist.
    pub hire_cli: String,
    /// Optional model & effort override for the next manually hired specialist.
    pub hire_model: Option<String>,
    pub hire_effort: Option<String>,
    /// Cached list of preset CLI ids detected on PATH (populated once).
    pub installed_clis: Option<Vec<&'static str>>,
    /// Owner messages sent during this session, shown cleanly in the room feed.
    pub owner_log: Vec<OwnerNote>,
    /// Opt-in debug console drawer inside an Agent or Solo room (always off by default).
    pub inspect_console: bool,
    /// Active AI engine popover target ("composer" or "hire").
    pub ai_picker: Option<String>,
    /// State for the modular per-CLI Model & Effort picker popover.
    pub model_picker: super::model_picker::ModelPickerUi,
    /// Subtle overflow "..." menu in the room header (Wake, Trace, Debug Console).
    pub room_menu: bool,
    /// Grok-style collapsible left channel/DM sidebar.
    pub sidebar_hidden: bool,
    /// Whether the Right Decisions/Inspector rail is explicitly pinned open (auto-hides when empty).
    pub right_open: bool,
    /// Dual-surface right rail: Decisions vs Artifact/Trace Inspector.
    pub right_panel: RightPanel,
    /// Expanded collapsible receipt/trace cards in the conversation feed.
    pub expanded_traces: HashSet<String>,
    /// Tracks Quick Solo seats currently in Working state so we detect turn completion.
    pub was_working: HashSet<String>,
    /// Last cleaned reply snapshot already persisted per Solo seat key, preventing duplicates.
    pub last_captured: HashMap<String, String>,
    /// Shared Team Brain editor state.
    pub brain_input: Option<Entity<TextareaState>>,
    pub brain_loaded: bool,
    pub brain_status: Option<String>,
    /// Team Studio editor state.
    pub studio: Option<super::studio::StudioState>,
    /// The person whose desk is on the stage, for the crumb back.
    pub desk: Option<String>,
    /// One completely isolated Engine per project folder (keyed by store::project_key).
    pub engines: HashMap<String, crate::company::engine::Engine>,
    /// Maps store::project_key -> original project folder path for background ticks.
    pub engine_dirs: HashMap<String, String>,
    /// Cached view for the active project as of its change count.
    pub view: std::cell::RefCell<Option<(String, u64, crate::company::engine::CompanyView)>>,
    /// The fixture company a debug build shows with BYTEHIVE_COMPANY_DEMO=1, in place of the engine.
    pub demo: Option<super::demo::Demo>,
    /// When the engine last ticked.
    pub ticked: u64,
    /// Why the last action failed, in the owner's words.
    pub failure: Option<String>,
    pub box_failure: Option<String>,
    /// When a failure was said: it clears on its own a few seconds on.
    pub failed_at: u64,
    /// Notes being typed, by job.
    pub notes: HashMap<String, Entity<TextareaState>>,
    /// Jobs whose note box is open, the ones told they need a note, and plans unfolded.
    pub asking: HashSet<String>,
    pub short: HashSet<String>,
    pub unfolded: HashSet<String>,
    /// The job whose menu is open, and the job waiting on its Stop to be confirmed.
    pub menu: Option<String>,
    /// The Needs you list, to tell which cards are cut at its foot.
    pub needs_scroll: ScrollHandle,
    /// The window size and card count the cards were last laid out at.
    pub laid_out: (Size<Pixels>, usize),
    /// The narrow layout's rail, which scrolls as one, and where its cards and its Jobs
    /// heading were painted last (window coordinates), to say what waits below.
    pub rail_scroll: ScrollHandle,
    pub cards_at: std::rc::Rc<std::cell::RefCell<Vec<Bounds<Pixels>>>>,
    pub jobs_at: std::rc::Rc<std::cell::RefCell<Option<Bounds<Pixels>>>>,
    pub confirm: Option<String>,
    /// The job box, made the first time the page shows.
    pub ask: Option<Entity<TextareaState>>,
    /// Per-room smart auto-scroll handles & unread-below counters.
    pub chat_scroll: std::cell::RefCell<super::chat_scroll::ChatScrollBook>,
    /// Transient "Copied ✓" state for message and code-block Copy buttons.
    pub copy_feedback: super::chat_scroll::CopyFeedback,
    /// Focus handle for the chat reading surface (receives focus when selecting bubble text).
    pub chat_focus: Option<FocusHandle>,
    /// Per-frame monotonic counter assigning reading order to selectable Markdown elements.
    pub doc_order: std::rc::Rc<std::cell::Cell<u64>>,
    /// Active right-click context menu for a chat bubble.
    pub chat_menu: Option<super::chat_menu::ChatContextMenu>,
    /// Live turn timer & activity snapshot tracker for working agents and solo seats.
    pub activity_tracker: std::cell::RefCell<super::activity::ActivityTracker>,
    /// Timestamps of manual Retry clicks keyed by `(room_id, msg_seq)` so timeout resets immediately.
    pub retried_at: HashMap<(String, u64), u64>,
    /// Keyboard highlight index for `@mention` and `/slash` composer autocomplete popups.
    pub popup_nav: super::composer_nav::PopupNavState,
    /// In-room `Ctrl+F` search state, filter pills, jump flash, and image lightbox path.
    pub chat_search: super::chat_search::RoomSearchState,
    /// Dynamic custom group channel (`ch-<slug>`) creation modal & header Manage popover state.
    pub channel_modal: super::channel_modal::ChannelModalState,
    /// Per-agent Owner-viewable Kanban board UI state (`Chat | Board (N)` toggle & forms).
    pub kanban_ui: super::kanban_view::KanbanUiState,
    /// Latest message sequence seen by Owner per room (keyed by `<project_key>:<room_id>`).
    pub owner_seen_seq: HashMap<String, u64>,
    /// Guard ensuring `cx.intercept_keystrokes` is registered once per `Inbox`.
    pub key_interceptor_installed: bool,
    pub hint: String,
    /// The engine found a Job on disk at start: open on the Company once.
    pub land: bool,
    /// The boot has not decided yet whether to land on the Company.
    pub boot: bool,
    /// The owner pressed a key or clicked since start: the app stays where they are.
    pub touched: bool,
    pub subs: Vec<Subscription>,
    /// What each person has used in fresh tokens, keyed by project_key -> person_id.
    pub fresh: HashMap<String, HashMap<String, Option<u64>>>,
    pub fresh_at: u64,
    pub fresh_busy: bool,
    /// Where the 3D office's camera is: the Building or one floor.
    pub level3d: crate::office3d::layout::Level,
}

impl CompanyUi {
    pub(super) fn note_typed(&self, job: &str, cx: &App) -> bool {
        self.notes.get(job).is_some_and(|n| !n.read(cx).value().is_empty())
    }
}

impl Inbox {
    pub(super) fn co_sync_theme(&self, cx: &mut Context<Self>) {
        let dark = self.prefs.co_dark_mode;
        look::set_dark_mode(dark);
        let mode = if dark {
            gpui_kit::component::theme::ThemeMode::Dark
        } else {
            gpui_kit::component::theme::ThemeMode::Light
        };
        if gpui_kit::component::theme::Theme::global(cx).mode != mode {
            gpui_kit::component::theme::Theme::change(mode, None, cx);
        }
    }

    pub(super) fn co_toggle_dark_mode(&mut self, cx: &mut Context<Self>) {
        self.prefs.co_dark_mode = !self.prefs.co_dark_mode;
        self.prefs.save();
        self.co_sync_theme(cx);
        cx.notify();
    }

    pub(in crate::inbox) fn open_company(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.palette = None;
        self.menu = None;
        self.popup = None;
        crate::keys::set_active(false);
        self.co_sync_theme(cx);
        self.company.open = true;
        self.company.desk = None;
        if self.company.ask.is_none() {
            let ask = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 10).submit_on_enter(true));
            let sub = cx.subscribe_in(&ask, window, |this, _, event: &InputEvent, window, cx| match event {
                // Enter sends, Shift+Enter starts a new line; the box keeps Enter while an IME composes.
                InputEvent::PressEnter { secondary: false, shift: false } => this.co_submit_composer(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            });
            self.company.subs.push(sub);
            self.company.ask = Some(ask);
        }
        cx.notify();
    }

    pub(in crate::inbox) fn close_company(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.fleet.seats.is_empty() {
            return;
        }
        gpui_kit::component::theme::Theme::change(gpui_kit::component::theme::ThemeMode::Dark, None, cx);
        self.company.open = false;
        self.company.menu = None;
        self.company.confirm = None;
        if let Some(index) = self.fleet.focused {
            self.fleet.focus(index, window, cx);
        }
        cx.notify();
    }

    /// Ctrl+Shift+O and the palette: Company and the Inbox, back and forth.
    pub(in crate::inbox) fn toggle_company(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A dialog, a sheet, Settings or Sessions stays in front: no page swaps under it.
        if self.dialog_up() || self.sessions.is_some() {
            return;
        }
        if self.company.open { self.close_company(window, cx) } else { self.open_company(window, cx) }
    }

    /// Esc on the page puts away its confirm, then its menu, then takes the 3D
    /// office one level up. The page itself stays.
    pub(in crate::inbox) fn company_escape(&mut self, cx: &mut Context<Self>) -> bool {
        let co = &mut self.company;
        let closed_ui = co.chat_search.lightbox_path.take().is_some()
            || std::mem::take(&mut co.channel_modal.create_open)
            || std::mem::take(&mut co.channel_modal.manage_open)
            || co.kanban_ui.creating_for.take().is_some()
            || co.kanban_ui.reject_task_id.take().is_some()
            || co.chat_menu.take().is_some()
            || co.composer_popup.take().is_some()
            || std::mem::take(&mut co.chat_search.open)
            || {
                let had = co.ai_picker.take().is_some();
                if had {
                    co.model_picker.custom_open = false;
                }
                had
            }
            || std::mem::take(&mut co.room_menu)
            || std::mem::take(&mut co.project_menu)
            || co.reply_to.take().is_some();
        let done = closed_ui || co.confirm.take().is_some() || co.menu.take().is_some();
        if done {
            cx.notify();
        }
        done || self.co_level_up(cx)
    }

    /// Context-aware placeholder that adapts to Chat / Mission / 1 AI mode and advertises `@` & `/`.
    pub(super) fn co_hint(&mut self, first_floor: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let hint = match self.company.composer_mode {
            ComposerMode::Mission => format!("Plan a mission (e.g. {}) · / for commands", ask_hint(first_floor)),
            ComposerMode::Solo => "Ask 1 AI agent directly · + attach files, / for commands".to_string(),
            ComposerMode::Chat => match &self.company.center {
                CenterView::Agent(pid) if pid == FOUNDER_ID => "Message CEO privately · + attach files, / for commands".to_string(),
                CenterView::Agent(_) => "Message specialist directly · + attach files, / for commands".to_string(),
                CenterView::Channel(_) => "Message channel · @ to mention members, / for commands".to_string(),
                CenterView::Hq => "Message #team-hq · @ to mention, / for commands".to_string(),
                _ => format!("Message #{} · @ to mention, / for commands", first_floor.unwrap_or("team-hq")),
            },
        };
        if self.company.hint == hint {
            return;
        }
        if let Some(ask) = &self.company.ask {
            ask.update(cx, |a, cx| a.set_placeholder(hint.clone(), window, cx));
        }
        self.company.hint = hint;
    }

    /// An example goes in the box; the sending stays the owner's.
    pub(super) fn co_chip(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ask) = &self.company.ask {
            ask.update(cx, |a, cx| {
                a.set_value(words.to_string(), window, cx);
                a.focus(window, cx);
            });
        }
        cx.notify();
    }

    /// Cached installed CLI preset ids on this machine (detected once).
    pub(super) fn co_ensure_installed_clis(&mut self) {
        if self.company.installed_clis.is_none() {
            let found: Vec<&'static str> = PRESETS.iter().filter(|p| crate::presets::installed(p.program)).map(|p| p.id).collect();
            self.company.installed_clis = Some(found);
        }
    }

    /// Best default AI CLI when the user has not picked one yet: respects prefs, then first installed.
    pub(super) fn co_preferred_cli(&self) -> String {
        if !self.company.solo_cli.is_empty() {
            return self.company.solo_cli.clone();
        }
        if self.prefs.default_cli != "last" && crate::presets::preset(&self.prefs.default_cli).is_some() {
            return self.prefs.default_cli.clone();
        }
        if let Some(last) = self.prefs.last_cli.as_deref()
            && !last.starts_with("custom:")
            && crate::presets::preset(last).is_some()
        {
            return last.to_string();
        }
        if let Some(list) = &self.company.installed_clis
            && let Some(first) = list.first()
        {
            return (*first).to_string();
        }
        "claude".to_string()
    }

    pub(super) fn co_sync_seat_cli(&mut self, person_id: &str, cli_id: &str) {
        let Some(preset) = crate::presets::preset(cli_id) else { return };
        let Some(idx) = self.co_seat(person_id) else { return };
        if self.fleet.seats[idx].spec.cli.eq_ignore_ascii_case(preset.program) {
            return;
        }
        self.fleet.stop(idx);
        let spec = &mut self.fleet.seats[idx].spec;
        spec.cli = preset.program.to_string();
        spec.args = preset.skip_args.iter().map(|s| s.to_string()).collect();
        spec.session_id = None;
        self.fleet.save();
    }

    /// Stops a running seat so its next wake launches with freshly persisted model/effort flags.
    pub(super) fn co_sync_seat_model(&mut self, person_id: &str) {
        if let Some(idx) = self.co_seat(person_id) {
            self.fleet.stop(idx);
        }
    }

    /// Switches the AI CLI for a single team member (CEO or specialist).
    pub(super) fn co_set_person_cli(&mut self, person_id: &str, cli: &str, cx: &mut Context<Self>) {
        let r = self.co_engine(cx, |e, host| e.set_person_cli(host, person_id, cli));
        if self.co_result(r, cx) {
            self.co_sync_seat_cli(person_id, cli);
            if person_id == FOUNDER_ID {
                let (sm, se) = crate::company::models::CliModelCatalog::sanitize_for_cli(
                    cli,
                    self.company.solo_model.as_deref(),
                    self.company.solo_effort.as_deref(),
                );
                self.company.solo_cli = cli.to_string();
                self.company.solo_model = sm;
                self.company.solo_effort = se;
                let (hm, he) = crate::company::models::CliModelCatalog::sanitize_for_cli(
                    cli,
                    self.company.hire_model.as_deref(),
                    self.company.hire_effort.as_deref(),
                );
                self.company.hire_cli = cli.to_string();
                self.company.hire_model = hm;
                self.company.hire_effort = he;
                self.prefs.default_cli = cli.to_string();
                self.prefs.save();
            }
            let label = crate::presets::preset(cli).map(|p| p.label).unwrap_or(cli);
            self.toast(format!("AI engine switched to {label}."), cx);
        }
        cx.notify();
    }

    /// Updates model and/or reasoning effort for a single team member and stops their running seat
    /// so the next wake launches cleanly with the updated CLI flags.
    pub(super) fn co_set_person_model_effort(
        &mut self,
        person_id: &str,
        model: Option<&str>,
        effort: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let r = self.co_engine(cx, |e, host| e.set_person_model_effort(host, person_id, model, effort));
        if self.co_result(r, cx) {
            self.co_sync_seat_model(person_id);
            let cli = self
                .co_active_engine()
                .and_then(|e| e.view().company)
                .and_then(|c| c.people.into_iter().find(|p| p.id == person_id))
                .map(|p| p.cli)
                .unwrap_or_else(|| self.co_preferred_cli());
            let badge = crate::company::models::CliModelCatalog::format_engine_badge(&cli, model, effort);
            self.toast(format!("Updated to {badge}."), cx);
        }
        cx.notify();
    }

    /// Populates the per-project list once from saved prefs (only existing directories, deduplicated).
    pub(super) fn co_ensure_projects(&mut self) {
        if self.company.projects_booted {
            return;
        }
        self.company.projects_booted = true;
        let mut seen: Vec<String> = Vec::new();
        let mut push_dir = |dir: &str| {
            let d = dir.trim();
            if d.is_empty() || !std::path::Path::new(d).is_dir() {
                return;
            }
            if !seen.iter().any(|x| crate::presets::same_folder(x, d)) {
                seen.push(d.to_string());
            }
        };
        if let Some(cur) = self.prefs.project.clone() {
            push_dir(&cur);
        }
        for r in self.prefs.recents.clone() {
            push_dir(&r);
        }
        if self.company.active_project.is_none() {
            self.company.active_project = seen.first().cloned();
        }
        self.company.project_list = seen;
        if let Some(dir) = self.company.active_project.clone() {
            self.co_restore_room(&dir);
        }
    }

    /// Encodes a CenterView as a stable room key persisted per project in `prefs.last_room`.
    fn encode_center_room(center: &CenterView) -> Option<String> {
        match center {
            CenterView::Hq => Some("hq".into()),
            CenterView::ProjectRoom(fid) => Some(format!("proj:{fid}")),
            CenterView::Channel(cid) => Some(format!("ch:{cid}")),
            CenterView::Mission(jid) => Some(format!("mission:{jid}")),
            CenterView::Agent(pid) => Some(format!("dm:{pid}")),
            CenterView::Solo(_) => None,
        }
    }

    /// Restores the last opened room for `dir` so reopening the app lands right back in the old chat.
    pub(super) fn co_restore_room(&mut self, dir: &str) {
        let key = crate::company::store::project_key(dir);
        let restored = match self.prefs.last_room.get(&key).map(String::as_str) {
            Some("hq") => CenterView::Hq,
            Some(s) if let Some(fid) = s.strip_prefix("proj:") => CenterView::ProjectRoom(fid.to_string()),
            Some(s) if let Some(cid) = s.strip_prefix("ch:") => CenterView::Channel(cid.to_string()),
            Some(s) if let Some(jid) = s.strip_prefix("mission:") => {
                self.company.selected_mission = Some(jid.to_string());
                CenterView::Mission(jid.to_string())
            }
            Some(s) if let Some(pid) = s.strip_prefix("dm:") => CenterView::Agent(pid.to_string()),
            _ => CenterView::Hq,
        };
        self.company.center = restored;
    }

    /// Composite key for per-project, per-room Owner unread tracking.
    pub(super) fn co_seen_key(&self, room_id: &str) -> String {
        match self.co_active_key() {
            Some(pk) => format!("{pk}:{room_id}"),
            None => room_id.to_string(),
        }
    }

    /// Marks `room_id` as read by the Owner up to its latest message sequence number.
    pub(super) fn co_mark_room_seen(&mut self, room_id: &str, latest_seq: u64) {
        if latest_seq == 0 {
            return;
        }
        let key = self.co_seen_key(room_id);
        let entry = self.company.owner_seen_seq.entry(key).or_insert(0);
        if latest_seq > *entry {
            *entry = latest_seq;
        }
    }

    /// Computes the Owner's unread badge count for `room_id` (0 if currently viewing that room).
    pub(super) fn co_room_unread(&self, room_id: &str, rooms: &std::collections::BTreeMap<String, crate::company::chat::ChatRoom>) -> usize {
        if self.co_active_room_id().as_deref() == Some(room_id) {
            return 0;
        }
        let Some(room) = rooms.get(room_id) else {
            return 0;
        };
        let key = self.co_seen_key(room_id);
        let seen = self.company.owner_seen_seq.get(&key).copied();
        super::chat_scroll::effective_owner_unread(room, seen)
    }

    /// Switches the active chat room inside the current project and persists it to `prefs.last_room`.
    pub(super) fn co_set_center(&mut self, center: CenterView, cx: &mut Context<Self>) {
        if let Some(dir) = self.co_active_dir()
            && let Some(tag) = Self::encode_center_room(&center)
        {
            let key = crate::company::store::project_key(&dir);
            if self.prefs.last_room.get(&key).map(String::as_str) != Some(tag.as_str()) {
                self.prefs.last_room.insert(key, tag);
                self.prefs.save();
            }
        }
        self.company.center = center;
        self.company.ai_picker = None;
        self.company.composer_popup = None;
        self.company.room_menu = false;
        self.company.channel_modal.manage_open = false;
        self.company.kanban_ui.clear_forms();
        if let Some(rid) = self.co_active_room_id()
            && let Some(seq) = self.co_active_engine().and_then(|e| e.view().rooms.get(&rid).map(|r| r.latest_seq()))
        {
            self.co_mark_room_seen(&rid, seq);
        }
        cx.notify();
    }

    /// Switches to (or creates) an isolated Project Team Workspace for `dir`.
    pub(in crate::inbox) fn co_switch_project(&mut self, dir: String, cx: &mut Context<Self>) {
        let dir = dir.trim().to_string();
        if dir.is_empty() {
            return;
        }
        self.co_ensure_projects();
        if !self.company.project_list.iter().any(|d| crate::presets::same_folder(d, &dir)) {
            self.company.project_list.push(dir.clone());
        }
        let changed = self.company.active_project.as_deref().is_none_or(|cur| !crate::presets::same_folder(cur, &dir));
        self.company.active_project = Some(dir.clone());
        self.company.project_menu = false;
        self.prefs.open_project(&dir);
        if changed {
            self.company.right_panel = RightPanel::Decisions;
            self.company.selected_mission = None;
            self.company.ai_picker = None;
            self.company.composer_popup = None;
            self.company.room_menu = false;
            self.company.channel_modal.create_open = false;
            self.company.channel_modal.manage_open = false;
            self.company.kanban_ui.clear_forms();
            self.company.adding_specialist = false;
            self.company.studio = None;
            self.company.brain_loaded = false;
            self.company.brain_status = None;
            self.company.composer_mode = ComposerMode::Chat;
            self.company.solo_mode = false;
            self.company.level3d = crate::office3d::layout::Level::Building;
            *self.company.view.borrow_mut() = None;
            self.co_restore_room(&dir);
        }
        self.co_ensure_engine_for(&dir, cx);
        let name = crate::fleet::project_of(&dir);
        self.toast(format!("Switched to {name} Team."), cx);
        cx.notify();
    }

    /// Removes a project from the Project Rail without deleting its saved team data on disk.
    pub(super) fn co_close_project(&mut self, dir: &str, cx: &mut Context<Self>) {
        self.company.project_list.retain(|d| !crate::presets::same_folder(d, dir));
        self.prefs.recents.retain(|d| !crate::presets::same_folder(d, dir));
        if self.prefs.project.as_deref().is_some_and(|p| crate::presets::same_folder(p, dir)) {
            self.prefs.project = self.company.project_list.first().cloned();
        }
        self.prefs.save();
        if self.company.active_project.as_deref().is_some_and(|p| crate::presets::same_folder(p, dir)) {
            let next = self.company.project_list.first().cloned();
            self.company.active_project = next;
            self.company.center = CenterView::Hq;
            self.company.ai_picker = None;
            self.company.channel_modal.create_open = false;
            self.company.channel_modal.manage_open = false;
            self.company.kanban_ui.clear_forms();
            self.company.right_panel = RightPanel::Decisions;
            self.company.selected_mission = None;
            self.company.studio = None;
            self.company.brain_loaded = false;
            *self.company.view.borrow_mut() = None;
        }
        self.company.project_menu = false;
        let name = crate::fleet::project_of(dir);
        self.toast(format!("Closed {name} from workspace rail (saved team data kept on disk)."), cx);
        cx.notify();
    }

    /// How many teammates in a given project's isolated team are currently actively working.
    pub(super) fn co_project_working_count(&self, dir: &str, cx: &App) -> usize {
        let Some(root) = self.co_root_for(dir) else { return 0 };
        let root_str = root.to_string_lossy();
        self.fleet
            .seats
            .iter()
            .filter(|s| {
                s.spec.person.is_some()
                    && s.spec.company_root.as_deref().is_some_and(|r| crate::presets::same_folder(r, &root_str))
                    && s.state(cx) == crate::inbox::State::Working
            })
            .count()
    }

    /// Applies one AI CLI (and optional model/effort) across the CEO, all specialists, and all Role Packs of the ACTIVE project only.
    pub(super) fn co_set_team_ai_config(
        &mut self,
        cli: &str,
        model: Option<&str>,
        effort: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let people: Vec<String> = self
            .co_active_engine()
            .and_then(|e| e.view().company)
            .map(|c| c.people.into_iter().map(|p| p.id).collect())
            .unwrap_or_default();
        let (clean_m, clean_e) = crate::company::models::CliModelCatalog::sanitize_for_cli(cli, model, effort);
        let r = self.co_engine(cx, |e, host| e.set_team_ai_config(host, cli, clean_m.as_deref(), clean_e.as_deref()));
        if self.co_result(r, cx) {
            for pid in people {
                self.co_sync_seat_cli(&pid, cli);
                self.co_sync_seat_model(&pid);
            }
            self.company.solo_cli = cli.to_string();
            self.company.solo_model = clean_m.clone();
            self.company.solo_effort = clean_e.clone();
            self.company.hire_cli = cli.to_string();
            self.company.hire_model = clean_m.clone();
            self.company.hire_effort = clean_e.clone();
            self.prefs.default_cli = cli.to_string();
            self.prefs.save();
            let badge = crate::company::models::CliModelCatalog::format_engine_badge(cli, clean_m.as_deref(), clean_e.as_deref());
            self.toast(format!("All team roles on this project now use {badge}."), cx);
        }
        cx.notify();
    }

    /// Inserts an `@Name ` mention into the chat composer and focuses it.
    pub(super) fn co_insert_mention(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ask) = self.company.ask.clone() else { return };
        let cur = ask.read(cx).value().to_string();
        let next = if let Some((start, _)) = extract_trigger_query(&cur, '@') {
            format!("{}@{name} ", &cur[..start])
        } else {
            let prefix = if cur.is_empty() || cur.ends_with(' ') || cur.ends_with('\n') { "" } else { " " };
            format!("{cur}{prefix}@{name} ")
        };
        self.company.composer_popup = None;
        ask.update(cx, |a, cx| {
            a.set_value(next, window, cx);
            a.focus(window, cx);
        });
        cx.notify();
    }

    /// Sets an inline "In reply to ..." quote banner on the composer and focuses input.
    pub(super) fn co_set_reply(&mut self, room_id: &str, seq: u64, author: &str, raw_text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let single_line: String = raw_text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let mut excerpt: String = single_line.chars().take(100).collect();
        if single_line.chars().count() > 100 {
            excerpt.push_str("...");
        }
        self.company.reply_to = Some(ReplyTarget {
            room_id: room_id.to_string(),
            seq,
            author: author.to_string(),
            excerpt,
        });
        if let Some(ask) = self.company.ask.clone() {
            ask.update(cx, |a, cx| a.focus(window, cx));
        }
        cx.notify();
    }

    /// Opens Windows' native multi-file picker to stage files into the Grok Bot attachment tray.
    pub(super) fn co_attach_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.company.staged_files.len() >= MAX_STAGED_ATTACHMENTS {
            self.toast(format!("Max {MAX_STAGED_ATTACHMENTS} attachments per message."), cx);
            return;
        }
        self.company.composer_popup = None;
        self.company.ai_picker = None;
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Attach files or images to your message".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await {
                let _ = this.update_in(cx, |this, window, cx| {
                    for p in paths {
                        if this.company.staged_files.len() >= MAX_STAGED_ATTACHMENTS {
                            break;
                        }
                        let full = p.display().to_string();
                        if this.company.staged_files.iter().any(|s| s.path.eq_ignore_ascii_case(&full)) {
                            continue;
                        }
                        let name = p
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| full.clone());
                        let ext = p
                            .extension()
                            .map(|e| e.to_string_lossy().to_ascii_uppercase())
                            .unwrap_or_else(|| "FILE".into());
                        let size_label = std::fs::metadata(&p)
                            .map(|m| format_file_size(m.len()))
                            .unwrap_or_else(|_| "File".into());
                        this.company.staged_files.push(StagedAttachment {
                            path: full,
                            name,
                            ext,
                            size_label,
                        });
                    }
                    if let Some(ask) = this.company.ask.clone() {
                        ask.update(cx, |a, cx| a.focus(window, cx));
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn co_remove_attachment(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx < self.company.staged_files.len() {
            self.company.staged_files.remove(idx);
            cx.notify();
        }
    }

    pub(super) fn co_toggle_composer_tag(&mut self, tag: &str, cx: &mut Context<Self>) {
        if let Some(pos) = self.company.composer_tags.iter().position(|t| t == tag) {
            self.company.composer_tags.remove(pos);
        } else {
            self.company.composer_tags.push(tag.to_string());
        }
        cx.notify();
    }

    pub(super) fn co_clear_composer_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.company.reply_to = None;
        self.company.staged_files.clear();
        self.company.composer_tags.clear();
        self.company.pin_next = None;
        self.company.composer_popup = None;
        self.company.ai_picker = None;
        self.company.box_failure = None;
        if let Some(ask) = self.company.ask.clone() {
            ask.update(cx, |a, cx| {
                a.set_value("", window, cx);
                a.focus(window, cx);
            });
        }
        cx.notify();
    }

    /// Executes or inserts a Grok Bot `/` slash command from the floating Slash Menu or direct Enter.
    pub(super) fn co_apply_slash_command(&mut self, cmd: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ask) = self.company.ask.clone() else { return };
        let cur = ask.read(cx).value().to_string();
        let stripped = if let Some((start, _)) = extract_trigger_query(&cur, '/') {
            cur[..start].trim_end().to_string()
        } else {
            cur.trim_end().to_string()
        };
        self.company.composer_popup = None;
        self.company.ai_picker = None;

        match cmd {
            "mission" => {
                self.company.composer_mode = ComposerMode::Mission;
                self.company.solo_mode = false;
                ask.update(cx, |a, cx| {
                    a.set_value(stripped, window, cx);
                    a.focus(window, cx);
                });
            }
            "solo" => {
                self.company.composer_mode = ComposerMode::Solo;
                self.company.solo_mode = true;
                ask.update(cx, |a, cx| {
                    a.set_value(stripped, window, cx);
                    a.focus(window, cx);
                });
            }
            "brain" => {
                ask.update(cx, |a, cx| a.set_value(stripped, window, cx));
                self.company.page_tab = TeamTab::Brain;
            }
            "pin" => {
                self.company.pin_next = match self.company.pin_next {
                    None => Some(crate::company::chat::KeyPointKind::Decision),
                    Some(crate::company::chat::KeyPointKind::Decision) => Some(crate::company::chat::KeyPointKind::Constraint),
                    Some(crate::company::chat::KeyPointKind::Constraint) => Some(crate::company::chat::KeyPointKind::Question),
                    Some(crate::company::chat::KeyPointKind::Question) => Some(crate::company::chat::KeyPointKind::Artifact),
                    Some(crate::company::chat::KeyPointKind::Artifact) => None,
                };
                ask.update(cx, |a, cx| {
                    a.set_value(stripped, window, cx);
                    a.focus(window, cx);
                });
            }
            "clear" => {
                self.co_clear_composer_all(window, cx);
                return;
            }
            "hire" => {
                let prefix = if stripped.is_empty() { "" } else { " " };
                let next = format!("{stripped}{prefix}@CEO Hãy tuyển và lưu thêm chuyên gia mới: ");
                ask.update(cx, |a, cx| {
                    a.set_value(next, window, cx);
                    a.focus(window, cx);
                });
            }
            "review" => {
                let prefix = if stripped.is_empty() { "" } else { " " };
                let next = format!("{stripped}{prefix}@CEO Review thay đổi hiện tại, soi lỗi logic/edge-case và báo kết quả: ");
                ask.update(cx, |a, cx| {
                    a.set_value(next, window, cx);
                    a.focus(window, cx);
                });
            }
            "plan" => {
                let prefix = if stripped.is_empty() { "" } else { " " };
                let next = format!("{stripped}{prefix}@CEO Lập kế hoạch kiến trúc từng bước trước khi triển khai: ");
                ask.update(cx, |a, cx| {
                    a.set_value(next, window, cx);
                    a.focus(window, cx);
                });
            }
            "fix" => {
                let prefix = if stripped.is_empty() { "" } else { " " };
                let next = format!("{stripped}{prefix}Chẩn đoán lỗi, tìm nguyên nhân gốc và sửa dứt điểm kèm test: ");
                ask.update(cx, |a, cx| {
                    a.set_value(next, window, cx);
                    a.focus(window, cx);
                });
            }
            "research" => {
                let prefix = if stripped.is_empty() { "" } else { " " };
                let next = format!("{stripped}{prefix}Nghiên cứu sâu codebase/tài liệu và đề xuất phương án tối ưu cho: ");
                ask.update(cx, |a, cx| {
                    a.set_value(next, window, cx);
                    a.focus(window, cx);
                });
            }
            _ => {}
        }
        cx.notify();
    }

    /// Stops any currently running agent seat whose active turn belongs strictly to the current room.
    pub(super) fn co_stop_active_agent(&mut self, cx: &mut Context<Self>) {
        if let CenterView::Solo(idx) = self.company.center {
            if idx < self.fleet.seats.len() {
                self.fleet.stop(idx);
                self.toast("Stopped active agent turn.", cx);
                cx.notify();
            }
            return;
        }
        let Some(rid) = self.co_current_room_id() else { return };
        let person_ids: Vec<String> = self
            .co_active_engine()
            .map(|e| {
                let view = e.view();
                let ch_members = match &self.company.center {
                    CenterView::Channel(cid) => view.channels.iter().find(|c| &c.id == cid).map(|c| c.members.as_slice()),
                    _ => None,
                };
                stop_targets_for_room(&view.active_rooms, &rid, ch_members)
            })
            .unwrap_or_default();
        let targets: Vec<usize> = person_ids.iter().filter_map(|pid| self.co_seat(pid)).collect();
        if !targets.is_empty() {
            for idx in targets {
                self.fleet.stop(idx);
            }
            let to_clear = person_ids.clone();
            let _ = self.co_engine(cx, |e, _| {
                for pid in &to_clear {
                    e.clear_active_room(pid);
                }
            });
            for pid in &person_ids {
                self.company.activity_tracker.borrow_mut().clear_idle(pid);
            }
            self.toast("Stopped active agent turn.", cx);
            cx.notify();
        }
    }

    /// Pins an existing chat message into the room's lossless Key Points ledger.
    pub(super) fn co_pin_msg(&mut self, room_id: &str, seq: u64, kind: crate::company::chat::KeyPointKind, cx: &mut Context<Self>) {
        let res = self.co_engine(cx, |e, host| e.pin_room_message(host, room_id, seq, kind));
        match res {
            Some(Ok(pid)) => {
                self.company.pins_hidden = false;
                self.toast(format!("Pinned as {pid} (preserved across compactions)."), cx);
            }
            Some(Err(why)) => {
                self.company.failure = Some(why);
                self.company.failed_at = now_ms();
            }
            None => {}
        }
        cx.notify();
    }

    /// Marks an open Key Point resolved.
    pub(super) fn co_resolve_pin(&mut self, room_id: &str, pin_id: &str, cx: &mut Context<Self>) {
        let res = self.co_engine(cx, |e, host| e.resolve_room_pin(host, room_id, pin_id));
        if self.co_result(res, cx) {
            self.toast(format!("Resolved {pin_id}."), cx);
        }
        cx.notify();
    }

    /// Resolves this isolated project's single floor id from its Engine.
    pub(super) fn co_current_floor_from_engine(&self) -> Option<(String, String)> {
        let c = self.co_active_engine()?.view().company?;
        c.floors.first().map(|f| (f.id.clone(), f.dir.clone()))
    }

    /// Opens the native folder picker to open or create an isolated Project Team Workspace.
    pub(super) fn co_pick_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose project folder (gets its own isolated Team)".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(path) = paths.first()
            {
                let dir = path.display().to_string();
                let _ = this.update_in(cx, |this, _, cx| {
                    this.co_switch_project(dir, cx);
                });
            }
        })
        .detach();
    }

    /// Hires a specialist directly onto the active project floor with the chosen AI CLI.
    pub(super) fn co_hire_specialist(&mut self, role_id: &str, cli: &str, cx: &mut Context<Self>) {
        let floor = self.co_current_floor_from_engine().map(|(id, _)| id);
        let res = self.co_engine(cx, |e, host| e.hire_specialist(host, role_id, cli, floor.as_deref()));
        match res {
            Some(Ok(pid)) => {
                let hm = self.company.hire_model.clone();
                let he = self.company.hire_effort.clone();
                if hm.is_some() || he.is_some() {
                    let _ = self.co_engine(cx, |e, host| e.set_person_model_effort(host, &pid, hm.as_deref(), he.as_deref()));
                }
                self.company.adding_specialist = false;
                self.company.ai_picker = None;
                self.company.center = CenterView::Agent(pid);
                self.company.inspect_console = false;
                self.company.failure = None;
                self.toast(format!("Added {role_id} specialist to active project."), cx);
            }
            Some(Err(why)) => {
                self.company.failure = Some(why);
                self.company.failed_at = now_ms();
            }
            None => {}
        }
        cx.notify();
    }

    /// Hires a full preset squad (Product, Engineering, or Growth) onto the active project floor in 1 click.
    pub(super) fn co_hire_squad(&mut self, squad_name: &str, role_ids: &[&str], cli: &str, cx: &mut Context<Self>) {
        let floor = self.co_current_floor_from_engine().map(|(id, _)| id);
        let res = self.co_engine(cx, |e, host| e.hire_squad(host, role_ids, cli, floor.as_deref()));
        match res {
            Some(Ok(ids)) => {
                let hm = self.company.hire_model.clone();
                let he = self.company.hire_effort.clone();
                if hm.is_some() || he.is_some() {
                    for pid in &ids {
                        let _ = self.co_engine(cx, |e, host| e.set_person_model_effort(host, pid, hm.as_deref(), he.as_deref()));
                    }
                }
                self.company.adding_specialist = false;
                self.company.ai_picker = None;
                self.company.failure = None;
                if ids.is_empty() {
                    self.toast(format!("{squad_name} roles are already on this project."), cx);
                } else {
                    self.toast(format!("Assembled {squad_name} ({} specialists).", ids.len()), cx);
                }
            }
            Some(Err(why)) => {
                self.company.failure = Some(why);
                self.company.failed_at = now_ms();
            }
            None => {}
        }
        cx.notify();
    }

    /// Saves the shared Team Brain markdown file and refreshes every teammate's instructions.
    pub(super) fn co_save_brain(&mut self, cx: &mut Context<Self>) {
        let Some(input) = self.company.brain_input.clone() else { return };
        let text = input.read(cx).value().to_string();
        let res = self.co_engine(cx, |e, host| e.save_team_brain(host, &text));
        match res {
            Some(Ok(())) => {
                self.company.brain_status = Some("Team Brain saved and synced to every teammate.".into());
                self.toast("Team Brain updated across your team.", cx);
            }
            Some(Err(why)) => {
                self.company.failure = Some(why);
                self.company.failed_at = now_ms();
            }
            None => {}
        }
        cx.notify();
    }

    /// Unified composer submit:
    /// - Solo mode: sends a follow-up if viewing a Solo room, else launches a new 1-Agent Solo room on the active project.
    /// - Mission mode: launches a formal CEO-planned Mission DAG scoped to the active project.
    /// - Chat mode (default): posts directly to the active group/DM chat room with selective @mention wake & delta context (no bogus Job!).
    pub(super) fn co_submit_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.company.confirm.is_some() {
            return;
        }
        // Intercept standalone quick slash actions typed directly ("/clear", "/brain", "/mission", "/solo", "/pin")
        if let Some(ask) = self.company.ask.clone() {
            let raw = ask.read(cx).value().trim().to_string();
            if let Some(cmd) = raw.strip_prefix('/')
                && matches!(cmd, "clear" | "brain" | "mission" | "solo" | "pin")
            {
                self.co_apply_slash_command(cmd, window, cx);
                return;
            }
        }
        self.company.composer_popup = None;
        self.company.ai_picker = None;
        if self.company.solo_mode || self.company.composer_mode == ComposerMode::Solo {
            if let CenterView::Solo(idx) = self.company.center
                && idx < self.fleet.seats.len()
            {
                self.co_solo_followup(idx, window, cx);
            } else {
                self.co_launch_solo(window, cx);
            }
            return;
        }
        if self.company.composer_mode == ComposerMode::Mission {
            self.co_give(window, cx);
            return;
        }
        self.co_post_chat(window, cx);
    }

    /// Posts the composer text (+ optional reply quote, directives, and attachments) to the active chat room.
    pub(super) fn co_post_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ask) = self.company.ask.clone() else { return };
        let raw_text = ask.read(cx).value().to_string();
        let payload = compose_outgoing_payload(
            &raw_text,
            self.company.reply_to.as_ref(),
            &self.company.composer_tags,
            &self.company.staged_files,
        );
        if payload.trim().is_empty() {
            return;
        }
        let active_floor = self.co_current_floor_from_engine().map(|(id, _)| id);
        let room_id = match &self.company.center {
            CenterView::Hq => crate::company::chat::HQ_ROOM.to_string(),
            CenterView::ProjectRoom(fid) => crate::company::chat::project_room_id(fid),
            CenterView::Channel(cid) => cid.clone(),
            CenterView::Mission(jid) => crate::company::chat::mission_room_id(jid),
            CenterView::Agent(pid) => crate::company::chat::dm_room_id(pid),
            CenterView::Solo(_) => active_floor
                .as_deref()
                .map(crate::company::chat::project_room_id)
                .unwrap_or_else(|| crate::company::chat::HQ_ROOM.to_string()),
        };
        let pin_kind = self.company.pin_next.take();
        self.company.box_failure = None;
        let res = self.co_engine(cx, |e, host| {
            e.post_owner_chat(host, &room_id, active_floor.as_deref(), &payload, pin_kind)
        });
        match res {
            Some(Ok(())) => {
                if pin_kind.is_some() {
                    self.company.pins_hidden = false;
                }
                self.company.reply_to = None;
                self.company.staged_files.clear();
                self.company.composer_popup = None;
                self.company.chat_scroll.borrow_mut().jump_to_bottom(&room_id);
                if ask.read(cx).value() == raw_text {
                    ask.update(cx, |a, cx| a.set_value("", window, cx));
                }
            }
            Some(Err(why)) => {
                self.company.box_failure = Some(why);
                self.company.failed_at = now_ms();
            }
            None => {}
        }
        cx.notify();
    }

    /// Sends a direct message to a specialist without leaving the Team Workspace.
    #[allow(dead_code)]
    pub(super) fn co_message_person(&mut self, person_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ask) = self.company.ask.clone() else { return };
        let text = ask.read(cx).value().to_string();
        if text.trim().is_empty() {
            return;
        }
        self.company.box_failure = None;
        let sent = self.co_engine(cx, |e, host| e.message_person(host, person_id, &text)).is_some();
        if sent {
            let project = self.co_active_key().unwrap_or_default();
            self.company.owner_log.push(OwnerNote { project, target: person_id.to_string(), text: text.trim().to_string() });
            if ask.read(cx).value() == text {
                ask.update(cx, |a, cx| a.set_value("", window, cx));
            }
        }
        cx.notify();
    }

    /// Sends a follow-up message to a Quick Solo agent right from its clean room.
    pub(super) fn co_solo_followup(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ask) = self.company.ask.clone() else { return };
        let raw_text = ask.read(cx).value().to_string();
        let payload = compose_outgoing_payload(
            &raw_text,
            self.company.reply_to.as_ref(),
            &self.company.composer_tags,
            &self.company.staged_files,
        );
        if payload.trim().is_empty() || index >= self.fleet.seats.len() {
            return;
        }
        if self.fleet.seats[index].terminal.is_none() {
            let _ = self.fleet.start(index, cx);
        }
        let seat_id = self.fleet.seats[index].spec.id.clone();
        self.queue_message(seat_id.clone(), payload.clone(), cx);
        let project = self.co_active_key().unwrap_or_default();
        self.company.owner_log.push(OwnerNote { project, target: format!("solo:{seat_id}"), text: payload.clone() });
        let _ = self.co_engine(cx, |e, host| e.append_solo_message(host, &seat_id, "owner", "You", &payload));
        self.company.chat_scroll.borrow_mut().jump_to_bottom(&format!("solo-{seat_id}"));
        self.company.reply_to = None;
        self.company.staged_files.clear();
        self.company.composer_popup = None;
        if ask.read(cx).value() == raw_text {
            ask.update(cx, |a, cx| a.set_value("", window, cx));
        }
        cx.notify();
    }

    /// Launches a single standalone agent for a quick one-off task, staying inside the Team Workspace.
    pub(super) fn co_launch_solo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ask) = self.company.ask.clone() else { return };
        let raw_text = ask.read(cx).value().to_string();
        let payload = compose_outgoing_payload(
            &raw_text,
            self.company.reply_to.as_ref(),
            &self.company.composer_tags,
            &self.company.staged_files,
        );
        if payload.trim().is_empty() {
            return;
        }
        let dir = self
            .co_active_dir()
            .or_else(|| self.co_current_floor_from_engine().map(|(_, d)| d))
            .or_else(|| self.prefs.project.clone());
        let Some(dir) = dir else {
            self.company.box_failure = Some("Open a project folder first using + in the left Project Rail.".into());
            self.company.failed_at = now_ms();
            cx.notify();
            return;
        };
        let cli = self.co_preferred_cli();
        let (program, args, remembered) = if let Some(p) = PRESETS.iter().find(|p| p.id.eq_ignore_ascii_case(&cli) || p.program.eq_ignore_ascii_case(&cli)) {
            let mut a: Vec<String> = if self.prefs.skip_perms { p.skip_args.iter().map(|s| s.to_string()).collect() } else { Vec::new() };
            a.extend(crate::company::models::CliModelCatalog::launch_model_args(
                p.id,
                self.company.solo_model.as_deref(),
                self.company.solo_effort.as_deref(),
            ));
            (p.program.to_string(), a, p.id.to_string())
        } else {
            (cli.clone(), Vec::new(), format!("custom:{cli}"))
        };
        let before_len = self.fleet.seats.len();
        // quiet: true keeps us inside the clean Team Workspace instead of jumping to the raw terminal view.
        match self.launch(Launch { program, args, dir, count: 1, job: payload.clone(), remembered, quiet: true }, window, cx) {
            Ok(()) => {
                ask.update(cx, |a, cx| a.set_value("", window, cx));
                self.company.reply_to = None;
                self.company.staged_files.clear();
                self.company.composer_popup = None;
                if self.fleet.seats.len() > before_len {
                    let seat_id = self.fleet.seats[before_len].spec.id.clone();
                    let project = self.co_active_key().unwrap_or_default();
                    self.company.owner_log.push(OwnerNote { project, target: format!("solo:{seat_id}"), text: payload.clone() });
                    let _ = self.co_engine(cx, |e, host| e.append_solo_message(host, &seat_id, "owner", "You", &payload));
                    self.company.center = CenterView::Solo(before_len);
                }
                self.company.inspect_console = false;
                self.company.box_failure = None;
            }
            Err(why) => {
                self.company.box_failure = Some(why);
                self.company.failed_at = now_ms();
            }
        }
        cx.notify();
    }

    /// Selects a Quick Solo agent inside the Team Workspace (never jumps to raw terminal).
    pub(super) fn co_open_solo_seat(&mut self, index: usize, _window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.fleet.seats.len() {
            return;
        }
        self.company.open = true;
        self.company.page_tab = TeamTab::Workspace;
        self.company.solo_mode = true;
        self.company.composer_mode = ComposerMode::Solo;
        self.company.center = CenterView::Solo(index);
        self.company.inspect_console = false;
        cx.notify();
    }

    /// Explicit opt-in debug console view: ONLY opened when the user manually clicks "Console".
    pub(super) fn co_open_console(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.fleet.seats.len() {
            return;
        }
        self.company.open = false;
        self.company.desk = self.fleet.seats[index].spec.person.clone();
        self.fleet.focus(index, window, cx);
        cx.notify();
    }

    pub(super) fn co_give(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Behind the confirm's scrim the box takes no Enter.
        if self.company.confirm.is_some() {
            return;
        }
        let Some(ask) = self.company.ask.clone() else { return };
        let raw_text = ask.read(cx).value().to_string();
        let payload = compose_outgoing_payload(
            &raw_text,
            self.company.reply_to.as_ref(),
            &self.company.composer_tags,
            &self.company.staged_files,
        );
        if payload.trim().is_empty() || (self.co_active_engine().is_none() && self.company.demo.is_none()) {
            return;
        }
        self.company.box_failure = None;
        let floor = self.co_current_floor_from_engine().map(|(id, _)| id);
        let r = match &mut self.company.demo {
            Some(d) => Some(Ok(d.give_job(&payload))),
            None => self.co_engine(cx, |e, host| e.give_job_on_floor(host, &payload, floor.as_deref())),
        };
        match r {
            Some(Ok(())) => {
                let project = self.co_active_key().unwrap_or_default();
                self.company.owner_log.push(OwnerNote { project, target: FOUNDER_ID.into(), text: payload });
                self.company.composer_mode = ComposerMode::Chat;
                self.company.reply_to = None;
                self.company.staged_files.clear();
                self.company.composer_popup = None;
                if ask.read(cx).value() == raw_text {
                    ask.update(cx, |a, cx| a.set_value("", window, cx));
                }
                if let Some(latest) = self.co_active_engine().and_then(|e| e.view().jobs.last().map(|j| j.id.clone())) {
                    self.company.selected_mission = Some(latest.clone());
                    self.company.center = CenterView::Mission(latest);
                }
            }
            Some(Err(why)) => {
                self.company.box_failure = Some(why);
                self.company.failed_at = now_ms();
            }
            None => {}
        }
        cx.notify();
    }

    /// An owner action on the demo when it is up, else on the engine.
    fn co_act(
        &mut self,
        cx: &mut Context<Self>,
        demo: impl FnOnce(&mut super::demo::Demo),
        real: impl FnOnce(&mut crate::company::engine::Engine, &mut dyn crate::company::host::Host) -> Result<(), String>,
    ) -> Option<Result<(), String>> {
        match &mut self.company.demo {
            Some(d) => {
                demo(d);
                Some(Ok(()))
            }
            None => self.co_engine(cx, real),
        }
    }

    pub(super) fn co_result(&mut self, r: Option<Result<(), String>>, cx: &mut Context<Self>) -> bool {
        let ok = matches!(r, Some(Ok(())));
        self.company.failed_at = now_ms();
        self.company.failure = match r {
            Some(Err(why)) => Some(if why.is_empty() { SOMETHING_WRONG.into() } else { why }),
            _ => None,
        };
        cx.notify();
        ok
    }

    pub(super) fn co_approve(&mut self, job: &str, cx: &mut Context<Self>) {
        // Told the note is missing, the owner answers that first: write it, or close it.
        if self.company.short.contains(job) {
            return;
        }
        let r = self.co_act(cx, |d| d.approve(job), |e, host| e.approve(host, job));
        self.co_result(r, cx);
    }

    /// The first press opens the note box. An empty note never reaches the job.
    pub(super) fn co_send_back(&mut self, job: &str, window: &mut Window, cx: &mut Context<Self>) {
        let note = self.co_note_box(job, window, cx);
        let words = note.read(cx).value().to_string();
        if words.trim().is_empty() {
            if self.company.asking.contains(job) {
                self.company.short.insert(job.to_string());
            }
            self.company.asking.insert(job.to_string());
            note.update(cx, |n, cx| n.focus(window, cx));
            cx.notify();
            return;
        }
        self.company.short.remove(job);
        let r = self.co_act(cx, |d| d.send_back(job, &words), |e, host| e.send_back(host, job, &words));
        if self.co_result(r, cx) && note.read(cx).value() == words {
            self.company.notes.remove(job);
            self.company.asking.remove(job);
        }
    }

    fn co_note_box(&mut self, job: &str, window: &mut Window, cx: &mut Context<Self>) -> Entity<TextareaState> {
        if let Some(n) = self.company.notes.get(job) {
            return n.clone();
        }
        let note = cx.new(|cx| TextareaState::new(window, cx).placeholder(WHY_HINT).auto_grow(2, 6));
        let j = job.to_string();
        let sub = cx.subscribe_in(&note, window, move |this, _, event: &InputEvent, _, cx| {
            if let InputEvent::Change = event {
                this.company.short.remove(&j);
                cx.notify();
            }
        });
        self.company.subs.push(sub);
        self.company.notes.insert(job.to_string(), note.clone());
        note
    }

    pub(super) fn co_unask(&mut self, job: &str, cx: &mut Context<Self>) {
        self.company.asking.remove(job);
        self.company.short.remove(job);
        self.company.notes.remove(job);
        cx.notify();
    }

    pub(super) fn co_raise(&mut self, job: &str, cx: &mut Context<Self>) {
        let r = self.co_act(cx, |d| d.raise_cap(job, RAISE_BY), |e, host| e.raise_cap(host, job, RAISE_BY));
        self.co_result(r, cx);
    }

    /// Start the stopped people of a Job again, the way the engine wakes anyone: on
    /// their own worktree, a fresh one if theirs is gone. Their folders are made
    /// ready off the UI thread and they start one a tick, so no frame freezes.
    pub(super) fn co_resume(&mut self, job: &str, cx: &mut Context<Self>) {
        let Some(engine) = self.co_active_engine() else { return };
        let people = engine.view().jobs.into_iter().find(|j| j.id == job).map(|j| j.people).unwrap_or_default();
        for p in people {
            let r = self.co_engine(cx, |e, host| e.wake_person(host, &p));
            if let Some(Err(why)) = r {
                self.co_result(Some(Err(why)), cx);
                return;
            }
        }
        cx.notify();
    }

    pub(super) fn co_finish(&mut self, job: &str, cx: &mut Context<Self>) {
        let r = self.co_act(cx, |d| d.finish(job), |e, host| e.finish_job(host, job));
        if self.co_result(r, cx)
            && let Some(e) = self.co_active_engine()
        {
            let jobs = e.view().jobs;
            // Someone still on another Job keeps their folder and their seat.
            let busy: Vec<&String> = jobs.iter().filter(|j| j.id != job && going(&j.status).is_some()).flat_map(|j| &j.people).collect();
            let done: Vec<String> = jobs.iter().filter(|j| j.id == job).flat_map(|j| j.people.clone()).filter(|p| !busy.contains(&p)).collect();
            self.co_tidy(&done, cx);
        }
    }

    pub(super) fn co_stop(&mut self, job: &str, cx: &mut Context<Self>) {
        let r = self.co_act(cx, |d| d.stop(job), |e, host| e.stop_job(host, job));
        self.co_result(r, cx);
    }

    pub(super) fn co_dismiss(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some(d) = &mut self.company.demo {
            d.dismiss(key);
        } else if let Some(e) = self.co_active_engine_mut() {
            e.dismiss(key);
        }
        cx.notify();
    }

    /// The seat a person sits at inside the ACTIVE project's isolated team.
    pub(super) fn co_seat(&self, person: &str) -> Option<usize> {
        let root = self.co_active_root()?;
        let root_str = root.to_string_lossy();
        self.fleet.seats.iter().position(|s| {
            s.spec.person.as_deref() == Some(person)
                && s.spec.company_root.as_deref().is_some_and(|r| crate::presets::same_folder(r, &root_str))
        })
    }

    /// Clicking a person or Need card opens their clean Room inside the Team Workspace
    /// instead of kicking the user out to a raw terminal screen.
    pub(super) fn co_go(&mut self, to: Target, window: &mut Window, cx: &mut Context<Self>) {
        let (id, changes) = match to {
            Target::Company => return,
            Target::Desk(id) => (id, false),
            Target::Changes(id) => (id, true),
        };
        self.company.open = true;
        self.company.page_tab = TeamTab::Workspace;
        self.company.solo_mode = false;
        self.company.composer_mode = ComposerMode::Chat;
        self.company.inspect_console = false;
        self.co_set_center(CenterView::Agent(id.clone()), cx);
        if changes
            && let Some(index) = self.co_seat(&id)
        {
            self.open_changes(index, window, cx);
        }
        cx.notify();
    }
}

/// Returns person IDs whose currently active turn belongs strictly to `room_id`.
/// For custom `ch-*` channels, `allowed_members` further scopes stops to channel members.
pub(super) fn stop_targets_for_room(
    active_rooms: &std::collections::BTreeMap<String, String>,
    room_id: &str,
    allowed_members: Option<&[String]>,
) -> Vec<String> {
    active_rooms
        .iter()
        .filter(|(pid, rid)| {
            rid.as_str() == room_id && allowed_members.is_none_or(|m| m.iter().any(|id| id == *pid))
        })
        .map(|(pid, _)| pid.clone())
        .collect()
}

#[cfg(test)]
mod composer_tests {
    use super::{ReplyTarget, StagedAttachment, compose_outgoing_payload, extract_trigger_query, format_file_size, stop_targets_for_room};
    use std::collections::BTreeMap;

    #[test]
    fn trigger_query_parses_at_mentions_and_slash_commands() {
        assert_eq!(extract_trigger_query("@bo", '@'), Some((0, "bo")));
        assert_eq!(extract_trigger_query("hey @An", '@'), Some((4, "An")));
        assert_eq!(extract_trigger_query("mail@host.com", '@'), None);
        assert_eq!(extract_trigger_query("hello @Ana ", '@'), None);
        assert_eq!(extract_trigger_query("/re", '/'), Some((0, "re")));
        assert_eq!(extract_trigger_query("ok /pin", '/'), Some((3, "pin")));
        assert_eq!(extract_trigger_query("https://example.com", '/'), None);
    }

    #[test]
    fn compose_payload_includes_reply_directives_text_and_attachments() {
        let reply = ReplyTarget {
            room_id: "team-hq".into(),
            seq: 4,
            author: "CEO".into(),
            excerpt: "Ready to ship".into(),
        };
        let tags = vec!["Deep think".into(), "Write tests".into()];
        let files = vec![StagedAttachment {
            path: "D:\\proj\\src\\main.rs".into(),
            name: "main.rs".into(),
            ext: "RS".into(),
            size_label: "4 KB".into(),
        }];
        let out = compose_outgoing_payload("Fix the login bug", Some(&reply), &tags, &files);
        assert!(out.contains("> Replying to CEO (#4): \"Ready to ship\""));
        assert!(out.contains("[Style/Tools: Deep think, Write tests]"));
        assert!(out.contains("Fix the login bug"));
        assert!(out.contains("[Attached files]\n- D:\\proj\\src\\main.rs"));
    }

    #[test]
    fn formats_file_sizes_readably() {
        assert_eq!(format_file_size(512), "512 B");
        assert_eq!(format_file_size(2048), "2 KB");
        assert_eq!(format_file_size(1_572_864), "1.5 MB");
    }

    #[test]
    fn stop_targets_for_room_isolates_active_room_across_hq_dm_and_channels() {
        let active = BTreeMap::from([
            ("founder".to_string(), "dm-founder".to_string()),
            ("p-nam".to_string(), "team-hq".to_string()),
            ("p-an".to_string(), "ch-eng".to_string()),
        ]);

        // Stopping in #team-hq stops ONLY Nam, NEVER CEO's private dm-founder turn.
        assert_eq!(stop_targets_for_room(&active, "team-hq", None), vec!["p-nam".to_string()]);
        // Stopping in dm-founder stops ONLY CEO.
        assert_eq!(stop_targets_for_room(&active, "dm-founder", None), vec!["founder".to_string()]);
        // Custom channel scopes strictly to members whose active_room matches the channel.
        let ch_members = vec!["p-an".to_string(), "founder".to_string()];
        assert_eq!(stop_targets_for_room(&active, "ch-eng", Some(&ch_members)), vec!["p-an".to_string()]);
        let other_members = vec!["p-nam".to_string()];
        assert!(stop_targets_for_room(&active, "ch-eng", Some(&other_members)).is_empty());
        // Room with no active turns returns empty.
        assert!(stop_targets_for_room(&active, "proj-bytehive", None).is_empty());
    }
}
