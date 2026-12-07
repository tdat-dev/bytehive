use super::*;

#[test]
fn owner_profile_dedup_supersede_caps_and_secret_filter() {
    let mut p = OwnerProfile::default();

    // Secret rejection
    assert!(p.upsert(TraitCategory::Engineering, "Use key sk-abcdefghijklmnopqrstuvwxyz123", "CEO", 10, None).is_err());
    assert!(p.upsert(TraitCategory::Preference, "password=supersecretvalue", "CEO", 11, None).is_err());
    assert!(p.upsert(TraitCategory::Style, "   ", "CEO", 12, None).is_err());
    assert!(p.upsert(TraitCategory::Style, &"a".repeat(MAX_TRAIT_CHARS + 1), "CEO", 13, None).is_err());

    // Normal add + whitespace collapse + deduplication
    let t1 = p.upsert(TraitCategory::Communication, "Direct replies,\nno em-dashes.", "CEO", 100, None).unwrap();
    assert_eq!(t1.id, "op1");
    assert_eq!(t1.text, "Direct replies, no em-dashes.");

    let dup = p.upsert(TraitCategory::Style, "  direct replies,   no em-dashes  ", "Nam", 110, None).unwrap();
    assert_eq!(dup.id, "op1");
    assert_eq!(dup.category, TraitCategory::Style);
    assert_eq!(p.traits.len(), 1);

    // Supersede in-place without growing count
    let rep = p.upsert(TraitCategory::Communication, "Keep replies crisp with zero em-dashes.", "CEO", 120, Some("op1")).unwrap();
    assert_eq!(rep.id, "op2");
    assert_eq!(rep.supersedes.as_deref(), Some("op1"));
    assert_eq!(p.traits.len(), 1);

    // Missing replaces_id errors cleanly
    assert!(p.upsert(TraitCategory::Product, "Ship fast", "CEO", 130, Some("op999")).is_err());

    // Cap enforcement at MAX_TRAITS (30)
    for i in 1..MAX_TRAITS {
        p.upsert(TraitCategory::Engineering, &format!("Rule number {i} for modular code"), "CEO", 200 + i as u64, None).unwrap();
    }
    assert_eq!(p.traits.len(), MAX_TRAITS);
    assert!(p.upsert(TraitCategory::Engineering, "Trait 31 should fail at cap", "CEO", 999, None).is_err());

    // Replacing at cap succeeds and keeps count == MAX_TRAITS
    let at_cap = p.upsert(TraitCategory::Principle, "Zero idle RAM daemons.", "CEO", 1000, Some("op2")).unwrap();
    assert_eq!(at_cap.supersedes.as_deref(), Some("op2"));
    assert_eq!(p.traits.len(), MAX_TRAITS);
}

#[test]
fn owner_profile_prompt_formatter_is_capped_at_2048_bytes_and_roundtrips_disk() {
    let dir = tempfile::tempdir().unwrap();
    let path = profile_path_in(dir.path());

    assert_eq!(OwnerProfile::load(&path).unwrap(), OwnerProfile::default());
    assert_eq!(OwnerProfile::default().format_for_prompt(), None);

    let mut p = OwnerProfile::default();
    for i in 0..MAX_TRAITS {
        let body = format!("Preference #{i:02}: {}", "concise clean modular rust ".repeat(7));
        let clipped: String = body.chars().take(200).collect();
        p.upsert(TraitCategory::Preference, &clipped, "CEO", 500 + i as u64, None).unwrap();
    }
    p.save(&path).unwrap();

    let loaded = OwnerProfile::load(&path).unwrap();
    assert_eq!(loaded.traits.len(), MAX_TRAITS);
    let formatted = loaded.format_for_prompt().unwrap();
    assert!(formatted.len() <= MAX_PROMPT_BYTES, "formatted bytes = {}", formatted.len());
    assert!(!formatted.contains('\u{2014}'));
    assert!(!formatted.contains('\u{2013}'));

    let mut prompt = String::from("Base prompt");
    append_owner_profile(&mut prompt, &path);
    assert!(prompt.contains("Owner profile"));
    assert!(prompt.contains("[op1|preference]"));
}
