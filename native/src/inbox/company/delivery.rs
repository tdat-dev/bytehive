//! Delivery & turn status state machine for Owner chat messages, with 1-click Retry.

use gpui_kit::*;

use crate::company::chat::ChatMessage;
use crate::company::types::{FOUNDER_ID, Rank};

use super::look::*;
use super::model::{OfficeModel, OfficeState};
use super::*;

pub(super) const WAKE_TIMEOUT_MS: u64 = 90_000;
pub(super) const STOPPED_TIMEOUT_MS: u64 = 45_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TargetStatus {
    pub id: String,
    pub name: String,
    pub state: OfficeState,
    pub seated: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum DeliveryState {
    Sent,
    Waking(String),
    Working(String),
    Replied,
    TimedOut(String),
    Failed(String),
}

/// Resolves the delivery/turn status for an Owner message from subsequent room messages,
/// optional retry timestamp, and live target seat states.
pub(super) fn resolve_delivery_state(
    msg: &ChatMessage,
    room_msgs: &[ChatMessage],
    targets: &[TargetStatus],
    retried_at: Option<u64>,
    now_ms: u64,
) -> DeliveryState {
    let target_ids: Vec<&str> = targets.iter().map(|t| t.id.as_str()).collect();
    let replied = room_msgs.iter().any(|m| {
        m.seq > msg.seq
            && m.from_id != "owner"
            && m.from_id != "system"
            && (target_ids.is_empty() || target_ids.contains(&m.from_id.as_str()))
    });
    if replied {
        return DeliveryState::Replied;
    }
    if let Some(t) = targets.iter().find(|t| t.error.is_some()) {
        return DeliveryState::Failed(t.error.clone().unwrap_or_else(|| "Agent error".into()));
    }
    if let Some(t) = targets.iter().find(|t| t.state == OfficeState::Working) {
        return DeliveryState::Working(t.name.clone());
    }
    let effective_ts = msg.ts.max(retried_at.unwrap_or(0));
    let elapsed = now_ms.saturating_sub(effective_ts);
    if let Some(t) = targets.first() {
        let timeout = if !t.seated || t.state == OfficeState::Stopped { STOPPED_TIMEOUT_MS } else { WAKE_TIMEOUT_MS };
        if effective_ts > 0 && elapsed >= timeout {
            return DeliveryState::TimedOut(t.name.clone());
        }
        return DeliveryState::Waking(t.name.clone());
    }
    DeliveryState::Sent
}

/// Treats an agent's `Working` state as `Idle` when their active turn belongs to a different room,
/// preventing e.g. a private `dm-founder` turn from rendering "@CEO working" in `#team-hq`.
pub(super) fn room_scoped_state(p: &super::model::OfficePerson, room_id: &str) -> OfficeState {
    if p.state == OfficeState::Working && !p.is_working_in_room(room_id) {
        OfficeState::Idle
    } else {
        p.state
    }
}

/// Resolves the intended target seat(s) for an Owner message in `room_id`,
/// reading live terminal exit codes from `fleet` so failures surface `DeliveryState::Failed`.
pub(super) fn resolve_room_targets(
    room_id: &str,
    msg: &ChatMessage,
    m: &OfficeModel,
    fleet: &crate::fleet::Fleet,
    allowed_members: Option<&[String]>,
    cx: &App,
) -> Vec<TargetStatus> {
    let seat_error = |person_id: &str| -> Option<String> {
        let seat = fleet.seats.iter().find(|s| s.spec.person.as_deref() == Some(person_id))?;
        let term = seat.terminal.as_ref()?.read(cx);
        term.exit_code().filter(|&c| c != 0).map(|code| format!("CLI exited with code {code}"))
    };
    let to_status = |p: &super::model::OfficePerson| TargetStatus {
        id: p.id.clone(),
        name: if p.rank == Rank::Founder { "CEO".into() } else { p.name.clone() },
        state: room_scoped_state(p, room_id),
        seated: p.seated,
        error: seat_error(&p.id),
    };

    if let Some(pid) = room_id.strip_prefix("dm-") {
        return m.person(pid).map(to_status).into_iter().collect();
    }
    let in_scope = |pid: &str| allowed_members.is_none_or(|list| list.iter().any(|x| x == pid));
    let mut matched: Vec<TargetStatus> = Vec::new();
    for mention in &msg.mentions {
        if mention.eq_ignore_ascii_case("channel") || mention.eq_ignore_ascii_case("team") || mention.eq_ignore_ascii_case("all") {
            for p in m.everyone().filter(|p| in_scope(&p.id)) {
                if !matched.iter().any(|x| x.id == p.id) {
                    matched.push(to_status(p));
                }
            }
        } else if mention.eq_ignore_ascii_case("ceo") || mention.eq_ignore_ascii_case("founder") {
            if in_scope(FOUNDER_ID)
                && let Some(f) = &m.founder
                && !matched.iter().any(|x| x.id == f.id)
            {
                matched.push(to_status(f));
            }
        } else if let Some(p) = m
            .everyone()
            .filter(|p| in_scope(&p.id))
            .find(|p| p.name.eq_ignore_ascii_case(mention) || p.id.eq_ignore_ascii_case(mention))
            && !matched.iter().any(|x| x.id == p.id)
        {
            matched.push(to_status(p));
        }
    }
    if matched.is_empty() {
        if let Some(members) = allowed_members {
            if members.iter().any(|id| id == FOUNDER_ID) {
                if let Some(f) = m.person(FOUNDER_ID) {
                    matched.push(to_status(f));
                }
            } else {
                for id in members {
                    if let Some(p) = m.person(id) {
                        matched.push(to_status(p));
                    }
                }
            }
        } else if let Some(f) = m.person(FOUNDER_ID) {
            matched.push(to_status(f));
        }
    }
    matched
}

/// Renders a compact delivery status indicator (and 1-click Retry button on TimedOut/Failed).
pub(super) fn render_delivery_badge(
    room_id: &str,
    seq: u64,
    state: DeliveryState,
    cx: &mut Context<Inbox>,
) -> Div {
    let rid = room_id.to_string();
    let retry_btn = |rid: String| {
        div()
            .id(SharedString::from(format!("co-retry-{rid}-{seq}")))
            .cursor_pointer()
            .px(px(6.0))
            .py(px(1.0))
            .rounded_full()
            .bg(c(honey()).opacity(0.18))
            .hover(|h| h.bg(c(honey()).opacity(0.30)))
            .tooltip(tip("Re-send & wake target agent without duplicating this message"))
            .on_click(cx.listener(move |this, _, _, cx| this.co_retry_message(&rid, seq, cx)))
            .child(text(META, honey()).font_weight(FontWeight::SEMIBOLD).child("Retry"))
    };

    match state {
        DeliveryState::Sent => div().child(text(META, ink3()).child("Sent")),
        DeliveryState::Waking(who) => div().child(text(META, honey()).child(format!("Waking @{who}…"))),
        DeliveryState::Working(who) => div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(div().size(px(5.0)).rounded_full().bg(c(work())))
            .child(text(META, work()).child(format!("@{who} working"))),
        DeliveryState::Replied => div().child(text(META, work()).child("Replied ✓")),
        DeliveryState::TimedOut(who) => div()
            .flex()
            .items_center()
            .gap(px(5.0))
            .child(text(META, honey()).child(format!("No reply from @{who}")))
            .child(retry_btn(rid)),
        DeliveryState::Failed(err) => div()
            .flex()
            .items_center()
            .gap(px(5.0))
            .child(
                div()
                    .id(SharedString::from(format!("co-fail-{rid}-{seq}")))
                    .tooltip(tip(err))
                    .child(text(META, danger()).child("Failed")),
            )
            .child(retry_btn(rid)),
    }
}

#[cfg(test)]
mod tests {
    use super::{DeliveryState, OfficeState, STOPPED_TIMEOUT_MS, TargetStatus, WAKE_TIMEOUT_MS, resolve_delivery_state};
    use crate::company::chat::ChatMessage;

    fn msg(seq: u64, from: &str, ts: u64) -> ChatMessage {
        ChatMessage {
            seq,
            ts,
            from_id: from.into(),
            from_name: from.into(),
            role: from.into(),
            kind: from.into(),
            text: "hello".into(),
            mentions: vec![],
            artifact: None,
            pin_id: None,
            activity: None,
        }
    }

    fn target(id: &str, name: &str, state: OfficeState, seated: bool, error: Option<&str>) -> TargetStatus {
        TargetStatus { id: id.into(), name: name.into(), state, seated, error: error.map(str::to_string) }
    }

    #[test]
    fn delivery_state_machine_covers_all_transitions() {
        let base = 1_700_000_000_000u64;
        let owner = msg(1, "owner", base);

        // No targets -> Sent
        assert_eq!(resolve_delivery_state(&owner, std::slice::from_ref(&owner), &[], None, base + 5_000), DeliveryState::Sent);

        // Target idle & fresh -> Waking
        let idle = vec![target("nam", "Nam", OfficeState::Idle, true, None)];
        assert_eq!(resolve_delivery_state(&owner, std::slice::from_ref(&owner), &idle, None, base + 10_000), DeliveryState::Waking("Nam".into()));

        // Target working -> Working
        let working = vec![target("nam", "Nam", OfficeState::Working, true, None)];
        assert_eq!(resolve_delivery_state(&owner, std::slice::from_ref(&owner), &working, None, base + 20_000), DeliveryState::Working("Nam".into()));

        // Target replied -> Replied
        let replied = vec![owner.clone(), msg(2, "nam", base + 25_000)];
        assert_eq!(resolve_delivery_state(&owner, &replied, &idle, None, base + 120_000), DeliveryState::Replied);

        // Target still idle past WAKE_TIMEOUT_MS -> TimedOut
        let timed_out_now = base + WAKE_TIMEOUT_MS + 1;
        assert_eq!(resolve_delivery_state(&owner, std::slice::from_ref(&owner), &idle, None, timed_out_now), DeliveryState::TimedOut("Nam".into()));

        // Clicking Retry resets timeout window immediately: TimedOut -> Waking
        assert_eq!(resolve_delivery_state(&owner, std::slice::from_ref(&owner), &idle, Some(timed_out_now), timed_out_now + 2_000), DeliveryState::Waking("Nam".into()));
        // And times out again if still no reply after another WAKE_TIMEOUT_MS
        assert_eq!(resolve_delivery_state(&owner, std::slice::from_ref(&owner), &idle, Some(timed_out_now), timed_out_now + WAKE_TIMEOUT_MS + 1), DeliveryState::TimedOut("Nam".into()));

        // Target stopped past STOPPED_TIMEOUT_MS -> TimedOut
        let stopped = vec![target("nam", "Nam", OfficeState::Stopped, false, None)];
        assert_eq!(resolve_delivery_state(&owner, std::slice::from_ref(&owner), &stopped, None, base + STOPPED_TIMEOUT_MS + 1), DeliveryState::TimedOut("Nam".into()));

        // Target has error -> Failed
        let failed = vec![target("nam", "Nam", OfficeState::Stopped, false, Some("exit code 1"))];
        assert_eq!(resolve_delivery_state(&owner, std::slice::from_ref(&owner), &failed, None, base + 5_000), DeliveryState::Failed("exit code 1".into()));
    }

    #[test]
    fn room_scoped_state_isolates_cross_room_working_from_delivery_badge() {
        use crate::company::types::Rank;
        use crate::inbox::company::model::OfficePerson;

        let ceo = OfficePerson {
            id: "founder".into(),
            name: "CEO".into(),
            rank: Rank::Founder,
            title: "CEO".into(),
            state: OfficeState::Working,
            doing: None,
            floor_id: None,
            seated: true,
            cli: "agy".into(),
            model: None,
            effort: None,
            shirt: "#111".into(),
            hair: "#111".into(),
            prop: "none".into(),
            seat: 0,
            printing: true,
            active_room: Some("dm-founder".into()),
        };

        // CEO working in dm-founder MUST NOT appear as Working for unreplied messages in #team-hq or #proj-bytehive.
        assert_eq!(super::room_scoped_state(&ceo, "dm-founder"), OfficeState::Working);
        assert_eq!(super::room_scoped_state(&ceo, "team-hq"), OfficeState::Idle);
        assert_eq!(super::room_scoped_state(&ceo, "proj-bytehive"), OfficeState::Idle);

        let base = 1_700_000_000_000u64;
        let hq_owner_msg = msg(1, "owner", base);
        let hq_target = vec![target(&ceo.id, "CEO", super::room_scoped_state(&ceo, "team-hq"), ceo.seated, None)];
        assert_eq!(
            resolve_delivery_state(&hq_owner_msg, std::slice::from_ref(&hq_owner_msg), &hq_target, None, base + 5_000),
            DeliveryState::Waking("CEO".into()),
            "cross-room DM work must never render '@CEO working' in #team-hq"
        );

        let dm_target = vec![target(&ceo.id, "CEO", super::room_scoped_state(&ceo, "dm-founder"), ceo.seated, None)];
        assert_eq!(
            resolve_delivery_state(&hq_owner_msg, std::slice::from_ref(&hq_owner_msg), &dm_target, None, base + 5_000),
            DeliveryState::Working("CEO".into())
        );

        // Non-Working states pass through unchanged regardless of room.
        let stopped_ceo = OfficePerson { state: OfficeState::Stopped, active_room: None, ..ceo };
        assert_eq!(super::room_scoped_state(&stopped_ceo, "team-hq"), OfficeState::Stopped);
    }
}
