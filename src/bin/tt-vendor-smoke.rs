//! P8: the manually-run, version-stamped smoke for the vendor surfaces.
//!
//! Behavior that depends on a third-party agent's rendering is validated here,
//! never under `cargo test`. For each in-scope `claude`, `codex`, `agy` and
//! README-documented `dsh` surface this smoke:
//!
//! - compares the live `--version` with the surface's `validated_version` stamp by
//!   exact version-token equality; a difference is reported as an `INFO` line and does
//!   not fail the smoke, but a missing stamp or an unreadable `--version` does;
//! - launches the agent on that surface and checks that a flat surface (including
//!   `codex` `default`, launched with `--no-alt-screen`), and the classic-scroll
//!   `claude` `rich` surface, is not on the alternate screen;
//! - checks the declared `bracketed_paste` against the pane's live
//!   `bracket_paste_flag`;
//! - establishes idleness independently of the declared `ready_regex` (the pane
//!   must hold its native boot chrome and stay unchanged for a fixed window), then
//!   checks each declared `ready_regex`/`busy_regex` matches its state (a surface
//!   with only a `busy_regex`, such as `claude` `rich`, fails when it matches at
//!   idle); the busy
//!   phase samples every frame of the generating turn and fails if `ready_regex`
//!   matches at any point between the first and last busy frame (rather than only
//!   matching at the turn's completion), or if a surface that declares a `ready_regex`
//!   does not classify as idle once the turn has settled;
//! - checks a large (~5 KB) multi-line paste still arrives as one submission:
//!   positive composer evidence (a full-size collapse placeholder, or the end
//!   sentinel in the composer region of an inline-expanding surface) must be
//!   present and no turn may start across a sampled stability window, with
//!   transcript growth and busy frames as independent turn evidence;
//! - confirms a positive stable idle, then sends the declared `interrupt_key` two
//!   times, the second time immediately after the first, and checks whether the agent
//!   quits after either press, comparing the result with `quit_when_idle`; the later
//!   checks run in a new pane, so no menu from the second press is open;
//! - for the `claude` `rich` surface, measures the declared resume syntax: a session
//!   started with a known identifier and one finished turn is relaunched through the
//!   declared syntax and must show that turn's reply again.
//!
//! It exits non-zero on any failed check. The declarations are read from the shipped
//! built-in registry (claude, codex, agy) and from the `agents.toml` block the README
//! documents for `dsh`, so the smoke validates exactly what ships. Run it with:
//!
//! ```sh
//! cargo run --features vendor-smoke --bin tt-vendor-smoke
//! ```
//!
//! Pass `<agent>.<surface>` arguments (e.g. `claude.rich`) to check only those
//! surfaces. The agents start in the current directory, so run the smoke in a folder
//! they trust: a trust question on screen stops the check.

use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use regex::Regex;
use tmux_tools_core::agents::{Registry, Surface};
use tmux_tools_core::idle::{
    bottom_non_blank_lines, classify, PaneState, SurfacePatterns, DEFAULT_READY_SCAN_LINES,
};

/// How long a pane's capture must stay unchanged before it counts as idle. Used to
/// establish idleness independently of any declared `ready_regex`.
const IDLE_STABLE: Duration = Duration::from_secs(3);
/// How long the composer must stay unchanged after a paste before the paste check
/// concludes no turn started.
const PASTE_STABLE: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_millis(250);

/// How a surface renders a large paste, and therefore what counts as positive evidence
/// that the *whole* payload reached the composer as one unit.
#[derive(Clone, Copy, Eq, PartialEq)]
enum PasteEvidence {
    /// The agent collapses the paste to a placeholder reporting how many lines it
    /// holds, e.g. claude's `[Pasted text #1 +100 lines]`.
    Lines,
    /// The agent collapses the paste to a placeholder reporting its character count,
    /// e.g. codex's `[Pasted Content 5013 chars]`.
    Chars,
    /// The agent expands the paste inline, so the payload's end sentinel must appear in
    /// the composer region, e.g. `dsh --profile dshline`.
    InlineSentinel,
}

/// Every `claude`, `codex`, `agy` and README-documented `dsh` surface this smoke validates.
/// `never_alternate` marks a rendering that must not be on the alternate screen: every
/// flat surface (including `codex` `default`, which launches with `--no-alt-screen`),
/// and `claude` `rich`, which runs in classic scroll mode
/// (ADR-260919-0146-01#claude-rich-launch). `measure_resume` marks a surface whose
/// declared resume syntax is measured live. `draft_hides_ready` marks a surface whose
/// footer drops the ready marker while the composer holds unsent text, so after the paste
/// check the pane is `Unknown`, not `Idle`. `boot_evidence` is the surface's native startup
/// chrome: the smoke waits for it and then for a content-stable window, so idleness is
/// never inferred from the declared `ready_regex`. `paste_evidence` is how that surface
/// renders a collapsed or inline large paste. `note` is printed when the surface
/// declares no patterns.
struct InScope {
    agent: &'static str,
    surface: &'static str,
    never_alternate: bool,
    measure_resume: bool,
    draft_hides_ready: bool,
    boot_evidence: &'static str,
    paste_evidence: PasteEvidence,
    note: Option<&'static str>,
}

const IN_SCOPE: &[InScope] = &[
    InScope {
        agent: "claude",
        surface: "rich",
        never_alternate: true,
        measure_resume: true,
        draft_hides_ready: false,
        boot_evidence: r"Claude Code v",
        paste_evidence: PasteEvidence::Lines,
        note: None,
    },
    InScope {
        agent: "claude",
        surface: "flat",
        never_alternate: true,
        measure_resume: false,
        draft_hides_ready: false,
        boot_evidence: r"Claude Code v",
        paste_evidence: PasteEvidence::Lines,
        note: Some(
            "claude --ax-screen-reader has no native ready/busy chrome; the status-line patterns are opt-in via examples/claude-statusline, so this surface stays unpromoted",
        ),
    },
    InScope {
        agent: "codex",
        surface: "default",
        never_alternate: true,
        measure_resume: false,
        draft_hides_ready: false,
        boot_evidence: r"OpenAI Codex",
        paste_evidence: PasteEvidence::Chars,
        note: None,
    },
    InScope {
        agent: "agy",
        surface: "default",
        never_alternate: true,
        measure_resume: false,
        draft_hides_ready: true,
        boot_evidence: r"Antigravity CLI",
        paste_evidence: PasteEvidence::Lines,
        note: None,
    },
    InScope {
        agent: "dsh",
        surface: "rich",
        never_alternate: false,
        measure_resume: false,
        draft_hides_ready: false,
        boot_evidence: r"DeepSeek Harness",
        paste_evidence: PasteEvidence::Lines,
        note: Some("dsh --profile tui declares no readiness patterns"),
    },
    InScope {
        agent: "dsh",
        surface: "flat",
        never_alternate: true,
        measure_resume: false,
        draft_hides_ready: false,
        boot_evidence: r"dshline",
        paste_evidence: PasteEvidence::InlineSentinel,
        note: None,
    },
];

fn main() -> std::process::ExitCode {
    match run() {
        Ok(true) => {
            println!("\nRESULT: PASS");
            std::process::ExitCode::SUCCESS
        }
        Ok(false) => {
            println!("\nRESULT: FAIL");
            std::process::ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("smoke error: {error:#}");
            println!("\nRESULT: FAIL");
            std::process::ExitCode::FAILURE
        }
    }
}

/// Kills the smoke's private tmux server however the run ends.
struct Server {
    socket: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = Command::new("tmux")
            .args(["-L", &self.socket, "kill-server"])
            .output();
    }
}

fn run() -> Result<bool> {
    if Command::new("tmux").arg("-V").output().is_err() {
        bail!("tmux is required");
    }

    let registry = load_registry()?;
    let server = Server {
        socket: format!("tt-vendor-smoke-{}", std::process::id()),
    };
    let _ = tmux(&server, &["kill-server"]);

    // Optional `<agent>.<surface>` arguments limit the run to those surfaces.
    let only: Vec<String> = std::env::args().skip(1).collect();
    for name in &only {
        if !IN_SCOPE
            .iter()
            .any(|scope| format!("{}.{}", scope.agent, scope.surface) == *name)
        {
            bail!("{name} is not an in-scope surface (expected <agent>.<surface>)");
        }
    }
    let selected: Vec<&InScope> = IN_SCOPE
        .iter()
        .filter(|scope| {
            only.is_empty() || only.contains(&format!("{}.{}", scope.agent, scope.surface))
        })
        .collect();

    let mut failures: Vec<String> = Vec::new();

    for scope in selected.iter().copied() {
        println!("\n=== {}.{} ===", scope.agent, scope.surface);
        match check_surface(&server, &registry, scope) {
            Ok(mut surface_failures) => failures.append(&mut surface_failures),
            Err(error) => {
                let message = format!(
                    "{}.{}: could not be checked: {error:#}",
                    scope.agent, scope.surface
                );
                println!("    FAIL {message}");
                failures.push(message);
            }
        }
    }

    println!("\n--- summary ---");
    if failures.is_empty() {
        println!("all {} surfaces validated", selected.len());
        Ok(true)
    } else {
        for failure in &failures {
            println!("FAIL {failure}");
        }
        println!("{} check(s) failed", failures.len());
        Ok(false)
    }
}

/// Load the built-in registry plus the `dsh` surfaces the README documents, extracted
/// verbatim so the smoke validates exactly the shipped declaration.
fn load_registry() -> Result<Registry> {
    let readme_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("README.md");
    let readme = std::fs::read_to_string(&readme_path)
        .with_context(|| format!("failed to read {}", readme_path.display()))?;
    let dsh_toml = extract_dsh_block(&readme)?;

    let config_path =
        std::env::temp_dir().join(format!("tt-vendor-smoke-dsh-{}.toml", std::process::id()));
    std::fs::write(&config_path, dsh_toml)
        .with_context(|| format!("failed to write {}", config_path.display()))?;
    let (registry, warnings) = Registry::load_with_user_path(Some(&config_path))?;
    let _ = std::fs::remove_file(&config_path);

    if !warnings.is_empty() {
        bail!("the README dsh declaration loaded with warnings: {warnings:?}");
    }

    Ok(registry)
}

/// The `toml` fence under the README's `#### \`dsh\` surfaces` heading.
fn extract_dsh_block(readme: &str) -> Result<String> {
    let heading = readme
        .find("#### `dsh` surfaces")
        .ok_or_else(|| anyhow!("README does not document the dsh surfaces"))?;
    let after_heading = &readme[heading..];
    let fence_open = after_heading
        .find("```toml")
        .ok_or_else(|| anyhow!("the dsh section has no ```toml block"))?
        + "```toml".len();
    let body = &after_heading[fence_open..];
    let fence_close = body
        .find("```")
        .ok_or_else(|| anyhow!("the dsh toml block is not closed"))?;
    Ok(body[..fence_close].to_owned())
}

fn check_surface(server: &Server, registry: &Registry, scope: &InScope) -> Result<Vec<String>> {
    let mut failures = Vec::new();
    let agent = registry
        .get(scope.agent)
        .ok_or_else(|| anyhow!("agent {} is not in the registry", scope.agent))?;
    let surface = agent
        .surfaces
        .get(scope.surface)
        .ok_or_else(|| anyhow!("surface {} has no surface {}", scope.agent, scope.surface))?;

    check_version(&agent.binary, surface, &mut failures);

    let session = format!("smoke-{}-{}", scope.agent, scope.surface);

    // --- launch and independent idle ----------------------------------------
    let cmd = shell_command(&launch_argv(agent, surface));
    tmux_new_session(server, &session, &cmd)?;
    let patterns = compile_patterns(scope.agent, scope.surface, surface)?;
    let boot = Regex::new(scope.boot_evidence)
        .with_context(|| format!("smoke boot evidence for {}.{}", scope.agent, scope.surface))?;

    let Some(idle_capture) = wait_for_stable_idle(server, &session, &boot)? else {
        failures.push(format!(
            "{}.{}: never reached a content-stable idle window (boot evidence {:?})",
            scope.agent, scope.surface, scope.boot_evidence
        ));
        kill_session(server, &session);
        return Ok(failures);
    };

    // --- live rendering checks ----------------------------------------------
    let alternate_on = display(server, &session, "#{alternate_on}")?;
    if scope.never_alternate {
        if alternate_on.trim() == "0" {
            pass("pane is not on the alternate screen (alternate_on=0)");
        } else {
            failures.push(format!(
                "{}.{}: pane is on the alternate screen (alternate_on={:?}), expected 0",
                scope.agent,
                scope.surface,
                alternate_on.trim()
            ));
        }
    } else {
        println!("    INFO alternate_on={alternate_on} (full-screen rich surface: no requirement)");
    }

    let bracket_paste_flag = display(server, &session, "#{bracket_paste_flag}")?;
    let live_bracketed_paste = bracket_paste_flag.trim() == "1";
    if live_bracketed_paste == surface.bracketed_paste {
        pass(&format!(
            "bracketed_paste={} matches live flag={}",
            surface.bracketed_paste, live_bracketed_paste
        ));
    } else {
        failures.push(format!(
            "{}.{}: declared bracketed_paste={} but live bracket_paste_flag={}",
            scope.agent, scope.surface, surface.bracketed_paste, live_bracketed_paste
        ));
    }

    // --- declared patterns against their states ------------------------------
    if let Some(patterns) = &patterns {
        let state = classify(&idle_capture, patterns);
        if patterns.ready_regex.is_none() {
            // A busy-only surface (e.g. `claude` `rich`, ADR-260919-0146-01
            // #claude-rich-launch item 4): the busy pattern must not match at idle.
            if state == PaneState::Unknown {
                pass("busy_regex does not match the independently-established idle capture");
            } else {
                failures.push(format!(
                    "{}.{}: declared busy_regex matches the stable idle capture (classified {state:?})",
                    scope.agent, scope.surface
                ));
            }
        } else if state == PaneState::Idle {
            pass("ready_regex matches the independently-established idle capture (and busy_regex does not)");
        } else {
            failures.push(format!(
                "{}.{}: declared idle patterns classify the stable idle capture as {state:?}",
                scope.agent, scope.surface
            ));
        }

        if patterns.busy_regex.is_some() {
            check_busy(server, &session, scope, patterns, &mut failures)?;
        }
    } else if let Some(note) = scope.note {
        println!("    INFO no declared ready_regex/busy_regex (noted, not failed): {note}");
    } else {
        println!("    INFO no declared ready_regex/busy_regex (noted, not failed)");
    }

    // --- quit-when-idle ------------------------------------------------------
    check_quit(server, &session, scope, surface, &boot, &mut failures)?;

    // --- large paste as one submission --------------------------------------
    // The quit check ended its pane; launch a new one for the paste check.
    let paste_session = format!("{session}-paste");
    tmux_new_session(server, &paste_session, &cmd)?;
    match wait_for_stable_idle(server, &paste_session, &boot) {
        Ok(Some(_)) => {
            check_large_paste(server, &paste_session, scope, &patterns, &mut failures)?;
        }
        Ok(None) => failures.push(format!(
            "{}.{}: paste-check pane never reached a content-stable idle window",
            scope.agent, scope.surface
        )),
        Err(error) => failures.push(format!(
            "{}.{}: paste check could not confirm idle: {error:#}",
            scope.agent, scope.surface
        )),
    }

    kill_session(server, &paste_session);

    // --- resume --------------------------------------------------------------
    if scope.measure_resume {
        check_resume(server, registry, scope, &boot, &mut failures)?;
    }
    Ok(failures)
}

/// Send the declared `interrupt_key` to the idle agent two times, the second time
/// immediately after the first, and compare whether the agent quits after either press
/// with the declared `quit_when_idle`. The keys go out only after a positive,
/// independently established idle window; a timeout there is a failure, not a pass.
///
/// The check ends the session: a second press can leave a menu open (claude's Rewind),
/// so a later check must start a new pane to get the agent's normal input box.
fn check_quit(
    server: &Server,
    session: &str,
    scope: &InScope,
    surface: &Surface,
    boot: &Regex,
    failures: &mut Vec<String>,
) -> Result<()> {
    match wait_for_stable_idle(server, session, boot) {
        Ok(Some(_)) => {
            let press = ["send-keys", "-t", session, &surface.interrupt_key];
            tmux_ok(server, &press)?;
            let second = tmux_ok(server, &press);
            sleep(Duration::from_secs(3));
            let quit_observed = !session_alive(server, session);
            // The second press can fail only because the first one already quit the agent.
            if !quit_observed {
                second?;
            }
            if quit_observed == surface.quit_when_idle {
                pass(&format!(
                    "interrupt_key {} pressed twice quits idle={} matches quit_when_idle",
                    surface.interrupt_key, quit_observed
                ));
            } else {
                failures.push(format!(
                    "{}.{}: declared quit_when_idle={} but pressing {} twice while idle quit={}",
                    scope.agent,
                    scope.surface,
                    surface.quit_when_idle,
                    surface.interrupt_key,
                    quit_observed
                ));
            }
        }
        Ok(None) => failures.push(format!(
            "{}.{}: could not confirm idle before the quit check",
            scope.agent, scope.surface
        )),
        Err(error) => failures.push(format!(
            "{}.{}: quit check could not confirm idle: {error:#}",
            scope.agent, scope.surface
        )),
    }
    kill_session(server, session);
    Ok(())
}

/// Measure the declared resume syntax live: start the surface with a known session
/// identifier (`--session-id`), finish one turn whose reply is a run-unique token, end
/// the pane, then relaunch through [`Registry::resolve_launch`] with that identifier.
/// The resumed pane must reach a stable idle and show the token again.
fn check_resume(
    server: &Server,
    registry: &Registry,
    scope: &InScope,
    boot: &Regex,
    failures: &mut Vec<String>,
) -> Result<()> {
    let label = format!("{}.{}", scope.agent, scope.surface);
    let id = session_uuid();
    let started = registry.resolve_launch(scope.agent, None, Some(scope.surface), None)?;
    let mut first_argv = vec![started.binary.clone()];
    first_argv.extend(started.args);
    first_argv.extend(["--session-id".to_owned(), id.clone()]);

    let first = format!("smoke-{}-{}-resume-a", scope.agent, scope.surface);
    tmux_new_session(server, &first, &shell_command(&first_argv))?;
    if wait_for_stable_idle(server, &first, boot)?.is_none() {
        failures.push(format!(
            "{label}: resume: the first pane never reached a stable idle"
        ));
        kill_session(server, &first);
        return Ok(());
    }
    // The prompt carries the addends, never their sum, so only the reply prints it.
    let seed = u64::from(std::process::id());
    let token = (seed + 271_828).to_string();
    tmux_ok(
        server,
        &[
            "send-keys",
            "-l",
            "-t",
            &first,
            &format!("Reply with only the decimal sum of {seed} and 271828, digits only"),
        ],
    )?;
    sleep(Duration::from_millis(500));
    tmux_ok(server, &["send-keys", "-t", &first, "Enter"])?;
    let replied = wait_for_text(server, &first, &token, Duration::from_secs(120))?;
    let settled = replied && wait_for_stable_idle(server, &first, boot)?.is_some();
    kill_session(server, &first);
    if !settled {
        failures.push(format!(
            "{label}: resume: the first turn never printed its token {token} and settled"
        ));
        return Ok(());
    }

    let resumed = match registry.resolve_launch(scope.agent, None, Some(scope.surface), Some(&id)) {
        Ok(resumed) => resumed,
        Err(error) => {
            failures.push(format!("{label}: resume: {error:#}"));
            return Ok(());
        }
    };
    let mut resume_argv = vec![resumed.binary.clone()];
    resume_argv.extend(resumed.args);
    let second = format!("smoke-{}-{}-resume-b", scope.agent, scope.surface);
    tmux_new_session(server, &second, &shell_command(&resume_argv))?;
    let shown = wait_for_text(server, &second, &token, Duration::from_secs(60))?;
    let idle = shown && wait_for_stable_idle(server, &second, boot)?.is_some();
    kill_session(server, &second);
    if idle {
        pass(&format!(
            "resume: {:?} relaunched session {id} and showed its earlier reply",
            resume_argv[1..].join(" ")
        ));
    } else {
        failures.push(format!(
            "{label}: resume: relaunching with {:?} did not show the earlier reply {token}",
            resume_argv[1..].join(" ")
        ));
    }
    Ok(())
}

/// A fresh random-version UUID for `--session-id`, from the clock and the pid.
fn session_uuid() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or_default();
    let pid = u64::from(std::process::id());
    let high = pid.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (nanos as u64).rotate_left(29);
    let mixed = (u128::from(high) << 64) | (nanos & u128::from(u64::MAX));
    format!(
        "{:08x}-{:04x}-4{:03x}-8{:03x}-{:012x}",
        (mixed >> 96) as u32,
        (mixed >> 80) as u16,
        (mixed >> 64) as u16 & 0x0fff,
        (mixed >> 48) as u16 & 0x0fff,
        mixed as u64 & 0xffff_ffff_ffff
    )
}

/// Poll the pane's whole capture until it contains `text`; `false` on timeout.
fn wait_for_text(server: &Server, session: &str, text: &str, timeout: Duration) -> Result<bool> {
    let deadline = Instant::now() + timeout;
    loop {
        if capture_pane(server, session)?.contains(text) {
            return Ok(true);
        }
        if Instant::now() >= deadline {
            return Ok(false);
        }
        sleep(POLL);
    }
}

/// Compare the agent's `--version` with the surface's stamp. A version difference is
/// reported and is not a failure; a missing stamp, or a version that cannot be read, is.
fn check_version(binary: &str, surface: &Surface, failures: &mut Vec<String>) {
    let live = Command::new(binary).arg("--version").output();
    let live_text = match live {
        Ok(output) if output.status.success() => String::from_utf8_lossy(&output.stdout)
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .to_owned(),
        Ok(output) => {
            failures.push(format!(
                "{binary}: --version failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
            return;
        }
        Err(error) => {
            failures.push(format!("{binary}: could not run --version: {error}"));
            return;
        }
    };

    let Some(declared) = surface.validated_version.as_deref() else {
        failures.push(format!(
            "{binary}: surface has no validated_version stamp (live version {live_text:?})"
        ));
        return;
    };

    if versions_match(declared, &live_text) {
        pass(&format!(
            "validated_version {declared:?} matches live {live_text:?}"
        ));
    } else if version_token(declared).is_some() && version_token(&live_text).is_some() {
        // P8: a new agent version alone requires no new stamp.
        println!(
            "    INFO validated_version {declared:?} differs from live {live_text:?} \
             (reported, not failed)"
        );
    } else {
        failures.push(format!(
            "{binary}: cannot compare validated_version {declared:?} with live {live_text:?}: \
             no version number in one of them"
        ));
    }
}

/// The version token of `text`, e.g. `2.1.278 (Claude Code)` -> `2.1.278` and
/// `dsh 0.1.5-rc.1` -> `0.1.5-rc.1`.
fn version_token(text: &str) -> Option<String> {
    let regex = Regex::new(r"[0-9]+\.[0-9]+(?:\.[0-9]+)?(?:-[0-9A-Za-z.]+)?").ok()?;
    regex.find(text).map(|found| found.as_str().to_owned())
}

/// Whether the stamp's version token equals the live `--version` output's token
/// exactly. Substring matching is deliberately avoided: live `2.1.27` must not match
/// a stamp of `claude 2.1.278`, and live `0.1.5` must not match `dsh 0.1.5-rc.1`.
fn versions_match(declared: &str, live: &str) -> bool {
    match (version_token(declared), version_token(live)) {
        (Some(declared), Some(live)) => declared == live,
        _ => false,
    }
}

/// Poll until the capture matches the surface's native `boot_evidence` and has then
/// stayed byte-identical for `IDLE_STABLE`. This establishes idleness without
/// consulting the declared `ready_regex`, so the later pattern checks are not
/// circular. `Ok(None)` on timeout.
fn wait_for_stable_idle(server: &Server, session: &str, boot: &Regex) -> Result<Option<String>> {
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut last: Option<String> = None;
    let mut since = Instant::now();

    loop {
        let capture = capture_pane(server, session)?;
        if last.as_deref() != Some(capture.as_str()) {
            last = Some(capture.clone());
            since = Instant::now();
        }
        if boot.is_match(&capture) && since.elapsed() >= IDLE_STABLE {
            return Ok(Some(capture));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        sleep(POLL);
    }
}

/// Submit a generating prompt and sample every frame until the turn returns to a
/// stable idle. Fails if `busy_regex` never matches, if `ready_regex` matches any
/// frame where `busy_regex` also matches (a premature-ready frame), if the turn
/// never settles, or if a surface that declares a `ready_regex` settles on a capture
/// that does not classify as `Idle`.
fn check_busy(
    server: &Server,
    session: &str,
    scope: &InScope,
    patterns: &SurfacePatterns,
    failures: &mut Vec<String>,
) -> Result<()> {
    // Submit a prompt that keeps the agent generating long enough to observe the
    // busy pattern. Codex needs a beat between the literal text and Enter.
    tmux_ok(
        server,
        &[
            "send-keys",
            "-l",
            "-t",
            session,
            "Count slowly from 1 to 40, one number per line.",
        ],
    )?;
    sleep(Duration::from_millis(500));
    let _ = tmux_ok(server, &["send-keys", "-t", session, "Enter"]);

    let deadline = Instant::now() + Duration::from_secs(90);
    // Every sampled frame from submission to the independently-established turn end,
    // as `(busy, ready)`. The turn end is byte-stability (`IDLE_STABLE`), never a
    // `ready_regex` match, so a premature ready frame cannot end the loop.
    let mut frames: Vec<(bool, bool)> = Vec::new();
    let mut last: Option<String> = None;
    let mut since = Instant::now();
    let mut completed = false;

    loop {
        let capture = capture_pane(server, session)?;
        let busy = patterns
            .busy_regex
            .as_ref()
            .is_some_and(|regex| regex.is_match(&capture));
        let ready = patterns
            .ready_regex
            .as_ref()
            .is_some_and(|regex| ready_matches(&capture, regex, patterns.ready_scan_lines));
        frames.push((busy, ready));

        if last.as_deref() != Some(capture.as_str()) {
            last = Some(capture.clone());
            since = Instant::now();
        }
        // The turn ends when the pane has held still for the window and is not busy.
        // A byte-stable busy pane (e.g. a static permission footer) never completes.
        if since.elapsed() >= IDLE_STABLE && !busy {
            completed = true;
            break;
        }

        if Instant::now() >= deadline {
            break;
        }
        sleep(POLL);
    }

    let settled = if completed { last.as_deref() } else { None };

    match turn_problem(&frames, settled, patterns) {
        Some(detail) => failures.push(format!("{}.{}: {detail}", scope.agent, scope.surface)),
        None if patterns.ready_regex.is_none() => pass(
            "busy_regex matched generating frames and not the settled frame after the turn",
        ),
        None => pass(
            "busy_regex matched generating frames; ready_regex first matched only after the last busy frame",
        ),
    }

    Ok(())
}

/// What is wrong with a sampled turn, or `None` when it passes. `settled` is the
/// byte-stable, non-busy capture that ended the turn, or `None` when the turn never
/// ended. The turn end is found without `ready_regex`, so a surface that declares one
/// must also classify that capture as `Idle`; a busy-only surface has no such state.
fn turn_problem(
    frames: &[(bool, bool)],
    settled: Option<&str>,
    patterns: &SurfacePatterns,
) -> Option<String> {
    if !frames.iter().any(|(busy, _)| *busy) {
        return Some("declared busy_regex never matched a generating frame within 90s".to_owned());
    }
    let Some(settled) = settled else {
        return Some(
            "the generating turn never returned to a byte-stable, non-busy state".to_owned(),
        );
    };
    if ready_matched_during_generation(frames) {
        return Some(
            "ready_regex matched between the first and last busy frame — that frame would complete wait-idle mid-turn"
                .to_owned(),
        );
    }
    let state = classify(settled, patterns);
    if patterns.ready_regex.is_some() && state != PaneState::Idle {
        return Some(format!(
            "declared patterns classify the settled capture after the turn as {state:?}, expected Idle — ready_regex did not match when the turn ended"
        ));
    }
    None
}

/// Whether `ready_regex` matched during the generating window — from the first busy
/// frame through the last. A match there lets `wait-idle` complete mid-turn, so it
/// fails; a match before the first busy frame is the pane's pre-turn idle chrome, and
/// one after the last busy frame is the turn's actual completion. Frames are
/// `(busy, ready)` in sample order.
fn ready_matched_during_generation(frames: &[(bool, bool)]) -> bool {
    let first_busy = frames.iter().position(|(busy, _)| *busy);
    let last_busy = frames.iter().rposition(|(busy, _)| *busy);
    match (first_busy, last_busy) {
        // A frame where both match is inside this window too, and classify() would call
        // it Unknown rather than Idle — still a premature match, still a failure.
        (Some(first), Some(last)) => frames[first..=last].iter().any(|(_, ready)| *ready),
        _ => false,
    }
}

/// How many bottom non-blank lines make up the composer region. Paste evidence is only
/// accepted there: a fragmented paste echoes submitted lines into the transcript above
/// the composer, where they must not count.
const COMPOSER_SCAN_LINES: usize = 8;

/// The payload's terminal marker. An inline-expanding surface renders it in the
/// composer; a collapsed placeholder stands in for it.
const PASTE_SENTINEL: &str = "END-MARKER-9Z";

/// Whether the composer region proves the whole large payload arrived as one unit.
/// Exactly one collapse placeholder covering ~the whole payload, or the end sentinel on
/// an inline-expanding surface, is required; anything else (no evidence, several
/// fragments, a too-small placeholder) is a failure.
fn composer_paste_evidence(
    composer: &str,
    kind: PasteEvidence,
    payload_lines: usize,
    payload_bytes: usize,
) -> std::result::Result<(), String> {
    match kind {
        PasteEvidence::Lines => {
            let placeholder = Regex::new(r"\[(?:Pasted text|paste) #\d+ \+(\d+) lines\]").unwrap();
            let counts = placeholder_counts(&placeholder, composer);
            match counts.as_slice() {
                [count] if *count + 2 >= payload_lines => Ok(()),
                _ => Err(format!(
                    "the composer region holds {counts:?} collapsed line-count placeholder(s), not one covering the whole {payload_lines}-line payload"
                )),
            }
        }
        PasteEvidence::Chars => {
            let placeholder = Regex::new(r"\[Pasted Content (\d+) chars\]").unwrap();
            let counts = placeholder_counts(&placeholder, composer);
            match counts.as_slice() {
                [count] if *count + 16 >= payload_bytes => Ok(()),
                _ => Err(format!(
                    "the composer region holds {counts:?} collapsed char-count placeholder(s), not one covering the whole {payload_bytes}-byte payload"
                )),
            }
        }
        PasteEvidence::InlineSentinel => {
            if composer.contains(PASTE_SENTINEL) {
                Ok(())
            } else {
                Err("the payload's end sentinel is not in the composer region".to_owned())
            }
        }
    }
}

fn placeholder_counts(regex: &Regex, composer: &str) -> Vec<usize> {
    regex
        .captures_iter(composer)
        .filter_map(|captures| captures.get(1))
        .filter_map(|matched| matched.as_str().parse().ok())
        .collect()
}

/// Paste a genuinely large multi-line payload and require positive evidence that the
/// whole thing reached the composer as one unit, with no turn started. A collapsed
/// placeholder reporting the full size, or the payload's end sentinel inside the
/// composer region on an inline-expanding surface, is that evidence. A missing
/// placeholder, a too-small one, an observed busy frame, transcript growth, or an
/// unsettled pane is a failure.
fn check_large_paste(
    server: &Server,
    session: &str,
    scope: &InScope,
    patterns: &Option<SurfacePatterns>,
    failures: &mut Vec<String>,
) -> Result<()> {
    // ~5 KB / 101 lines: large enough to exercise P8's large-paste guarantee.
    let mut lines: Vec<String> = (1..=100)
        .map(|index| format!("line-{index:03}-{}", "x".repeat(40)))
        .collect();
    lines.push(PASTE_SENTINEL.to_owned());
    let payload = lines.join("\n");
    let payload_lines = lines.len();
    let payload_bytes = payload.len();

    let payload_path = std::env::temp_dir().join(format!(
        "tt-vendor-smoke-paste-{}-{}-{}.txt",
        std::process::id(),
        scope.agent,
        scope.surface
    ));
    {
        let mut file = std::fs::File::create(&payload_path)
            .with_context(|| format!("failed to create {}", payload_path.display()))?;
        file.write_all(payload.as_bytes())?;
    }

    let history_before = history_size(server, session)?;
    tmux_ok(
        server,
        &[
            "load-buffer",
            "-b",
            "tt-vendor-smoke",
            payload_path.to_str().unwrap(),
        ],
    )?;
    tmux_ok(
        server,
        &[
            "paste-buffer",
            "-p",
            "-d",
            "-b",
            "tt-vendor-smoke",
            "-t",
            session,
        ],
    )?;

    // Sample a stability window: the composer update settles, and nothing else may
    // change. A turn would keep the pane animating and/or classify it Busy.
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut last: Option<String> = None;
    let mut since = Instant::now();
    let mut busy_seen = false;
    let mut settled = false;

    loop {
        let capture = capture_pane(server, session)?;
        if last.as_deref() != Some(capture.as_str()) {
            last = Some(capture.clone());
            since = Instant::now();
        }
        if let Some(patterns) = patterns {
            if patterns
                .busy_regex
                .as_ref()
                .is_some_and(|regex| regex.is_match(&capture))
            {
                busy_seen = true;
            }
        }

        if busy_seen {
            break;
        }
        if since.elapsed() >= PASTE_STABLE {
            settled = true;
            break;
        }
        if Instant::now() >= deadline {
            break;
        }
        sleep(POLL);
    }

    let history_after = history_size(server, session)?;
    let _ = std::fs::remove_file(&payload_path);

    let final_capture = last.unwrap_or_default();
    // The composer region only — never the whole scrollback.
    let composer = bottom_non_blank_lines(&final_capture, COMPOSER_SCAN_LINES).join("\n");

    let mut check_failures = Vec::new();

    // Positive evidence that the whole payload is one composer unit.
    if let Err(detail) = composer_paste_evidence(
        &composer,
        scope.paste_evidence,
        payload_lines,
        payload_bytes,
    ) {
        check_failures.push(detail);
    }

    // Independent turn evidence, alongside the collapse/inline evidence above.
    if busy_seen {
        check_failures.push("a busy frame was observed (a turn started)".to_owned());
    }
    if history_after > history_before {
        check_failures.push(format!(
            "the transcript grew during the paste (history_size {history_before} -> {history_after})"
        ));
    }
    if !settled {
        check_failures.push("the pane never settled after the paste".to_owned());
    }
    if let Some(patterns) = patterns {
        let state = classify(&final_capture, patterns);
        // A busy-only surface, or one whose ready marker an unsent draft hides, classifies
        // this pane as `Unknown`; it must not be busy.
        if patterns.ready_regex.is_none() || scope.draft_hides_ready {
            if state == PaneState::Busy {
                check_failures.push("the pane classifies as busy after the paste".to_owned());
            }
        } else if state != PaneState::Idle {
            check_failures.push("the pane does not classify as idle after the paste".to_owned());
        }
    }

    if check_failures.is_empty() {
        pass("large paste arrived as one submission (whole payload in the composer, no turn started)");
    } else {
        for failure in check_failures {
            failures.push(format!("{}.{}: {failure}", scope.agent, scope.surface));
        }
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// tmux plumbing (a private server, so the maintainer's panes are untouched)
// ---------------------------------------------------------------------------

fn tmux(server: &Server, args: &[&str]) -> std::process::Output {
    let mut command = Command::new("tmux");
    // The private server's panes must not inherit a calling Claude session's variables
    // (`CLAUDECODE`, `CLAUDE_*`): a Claude started under them saves no transcript, so
    // the resume measurement would have nothing to resume.
    for (key, _) in std::env::vars_os() {
        if key
            .to_str()
            .is_some_and(|key| key == "CLAUDECODE" || key.starts_with("CLAUDE_"))
        {
            command.env_remove(key);
        }
    }
    command
        .arg("-L")
        .arg(&server.socket)
        .args(args)
        .output()
        .expect("failed to spawn tmux")
}

fn tmux_ok(server: &Server, args: &[&str]) -> Result<String> {
    let output = tmux(server, args);
    if !output.status.success() {
        bail!(
            "tmux {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn tmux_new_session(server: &Server, session: &str, cmd: &str) -> Result<()> {
    tmux_ok(
        server,
        &[
            "new-session",
            "-d",
            "-s",
            session,
            "-x",
            "220",
            "-y",
            "50",
            cmd,
        ],
    )?;
    Ok(())
}

fn kill_session(server: &Server, session: &str) {
    let _ = tmux(server, &["kill-session", "-t", session]);
}

fn session_alive(server: &Server, session: &str) -> bool {
    tmux(server, &["has-session", "-t", session])
        .status
        .success()
}

fn capture_pane(server: &Server, session: &str) -> Result<String> {
    tmux_ok(server, &["capture-pane", "-t", session, "-p", "-S", "-"])
}

fn display(server: &Server, session: &str, format: &str) -> Result<String> {
    tmux_ok(server, &["display-message", "-p", "-t", session, format])
}

/// The pane's scrollback length, used as independent transcript-growth evidence.
fn history_size(server: &Server, session: &str) -> Result<usize> {
    let raw = display(server, session, "#{history_size}")?;
    raw.trim()
        .parse()
        .with_context(|| format!("tmux reported a non-numeric history_size: {raw:?}"))
}

fn compile_patterns(agent: &str, surface: &str, spec: &Surface) -> Result<Option<SurfacePatterns>> {
    let ready = match &spec.ready_regex {
        Some(pattern) => Some(
            Regex::new(pattern)
                .with_context(|| format!("invalid ready_regex for {agent}.{surface}"))?,
        ),
        None => None,
    };
    let busy = match &spec.busy_regex {
        Some(pattern) => Some(
            Regex::new(pattern)
                .with_context(|| format!("invalid busy_regex for {agent}.{surface}"))?,
        ),
        None => None,
    };
    if ready.is_none() && busy.is_none() {
        return Ok(None);
    }
    Ok(Some(SurfacePatterns {
        ready_regex: ready,
        ready_scan_lines: spec.ready_lines.unwrap_or(DEFAULT_READY_SCAN_LINES),
        busy_regex: busy,
    }))
}

/// Whether `ready_regex` matches any of the bottom `ready_scan_lines` non-blank lines.
fn ready_matches(capture: &str, ready: &Regex, ready_scan_lines: usize) -> bool {
    bottom_non_blank_lines(capture, ready_scan_lines)
        .iter()
        .any(|line| ready.is_match(line))
}

fn launch_argv(agent: &tmux_tools_core::agents::AgentSpec, surface: &Surface) -> Vec<String> {
    let mut argv = vec![agent.binary.clone()];
    argv.extend(surface.args.iter().cloned());
    if let Some(profile) = agent.access_profiles.get("default") {
        argv.extend(profile.args.iter().cloned());
    }
    argv
}

fn shell_command(argv: &[String]) -> String {
    argv.iter()
        .map(|arg| shell_quote(arg))
        .collect::<Vec<_>>()
        .join(" ")
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

fn pass(message: &str) {
    println!("    PASS {message}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_token_extracts_the_version_from_stamps_and_live_output() {
        assert_eq!(
            version_token("2.1.278 (Claude Code)").as_deref(),
            Some("2.1.278")
        );
        assert_eq!(version_token("claude 2.1.278").as_deref(), Some("2.1.278"));
        assert_eq!(
            version_token("codex-cli 0.155.1").as_deref(),
            Some("0.155.1")
        );
        assert_eq!(version_token("0.1.5-rc.1").as_deref(), Some("0.1.5-rc.1"));
        assert_eq!(version_token("no version here"), None);
    }

    #[test]
    fn versions_match_requires_exact_tokens() {
        // Matching pairs, including the agent-name prefix on the stamp.
        assert!(versions_match("claude 2.1.278", "2.1.278 (Claude Code)"));
        assert!(versions_match("codex-cli 0.155.1", "codex-cli 0.155.1"));
        assert!(versions_match("dsh 0.1.5-rc.1", "0.1.5-rc.1"));
    }

    #[test]
    fn versions_match_rejects_prefix_adjacent_and_prerelease_mismatches() {
        // Prefix-adjacent: live `2.1.27` must not match the `2.1.278` stamp.
        assert!(!versions_match("claude 2.1.278", "2.1.27 (Claude Code)"));
        // Prerelease suffix: live `0.1.5` must not match `0.1.5-rc.1`.
        assert!(!versions_match("dsh 0.1.5-rc.1", "0.1.5"));
        // Different prerelease ordinal.
        assert!(!versions_match("dsh 0.1.5-rc.1", "0.1.5-rc.2"));
        // A stamp with no version at all never matches.
        assert!(!versions_match("dsh", "0.1.5-rc.1"));
    }

    /// The failures the version check reports for a stand-in agent whose `--version`
    /// runs `script`, on a surface that carries `stamp`.
    fn version_failures(name: &str, script: &str, stamp: Option<&str>) -> Vec<String> {
        use std::os::unix::fs::PermissionsExt;

        let binary = std::env::temp_dir().join(format!(
            "tt-vendor-smoke-test-{name}-{}",
            std::process::id()
        ));
        std::fs::write(&binary, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut surface = Surface::default();
        surface.validated_version = stamp.map(str::to_owned);
        let mut failures = Vec::new();
        check_version(binary.to_str().unwrap(), &surface, &mut failures);
        std::fs::remove_file(&binary).unwrap();
        failures
    }

    #[test]
    fn a_version_that_differs_from_the_stamp_is_not_a_failure() {
        assert_eq!(
            version_failures("differs", "echo 'agy 1.6.5'", Some("agy 1.6.3")),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_surface_without_a_stamp_fails_the_version_check() {
        let failures = version_failures("unstamped", "echo 'agy 1.6.5'", None);
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert!(
            failures[0].contains("no validated_version stamp"),
            "{failures:?}"
        );
    }

    #[test]
    fn an_agent_whose_version_command_fails_fails_the_version_check() {
        // The version on stdout differs from the stamp: the exit status decides.
        let script = "echo 'agy 1.6.5'; echo broken >&2; exit 3";
        let failures = version_failures("exits", script, Some("agy 1.6.3"));
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert!(
            failures[0].contains("--version failed: broken"),
            "{failures:?}"
        );
    }

    #[test]
    fn an_agent_whose_version_command_cannot_run_fails_the_version_check() {
        let mut surface = Surface::default();
        surface.validated_version = Some("agy 1.6.3".to_owned());
        let mut failures = Vec::new();
        check_version("/nonexistent/agent", &surface, &mut failures);
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert!(
            failures[0].contains("could not run --version"),
            "{failures:?}"
        );
    }

    #[test]
    fn an_agent_that_prints_no_version_fails_the_version_check() {
        let failures = version_failures("silent", ":", Some("agy 1.6.3"));
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert!(failures[0].contains("cannot compare"), "{failures:?}");
    }

    #[test]
    fn premature_ready_is_only_the_generating_window() {
        // Pre-turn idle (ready), then busy, then completion (ready): neither the
        // pre-turn idle nor the completion may be treated as premature.
        assert!(!ready_matched_during_generation(&[
            (false, true),
            (true, false),
            (true, false),
            (false, true),
        ]));

        // A mid-turn frame where ready matches and busy does not — the hazard
        // classify() maps to Idle — is followed by another busy frame: premature.
        assert!(ready_matched_during_generation(&[
            (true, false),
            (false, true),
            (true, false),
        ]));

        // A frame where both match (classify() -> Unknown) is also premature.
        assert!(ready_matched_during_generation(&[
            (true, false),
            (true, true),
            (false, true),
        ]));

        // Ready only ever matching after the last busy frame is the turn's completion.
        assert!(!ready_matched_during_generation(&[
            (true, false),
            (false, false),
            (false, true),
        ]));

        // No busy frame at all is handled by the separate busy-seen failure.
        assert!(!ready_matched_during_generation(&[(false, true)]));
    }

    #[test]
    fn a_turn_must_settle_idle_when_the_surface_declares_a_ready_regex() {
        let patterns = |ready: Option<&str>| SurfacePatterns {
            ready_regex: ready.map(|pattern| Regex::new(pattern).unwrap()),
            ready_scan_lines: 1,
            busy_regex: Some(Regex::new("^WORKING").unwrap()),
        };
        let both = patterns(Some("^READY"));
        let turn_then_ready = [(true, false), (false, true)];
        let turn_then_neither = [(true, false), (false, false)];

        assert_eq!(
            turn_problem(&turn_then_ready, Some("40\nREADY\n"), &both),
            None
        );
        // The turn ended on a footer that ready_regex does not match.
        let problem = turn_problem(&turn_then_neither, Some("40\nother footer\n"), &both)
            .expect("a settled capture that is not Idle must fail");
        assert!(problem.contains("settled capture"), "{problem}");
        assert!(problem.contains("Unknown"), "{problem}");

        // A busy-only surface has no Idle state to require.
        assert_eq!(
            turn_problem(
                &turn_then_neither,
                Some("40\nother footer\n"),
                &patterns(None)
            ),
            None
        );
    }

    #[test]
    fn composer_paste_evidence_requires_one_full_unit() {
        // One collapse placeholder covering the whole 101-line payload passes.
        assert!(composer_paste_evidence(
            "[Pasted text #1 +100 lines]",
            PasteEvidence::Lines,
            101,
            5013
        )
        .is_ok());
        // dsh spells it differently and reports the full line count.
        assert!(
            composer_paste_evidence("[paste #1 +101 lines]", PasteEvidence::Lines, 101, 5013)
                .is_ok()
        );
        // Fragmented into several placeholders fails.
        assert!(composer_paste_evidence(
            "[Pasted text #1 +20 lines][Pasted text #2 +20 lines]",
            PasteEvidence::Lines,
            101,
            5013
        )
        .is_err());
        // A single placeholder covering only part of the payload fails.
        assert!(composer_paste_evidence(
            "[Pasted text #1 +19 lines]",
            PasteEvidence::Lines,
            101,
            5013
        )
        .is_err());
        // A dropped paste leaves no evidence at all.
        assert!(composer_paste_evidence("", PasteEvidence::Lines, 101, 5013).is_err());

        // codex's character-count placeholder must cover the payload bytes.
        assert!(composer_paste_evidence(
            "[Pasted Content 5013 chars]",
            PasteEvidence::Chars,
            101,
            5013
        )
        .is_ok());
        assert!(composer_paste_evidence(
            "[Pasted Content 100 chars]",
            PasteEvidence::Chars,
            101,
            5013
        )
        .is_err());

        // Inline surfaces need the end sentinel in the composer region.
        assert!(
            composer_paste_evidence("END-MARKER-9Z", PasteEvidence::InlineSentinel, 101, 5013)
                .is_ok()
        );
        assert!(composer_paste_evidence(
            "some other composer text",
            PasteEvidence::InlineSentinel,
            101,
            5013
        )
        .is_err());
    }

    /// A stand-in agent on a private tmux server. It draws a prompt, waits for a key,
    /// and then runs `on_key`, where `second` holds the key that arrived within one
    /// second of the first (empty when none did).
    fn fake_agent(name: &str, on_key: &str) -> Server {
        let server = Server {
            socket: format!("tt-vendor-smoke-test-{name}-{}", std::process::id()),
        };
        let script = format!(
            "stty raw -echo; printf 'FAKE AGENT'; while :; do \
             stty min 1 time 0; first=$(dd bs=1 count=1 2>/dev/null); \
             stty min 0 time 10; second=$(dd bs=1 count=1 2>/dev/null); \
             {on_key}; done"
        );
        let argv = ["sh".to_owned(), "-c".to_owned(), script];
        tmux_new_session(&server, "agent", &shell_command(&argv)).unwrap();
        server
    }

    /// The failures the quit check reports for the stand-in agent.
    fn quit_failures(server: &Server, key: &str, quit_when_idle: bool) -> Vec<String> {
        let mut surface = Surface::default();
        surface.interrupt_key = key.to_owned();
        surface.quit_when_idle = quit_when_idle;
        let boot = Regex::new("FAKE AGENT").unwrap();
        let mut failures = Vec::new();
        check_quit(
            server,
            "agent",
            &IN_SCOPE[0],
            &surface,
            &boot,
            &mut failures,
        )
        .unwrap();
        failures
    }

    #[test]
    fn an_agent_that_quits_only_on_an_immediate_second_press_is_a_quit_hazard() {
        let server = fake_agent("second", r#"[ -n "$second" ] && exit 0"#);
        let failures = quit_failures(&server, "C-c", false);
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert!(failures[0].contains("quit=true"), "{failures:?}");
    }

    #[test]
    fn an_agent_that_quits_on_the_first_press_matches_a_declared_quit_hazard() {
        let server = fake_agent("first", ":");
        // End the agent inside the first press, so the second one finds no pane.
        let quit = ["set-hook", "-g", "after-send-keys", "kill-session -t agent"];
        tmux_ok(&server, &quit).unwrap();
        assert_eq!(quit_failures(&server, "C-c", true), Vec::<String>::new());
    }

    #[test]
    fn the_quit_check_leaves_no_pane_with_a_menu_from_the_second_press() {
        let server = fake_agent("menu", r#"[ -n "$second" ] && printf 'MENU'"#);
        assert_eq!(
            quit_failures(&server, "Escape", false),
            Vec::<String>::new()
        );
        assert!(!session_alive(&server, "agent"));
    }
}
