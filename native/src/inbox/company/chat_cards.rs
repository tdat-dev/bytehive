//! Rich inline cards for structured chat messages:
//! - QA Verdict header pills (`QA PASS` / `QA FAIL`)
//! - Compact file/diff summary chips (`+N -M`, `K files`)
//! - Inline Mission Plan `Approve Plan` / `Request Changes` action buttons

use gpui_kit::*;

use crate::company::chat::ChatMessage;
use crate::company::types::JobStatus;

use super::look::*;
use super::model::OfficeModel;
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum VerdictKind {
    Pass,
    Fail,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DiffSummary {
    pub added: u32,
    pub removed: u32,
    pub files: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct RichCardMeta {
    pub verdict: Option<VerdictKind>,
    pub diff: Option<DiffSummary>,
}

/// Inspects a message body/kind for structured QA verdict or diff summary metadata.
pub(super) fn detect_rich_cards(msg: &ChatMessage) -> RichCardMeta {
    let upper = msg.text.to_ascii_uppercase();
    let verdict = if upper.contains("VERDICT: PASS")
        || upper.contains("VERDICT IS **PASS**")
        || upper.contains("QA PASS")
        || upper.contains("[QA PASS]")
    {
        Some(VerdictKind::Pass)
    } else if upper.contains("VERDICT: FAIL")
        || upper.contains("VERDICT IS **FAIL**")
        || upper.contains("QA FAIL")
        || upper.contains("[QA FAIL]")
    {
        Some(VerdictKind::Fail)
    } else {
        None
    };

    let diff = parse_diff_summary(&msg.text);
    RichCardMeta { verdict, diff }
}

fn parse_diff_summary(text: &str) -> Option<DiffSummary> {
    let mut added = None;
    let mut removed = None;
    for tok in text.split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | ',' | '/' | ';' | '`')) {
        if let Some(rest) = tok.strip_prefix('+')
            && !rest.is_empty()
            && rest.bytes().all(|b| b.is_ascii_digit())
            && let Ok(n) = rest.parse::<u32>()
        {
            added = Some(n);
        } else if let Some(rest) = tok.strip_prefix('-')
            && !rest.is_empty()
            && rest.bytes().all(|b| b.is_ascii_digit())
            && added.is_some()
            && let Ok(n) = rest.parse::<u32>()
        {
            removed = Some(n);
            break;
        }
    }
    let (a, r) = (added?, removed?);
    let files = parse_file_count(text);
    Some(DiffSummary { added: a, removed: r, files })
}

fn parse_file_count(text: &str) -> Option<u32> {
    let words: Vec<&str> = text.split_whitespace().collect();
    for pair in words.windows(2) {
        let w = pair[1].trim_matches(|c: char| !c.is_ascii_alphabetic()).to_ascii_lowercase();
        if (w == "file" || w == "files")
            && let Ok(n) = pair[0].trim_matches(|c: char| !c.is_ascii_digit()).parse::<u32>()
            && n > 0
        {
            return Some(n);
        }
    }
    None
}

/// Renders compact QA Verdict + Diff summary header pills at the top of a structured bubble.
pub(super) fn render_rich_header(meta: &RichCardMeta) -> Option<Div> {
    if meta.verdict.is_none() && meta.diff.is_none() {
        return None;
    }
    let mut row = div().flex().items_center().flex_wrap().gap(px(6.0));
    if let Some(v) = meta.verdict {
        let (tone, label) = match v {
            VerdictKind::Pass => (work(), "✓ QA PASS"),
            VerdictKind::Fail => (danger(), "× QA FAIL"),
        };
        row = row.child(
            div()
                .px(px(8.0))
                .py(px(2.0))
                .rounded_full()
                .bg(c(tone).opacity(0.18))
                .shadow(vec![ring(c(tone).opacity(0.45))])
                .child(text(META, tone).font_weight(FontWeight::BOLD).child(label)),
        );
    }
    if let Some(d) = &meta.diff {
        let mut chip = div()
            .flex()
            .items_center()
            .gap(px(5.0))
            .px(px(7.0))
            .py(px(1.5))
            .rounded(px(6.0))
            .bg(white_at(0.06))
            .font_family("Geist Mono")
            .child(text(META, work()).font_weight(FontWeight::SEMIBOLD).child(format!("+{}", d.added)))
            .child(text(META, danger()).font_weight(FontWeight::SEMIBOLD).child(format!("-{}", d.removed)));
        if let Some(f) = d.files {
            chip = chip.child(text(META, ink3()).child(format!("· {f} {}", if f == 1 { "file" } else { "files" })));
        }
        row = row.child(chip);
    }
    Some(row)
}

/// Renders inline `Approve Plan` / `Request Changes` buttons when a Mission plan awaits owner sign-off.
pub(super) fn render_plan_approval_bar(
    room_id: &str,
    msg: &ChatMessage,
    m: &OfficeModel,
    is_latest_ceo: bool,
    cx: &mut Context<Inbox>,
) -> Option<Div> {
    if msg.from_id == "owner" || msg.from_id == "system" {
        return None;
    }
    let pending = if let Some(jid) = room_id.strip_prefix("mission-") {
        m.jobs.iter().find(|j| j.id == jid && j.status == JobStatus::AwaitingPlan)
    } else if is_latest_ceo {
        m.jobs.iter().rev().find(|j| j.status == JobStatus::AwaitingPlan)
    } else {
        None
    }?;

    let job_approve = pending.id.clone();
    let job_title = pending.title.clone();
    let seq = msg.seq;
    Some(
        div()
            .mt(px(4.0))
            .p(px(8.0))
            .rounded(px(10.0))
            .bg(c(honey()).opacity(0.10))
            .shadow(vec![ring(c(honey()).opacity(0.35))])
            .flex()
            .items_center()
            .justify_between()
            .flex_wrap()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .child(text(META, honey()).font_weight(FontWeight::SEMIBOLD).child("PLAN AWAITING APPROVAL"))
                    .child(text(META, ink2()).truncate().child(job_title)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(button(SharedString::from(format!("co-ic-app-{seq}")), "Approve Plan", Btn::Primary, true, false).on_click(
                        cx.listener(move |this, _, _, cx| this.co_approve(&job_approve, cx)),
                    ))
                    .child(button(SharedString::from(format!("co-ic-chg-{seq}")), "Request Changes", Btn::Secondary, true, false).on_click(
                        cx.listener(|this, _, window, cx| {
                            if let Some(ask) = this.company.ask.clone() {
                                ask.update(cx, |a, cx| {
                                    a.set_value("@CEO Request changes on plan: ", window, cx);
                                    a.focus(window, cx);
                                });
                            }
                            cx.notify();
                        }),
                    )),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::{DiffSummary, VerdictKind, detect_rich_cards};
    use crate::company::chat::ChatMessage;

    fn sample(text: &str) -> ChatMessage {
        ChatMessage {
            seq: 1, ts: 1, from_id: "p-an".into(), from_name: "An".into(), role: "qa".into(),
            kind: "verdict".into(), text: text.into(), mentions: vec![],
            artifact: None, pin_id: None, activity: None,
        }
    }

    #[test]
    fn detects_qa_verdicts_and_diff_summary_chips() {
        let pass = detect_rich_cards(&sample("## Verdict: PASS\nVerified 5 files (+156 -97) cleanly."));
        assert_eq!(pass.verdict, Some(VerdictKind::Pass));
        assert_eq!(pass.diff, Some(DiffSummary { added: 156, removed: 97, files: Some(5) }));

        let fail = detect_rich_cards(&sample("QA verdict is **FAIL** (2 blockers in (+18/-46 lines))"));
        assert_eq!(fail.verdict, Some(VerdictKind::Fail));
        assert_eq!(fail.diff, Some(DiffSummary { added: 18, removed: 46, files: None }));

        let plain = detect_rich_cards(&sample("Just a normal status message."));
        assert!(plain.verdict.is_none() && plain.diff.is_none());
    }
}
