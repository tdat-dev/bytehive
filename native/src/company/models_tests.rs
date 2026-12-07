use super::{CliModelCatalog, load_codex_models, load_opencode_models};

#[test]
fn catalogs_are_distinct_per_cli_and_start_with_default() {
    let claude = CliModelCatalog::model_choices("claude");
    let codex = CliModelCatalog::model_choices("codex");
    let agy = CliModelCatalog::model_choices("agy");
    let opencode = CliModelCatalog::model_choices("opencode");
    assert_eq!(claude[0].id, "default");
    assert_eq!(codex[0].id, "default");
    assert_eq!(agy[0].id, "default");
    assert_eq!(opencode[0].id, "default");
    assert!(claude.iter().any(|m| m.id == "opus"));
    assert!(codex.iter().any(|m| m.id == "gpt-5.4"));
    assert!(agy.iter().any(|m| m.id == "gemini-4-neon-high"));
    assert!(opencode.iter().any(|m| m.id.contains('/')));
    assert!(!codex.iter().any(|m| m.id == "opus"));
}

#[test]
fn verified_launch_args_for_every_supported_cli_and_unknown_cli() {
    assert_eq!(
        CliModelCatalog::launch_model_args("claude", Some("opus"), Some("high")),
        vec!["--model", "opus", "--effort", "high"]
    );
    assert_eq!(
        CliModelCatalog::launch_model_args("codex", Some("gpt-5.4"), Some("xhigh")),
        vec!["--model", "gpt-5.4", "-c", "model_reasoning_effort='xhigh'"]
    );
    assert_eq!(
        CliModelCatalog::launch_model_args("antigravity", Some("gemini-4-neon-high"), Some("max")),
        vec!["--model", "gemini-4-neon-high", "--effort", "max"]
    );
    assert_eq!(
        CliModelCatalog::launch_model_args("cursor-agent", Some("gpt-5"), Some("high")),
        vec!["--model", "gpt-5"]
    );
    // Top-level `opencode` does not take `--model` (configured via isolated opencode.json).
    assert!(CliModelCatalog::launch_model_args("opencode", Some("kaggle/DeepSeek"), Some("high")).is_empty());
    // Default / empty produces zero extra flags.
    assert!(CliModelCatalog::launch_model_args("claude", Some("default"), Some("")).is_empty());
    assert!(CliModelCatalog::launch_model_args("codex", None, None).is_empty());
    // Unknown CLI never emits unknown flags.
    assert!(CliModelCatalog::launch_model_args("custom-cli", Some("foo"), Some("high")).is_empty());
    // Shell metacharacters are rejected from model args.
    assert!(CliModelCatalog::launch_model_args("codex", Some("gpt-5&calc"), Some("low")).iter().all(|a| !a.contains("calc")));
}

#[test]
fn sanitize_clears_incompatible_model_and_effort_across_clis() {
    // Switching Claude (opus + max) -> Codex clears both opus and unsupported max effort.
    assert_eq!(CliModelCatalog::sanitize_for_cli("codex", Some("opus"), Some("max")), (None, None));
    // Switching Claude (opus + high) -> Codex clears opus, keeps high.
    assert_eq!(CliModelCatalog::sanitize_for_cli("codex", Some("opus"), Some("high")), (None, Some("high".into())));
    // Switching Codex (gpt-5.4 + xhigh) -> Claude clears gpt-5.4, keeps xhigh.
    assert_eq!(CliModelCatalog::sanitize_for_cli("claude", Some("gpt-5.4"), Some("xhigh")), (None, Some("xhigh".into())));
    // Switching Codex (gpt-6-luna + high) -> Codex preserves custom model.
    assert_eq!(
        CliModelCatalog::sanitize_for_cli("codex", Some("gpt-6-luna"), Some("HIGH")),
        (Some("gpt-6-luna".into()), Some("high".into()))
    );
    // Switching to opencode clears non-provider models and all effort values.
    assert_eq!(CliModelCatalog::sanitize_for_cli("opencode", Some("opus"), Some("high")), (None, None));
    assert_eq!(
        CliModelCatalog::sanitize_for_cli("opencode", Some("kaggle/DeepSeek-R1"), Some("high")),
        (Some("kaggle/DeepSeek-R1".into()), None)
    );
    // Unsafe shell metacharacters and whitespace are rejected right inside sanitize_for_cli & badge.
    for bad in ["gpt-5&calc", "gpt 5.4;whoami", "gpt-5$(id)", "gpt-5`id`", "gpt-5|cat", "gpt-5\tfoo"] {
        assert_eq!(CliModelCatalog::sanitize_for_cli("codex", Some(bad), Some("high")), (None, Some("high".into())));
        assert_eq!(CliModelCatalog::format_engine_badge("codex", Some(bad), None), "Codex");
    }
}

#[test]
fn effective_precedence_respects_explicit_default_override_over_role() {
    assert_eq!(
        CliModelCatalog::effective(Some("opus"), Some("max"), Some("sonnet"), Some("low")),
        (Some("opus".into()), Some("max".into()))
    );
    // None inherits Role Pack defaults.
    assert_eq!(
        CliModelCatalog::effective(None, None, Some("sonnet"), Some("medium")),
        (Some("sonnet".into()), Some("medium".into()))
    );
    // Explicit "default" on person overrides Role Pack default back to CLI native default (None).
    assert_eq!(
        CliModelCatalog::effective(Some("default"), None, Some("sonnet"), Some("medium")),
        (None, Some("medium".into()))
    );
    assert_eq!(
        CliModelCatalog::effective(Some("DEFAULT"), Some("default"), Some("opus"), Some("high")),
        (None, None)
    );
    assert_eq!(
        CliModelCatalog::persist_override(None, Some("opus")),
        Some("default".into())
    );
    assert_eq!(CliModelCatalog::persist_override(None, None), None);
}

#[test]
fn loads_local_opencode_and_codex_configs_without_failing() {
    let dir = tempfile::tempdir().unwrap();
    let oc = dir.path().join("opencode.json");
    std::fs::write(
        &oc,
        "\u{feff}{\"model\":\"kaggle/DeepSeek-R1\",\"provider\":{\"kaggle\":{\"models\":{\"DeepSeek-R1\":{\"name\":\"DeepSeek R1\"}}}}}",
    )
    .unwrap();
    let oc_models = load_opencode_models(&oc);
    assert_eq!(oc_models.len(), 1);
    assert_eq!(oc_models[0].id, "kaggle/DeepSeek-R1");

    let cx = dir.path().join("config.toml");
    std::fs::write(&cx, "model = \"gpt-6-luna\"\nmodel_reasoning_effort = \"high\"\n[mcp_servers]\nmodel = \"ignored\"\n").unwrap();
    let cx_models = load_codex_models(&cx);
    assert_eq!(cx_models.len(), 1);
    assert_eq!(cx_models[0].id, "gpt-6-luna");

    assert!(load_opencode_models(&dir.path().join("missing.json")).is_empty());
    assert!(load_codex_models(&dir.path().join("missing.toml")).is_empty());
}

#[test]
fn format_engine_badge_is_compact_and_handles_overrides() {
    assert_eq!(CliModelCatalog::format_engine_badge("codex", None, None), "Codex");
    assert_eq!(CliModelCatalog::format_engine_badge("claude", Some("opus"), Some("high")), "Claude · Opus · High");
    assert_eq!(
        CliModelCatalog::format_engine_badge("agy", Some("gemini-4-neon-high"), Some("xhigh")),
        "Antigravity · Gemini 4 Neon · XHigh"
    );
    let badge = CliModelCatalog::format_engine_badge("opencode", Some("kaggle/DeepSeek-R1-Distill-Qwen-14B"), None);
    assert!(badge.starts_with("OpenCode · "));
    assert!(badge.contains('…'));
}

#[test]
fn catalog_exposes_hint_metadata_and_compact_effort_labels() {
    let claude = CliModelCatalog::model_choices("claude");
    assert_eq!(claude[0].hint.as_deref(), Some("Default"));
    assert_eq!(claude.iter().find(|m| m.id == "haiku").and_then(|m| m.hint.as_deref()), Some("Fast"));
    assert_eq!(claude.iter().find(|m| m.id == "opus").and_then(|m| m.hint.as_deref()), Some("Thinking"));

    let dir = tempfile::tempdir().unwrap();
    let cx = dir.path().join("config.toml");
    std::fs::write(&cx, "model = \"gpt-6-luna\"\n").unwrap();
    let cx_models = load_codex_models(&cx);
    assert_eq!(cx_models[0].hint.as_deref(), Some("Config"));

    let shorts: Vec<&str> = CliModelCatalog::effort_choices("claude").iter().map(|e| e.short_label()).collect();
    assert_eq!(shorts, vec!["Low", "Med", "High", "XHigh", "Max"]);
    assert_eq!(CliModelCatalog::short_engine_name("agy"), "Antigravity");
    assert_eq!(CliModelCatalog::short_engine_name("cursor-agent"), "Cursor");
}
