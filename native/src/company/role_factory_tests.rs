use super::{RolePackDraft, RolePackFactory, RolePackValidator, RoleSkillDraft};

pub fn strong_prompt() -> String {
    "\
## Mission & Domain Mastery
You are a Senior Revenue Operations & Analytics Specialist owning pipeline attribution, funnel diagnostics, and revenue forecasting for this company.

## Step-by-Step SOP & Frameworks
1. Audit raw CRM and funnel event schemas before computing conversion rates.
2. Apply cohort retention and multi-touch attribution frameworks with explicit formulas and date windows.
3. Cross-check totals against source-of-truth billing ledgers before publishing.

## Hard Guardrails & Anti-Patterns
- Never fabricate metrics, sample sizes, or confidence intervals when data is missing.
- Do not mix attribution windows or unverified estimates with audited billing figures.

## Quality Bar & Verification Rubric
- Verify every SQL query, formula, and chart number against raw source records.
- Self-check checklist: date range stated, denominator explicit, caveats documented, reproducible artifacts linked."
        .into()
}

fn valid_draft<'a>(prompt: &'a str, skills: &'a [RoleSkillDraft]) -> RolePackDraft<'a> {
    RolePackDraft {
        id: "revops-analyst",
        title: "RevOps Analyst",
        department: "Growth",
        cli: "agy",
        model: Some("gemini-4-neon-high"),
        effort: Some("high"),
        prompt,
        handoff_template: Some("## Summary\n- Findings & metrics\n## Verification\n- Queries & checks\n## Artifacts\n- File paths"),
        memory: Some("Prefer cohort tables over blended vanity averages."),
        skills,
        mcp_servers: &[],
        writable_paths: &[],
        deny_tools: &[],
    }
}

#[test]
fn quality_gate_accepts_deep_four_pillar_role_pack() {
    let prompt = strong_prompt();
    let skills = vec![RoleSkillDraft {
        name: "funnel-attribution".into(),
        content: "# Funnel Attribution\nAlways separate lead-to-MQL, MQL-to-SQL, and closed-won cohorts with explicit denominators.".into(),
    }];
    let draft = valid_draft(&prompt, &skills);
    let report = RolePackValidator::validate_new_role_pack(&draft).expect("deep pack should pass");
    assert!(report.strong);
    assert_eq!(report.score, 4);
    assert!(report.has_handoff);
    assert!(report.missing_pillars.is_empty());
}

#[test]
fn quality_gate_rejects_shallow_stubs_and_names_missing_pillars() {
    let mut draft = valid_draft("You are a helpful specialist. Do your best work.", &[]);
    draft.handoff_template = None;
    let errs = RolePackValidator::validate_new_role_pack(&draft).unwrap_err();
    let joined = errs.join(" | ");
    assert!(joined.contains("too short"), "{joined}");
    assert!(joined.contains("missing required harness pillars"), "{joined}");
    assert!(joined.contains("handoffTemplate"), "{joined}");
}

#[test]
fn skill_slug_validator_blocks_traversal_separators_and_windows_devices() {
    assert!(RolePackValidator::valid_skill_slug("funnel-attribution"));
    assert!(RolePackValidator::valid_skill_slug("seo-audit-2"));
    for bad in ["../evil", "a/b", "a\\b", "A-upper", "x", "con", "lpt1", "bad--dash", "has space", "-leading", "trailing-"] {
        assert!(!RolePackValidator::valid_skill_slug(bad), "slug '{bad}' must be rejected");
    }
    let prompt = strong_prompt();
    let bad_skills = vec![RoleSkillDraft { name: "../escape".into(), content: "Valid length content for testing rejection.".into() }];
    let errs = RolePackValidator::validate_new_role_pack(&valid_draft(&prompt, &bad_skills)).unwrap_err();
    assert!(errs.iter().any(|e| e.contains("../escape")), "{errs:?}");
}

#[test]
fn save_role_pack_with_skills_persists_and_prunes_deleted_skills() {
    let dir = tempfile::tempdir().unwrap();
    let prompt = strong_prompt();
    let skills_v1 = vec![
        RoleSkillDraft { name: "cohort-audit".into(), content: "# Cohort Audit\nVerify retention curves by signup week and segment.".into() },
        RoleSkillDraft { name: "sql-checks".into(), content: "# SQL Checks\nReconcile row counts before and after every join.".into() },
    ];
    let role = RolePackFactory::build_role_def(&valid_draft(&prompt, &skills_v1), None, 0);
    let saved = RolePackFactory::save_role_pack_with_skills(dir.path(), &role, &skills_v1).unwrap();
    assert_eq!(saved.skills, vec!["cohort-audit", "sql-checks"]);
    assert!(dir.path().join("roles/revops-analyst/skills/cohort-audit/SKILL.md").is_file());
    assert!(dir.path().join("roles/revops-analyst/skills/sql-checks/SKILL.md").is_file());

    // Upgrade removing `sql-checks` must prune its folder cleanly.
    let skills_v2 = vec![skills_v1[0].clone()];
    let saved2 = RolePackFactory::save_role_pack_with_skills(dir.path(), &saved, &skills_v2).unwrap();
    assert_eq!(saved2.skills, vec!["cohort-audit"]);
    assert!(dir.path().join("roles/revops-analyst/skills/cohort-audit/SKILL.md").is_file());
    assert!(!dir.path().join("roles/revops-analyst/skills/sql-checks").exists());

    // Reload via load_skill_drafts matches cleanly.
    let loaded = RolePackFactory::load_skill_drafts(dir.path(), &saved2);
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].name, "cohort-audit");
}

#[test]
fn quality_gate_handles_uppercase_vietnamese_diacritic_headings() {
    let vn_prompt = "\
## SỨ MỆNH & CHUYÊN MÔN
Bạn là Chuyên gia Tăng trưởng & Phân tích Phễu chuyển đổi phụ trách chẩn đoán dữ liệu vận hành và tối ưu hóa tỷ lệ giữ chân khách hàng cho công ty.

## QUY TRÌNH THỰC THI
1. Kiểm tra lược đồ dữ liệu gốc và đối chiếu sổ thanh toán trước khi tính toán chỉ số chuyển đổi.
2. Phân tích từng nhóm khách hàng theo tuần đăng ký với công thức minh bạch.

## TUYỆT ĐỐI KHÔNG LÀM
- Tuyệt đối không bịa đặt số liệu, mẫu thử hay gộp dữ liệu ước lượng với doanh thu đã đối soát.

## TIÊU CHUẨN KIỂM CHỨNG
- Đối chiếu mọi truy vấn SQL và bảng số liệu với nguồn gốc trước khi bàn giao kết quả.";
    let draft = valid_draft(vn_prompt, &[]);
    let report = RolePackValidator::validate_new_role_pack(&draft).expect("uppercase Vietnamese headings should pass 4/4");
    assert!(report.strong);
    assert_eq!(report.score, 4);
    assert!(report.missing_pillars.is_empty());
}
