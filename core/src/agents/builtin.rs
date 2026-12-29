use std::collections::BTreeMap;
use std::sync::OnceLock;

use super::{AccessProfile, AgentCapabilities, AgentSpec, ResumeSpec, Surface};

pub fn all() -> &'static BTreeMap<String, AgentSpec> {
    static BUILTINS: OnceLock<BTreeMap<String, AgentSpec>> = OnceLock::new();
    BUILTINS.get_or_init(build_all)
}

fn build_all() -> BTreeMap<String, AgentSpec> {
    BTreeMap::from([
        (
            "codex".to_owned(),
            AgentSpec {
                name: "codex".to_owned(),
                binary: "codex".to_owned(),
                interaction_patterns: Vec::new(),
                access_profiles: BTreeMap::from([
                    ("default".to_owned(), profile(&["--sandbox", "read-only"])),
                    ("read-only".to_owned(), profile(&["--sandbox", "read-only"])),
                    (
                        "workspace-write".to_owned(),
                        profile(&["--sandbox", "workspace-write"]),
                    ),
                    (
                        "full-access".to_owned(),
                        profile(&[
                            "--sandbox",
                            "danger-full-access",
                            "--ask-for-approval",
                            "never",
                        ]),
                    ),
                ]),
                capabilities: capabilities(
                    false, false, false, true, true, true, true, true, false, false, false, false,
                    true,
                ),
                // No shipped ready_regex until the P8 smoke measured one: Codex's input
                // glyph `▌`/`›` is on screen idle *and* generating, so it cannot
                // discriminate. Its reliable idle/busy signal is the status line —
                // `· Ready · Context …` vs `· Working ·` — which the P8 smoke
                // (src/bin/tt-vendor-smoke.rs) measured against codex-cli 0.168.0
                // and stamped below. The status line is one of the bottom two non-blank
                // lines (on 0.167.0 it sits directly below the composer), so
                // ready_lines = 2. Run the smoke again when codex misbehaves, or when this
                // surface or the smoke changes. A new codex version alone requires no run
                // and no new stamp; update the stamp only with another change to the surface.
                surfaces: BTreeMap::from([(
                    "default".to_owned(),
                    Surface {
                        ready_regex: Some("· Ready · Context".to_owned()),
                        ready_lines: Some(2),
                        busy_regex: Some("· Working ·".to_owned()),
                        // Measured live: codex enables bracketed paste, and C-c quits it
                        // while idle. With a busy pattern declared, `interrupt` can still
                        // fire while generating.
                        bracketed_paste: true,
                        quit_when_idle: true,
                        validated_version: Some("codex-cli 0.168.0".to_owned()),
                        // Resume is a subcommand: `codex resume <session-id>`, where the
                        // session id is a UUID. With no id codex opens an interactive
                        // session picker, which P6 refuses. Measured live on codex-cli 0.167.0.
                        resume: resume("resume {id}", UUID_SHAPE),
                        // Floor: one step above the 2026-08-01 cliff (the status line
                        // wraps at 56 columns), measured against this surface's
                        // ready_regex/ready_lines. Changing those invalidates it; the
                        // measurement recorded no codex version.
                        min_cols: Some(58),
                        min_rows: Some(9),
                        // Q187: codex's TUI uses the alternate screen by default;
                        // `--no-alt-screen` runs it inline, so the pane keeps tmux
                        // scrollback (`#{alternate_on}` = 0, checked by the P8 smoke).
                        ..surface(&["--no-alt-screen"])
                    },
                )]),
                pre_surface_rendering: Some("default".to_owned()),
                default_surface: Some("default".to_owned()),
            },
        ),
        (
            "claude".to_owned(),
            AgentSpec {
                name: "claude".to_owned(),
                binary: "claude".to_owned(),
                interaction_patterns: Vec::new(),
                // Mirrors the codex vocabulary (read-only / workspace-write /
                // full-access) so one `--access` value works across agents, and
                // maps each tier onto Claude's permission modes.
                access_profiles: BTreeMap::from([
                    (
                        "default".to_owned(),
                        profile(&["--permission-mode", "plan"]),
                    ),
                    (
                        "read-only".to_owned(),
                        profile(&["--permission-mode", "plan"]),
                    ),
                    (
                        "workspace-write".to_owned(),
                        profile(&["--permission-mode", "acceptEdits"]),
                    ),
                    (
                        "full-access".to_owned(),
                        profile(&["--dangerously-skip-permissions"]),
                    ),
                ]),
                capabilities: capabilities(
                    true, true, true, true, true, true, true, false, true, true, true, true, true,
                ),
                // Two renderings. `rich` is Claude's own interface (prompt, status line,
                // footer) in classic scroll mode and the pre-surface rendering; `flat` is
                // the reduced screen-reader rendering.
                // `rich` ships a `busy_regex` and no `ready_regex`: while a turn runs the
                // footer shows `· esc to interrupt`, last or followed by further `·`
                // segments (plan mode: `· esc to interrupt · ← for agents`), and an idle
                // session does not show it, but no native chrome marks idle — Claude Code's prompt glyph `❯`
                // is empty in both states, and the permission-mode footer's `← for agents`
                // suffix is present while generating too. Through the P3 classifier a
                // capture is `busy` or `unknown`, so Idle detection ends a turn and the
                // busy pattern suppresses it (and gates `interrupt`, Turn observation, and
                // the `--for turn --fallback-until` match). `claude --ax-screen-reader` has
                // no native ready/busy chrome at all, so the flat surface cannot satisfy
                // P2's promotion bar (a measured pair) and claude keeps `rich` as its
                // default. The status-line patterns the optional
                // examples/claude-statusline/ setup emits stay opt-in, declared by the
                // user in ~/.config/tmux-tools/agents.toml, where an agent-level
                // `ready_regex` binds to the rich pre-surface rendering.
                //
                // The native declarations below (bracketed paste, quit hazard, resume, and
                // the rich `busy_regex`) are measured by the P8 smoke
                // (src/bin/tt-vendor-smoke.rs). Run it again when claude misbehaves, or when
                // a surface or the smoke changes. A new claude version alone requires no run
                // and no new stamp; update `validated_version` only with another change to
                // that surface.
                surfaces: BTreeMap::from([
                    (
                        "rich".to_owned(),
                        Surface {
                            // ADR-260919-0146-01#claude-rich-launch: Claude is full screen
                            // only when CLAUDE_CODE_NO_FLICKER=1 is set, and the user
                            // settings file overrides the process environment. `--settings`
                            // merges with the user settings, so this pins the pane to
                            // classic scroll mode (tmux scrollback, Herdr `how: history`).
                            args: vec![
                                "--settings".to_owned(),
                                r#"{"env":{"CLAUDE_CODE_NO_FLICKER":"0"}}"#.to_owned(),
                            ],
                            // The interface enables bracketed paste; the declared
                            // capability is expectation only and the live flag is read before
                            // pasting.
                            bracketed_paste: true,
                            // Escape stops a turn and does not quit an idle claude: two
                            // fast presses open the Rewind menu, and one more closes it.
                            // C-c is not used: two fast presses quit claude.
                            interrupt_key: "Escape".to_owned(),
                            quit_when_idle: false,
                            // ADR-260919-0146-01#claude-rich-launch item 4: the footer's
                            // `· esc to interrupt` segment shows only while a turn runs; it
                            // is the last segment (bypass mode) or followed by others (plan
                            // mode: `· ← for agents`). No `ready_regex`.
                            busy_regex: Some(
                                r"(?m)· esc to interrupt(?: · [^·\n]*)*\s*$".to_owned(),
                            ),
                            validated_version: Some("claude 2.1.358".to_owned()),
                            // Resume: `claude --resume <session-id>` (also `-r`), where the
                            // session id is a UUID. With no id claude opens an interactive
                            // session picker, which P6 refuses. Measured live by the P8
                            // smoke against claude 2.1.358.
                            resume: resume("--resume {id}", UUID_SHAPE),
                            // Floor: one step above the 2026-08-01 cliff (at 14 rows a
                            // `ready_lines = 0` scan no longer finds the sentinel), measured
                            // against the opt-in status-line pattern a user declares on this
                            // surface. The measurement recorded no claude version, and
                            // `validated_version` above does not cover the floor.
                            min_cols: Some(26),
                            min_rows: Some(16),
                            ..Surface::default()
                        },
                    ),
                    (
                        "flat".to_owned(),
                        Surface {
                            // No ready_regex/busy_regex: `--ax-screen-reader` has no native
                            // idle/busy chrome. See the comment above.
                            bracketed_paste: true,
                            // As on `rich`: C-c is not used, because two fast presses
                            // quit claude.
                            interrupt_key: "Escape".to_owned(),
                            quit_when_idle: false,
                            validated_version: Some("claude 2.1.358".to_owned()),
                            // `--ax-screen-reader` selects the rendering; it does not change
                            // resume, so the flat surface declares the same syntax and shape.
                            resume: resume("--resume {id}", UUID_SHAPE),
                            ..surface(&["--ax-screen-reader"])
                        },
                    ),
                ]),
                pre_surface_rendering: Some("rich".to_owned()),
                default_surface: Some("rich".to_owned()),
            },
        ),
        (
            "cursor".to_owned(),
            AgentSpec {
                name: "cursor".to_owned(),
                binary: "cursor-agent".to_owned(),
                interaction_patterns: Vec::new(),
                // Access-profile names mirror the codex vocabulary (read-only /
                // workspace-write / full-access) so one `--access` value works across
                // agents, plus a cursor-specific `plan` tier.
                access_profiles: BTreeMap::from([
                    ("default".to_owned(), profile(&["--mode", "ask"])),
                    ("read-only".to_owned(), profile(&["--mode", "ask"])),
                    ("plan".to_owned(), profile(&["--mode", "plan"])),
                    (
                        "workspace-write".to_owned(),
                        profile(&["--sandbox", "enabled"]),
                    ),
                    (
                        "full-access".to_owned(),
                        profile(&["--force", "--sandbox", "disabled"]),
                    ),
                ]),
                capabilities: capabilities(
                    false, false, false, false, false, false, false, false, false, false, false,
                    false, false,
                ),
                // cursor's TUI input box renders 4 non-blank lines from the bottom
                // (mode row + Composer status row + cwd row sit below it), so
                // ready_lines = 4. The placeholder, anchored with `\s*$`, is present
                // only in the idle state. See ~/.config/tmux-tools/agents.toml for the
                // full rationale and the validated cursor-agent version.
                surfaces: BTreeMap::from([(
                    "default".to_owned(),
                    Surface {
                        ready_regex: Some(
                            "→ (Add a follow-up|Plan, search, build anything)\\s*$".to_owned(),
                        ),
                        ready_lines: Some(4),
                        // Floor: one step above the 2026-08-01 cliff, measured against
                        // this surface's ready_regex/ready_lines (no cursor-agent version
                        // recorded). Changing those invalidates it.
                        min_cols: Some(36),
                        min_rows: Some(9),
                        ..Surface::default()
                    },
                )]),
                pre_surface_rendering: Some("default".to_owned()),
                default_surface: Some("default".to_owned()),
            },
        ),
        (
            "agy".to_owned(),
            AgentSpec {
                name: "agy".to_owned(),
                binary: "agy".to_owned(),
                interaction_patterns: Vec::new(),
                // Antigravity CLI (`agy`). With no mode argument it starts in the user's
                // saved agent mode, which is Auto by default: Auto edits files and runs
                // commands that it judges safe without asking, so `default` and
                // `workspace-write` are not approval-gated. There is no `read-only`
                // profile: `--mode plan` asks for approval before it acts but does not
                // block writes, and `agy -p` can write files.
                access_profiles: BTreeMap::from([
                    ("default".to_owned(), profile(&[])),
                    ("workspace-write".to_owned(), profile(&[])),
                    (
                        "full-access".to_owned(),
                        profile(&["--dangerously-skip-permissions"]),
                    ),
                ]),
                capabilities: capabilities(
                    false, false, false, false, false, false, false, false, false, false, false,
                    false, false,
                ),
                surfaces: BTreeMap::from([(
                    "default".to_owned(),
                    Surface {
                        // The bottom-most non-blank line is a footer: it starts with
                        // `? for shortcuts` when idle and with `esc to cancel` while
                        // generating, so ready_lines stays at the default. With text in
                        // the input box it shows neither.
                        ready_regex: Some("\\? for shortcuts".to_owned()),
                        // busy_regex is tested against the whole capture, so it is
                        // anchored to the last non-blank line. An approval prompt's
                        // footer starts with the same words and also shows `⚑`; it does
                        // not match, so the pane is `unknown` and Idle detection ends
                        // the wait.
                        busy_regex: Some(r"(?m)^esc to cancel[^⚑\n]*\s*\z".to_owned()),
                        // Measured live by the P8 smoke (src/bin/tt-vendor-smoke.rs). Run it
                        // again when agy misbehaves, or when this surface or the smoke
                        // changes. A new agy version alone requires no run and no new stamp;
                        // update the stamp only with another change to the surface.
                        bracketed_paste: true,
                        // Escape stops a turn and does not quit an idle agy. C-c is not
                        // used: after one C-c at idle, a second one quits agy.
                        interrupt_key: "Escape".to_owned(),
                        quit_when_idle: false,
                        validated_version: Some("agy 1.6.3".to_owned()),
                        // Resume: `agy --conversation <uuid>`. An unknown UUID starts a
                        // new conversation with a warning.
                        resume: resume("--conversation {id}", UUID_SHAPE),
                        // Floor, measured against this surface's ready_regex/ready_lines
                        // on agy 1.6.2 and 1.6.3: the width is one step above the cliff
                        // (ready at 15 columns, not at 14). agy has no height cliff, so
                        // the height takes the 9 rows of codex and cursor. Changing
                        // ready_regex or ready_lines invalidates it.
                        min_cols: Some(16),
                        min_rows: Some(9),
                        ..Surface::default()
                    },
                )]),
                pre_surface_rendering: Some("default".to_owned()),
                default_surface: Some("default".to_owned()),
            },
        ),
    ])
}

/// The measured identifier shape of the session IDs `claude`, `codex` and `agy` accept: a
/// canonical UUID. `claude` and `codex` open an interactive session picker when no
/// identifier is supplied, which P6's validation exists to avoid.
const UUID_SHAPE: &str =
    "^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$";

/// A resume declaration for a surface, read from the live binary's `--help`.
fn resume(syntax: &str, id_regex: &str) -> Option<ResumeSpec> {
    Some(ResumeSpec {
        syntax: syntax.to_owned(),
        id_regex: id_regex.to_owned(),
    })
}

/// A surface with the shipped defaults (no patterns, no bracketed-paste capability,
/// interrupt `C-c`, no quit hazard, no resume syntax) and the given launch arguments.
fn surface(args: &[&str]) -> Surface {
    Surface {
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        ..Surface::default()
    }
}

#[allow(clippy::too_many_arguments)]
fn capabilities(
    prompt_refinement: bool,
    branch_choice: bool,
    loop_verdict: bool,
    structured_output: bool,
    session_reuse: bool,
    native_json_schema: bool,
    model_selection: bool,
    reasoning_config: bool,
    system_prompt: bool,
    budget_limit: bool,
    turn_limit: bool,
    cost_reporting: bool,
    web_search: bool,
) -> AgentCapabilities {
    AgentCapabilities {
        worker_execution: true,
        prompt_refinement,
        branch_choice,
        loop_verdict,
        structured_output,
        session_reuse,
        native_json_schema,
        model_selection,
        reasoning_config,
        system_prompt,
        budget_limit,
        turn_limit,
        cost_reporting,
        tool_allowlist: system_prompt,
        web_search,
    }
}

fn profile(args: &[&str]) -> AccessProfile {
    AccessProfile {
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn includes_expected_builtin_agents_and_profiles() {
        let agents = all();

        assert_eq!(agents.len(), 4);
        assert!(agents.contains_key("codex"));
        assert!(agents.contains_key("claude"));
        assert!(agents.contains_key("cursor"));
        assert!(agents.contains_key("agy"));
        // Gemini was removed (replaced by the Antigravity CLI).
        assert!(!agents.contains_key("gemini"));

        assert!(agents["codex"].access_profiles.contains_key("default"));
        assert!(agents["codex"].access_profiles.contains_key("read-only"));
        assert!(agents["codex"]
            .access_profiles
            .contains_key("workspace-write"));
        assert!(agents["codex"].access_profiles.contains_key("full-access"));
        assert_eq!(
            agents["codex"].access_profiles["default"].args,
            agents["codex"].access_profiles["read-only"].args,
        );

        assert!(agents["claude"].access_profiles.contains_key("default"));
        assert!(agents["claude"].access_profiles.contains_key("read-only"));
        assert!(agents["claude"]
            .access_profiles
            .contains_key("workspace-write"));
        assert!(agents["claude"].access_profiles.contains_key("full-access"));
        assert_eq!(
            agents["claude"].access_profiles["default"].args,
            agents["claude"].access_profiles["read-only"].args,
        );

        // Cursor mirrors the codex vocabulary plus a `plan` tier.
        assert!(agents["cursor"].access_profiles.contains_key("default"));
        assert!(agents["cursor"].access_profiles.contains_key("read-only"));
        assert!(agents["cursor"].access_profiles.contains_key("plan"));
        assert!(agents["cursor"]
            .access_profiles
            .contains_key("workspace-write"));
        assert!(agents["cursor"].access_profiles.contains_key("full-access"));
        assert_eq!(agents["cursor"].binary, "cursor-agent");

        // agy has no read-only tier: `--mode plan` does not block writes.
        assert!(agents["agy"].access_profiles.contains_key("default"));
        assert!(agents["agy"]
            .access_profiles
            .contains_key("workspace-write"));
        assert!(agents["agy"].access_profiles.contains_key("full-access"));
        assert!(!agents["agy"].access_profiles.contains_key("read-only"));
    }

    #[test]
    fn every_builtin_has_exactly_one_default_surface() {
        for (name, agent) in all() {
            let default = agent
                .default_surface()
                .unwrap_or_else(|| panic!("{name} should have a default surface"));
            assert!(
                agent.surfaces.contains_key(default.name),
                "{name} default surface {} should exist",
                default.name
            );
            assert!(
                agent.default_surface.is_some(),
                "{name} should name its default surface"
            );
            assert!(
                agent.pre_surface().is_some(),
                "{name} should have a pre-surface rendering"
            );
        }
    }

    #[test]
    fn single_surface_agents_carry_their_measured_readiness_fields() {
        let agents = all();

        // codex's only surface is flat and is both its pre-surface rendering and its
        // default; it carries the P8 smoke's measured status-line patterns.
        assert_eq!(
            agents["codex"].surfaces["default"].ready_regex.as_deref(),
            Some("· Ready · Context")
        );
        assert_eq!(agents["codex"].surfaces["default"].ready_lines, Some(2));
        assert_eq!(
            agents["codex"].surfaces["default"].busy_regex.as_deref(),
            Some("· Working ·")
        );
        assert_eq!(agents["codex"].default_surface.as_deref(), Some("default"));
        assert_eq!(
            agents["codex"].pre_surface_rendering.as_deref(),
            Some("default")
        );

        // cursor keeps its 4-line scan depth and idle placeholder (out of scope for
        // this smoke; ISSUE-260918-0525-02 shipped these values).
        assert_eq!(
            agents["cursor"].surfaces["default"].ready_regex.as_deref(),
            Some("→ (Add a follow-up|Plan, search, build anything)\\s*$")
        );
        assert_eq!(agents["cursor"].surfaces["default"].ready_lines, Some(4));

        // agy keys off its bottom-line footer.
        assert_eq!(
            agents["agy"].surfaces["default"].ready_regex.as_deref(),
            Some("\\? for shortcuts")
        );
        assert_eq!(agents["agy"].surfaces["default"].ready_lines, None);
        assert!(agents["agy"].surfaces["default"].patterns_validated());
    }

    #[test]
    fn claude_keeps_rich_as_default_and_flat_has_no_native_patterns() {
        let claude = &all()["claude"];

        assert_eq!(claude.surfaces.len(), 2);
        // `claude --ax-screen-reader` has no native ready/busy chrome, so the flat
        // surface declares no patterns and does not satisfy P2's promotion bar.
        // Claude therefore keeps `rich` as its default and pre-surface rendering.
        assert_eq!(claude.default_surface.as_deref(), Some("rich"));
        assert_eq!(claude.pre_surface_rendering.as_deref(), Some("rich"));
        assert_eq!(claude.default_surface().unwrap().name, "rich");
        assert_eq!(claude.pre_surface().unwrap().name, "rich");

        let flat = &claude.surfaces["flat"];
        assert_eq!(flat.args, vec!["--ax-screen-reader".to_owned()]);
        assert_eq!(flat.ready_regex, None);
        assert_eq!(flat.busy_regex, None);
        assert_eq!(flat.ready_lines, None);
        assert!(
            !flat.patterns_validated(),
            "the flat surface cannot be promoted without a measured pattern pair"
        );

        // The rich surface declares a busy pattern and no ready pattern
        // (ADR-260919-0146-01#claude-rich-launch item 4), so it is not a measured pair.
        let rich = &claude.surfaces["rich"];
        assert_eq!(rich.ready_regex, None);
        assert_eq!(
            rich.busy_regex.as_deref(),
            Some(r"(?m)· esc to interrupt(?: · [^·\n]*)*\s*$")
        );
        assert!(!rich.patterns_validated());
    }

    #[test]
    fn claude_rich_busy_regex_classifies_turn_footers_busy_and_idle_footers_unknown() {
        // ADR-260919-0146-01#claude-rich-launch item 4, through the P3 classifier. The
        // footers are live claude frames: bypass mode ends with `· esc to interrupt`,
        // plan mode adds `· ← for agents` after it.
        use crate::idle::{classify, PaneState, SurfacePatterns};
        let rich = &all()["claude"].surfaces["rich"];
        let patterns = SurfacePatterns {
            ready_regex: None,
            ready_scan_lines: 1,
            busy_regex: Some(regex::Regex::new(rich.busy_regex.as_deref().unwrap()).unwrap()),
        };
        let screen = |footer: &str| format!("✻ Thinking…\n\n❯ \n  {footer}\n");
        for footer in [
            "⏵⏵ bypass permissions on (shift+tab to cycle) · esc to interrupt",
            "⏸ plan mode on (shift+tab to cycle) · esc to interrupt · ← for agents",
        ] {
            assert_eq!(
                classify(&screen(footer), &patterns),
                PaneState::Busy,
                "{footer}"
            );
        }
        for footer in [
            "⏵⏵ bypass permissions on (shift+tab to cycle)",
            "⏸ plan mode on (shift+tab to cycle)",
            "⏸ plan mode on (shift+tab to cycle) · ← for agents",
        ] {
            assert_eq!(
                classify(&screen(footer), &patterns),
                PaneState::Unknown,
                "{footer}"
            );
        }
    }

    #[test]
    fn agy_busy_regex_matches_only_a_last_line_that_starts_with_the_busy_words() {
        use crate::idle::{classify, PaneState, SurfacePatterns};
        let agy = &all()["agy"].surfaces["default"];
        let patterns = SurfacePatterns {
            ready_regex: Some(regex::Regex::new(agy.ready_regex.as_deref().unwrap()).unwrap()),
            ready_scan_lines: 1,
            busy_regex: Some(regex::Regex::new(agy.busy_regex.as_deref().unwrap()).unwrap()),
        };
        let screen = |last: &str| format!("> count\n────\n>\n────\n{last}\n\n");
        assert_eq!(
            classify(
                &screen("esc to cancel          auto · Gemini Neon · high"),
                &patterns
            ),
            PaneState::Busy
        );
        assert_eq!(
            classify(&screen("press esc to cancel"), &patterns),
            PaneState::Unknown,
            "the words in the middle of the last line are not the generating footer"
        );
    }

    #[test]
    fn claude_rich_launches_in_classic_scroll_mode() {
        // ADR-260919-0146-01#claude-rich-launch item 1: two argv items that turn off
        // a user-level CLAUDE_CODE_NO_FLICKER=1 through Claude's own settings merge.
        let registry = super::super::Registry::builtin();
        let launch = registry
            .resolve_launch("claude", None, None, None)
            .expect("claude resolves with no surface named");
        assert_eq!(launch.surface, "rich");
        assert_eq!(
            launch.args,
            vec![
                "--settings".to_owned(),
                r#"{"env":{"CLAUDE_CODE_NO_FLICKER":"0"}}"#.to_owned(),
                "--permission-mode".to_owned(),
                "plan".to_owned(),
            ]
        );

        // Item 2: `rich` stays the default surface and the pre-surface rendering.
        let claude = &all()["claude"];
        assert_eq!(claude.default_surface.as_deref(), Some("rich"));
        assert_eq!(claude.pre_surface_rendering.as_deref(), Some("rich"));
    }

    #[test]
    fn codex_default_launches_off_the_alternate_screen() {
        // Q187: the codex default surface carries `--no-alt-screen`, so the pane keeps
        // tmux scrollback; surface arguments come before the access-profile arguments.
        let codex = &all()["codex"];
        assert_eq!(
            codex.surfaces["default"].args,
            vec!["--no-alt-screen".to_owned()]
        );
        let launch = super::super::Registry::builtin()
            .resolve_launch("codex", None, None, None)
            .expect("codex resolves with no surface named");
        assert_eq!(launch.surface, "default");
        assert_eq!(
            launch.args,
            vec![
                "--no-alt-screen".to_owned(),
                "--sandbox".to_owned(),
                "read-only".to_owned(),
            ]
        );
    }

    #[test]
    fn in_scope_builtin_surfaces_ship_measured_declarations() {
        let agents = all();

        let expected = [
            ("claude", "rich", true, false, "Escape", "claude 2.1.358"),
            ("claude", "flat", true, false, "Escape", "claude 2.1.358"),
            ("codex", "default", true, true, "C-c", "codex-cli 0.168.0"),
            ("agy", "default", true, false, "Escape", "agy 1.6.3"),
        ];
        for (name, surface_name, bracketed_paste, quit_when_idle, key, version) in expected {
            let surface = &agents[name].surfaces[surface_name];
            assert_eq!(
                surface.bracketed_paste, bracketed_paste,
                "{name}.{surface_name} bracketed-paste declaration"
            );
            assert_eq!(
                surface.quit_when_idle, quit_when_idle,
                "{name}.{surface_name} quit-when-idle declaration"
            );
            assert_eq!(
                surface.validated_version.as_deref(),
                Some(version),
                "{name}.{surface_name} validated-version stamp"
            );
            assert_eq!(
                surface.interrupt_key, key,
                "{name}.{surface_name} interrupt key"
            );
        }

        // cursor is out of scope and keeps ISSUE-260918-0525-02's values: a single
        // unvalidated surface with no busy pattern and no stamp.
        let cursor = &agents["cursor"].surfaces["default"];
        assert!(!cursor.bracketed_paste, "cursor bracketed-paste unchanged");
        assert!(!cursor.quit_when_idle, "cursor quit hazard unchanged");
        assert_eq!(cursor.validated_version, None, "cursor stays unstamped");
        assert!(cursor.busy_regex.is_none(), "cursor keeps no busy_regex");
        assert!(!cursor.patterns_validated());

        // Resume syntax is read from the live binary; cursor keeps
        // ISSUE-260918-0525-02's values (no measured resume declaration).
        for (name, agent) in agents {
            for (surface_name, surface) in &agent.surfaces {
                let expected_resume = matches!(
                    (name.as_str(), surface_name.as_str()),
                    ("claude", "rich")
                        | ("claude", "flat")
                        | ("codex", "default")
                        | ("agy", "default")
                );
                assert_eq!(
                    surface.resume.is_some(),
                    expected_resume,
                    "{name}.{surface_name} resume declaration moved unexpectedly"
                );
            }
        }
    }

    #[test]
    fn measured_floors_seed_exactly_the_measured_surfaces() {
        let agents = all();
        for (name, agent) in agents {
            for (surface_name, surface) in &agent.surfaces {
                let expected = match (name.as_str(), surface_name.as_str()) {
                    ("codex", "default") => (Some(58), Some(9)),
                    ("cursor", "default") => (Some(36), Some(9)),
                    ("agy", "default") => (Some(16), Some(9)),
                    ("claude", "rich") => (Some(26), Some(16)),
                    _ => (None, None),
                };
                assert_eq!(
                    (surface.min_cols, surface.min_rows),
                    expected,
                    "{name}.{surface_name} floor seed"
                );
            }
        }
    }

    #[test]
    fn builtin_resume_declarations_match_their_measured_syntax() {
        let agents = all();
        let uuid = "0123abcd-4567-89ab-cdef-0123456789ab";

        // claude resumes by flag; both renderings share the CLI's UUID shape.
        for surface_name in ["rich", "flat"] {
            let resume = agents["claude"].surfaces[surface_name]
                .resume
                .as_ref()
                .unwrap_or_else(|| panic!("claude.{surface_name} should declare resume"));
            assert_eq!(resume.syntax, "--resume {id}");
            assert!(
                regex::Regex::new(&resume.id_regex).unwrap().is_match(uuid),
                "claude.{surface_name} resume shape must accept a UUID"
            );
            assert!(!regex::Regex::new(&resume.id_regex)
                .unwrap()
                .is_match("nope"));
        }

        // codex resumes by subcommand.
        let codex = agents["codex"].surfaces["default"]
            .resume
            .as_ref()
            .expect("codex.default should declare resume");
        assert_eq!(codex.syntax, "resume {id}");
        assert!(regex::Regex::new(&codex.id_regex).unwrap().is_match(uuid));

        // agy resumes by its conversation flag.
        let agy = agents["agy"].surfaces["default"]
            .resume
            .as_ref()
            .expect("agy.default should declare resume");
        assert_eq!(agy.syntax, "--conversation {id}");
        assert!(regex::Regex::new(&agy.id_regex).unwrap().is_match(uuid));

        // cursor was not measured, so it declares no resume syntax.
        assert!(agents["cursor"].surfaces["default"].resume.is_none());
    }
}
