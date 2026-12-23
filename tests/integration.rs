//! End-to-end integration smoke tests for the tmux-tools binary.
//!
//! Every test that talks to tmux holds its own [`IsolatedTmuxServer`]: a private
//! server on socket `-L tt-tests-<pid>-<n>`, started with `-f /dev/null` at a
//! fixed 280x82, whose `TMUX_TMPDIR` is `<tmp>/tt-tests-<pid>-<n>`. All `tmux`
//! and `tmux-tools` calls a test makes against a server go through it, so the
//! suite never reaches the developer's tmux server or loads their tmux
//! configuration. Dropping the value kills the server, which is the only
//! cleanup a test needs.
//!
//! The CLI runs in one of two modes (see [`CliMode`]): inside tmux, with `TMUX`
//! and `TMUX_PANE` naming the private server and a pane the harness owns, or
//! outside tmux, with both removed.

#[path = "harness/mod.rs"]
mod harness;

#[allow(unused_imports)]
use harness::*;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// Assert the server's label is `tt-tests-<pid>-<n>` and its `TMUX_TMPDIR` is
/// `<tmp>/<label>`.
fn assert_harness_naming(server: &IsolatedTmuxServer) {
    let prefix = format!("tt-tests-{}-", std::process::id());
    let n = server
        .label()
        .strip_prefix(&prefix)
        .unwrap_or_else(|| panic!("label {:?} must start with {prefix:?}", server.label()));
    assert!(
        !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()),
        "label {:?} must end in a per-process counter",
        server.label()
    );
    assert_eq!(
        server.tmpdir(),
        harness_tmp_base().join(server.label()),
        "TMUX_TMPDIR must be <tmp>/<label>"
    );
}

/// Acceptance: in inside-tmux mode, `launch --name` creates a pane on the private
/// `tt-tests-<pid>-<n>` server, listed there by `list-panes -a`.
#[test]
fn inside_mode_launch_creates_the_named_pane_on_the_private_server() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();
    assert_harness_naming(&server);
    let name = format!("harness-launch-{}", std::process::id());

    let launched = server.cli(&[
        "launch",
        "--cmd",
        "sleep 600",
        "--name",
        &name,
        "--bare",
        "--format",
        "json",
    ]);
    launched.assert_success("launch in inside-tmux mode");
    let pane = serde_json::from_str::<serde_json::Value>(launched.stdout.trim())
        .expect("launch JSON should parse")
        .get("pane_id")
        .and_then(|value| value.as_str())
        .expect("launch JSON should carry pane_id")
        .to_owned();

    let listed = server.tmux(&["list-panes", "-a", "-F", "#{pane_id}\t#{@tt-name}"]);
    listed.assert_success("list-panes -a on the private server");
    assert!(
        listed
            .stdout
            .lines()
            .any(|line| line == format!("{pane}\t{name}")),
        "the launched pane {pane} named {name} must be listed on {}; got: {:?}",
        server.label(),
        listed.stdout
    );
}

/// Acceptance: the environment the harness gives the CLI in inside-tmux mode
/// addresses a server that loaded no tmux configuration.
#[test]
fn inside_mode_cli_environment_reaches_a_server_without_user_config() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();
    let out = server.run_with_cli_env(
        "tmux",
        &["display-message", "-p", "#{config_files}\t#{socket_path}"],
    );
    out.assert_success("tmux display-message with the CLI environment");
    let (config_files, socket_path) = out
        .stdout
        .trim_end()
        .split_once('\t')
        .expect("two tab-separated fields");
    assert_eq!(config_files, "/dev/null", "no tmux configuration may load");
    assert!(
        socket_path.ends_with(&format!("/{}", server.label())),
        "the CLI environment must address the private server; got socket {socket_path:?}"
    );
}

/// The CLI-environment probe: `TMUX|TMUX_PANE|TMUX_TMPDIR`, `unset` when absent.
const CLI_ENV_PROBE: [&str; 2] = [
    "-c",
    "printf '%s|%s|%s' \"${TMUX-unset}\" \"${TMUX_PANE-unset}\" \"${TMUX_TMPDIR-unset}\"",
];

/// The CLI in inside-tmux mode sees `TMUX` naming the private server (socket path,
/// pid, harness session) and `TMUX_PANE` naming the harness pane, plus the server's
/// `TMUX_TMPDIR`.
#[test]
fn inside_mode_cli_environment_names_the_private_server_and_harness_pane() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();
    let context = server.tmux(&[
        "display-message",
        "-p",
        "-t",
        server.pane(),
        "#{socket_path},#{pid},#{session_id}",
    ]);
    context.assert_success("query the harness pane's server context");
    let expected_tmux = context.stdout.trim().replacen(",$", ",", 1);

    let out = server.run_with_cli_env("sh", &CLI_ENV_PROBE);
    out.assert_success("probe inside-tmux CLI environment");
    assert_eq!(
        out.stdout,
        format!(
            "{expected_tmux}|{}|{}",
            server.pane(),
            server.tmpdir().display()
        ),
        "inside-tmux mode must point TMUX and TMUX_PANE at the private server"
    );
}

/// Outside-tmux mode is unchanged: the CLI sees neither `TMUX` nor `TMUX_PANE`,
/// only the server's `TMUX_TMPDIR`.
#[test]
fn outside_mode_cli_environment_removes_tmux_and_tmux_pane() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_outside();
    let out = server.run_with_cli_env("sh", &CLI_ENV_PROBE);
    out.assert_success("probe outside-tmux CLI environment");
    assert_eq!(
        out.stdout,
        format!("unset|unset|{}", server.tmpdir().display()),
        "outside-tmux mode must remove TMUX and TMUX_PANE"
    );
}

/// Assert a new harness server's first window is 280x82.
fn assert_first_window_is_280x82(server: &IsolatedTmuxServer) {
    let windows = server.tmux(&[
        "list-windows",
        "-a",
        "-F",
        "#{window_width}x#{window_height}",
    ]);
    windows.assert_success("list windows of a new harness server");
    assert_eq!(
        windows.stdout.lines().next(),
        Some("280x82"),
        "first window of {} must be 280x82; got: {:?}",
        server.label(),
        windows.stdout
    );
}

/// Acceptance: a new inside-tmux harness server's first window is 280x82.
#[test]
fn inside_mode_server_first_window_is_280x82() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    assert_first_window_is_280x82(&IsolatedTmuxServer::start_inside());
}

/// Acceptance: a new outside-tmux harness server's first window is 280x82.
#[test]
fn outside_mode_server_first_window_is_280x82() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    assert_first_window_is_280x82(&IsolatedTmuxServer::start_outside());
}

/// Acceptance: dropping the harness value kills its server process and removes its
/// `<tmp>/tt-tests-<pid>-<n>` directory.
#[test]
fn harness_teardown_kills_the_server_and_removes_its_tmpdir() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();
    assert_harness_naming(&server);
    let tmpdir = server.tmpdir().to_path_buf();
    assert!(tmpdir.is_dir(), "{} must exist", tmpdir.display());
    server
        .tmux(&["has-session"])
        .assert_success("has-session against the private socket");
    let pid = server.tmux(&["display-message", "-p", "#{pid}"]);
    pid.assert_success("query server pid");
    let pid = pid.stdout.trim().to_owned();
    assert_eq!(
        pid,
        server.server_pid(),
        "the harness must record the server pid"
    );
    assert!(process_exists(&pid), "server pid {pid} must be running");

    drop(server);

    assert!(
        !process_exists(&pid),
        "server pid {pid} must be gone after teardown"
    );
    assert!(
        !tmpdir.exists(),
        "{} must be removed after teardown",
        tmpdir.display()
    );
}

#[test]
fn full_smoke() {
    let _serial = serial_guard();

    // Skip entirely if tmux is missing — there is nothing meaningful to test.
    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let pid = std::process::id();
    let shell_name = format!("shell-{pid}");
    let codex_name = format!("codex-test-{pid}");

    // Deferred failures (so all 8 cases run before we fail the test). We
    // capture per-case failure messages and panic at the end if any survived.
    let mut deferred_failures: Vec<String> = Vec::new();

    // ---- 1. launch ---------------------------------------------------------
    // `--bare` so the launched bash is exactly what the test inspects below;
    // the default keep-open wrap would replace bash with `$SHELL` if that bash
    // ever exited. Bash never exits during this test (we only send commands to
    // it), but `--bare` makes the intent explicit and removes a future
    // debugger's surprise.
    let launched = server.cli(&[
        "launch",
        "--cmd",
        "bash --norc --noprofile",
        "--name",
        &shell_name,
        "--bare",
        "--format",
        "json",
    ]);
    launched.assert_success("launch");
    let launch_json: serde_json::Value =
        serde_json::from_str(launched.stdout.trim()).expect("launch JSON should parse");
    let pane_id = launch_json
        .get("pane_id")
        .and_then(|v| v.as_str())
        .expect("launch JSON must include pane_id")
        .to_owned();
    assert!(
        pane_id.starts_with('%'),
        "pane_id must look like %N: {pane_id}"
    );

    // Verify @tt-name was set on the pane.
    let tt_name = server.tmux(&["display-message", "-p", "-t", &pane_id, "#{@tt-name}"]);
    tt_name.assert_success("display @tt-name after launch");
    assert_eq!(
        tt_name.stdout.trim(),
        shell_name,
        "@tt-name should match --name"
    );

    // Wait for bash to print its first prompt before sending input.
    wait_for_pane_ready(&server, &shell_name, Duration::from_secs(5));

    // ---- 2. send + capture -------------------------------------------------
    let sent = server.cli(&["send", "--target", &shell_name, "echo hi", "--enter"]);
    sent.assert_success("send echo hi");

    thread::sleep(Duration::from_millis(400));

    let cap = server.cli(&[
        "capture",
        "--target",
        &shell_name,
        "--lines",
        "20",
        "--format",
        "raw",
    ]);
    cap.assert_success("capture after echo");
    assert!(
        cap.stdout.contains("hi"),
        "capture should contain the echoed 'hi':\n{}",
        cap.stdout
    );

    // ---- 3. execute (success) ---------------------------------------------
    let exec_ls = server.cli(&[
        "execute",
        "--target",
        &shell_name,
        "ls /tmp",
        "--format",
        "json",
        "--timeout",
        "10",
    ]);
    exec_ls.assert_success("execute ls /tmp");
    let exec_ls_json: serde_json::Value =
        serde_json::from_str(exec_ls.stdout.trim()).expect("execute JSON should parse");
    assert_eq!(
        exec_ls_json.get("exit_code").and_then(|v| v.as_i64()),
        Some(0),
        "execute ls /tmp exit_code should be 0; payload: {}",
        exec_ls.stdout
    );
    assert_eq!(
        exec_ls_json.get("timed_out").and_then(|v| v.as_bool()),
        Some(false),
        "timed_out should be false"
    );
    let output = exec_ls_json
        .get("output")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    assert!(
        !output.is_empty(),
        "execute output should be non-empty for ls /tmp"
    );

    // ---- 4. execute (non-zero exit) ---------------------------------------
    // Use `(exit 7)` so the wrapping subshell propagates exit 7 cleanly.
    let exec_fail = server.cli(&[
        "execute",
        "--target",
        &shell_name,
        "(exit 7)",
        "--format",
        "json",
        "--timeout",
        "10",
    ]);
    exec_fail.assert_success("execute (exit 7)");
    let exec_fail_json: serde_json::Value =
        serde_json::from_str(exec_fail.stdout.trim()).expect("execute fail JSON should parse");
    assert_eq!(
        exec_fail_json.get("exit_code").and_then(|v| v.as_i64()),
        Some(7),
        "execute (exit 7) exit_code should be 7; payload: {}",
        exec_fail.stdout
    );

    // ---- 5. capture --lines 0 is the visible screen -----------------------
    // The typed command does not contain the marker, so only its output line does.
    let zero_marker = "zero-visible-marker";
    let sent = server.cli(&[
        "send",
        "--target",
        &shell_name,
        "printf 'zero-%s-marker\\n' visible",
        "--enter",
    ]);
    sent.assert_success("send marker line");

    // Compare captures of a settled screen: the marker line, then the next prompt.
    let started = Instant::now();
    loop {
        let screen = server.tmux(&["capture-pane", "-t", &pane_id, "-p"]);
        let settled = screen
            .stdout
            .lines()
            .skip_while(|line| *line != zero_marker)
            .skip(1)
            .any(|line| !line.trim().is_empty());
        if settled {
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the shell pane did not show the marker line and a new prompt:\n{}",
            screen.stdout
        );
        thread::sleep(Duration::from_millis(100));
    }

    for format in ["json", "raw", "concise"] {
        let visible = server.cli(&["capture", "--target", &shell_name, "--format", format]);
        visible.assert_success("capture");
        let zero = server.cli(&[
            "capture",
            "--target",
            &shell_name,
            "--lines",
            "0",
            "--format",
            format,
        ]);
        zero.assert_success("capture --lines 0");
        if !zero.stdout.contains(zero_marker) || zero.stdout != visible.stdout {
            deferred_failures.push(format!(
                "capture --lines 0 --format {format} should be the visible screen.\n\
                 --lines 0: {:?}\nno --lines: {:?}",
                zero.stdout, visible.stdout
            ));
        }
    }

    // ---- 6. spawn-agent codex (conditional) -------------------------------
    let codex_available = Command::new("codex")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    if codex_available {
        let spawn = server.cli_with_timeout(
            &[
                "spawn-agent",
                "codex",
                "--access",
                "read-only",
                "--name",
                &codex_name,
                "--format",
                "json",
            ],
            Duration::from_secs(15),
        );
        spawn.assert_success("spawn-agent codex");
        let spawn_json: serde_json::Value =
            serde_json::from_str(spawn.stdout.trim()).expect("spawn-agent JSON should parse");
        let codex_pane = spawn_json
            .get("pane_id")
            .and_then(|v| v.as_str())
            .expect("spawn-agent JSON must include pane_id")
            .to_owned();
        let agent_tag = server.tmux(&["display-message", "-p", "-t", &codex_pane, "#{@tt-agent}"]);
        agent_tag.assert_success("display @tt-agent for codex pane");
        assert_eq!(
            agent_tag.stdout.trim(),
            "codex",
            "@tt-agent should be 'codex' for spawned codex pane"
        );

        // Best-effort: wait for codex's status line up to 10s. We don't fail
        // the test if codex itself fails to start cleanly (it might be
        // unauthenticated etc.), only if wait-idle's CLI surface itself
        // crashes. `· Ready · Context` is codex's idle status line; with the
        // default `--ready-stable-seconds` debounce it must hold ~2s before
        // firing `until_matched`.
        let _wait = server.cli_with_timeout(
            &[
                "wait-idle",
                "--target",
                &codex_name,
                "--until",
                "· Ready · Context",
                "--timeout",
                "10",
            ],
            Duration::from_secs(20),
        );
        // We intentionally don't assert on `_wait.status` since codex may not
        // be authenticated in the test environment; the goal of step 6 is
        // mostly to cover spawn-agent + @tt-agent registration.
    } else {
        eprintln!("SKIP step 6: codex not on PATH");
    }

    // ---- 7. list -----------------------------------------------------------
    let list_out = server.cli(&["list", "--format", "json", "--all"]);
    list_out.assert_success("list --format json --all");
    let list_json: serde_json::Value =
        serde_json::from_str(list_out.stdout.trim()).expect("list JSON should parse");
    let arr = list_json
        .as_array()
        .expect("list output should be a JSON array");
    let found_shell = arr
        .iter()
        .any(|row| row.get("name").and_then(|v| v.as_str()) == Some(shell_name.as_str()));
    assert!(
        found_shell,
        "list should include the {shell_name} pane; got: {}",
        list_out.stdout
    );

    // ---- 8. kill -----------------------------------------------------------
    let kill_out = server.cli(&["kill", "--target", &shell_name]);
    kill_out.assert_success("kill shell pane");

    // Allow tmux a moment to remove the pane.
    thread::sleep(Duration::from_millis(200));

    let list_after = server.cli(&["list", "--format", "json", "--all"]);
    list_after.assert_success("list after kill");
    let list_after_json: serde_json::Value =
        serde_json::from_str(list_after.stdout.trim()).expect("post-kill list JSON should parse");
    let arr_after = list_after_json
        .as_array()
        .expect("post-kill list should be JSON array");
    let still_there = arr_after
        .iter()
        .any(|row| row.get("name").and_then(|v| v.as_str()) == Some(shell_name.as_str()));
    assert!(
        !still_there,
        "shell pane should be gone after kill; got: {}",
        list_after.stdout
    );

    // ---- final: surface deferred failures ---------------------------------
    if !deferred_failures.is_empty() {
        let combined = deferred_failures.join("\n");
        panic!(
            "{} deferred failure(s):\n{combined}",
            deferred_failures.len()
        );
    }
}

#[test]
fn wait_idle_timeout_concise_first_line_includes_idle_for() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let name = format!("wait-hint-line-{}", std::process::id());

    let launched = server.cli(&[
        "launch",
        "--cmd",
        "bash --norc --noprofile",
        "--name",
        &name,
        "--bare",
    ]);
    launched.assert_success("launch wait-idle hint pane");
    wait_for_pane_ready(&server, &name, Duration::from_secs(5));

    let waited = thread::scope(|scope| {
        let change = scope.spawn(|| {
            thread::sleep(Duration::from_millis(750));
            let sent = server.cli(&[
                "send",
                "--target",
                &name,
                "printf 'controlled-change-marker\\n'",
                "--enter",
            ]);
            sent.assert_success("emit controlled output during wait-idle");
        });

        let waited = server.cli(&[
            "wait-idle",
            "--target",
            &name,
            "--idle-seconds",
            "60",
            "--timeout",
            "2",
        ]);
        change
            .join()
            .expect("controlled pane update should complete");
        waited
    });
    waited.assert_success("wait-idle timeout");

    let first_line = waited.stdout.lines().next().unwrap_or_default();
    let expected_shape =
        regex::Regex::new(r"^reason=timed_out duration=(\d+\.\d{3}) idle_for=(\d+\.\d{3})$")
            .expect("test regex compiles");
    let captures = expected_shape.captures(first_line).unwrap_or_else(|| {
        panic!("timeout first line should expose duration and idle age; got: {first_line:?}")
    });
    let duration = captures[1]
        .parse::<f64>()
        .expect("duration should be numeric");
    let idle_for = captures[2]
        .parse::<f64>()
        .expect("idle_for should be numeric");
    assert!(
        idle_for >= 0.75,
        "idle_for should measure a stable interval after the controlled pane update; got {idle_for:.3}s"
    );
    assert!(
        duration - idle_for >= 0.5,
        "idle_for should reset after output changes and be materially less than total duration; duration={duration:.3}s idle_for={idle_for:.3}s"
    );
}

#[test]
fn wait_idle_timeout_concise_includes_delimited_bottom_ten_non_blank_lines() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let name = format!("wait-hint-tail-{}", std::process::id());

    let launched = server.cli(&[
        "launch",
        "--cmd",
        "printf 'line-01\nline-02\n\nline-03\nline-04\nline-05\nline-06\nline-07\nline-08\nline-09\nline-10\nline-11\nline-12\n'; sleep 30",
        "--name",
        &name,
        "--bare",
    ]);
    launched.assert_success("launch wait-idle tail pane");
    wait_for_pane_ready(&server, &name, Duration::from_secs(5));

    let waited = server.cli(&[
        "wait-idle",
        "--target",
        &name,
        "--idle-seconds",
        "60",
        "--timeout",
        "0.1",
    ]);
    waited.assert_success("wait-idle timeout with tail");

    let lines: Vec<&str> = waited.stdout.lines().collect();
    assert_eq!(
        lines.get(1).copied(),
        Some("--- timeout hint: bottom 10 non-blank lines ---"),
        "timeout tail should be separated by a greppable provenance marker"
    );
    assert_eq!(
        lines.get(2..),
        Some(
            [
                "line-03", "line-04", "line-05", "line-06", "line-07", "line-08", "line-09",
                "line-10", "line-11", "line-12",
            ]
            .as_slice()
        ),
        "timeout tail should contain exactly the bottom ten non-blank pane lines"
    );
}

#[test]
fn wait_idle_hint_lines_positive_value_controls_timeout_tail_length() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let name = format!("wait-hint-three-{}", std::process::id());

    let launched = server.cli(&[
        "launch",
        "--cmd",
        "printf 'line-01\nline-02\nline-03\nline-04\nline-05\n'; sleep 30",
        "--name",
        &name,
        "--bare",
    ]);
    launched.assert_success("launch wait-idle custom tail pane");
    wait_for_pane_ready(&server, &name, Duration::from_secs(5));

    let waited = server.cli(&[
        "wait-idle",
        "--target",
        &name,
        "--idle-seconds",
        "60",
        "--timeout",
        "0.1",
        "--hint-lines",
        "3",
    ]);
    waited.assert_success("wait-idle timeout with custom tail length");

    let lines: Vec<&str> = waited.stdout.lines().collect();
    assert_eq!(
        lines.get(1).copied(),
        Some("--- timeout hint: bottom 3 non-blank lines ---"),
        "timeout delimiter should report the configured positive tail length"
    );
    assert_eq!(
        lines.get(2..),
        Some(["line-03", "line-04", "line-05"].as_slice()),
        "--hint-lines 3 should contain exactly the bottom three non-blank pane lines"
    );
}

#[test]
fn wait_idle_hint_lines_zero_suppresses_timeout_tail() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let name = format!("wait-hint-off-{}", std::process::id());

    let launched = server.cli(&[
        "launch",
        "--cmd",
        "printf 'pane output\n'; sleep 30",
        "--name",
        &name,
        "--bare",
    ]);
    launched.assert_success("launch wait-idle no-tail pane");
    wait_for_pane_ready(&server, &name, Duration::from_secs(5));

    let waited = server.cli(&[
        "wait-idle",
        "--target",
        &name,
        "--idle-seconds",
        "60",
        "--timeout",
        "0.1",
        "--hint-lines",
        "0",
    ]);
    waited.assert_success("wait-idle timeout with hint disabled");

    assert_eq!(
        waited.stdout.lines().count(),
        1,
        "--hint-lines 0 should leave only the timeout reason line; got:\n{}",
        waited.stdout
    );
}

#[test]
fn wait_idle_timeout_json_includes_numeric_idle_for() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let name = format!("wait-hint-json-{}", std::process::id());

    let launched = server.cli(&[
        "launch",
        "--cmd",
        "printf 'json pane output\n'; sleep 30",
        "--name",
        &name,
        "--bare",
    ]);
    launched.assert_success("launch wait-idle JSON pane");
    wait_for_pane_ready(&server, &name, Duration::from_secs(5));

    let waited = server.cli(&[
        "wait-idle",
        "--target",
        &name,
        "--idle-seconds",
        "60",
        "--timeout",
        "0.1",
        "--format",
        "json",
    ]);
    waited.assert_success("wait-idle timeout JSON");

    let payload: serde_json::Value =
        serde_json::from_str(waited.stdout.trim()).expect("wait-idle JSON should parse");
    assert_eq!(
        payload.get("reason").and_then(|value| value.as_str()),
        Some("timed_out"),
        "controlled wait should exercise the timeout JSON path"
    );
    assert!(
        payload
            .get("idle_for")
            .and_then(|value| value.as_f64())
            .is_some(),
        "timeout JSON should expose idle_for as numeric seconds; payload: {}",
        waited.stdout
    );
    assert!(
        payload
            .get("final_capture")
            .and_then(|value| value.as_str())
            .is_some_and(|capture| capture.contains("json pane output")),
        "timeout JSON final_capture should retain the known pane text; payload: {}",
        waited.stdout
    );
}

/// Default `launch` wraps the command so the pane survives its exit. A
/// non-zero-exit command should leave its output visible in scrollback.
#[test]
fn launch_keeps_pane_alive_after_cmd_exit() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let pid = std::process::id();
    let name = format!("keepopen-{pid}");

    // Command prints "hello" then exits non-zero. Without the keep-open wrap,
    // tmux would reap the pane and "hello" would be lost. `echo` (not `printf`)
    // puts it on its own line, so a keep-alive shell prompt that clears the
    // current line cannot overwrite it before the capture.
    let launched = server.cli(&[
        "launch",
        "--cmd",
        "echo hello; exit 1",
        "--name",
        &name,
        "--format",
        "json",
    ]);
    launched.assert_success("launch with default keep-open wrap");

    wait_for_pane_ready(&server, &name, Duration::from_secs(5));

    // Give the wrap shell a moment to take over after `exit 1`.
    thread::sleep(Duration::from_millis(500));

    let cap = server.cli(&[
        "capture", "--target", &name, "--lines", "20", "--format", "raw",
    ]);
    cap.assert_success("capture after wrapped cmd exit");
    assert!(
        cap.stdout.contains("hello"),
        "capture should retain output from the exited command:\n{}",
        cap.stdout
    );

    assert!(
        pane_id_by_name(&server, &name).is_some(),
        "pane should still be alive after the wrapped command exited"
    );
}

/// `capture --lines N` is documented as a tail. Regression for the bug where
/// it was wired as `tmux capture-pane -S -N -E -` (a *lookback* — include N
/// rows of scrollback before the visible pane) so on a fresh pane all small
/// N values returned the same full visible buffer.
#[test]
fn capture_lines_tails_visible_pane() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let pid = std::process::id();
    let name = format!("tail-{pid}");

    let launched = server.cli(&[
        "launch",
        "--cmd",
        "bash --norc --noprofile",
        "--name",
        &name,
        "--bare",
        "--format",
        "json",
    ]);
    launched.assert_success("launch tail pane");

    wait_for_pane_ready(&server, &name, Duration::from_secs(5));

    let sent = server.cli(&[
        "send",
        "--target",
        &name,
        "for i in $(seq 1 30); do echo line-$i; done",
        "--enter",
    ]);
    sent.assert_success("send seq 1..30 burst");

    thread::sleep(Duration::from_millis(500));

    let cap = server.cli(&[
        "capture", "--target", &name, "--lines", "5", "--format", "raw",
    ]);
    cap.assert_success("capture --lines 5 after 30-line burst");

    // The tail also includes the trailing shell prompt, so `--lines 5` yields
    // ~4 numeric lines + the prompt. Assert the latest output is present and
    // that earlier lines are absent — the latter is the regression signal:
    // the buggy lookback wiring would have included the entire visible pane,
    // which contains every `line-1` … `line-30` row.
    for tail_line in ["line-29", "line-30"] {
        assert!(
            cap.stdout.contains(tail_line),
            "capture --lines 5 should include {tail_line}; got:\n{}",
            cap.stdout
        );
    }
    for early_line in ["line-1\n", "line-10", "line-20"] {
        assert!(
            !cap.stdout.contains(early_line),
            "capture --lines 5 must not include {early_line:?} \
             (proves we tailed rather than captured the whole visible pane); got:\n{}",
            cap.stdout
        );
    }
}

/// Regression: when several tmux sessions are opened in a short window by
/// other means, `tmux-tools launch` (no target flags) used to split whichever
/// pane was most-recently-active on the tmux server — i.e. the decoy session
/// — instead of the calling pane. Fix passes `$TMUX_PANE` as `-t` explicitly.
///
/// The test simulates the bug by:
///   1. creating a `harness` session whose pane id we pretend is the caller,
///   2. creating a `decoy` session afterward (so tmux considers it the
///      most-recently-active pane),
///   3. invoking `tmux-tools launch` with `TMUX` naming the harness session
///      and `TMUX_PANE` unset,
///   4. asserting the new pane's `#{session_name}` is the harness session,
///      not the decoy.
#[test]
fn launch_targets_calling_pane_not_most_recent_client() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let pid = std::process::id();
    let harness_session = format!("tt-harness-{pid}");
    let decoy_session = format!("tt-decoy-{pid}");
    let name = format!("calling-{pid}");

    // 1. Create the harness session first, then capture its pane id.
    server
        .tmux(&["new-session", "-d", "-s", &harness_session])
        .assert_success("create harness session");
    let harness_pane = server.tmux(&[
        "display-message",
        "-p",
        "-t",
        &harness_session,
        "#{pane_id}",
    ]);
    harness_pane.assert_success("query harness pane id");
    let harness_pane_id = harness_pane.stdout.trim().to_owned();
    assert!(
        harness_pane_id.starts_with('%'),
        "harness pane id must look like %N: {harness_pane_id}"
    );

    // 2. Create the decoy session AFTER, so it becomes the
    //    most-recently-active session on the server. With TMUX_PANE absent
    //    (next step) and no `-t`, `tmux split-window` would land here —
    //    that's the bug.
    server
        .tmux(&["new-session", "-d", "-s", &decoy_session])
        .assert_success("create decoy session");

    // 3. Invoke `tmux-tools launch` with `TMUX` naming the *harness* session of
    //    the private server ("<socket>,<server_pid>,<session_id_numeric>") but
    //    `TMUX_PANE` deliberately *unset*. This is the most realistic
    //    reproduction of the user-reported bug: TMUX is set correctly to the
    //    caller's session but TMUX_PANE was lost somewhere in process spawning
    //    (e.g. when a long-lived agent inherits TMUX from a wrapper). Without
    //    our fix, tmux's implicit "current pane" falls back to
    //    most-recently-active across the whole server — i.e. the decoy. The fix
    //    must still resolve the calling session via TMUX and pass `-t` so the
    //    split lands in the harness, not in the decoy.
    let launched = server.cli_without_pane(
        &[
            "launch", "--cmd", "sleep 30", "--name", &name, "--bare", "--format", "json",
        ],
        &harness_session,
        Duration::from_secs(15),
    );
    let (status, stdout, stderr) = (launched.status, launched.stdout, launched.stderr);

    assert_eq!(
        status, 0,
        "launch should succeed with TMUX_PANE override; stdout={stdout} stderr={stderr}"
    );
    let launch_json: serde_json::Value =
        serde_json::from_str(stdout.trim()).expect("launch JSON should parse");
    let new_pane = launch_json
        .get("pane_id")
        .and_then(|v| v.as_str())
        .expect("launch JSON must include pane_id")
        .to_owned();

    // 4. The new pane must live in the harness session, not the decoy.
    let session_q = server.tmux(&["display-message", "-p", "-t", &new_pane, "#{session_name}"]);
    session_q.assert_success("query session_name for new pane");
    let actual_session = session_q.stdout.trim();
    assert_eq!(
        actual_session, harness_session,
        "new pane should land in harness session ({harness_session}), not {actual_session} \
         (decoy was {decoy_session}) — regression for $TMUX_PANE-based targeting"
    );
}

// ---------------------------------------------------------------------------
// ISSUE-260801-1310-03 — new-window placement lands in the destination session.
//
// `--split window` (from the calling pane, or with `--target <pane>`) and
// `--session`/`--window` without `--target` create a new window in the
// destination session for every session name, including tmux's numeric ones.
// ---------------------------------------------------------------------------

/// Create a detached session `name` on the private server and return its pane id.
fn new_session_pane(server: &IsolatedTmuxServer, name: &str) -> String {
    let out = server.tmux(&[
        "new-session",
        "-d",
        "-s",
        name,
        "-P",
        "-F",
        "#{pane_id}",
        "sleep",
        "86400",
    ]);
    out.assert_success(&format!("create session {name}"));
    let pane = out.stdout.trim().to_owned();
    assert!(pane.starts_with('%'), "pane id must look like %N: {pane:?}");
    pane
}

/// One tmux format of `target` on the private server.
fn tmux_format(server: &IsolatedTmuxServer, target: &str, format: &str) -> String {
    let out = server.tmux(&["display-message", "-p", "-t", target, format]);
    out.assert_success(&format!("display {format} for {target}"));
    out.stdout.trim().to_owned()
}

/// The window indexes of the session whose exact name is `session`.
fn window_indexes(server: &IsolatedTmuxServer, session: &str) -> Vec<String> {
    let target = format!("={session}");
    let out = server.tmux(&["list-windows", "-t", &target, "-F", "#{window_index}"]);
    out.assert_success(&format!("list windows of {session}"));
    out.stdout.lines().map(str::to_owned).collect()
}

/// Every pane id on the private server.
fn all_pane_ids(server: &IsolatedTmuxServer) -> Vec<String> {
    let out = server.tmux(&["list-panes", "-a", "-F", "#{pane_id}"]);
    out.assert_success("list all panes");
    out.stdout.lines().map(str::to_owned).collect()
}

/// The `pane_id` of a successful `--format json` launch.
fn launched_pane_id(out: &CmdOutput, ctx: &str) -> String {
    out.assert_success(ctx);
    serde_json::from_str::<serde_json::Value>(out.stdout.trim())
        .unwrap_or_else(|e| panic!("{ctx}: JSON should parse ({e}): {:?}", out.stdout))
        .get("pane_id")
        .and_then(|value| value.as_str())
        .unwrap_or_else(|| panic!("{ctx}: JSON should carry pane_id: {:?}", out.stdout))
        .to_owned()
}

/// `launch --cmd 'sleep 600' --name <name> --format json` plus `extra`.
fn launch_args<'a>(name: &'a str, extra: &[&'a str]) -> Vec<&'a str> {
    let mut args = vec![
        "launch",
        "--cmd",
        "sleep 600",
        "--name",
        name,
        "--format",
        "json",
    ];
    args.extend_from_slice(extra);
    args
}

/// Acceptance: from inside tmux, `--split window` with no target creates a new window
/// in the calling pane's (non-numeric) session.
#[test]
fn split_window_from_calling_pane_lands_in_callers_session() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();
    let name = format!("split-window-caller-{}", std::process::id());

    let launched = server.cli(&launch_args(&name, &["--split", "window"]));
    let pane = launched_pane_id(&launched, "launch --split window from the calling pane");

    assert_ne!(
        tmux_format(&server, &pane, "#{window_id}"),
        tmux_format(&server, server.pane(), "#{window_id}"),
        "--split window must create a new window, not split the calling pane's"
    );
    assert_eq!(
        tmux_format(&server, &pane, "#{session_id}"),
        tmux_format(&server, server.pane(), "#{session_id}"),
        "the new window must be in the calling pane's session"
    );
}

/// Acceptance: a calling pane in a numeric-named session (`0`, which already has
/// window `0`) gets its new window in that session.
#[test]
fn split_window_from_calling_pane_in_numeric_session_lands_in_callers_session() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();
    let calling = new_session_pane(&server, "0");
    assert_eq!(
        window_indexes(&server, "0"),
        ["0"],
        "session 0 must have window 0"
    );
    let name = format!("split-window-numeric-caller-{}", std::process::id());

    let launched =
        server.cli_from_pane(&launch_args(&name, &["--split", "window"]), &calling, None);
    let pane = launched_pane_id(&launched, "launch --split window from a pane in session 0");

    assert_ne!(
        tmux_format(&server, &pane, "#{window_id}"),
        tmux_format(&server, &calling, "#{window_id}"),
        "--split window must create a new window, not split the calling pane's"
    );
    assert_eq!(
        tmux_format(&server, &pane, "#{session_id}"),
        tmux_format(&server, &calling, "#{session_id}"),
        "the new window must be in the calling pane's session 0"
    );
}

/// Acceptance: `--target <pane> --split window` with the target in session `0` (which
/// has window `0`) and the caller elsewhere lands in the target pane's session.
#[test]
fn split_window_with_target_in_numeric_session_lands_in_targets_session() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();
    let target = new_session_pane(&server, "0");
    assert_eq!(
        window_indexes(&server, "0"),
        ["0"],
        "session 0 must have window 0"
    );
    assert_ne!(
        tmux_format(&server, server.pane(), "#{session_id}"),
        tmux_format(&server, &target, "#{session_id}"),
        "the caller must not be in the target's session"
    );
    let name = format!("split-window-numeric-target-{}", std::process::id());

    let launched = server.cli(&launch_args(
        &name,
        &["--target", &target, "--split", "window"],
    ));
    let pane = launched_pane_id(&launched, "launch --target <pane in 0> --split window");

    assert_eq!(
        tmux_format(&server, &pane, "#{session_id}"),
        tmux_format(&server, &target, "#{session_id}"),
        "the new window must be in the target pane's session 0"
    );
}

/// Acceptance: `--target <pane> --split window` with the target in a non-numeric
/// session lands in the target pane's session.
#[test]
fn split_window_with_target_in_named_session_lands_in_targets_session() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();
    let pid = std::process::id();
    let target = new_session_pane(&server, &format!("tt-target-{pid}"));
    let name = format!("split-window-named-target-{pid}");

    let launched = server.cli(&launch_args(
        &name,
        &["--target", &target, "--split", "window"],
    ));
    let pane = launched_pane_id(
        &launched,
        "launch --target <named-session pane> --split window",
    );

    assert_eq!(
        tmux_format(&server, &pane, "#{session_id}"),
        tmux_format(&server, &target, "#{session_id}"),
        "the new window must be in the target pane's session"
    );
}

/// Acceptance: `--session 0 --split window` with no `--target`, where session `0`
/// already has window `0`, lands in session `0`.
#[test]
fn split_window_with_numeric_session_scope_lands_in_scoped_session() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();
    let scoped = new_session_pane(&server, "0");
    assert_eq!(
        window_indexes(&server, "0"),
        ["0"],
        "session 0 must have window 0"
    );
    let name = format!("split-window-numeric-scope-{}", std::process::id());

    let launched = server.cli(&launch_args(
        &name,
        &["--session", "0", "--split", "window"],
    ));
    let pane = launched_pane_id(&launched, "launch --session 0 --split window");

    assert_eq!(
        tmux_format(&server, &pane, "#{session_id}"),
        tmux_format(&server, &scoped, "#{session_id}"),
        "the new window must be in session 0"
    );
}

/// Acceptance: `--session 0` with no `--split` and no `--target` (a new-window
/// placement) adds exactly one window to session `0`, which already has window `0`.
#[test]
fn numeric_session_scope_without_split_adds_one_window_to_scoped_session() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();
    let scoped = new_session_pane(&server, "0");
    assert_eq!(
        window_indexes(&server, "0"),
        ["0"],
        "session 0 must have window 0"
    );
    let name = format!("numeric-scope-no-split-{}", std::process::id());

    let launched = server.cli(&launch_args(&name, &["--session", "0"]));
    let pane = launched_pane_id(&launched, "launch --session 0");

    assert_eq!(
        window_indexes(&server, "0").len(),
        2,
        "session 0 must gain exactly one window"
    );
    assert_eq!(
        tmux_format(&server, &pane, "#{session_id}"),
        tmux_format(&server, &scoped, "#{session_id}"),
        "the new window must be in session 0"
    );
}

/// Acceptance: `--session 0 --window 1 --split window` with no `--target`, where
/// session `0` has windows `0` and `1`, lands in session `0`.
#[test]
fn split_window_with_numeric_session_and_window_scope_lands_in_scoped_session() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();
    let scoped = new_session_pane(&server, "0");
    server
        .tmux(&["new-window", "-d", "-t", "=0:1", "sleep", "86400"])
        .assert_success("create window 1 in session 0");
    assert_eq!(
        window_indexes(&server, "0"),
        ["0", "1"],
        "session 0 must have windows 0 and 1"
    );
    let name = format!("split-window-numeric-window-scope-{}", std::process::id());

    let launched = server.cli(&launch_args(
        &name,
        &["--session", "0", "--window", "1", "--split", "window"],
    ));
    let pane = launched_pane_id(&launched, "launch --session 0 --window 1 --split window");

    assert_eq!(
        tmux_format(&server, &pane, "#{session_id}"),
        tmux_format(&server, &scoped, "#{session_id}"),
        "the new window must be in session 0"
    );
}

/// Required change: when the destination session cannot be resolved, a new-window
/// placement exits non-zero, creates no pane, and names the failing operation rather
/// than passing through tmux's `can't specify pane here`.
#[test]
fn new_window_placement_with_unresolvable_session_fails_without_a_pane() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();
    let pid = std::process::id();
    let missing = format!("tt-missing-{pid}");
    let before = all_pane_ids(&server);

    for (case, extra) in [
        (
            "split-window",
            vec!["--session", missing.as_str(), "--split", "window"],
        ),
        ("no-split", vec!["--session", missing.as_str()]),
    ] {
        let name = format!("unresolvable-{case}-{pid}");
        let out = server.cli(&launch_args(&name, &extra));
        assert_ne!(
            out.status, 0,
            "{case}: an unresolvable destination session must fail; stdout: {:?}",
            out.stdout
        );
        assert!(
            out.stderr.contains("new-window placement failed"),
            "{case}: the error must name the failing operation; stderr: {:?}",
            out.stderr
        );
        assert!(
            !out.stderr.contains("can't specify pane here"),
            "{case}: the error must not be the tmux passthrough; stderr: {:?}",
            out.stderr
        );
        assert_eq!(
            all_pane_ids(&server),
            before,
            "{case}: a failed placement must create no pane"
        );
    }
}

// ---------------------------------------------------------------------------
// P4 — `capture --all` reports its own ceiling.
//
// These tests drive the feature-gated `tt-fake-tui` fixture, so they compile
// and run only under the documented `--features test-fixtures` command. A bare
// `cargo test` skips them (the fixture binary is not built).
// ---------------------------------------------------------------------------

#[cfg(feature = "test-fixtures")]
const FAKE_TUI_BIN: &str = env!("CARGO_BIN_EXE_tt-fake-tui");

/// Launch `tt-fake-tui` in a uniquely-named bare pane and wait until it
/// renders its ready banner.
#[cfg(feature = "test-fixtures")]
fn launch_fake_tui(server: &IsolatedTmuxServer, name: &str) {
    launch_fake_tui_with(server, name, &[]);
}

/// Launch `tt-fake-tui` with extra fixture arguments (`--report`, `--no-bracketed-paste`,
/// `--ready`, ...) in a uniquely-named bare pane and wait until it renders.
#[cfg(feature = "test-fixtures")]
fn launch_fake_tui_with(server: &IsolatedTmuxServer, name: &str, extra_args: &[&str]) {
    let mut cmd = shell_quote(FAKE_TUI_BIN);
    for arg in extra_args {
        cmd.push(' ');
        cmd.push_str(&shell_quote(arg));
    }
    let launched = server.cli(&[
        "launch", "--cmd", &cmd, "--name", name, "--bare", "--format", "json",
    ]);
    launched.assert_success("launch tt-fake-tui");
    wait_for_pane_ready(server, name, Duration::from_secs(5));
}

/// Single-quote a value for the shell command `launch --cmd` runs.
#[cfg(feature = "test-fixtures")]
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// Drive the fixture's stdin control channel (`alt` / `normal` / `quit`).
#[cfg(feature = "test-fixtures")]
fn fake_tui_command(server: &IsolatedTmuxServer, name: &str, command: &str) {
    let sent = server.cli(&["send", "--target", name, command, "--literal", "--enter"]);
    sent.assert_success("send tt-fake-tui command");
}

/// Poll until the named pane's live `alternate_on` matches `expected`.
#[cfg(feature = "test-fixtures")]
fn wait_for_alternate_on(
    server: &IsolatedTmuxServer,
    name: &str,
    expected: bool,
    timeout: Duration,
) {
    let expected_flag = if expected { "1" } else { "0" };
    let started = Instant::now();
    while started.elapsed() < timeout {
        if let Some(pane) = pane_id_by_name(server, name) {
            let out = server.tmux(&["display-message", "-p", "-t", &pane, "#{alternate_on}"]);
            if out.status == 0 && out.stdout.trim() == expected_flag {
                return;
            }
        }
        thread::sleep(Duration::from_millis(100));
    }
    panic!("pane {name} did not reach alternate_on={expected_flag} within {timeout:?}");
}

/// Poll the visible pane until it contains `needle`. Used to wait out the
/// fixture's post-switch report so later captures race nothing.
#[cfg(feature = "test-fixtures")]
fn wait_for_pane_text(server: &IsolatedTmuxServer, name: &str, needle: &str, timeout: Duration) {
    let started = Instant::now();
    while started.elapsed() < timeout {
        if let Some(pane) = pane_id_by_name(server, name) {
            let cap = server.tmux(&["capture-pane", "-t", &pane, "-p"]);
            if cap.status == 0 && cap.stdout.contains(needle) {
                return;
            }
        }
        thread::sleep(Duration::from_millis(100));
    }
    panic!("pane {name} did not render {needle:?} within {timeout:?}");
}

/// Poll the visible pane until it no longer contains `needle`.
#[cfg(feature = "test-fixtures")]
fn wait_for_pane_text_absent(
    server: &IsolatedTmuxServer,
    name: &str,
    needle: &str,
    timeout: Duration,
) {
    let started = Instant::now();
    while started.elapsed() < timeout {
        if let Some(pane) = pane_id_by_name(server, name) {
            let cap = server.tmux(&["capture-pane", "-t", &pane, "-p"]);
            if cap.status == 0 && !cap.stdout.contains(needle) {
                return;
            }
        }
        thread::sleep(Duration::from_millis(100));
    }
    panic!("pane {name} still rendered {needle:?} after {timeout:?}");
}

/// The current visible text of a registered pane.
#[cfg(feature = "test-fixtures")]
fn capture_pane_text(server: &IsolatedTmuxServer, name: &str) -> String {
    let pane = pane_id_by_name(server, name).expect("pane should exist");
    let cap = server.tmux(&["capture-pane", "-t", &pane, "-p"]);
    cap.assert_success("capture pane");
    cap.stdout
}

/// Switch the fixture's live screen, then wait until both tmux's `alternate_on`
/// and the fixture's rendered state reflect the switch.
#[cfg(feature = "test-fixtures")]
fn set_fake_tui_alternate(server: &IsolatedTmuxServer, name: &str, on: bool) {
    let (command, expected_flag, rendered) = if on {
        ("alt", true, "tt-fake-tui: on the alternate screen")
    } else {
        ("normal", false, "tt-fake-tui: on the normal screen")
    };
    fake_tui_command(server, name, command);
    wait_for_alternate_on(server, name, expected_flag, Duration::from_secs(5));
    wait_for_pane_text(server, name, rendered, Duration::from_secs(5));
}

/// The documented concise rendering of a raw capture: `capture-pane -p` emits
/// no ANSI, so this trims each line's trailing whitespace and drops trailing
/// blank lines. Used as the independent pre-change expected value for concise
/// stdout (the fixture emits no idle-prompt-only lines, so the concise
/// duplicate collapse does not apply).
#[cfg(feature = "test-fixtures")]
fn expected_concise(raw: &str) -> String {
    let mut lines: Vec<&str> = raw.lines().map(str::trim_end).collect();
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

/// Poll the named pane's live `bracket_paste_flag` until it matches `expected`.
/// A fixture that enables bracketed paste flips this when tmux processes its
/// `\x1b[?2004h`, which may trail the ready banner by one poll.
#[cfg(feature = "test-fixtures")]
fn wait_for_bracket_paste_flag(
    server: &IsolatedTmuxServer,
    name: &str,
    expected: bool,
    timeout: Duration,
) {
    let expected_flag = if expected { "1" } else { "0" };
    let started = Instant::now();
    while started.elapsed() < timeout {
        if let Some(pane) = pane_id_by_name(server, name) {
            let out = server.tmux(&[
                "display-message",
                "-p",
                "-t",
                &pane,
                "#{bracket_paste_flag}",
            ]);
            if out.status == 0 && out.stdout.trim() == expected_flag {
                return;
            }
        }
        thread::sleep(Duration::from_millis(50));
    }
    panic!("pane {name} did not reach bracket_paste_flag={expected_flag} within {timeout:?}");
}

/// One framed record from the fixture's `--report` file.
#[cfg(feature = "test-fixtures")]
#[derive(Debug)]
struct ReportEvent {
    kind: String,
    bytes: Vec<u8>,
}

/// Parse the fixture's length-framed report: a `"<kind> <len>\n"` header followed
/// by exactly `len` bytes. A trailing partial frame is ignored so a poll can read
/// the file while the fixture is still writing.
#[cfg(feature = "test-fixtures")]
fn read_report(path: &std::path::Path) -> Vec<ReportEvent> {
    let data = std::fs::read(path).unwrap_or_default();
    let mut events = Vec::new();
    let mut rest: &[u8] = &data;
    while let Some(newline) = rest.iter().position(|&byte| byte == b'\n') {
        let Ok(header) = std::str::from_utf8(&rest[..newline]) else {
            break;
        };
        let mut parts = header.split(' ');
        let Some(kind) = parts.next() else { break };
        let Some(len) = parts.next().and_then(|len| len.parse::<usize>().ok()) else {
            break;
        };
        let body_start = newline + 1;
        if rest.len() < body_start + len {
            break;
        }
        events.push(ReportEvent {
            kind: kind.to_owned(),
            bytes: rest[body_start..body_start + len].to_vec(),
        });
        rest = &rest[body_start + len..];
    }
    events
}

/// Poll the report until `predicate` holds, returning the events seen. Used
/// because the fixture writes the report asynchronously with respect to the
/// `prompt` process exiting.
#[cfg(feature = "test-fixtures")]
fn wait_for_report<F>(path: &std::path::Path, timeout: Duration, predicate: F) -> Vec<ReportEvent>
where
    F: Fn(&[ReportEvent]) -> bool,
{
    let started = Instant::now();
    loop {
        let events = read_report(path);
        if predicate(&events) {
            return events;
        }
        if started.elapsed() > timeout {
            let summary: Vec<String> = events
                .iter()
                .map(|event| format!("{}:{}", event.kind, event.bytes.len()))
                .collect();
            panic!(
                "report at {path:?} did not satisfy the predicate within {timeout:?}; events: \
                 {summary:?}"
            );
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// Assert tmux shows no buffer carrying the prompt transport's name.
#[cfg(feature = "test-fixtures")]
fn assert_no_prompt_buffer(server: &IsolatedTmuxServer) {
    let out = server.tmux(&["list-buffers"]);
    assert_eq!(
        out.status, 0,
        "tmux list-buffers failed: stdout={:?} stderr={:?}",
        out.stdout, out.stderr
    );
    assert!(
        !out.stdout.contains("tmux-tools-prompt"),
        "a prompt buffer leaked into the paste ring: {:?}",
        out.stdout
    );
}

/// A payload larger than tmux's `send-keys` argument ceiling (measured between
/// 16000 accepted and 20000 rejected) and containing embedded newlines.
#[cfg(feature = "test-fixtures")]
fn large_multiline_prompt() -> String {
    let mut text = String::from("PROMPT-BEGIN\n");
    let mut index = 0;
    while text.len() < 24_000 {
        text.push_str(&format!(
            "payload-line-{index:05} abcdefghijklmnopqrstuvwxyz\n"
        ));
        index += 1;
    }
    text.push_str("PROMPT-END");
    text
}

/// A fake `tmux` that fails one subcommand and delegates everything else to the
/// real binary, so a test can inject a transport failure after `load-buffer`.
#[cfg(feature = "test-fixtures")]
fn tmux_wrapper_failing(subcommand: &str) -> String {
    format!(
        "#!/bin/sh\n\
         if [ \"$1\" = \"{subcommand}\" ]; then\n\
         \techo \"injected {subcommand} failure\" >&2\n\
         \texit 1\n\
         fi\n\
         exec '{}' \"$@\"\n",
        real_tmux_path()
    )
}

/// A fake `tmux` that, after a successful `load-buffer`, turns the target pane's
/// live bracketed-paste flag off (by telling the fixture to emit
/// `\x1b[?2004l`) and waits until tmux reflects it. This makes the flag read
/// that happens after `load-buffer` see a clear flag deterministically,
/// exercising the refusal that must happen between load and paste.
#[cfg(feature = "test-fixtures")]
fn tmux_wrapper_flipping_bracket_paste(pane_id: &str) -> String {
    let real = real_tmux_path();
    format!(
        "#!/bin/sh\n\
         REAL='{real}'\n\
         if [ \"$1\" = \"load-buffer\" ]; then\n\
         \t\"$REAL\" \"$@\" || exit $?\n\
         \t\"$REAL\" send-keys -t '{pane_id}' -l 'bracket off'\n\
         \t\"$REAL\" send-keys -t '{pane_id}' Enter\n\
         \ti=0\n\
         \twhile [ $i -lt 100 ]; do\n\
         \t\tflag=$(\"$REAL\" display-message -p -t '{pane_id}' '#{{bracket_paste_flag}}')\n\
         \t\t[ \"$flag\" = \"0\" ] && break\n\
         \t\ti=$((i+1))\n\
         \t\tsleep 0.02\n\
         \tdone\n\
         \texit 0\n\
         fi\n\
         exec \"$REAL\" \"$@\"\n"
    )
}

/// A fake `tmux` that records a successful `load-buffer` and then fails the next
/// `display-message`, so a test can make the post-load `bracket_paste_flag` read
/// fail while leaving the earlier reads intact.
#[cfg(feature = "test-fixtures")]
fn tmux_wrapper_failing_post_load_flag_read(state_path: &std::path::Path) -> String {
    let real = real_tmux_path();
    let state = state_path.display();
    format!(
        "#!/bin/sh\n\
         REAL='{real}'\n\
         STATE='{state}'\n\
         if [ \"$1\" = \"load-buffer\" ]; then\n\
         \t\"$REAL\" \"$@\" || exit $?\n\
         \t: > \"$STATE\"\n\
         \texit 0\n\
         fi\n\
         if [ \"$1\" = \"display-message\" ] && [ -f \"$STATE\" ]; then\n\
         \techo \"injected post-load flag read failure\" >&2\n\
         \texit 1\n\
         fi\n\
         exec \"$REAL\" \"$@\"\n"
    )
}

/// P4: `--all` against a pane on the alternate screen leaves raw and concise
/// stdout byte-identical and reports the ceiling on stderr.
#[cfg(feature = "test-fixtures")]
#[test]
fn capture_all_on_alternate_screen_keeps_stdout_and_warns_on_stderr() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let name = format!("capture-alt-{}", std::process::id());

    launch_fake_tui(&server, &name);
    set_fake_tui_alternate(&server, &name, true);

    let pane = pane_id_by_name(&server, &name).expect("fixture pane should exist");
    // Independent oracle: tmux's own full-history capture is exactly what
    // `capture --all --format raw` printed before this change.
    let expected_raw = server.tmux(&["capture-pane", "-p", "-S", "-", "-t", &pane]);
    expected_raw.assert_success("tmux capture-pane -p -S -");

    let raw = server.cli(&["capture", "--target", &name, "--all", "--format", "raw"]);
    raw.assert_success("capture --all raw");
    assert_eq!(
        raw.stdout, expected_raw.stdout,
        "raw stdout must stay byte-identical to the pre-change full-history capture"
    );
    assert!(
        raw.stderr.contains("full history is unavailable")
            && raw.stderr.to_lowercase().contains("alternate screen"),
        "raw stderr should carry the alternate-screen ceiling notice; got: {:?}",
        raw.stderr
    );
    assert!(
        !raw.stdout.contains("full history"),
        "the notice must not leak into raw stdout; got: {:?}",
        raw.stdout
    );

    let concise = server.cli(&["capture", "--target", &name, "--all", "--format", "concise"]);
    concise.assert_success("capture --all concise");
    assert_eq!(
        concise.stdout,
        expected_concise(&expected_raw.stdout),
        "concise stdout must stay byte-identical to the pre-change concise rendering"
    );
    assert!(
        concise.stderr.contains("full history is unavailable")
            && concise.stderr.to_lowercase().contains("alternate screen"),
        "concise stderr should carry the ceiling notice; got: {:?}",
        concise.stderr
    );
    assert!(
        !concise.stdout.contains("full history"),
        "the notice must not leak into concise stdout; got: {:?}",
        concise.stdout
    );
}

/// P4: JSON gains a structured field saying scrollback is unavailable.
#[cfg(feature = "test-fixtures")]
#[test]
fn capture_all_on_alternate_screen_reports_scrollback_unavailable_in_json() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let name = format!("capture-alt-json-{}", std::process::id());

    launch_fake_tui(&server, &name);
    set_fake_tui_alternate(&server, &name, true);

    let out = server.cli(&["capture", "--target", &name, "--all", "--format", "json"]);
    out.assert_success("capture --all json on alternate screen");
    let payload: serde_json::Value =
        serde_json::from_str(out.stdout.trim()).expect("capture JSON should parse");
    assert_eq!(
        payload
            .get("scrollback_available")
            .and_then(|v| v.as_bool()),
        Some(false),
        "alternate-screen JSON must say scrollback is unavailable; payload: {}",
        out.stdout
    );
    assert!(
        payload
            .get("lines")
            .and_then(|v| v.as_u64())
            .is_some_and(|lines| lines > 0),
        "capture JSON must still report its actual line count; payload: {}",
        out.stdout
    );
    assert!(
        out.stderr.is_empty(),
        "JSON reports the ceiling through its field, not stderr; got: {:?}",
        out.stderr
    );
}

/// P4: the determination reads live pane state, so entering the alternate
/// screen after launch turns the notice on and leaving it turns the notice off.
#[cfg(feature = "test-fixtures")]
#[test]
fn capture_all_tracks_live_alternate_screen_state() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let name = format!("capture-alt-live-{}", std::process::id());

    launch_fake_tui(&server, &name);

    // Each observation runs the human format (whose notice is on stderr) and
    // the JSON format (whose fact is the `scrollback_available` field).
    let observe = |ctx: &str| -> (String, serde_json::Value) {
        let human = server.cli(&["capture", "--target", &name, "--all"]);
        human.assert_success(ctx);
        let json = server.cli(&["capture", "--target", &name, "--all", "--format", "json"]);
        json.assert_success(ctx);
        assert!(
            json.stderr.is_empty(),
            "{ctx}: JSON reports through its field, not stderr; got: {:?}",
            json.stderr
        );
        let payload = serde_json::from_str(json.stdout.trim()).expect("capture JSON should parse");
        (human.stderr, payload)
    };

    let (before_stderr, before) = observe("capture --all on the normal screen");
    assert!(
        before_stderr.is_empty(),
        "a normal-screen pane must not warn; got: {before_stderr:?}"
    );
    assert_eq!(
        before.get("scrollback_available").and_then(|v| v.as_bool()),
        Some(true),
        "a normal-screen pane can supply scrollback; payload: {before}"
    );

    set_fake_tui_alternate(&server, &name, true);

    let (entered_stderr, entered) = observe("capture --all after entering the alternate screen");
    assert!(
        entered_stderr.contains("full history is unavailable"),
        "entering the alternate screen after launch must produce the notice; got: {entered_stderr:?}"
    );
    assert_eq!(
        entered
            .get("scrollback_available")
            .and_then(|v| v.as_bool()),
        Some(false),
        "entering the alternate screen must flag scrollback unavailable; payload: {entered}"
    );

    set_fake_tui_alternate(&server, &name, false);

    let (left_stderr, left) = observe("capture --all after leaving the alternate screen");
    assert!(
        left_stderr.is_empty(),
        "leaving the alternate screen must silence the notice; got: {left_stderr:?}"
    );
    assert_eq!(
        left.get("scrollback_available").and_then(|v| v.as_bool()),
        Some(true),
        "leaving the alternate screen must not say scrollback is unavailable; payload: {left}"
    );
}

/// P4: a `--lines N` shortfall is not a structural ceiling and stays silent;
/// the actual `lines` count still reports what was captured.
#[cfg(feature = "test-fixtures")]
#[test]
fn capture_lines_shortfall_stays_silent() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let name = format!("capture-lines-short-{}", std::process::id());

    launch_fake_tui(&server, &name);

    let requested = 200_u64;
    let out = server.cli(&[
        "capture",
        "--target",
        &name,
        "--lines",
        &requested.to_string(),
        "--format",
        "json",
    ]);
    out.assert_success("capture --lines on a short pane");
    assert!(
        out.stderr.is_empty(),
        "a --lines shortfall must stay silent; got: {:?}",
        out.stderr
    );

    let payload: serde_json::Value =
        serde_json::from_str(out.stdout.trim()).expect("capture JSON should parse");
    let actual = payload
        .get("lines")
        .and_then(|v| v.as_u64())
        .expect("capture JSON should report a numeric lines count");
    assert!(
        actual < requested,
        "the fixture pane should hold fewer than {requested} lines; got {actual}"
    );
    let output = payload
        .get("output")
        .and_then(|v| v.as_str())
        .expect("capture JSON should carry output");
    assert!(
        !output.trim().is_empty(),
        "the shortfall capture must not be empty; payload: {}",
        out.stdout
    );

    // Independent oracle: read the same pane's content directly from tmux
    // rather than trusting the response's own `output`/`lines` pair.
    let pane = pane_id_by_name(&server, &name).expect("fixture pane should exist");
    let range = format!("-{requested}");
    let oracle = server.tmux(&["capture-pane", "-t", &pane, "-p", "-S", &range, "-E", "-"]);
    oracle.assert_success("tmux capture-pane -p -S -200 -E -");
    let oracle_lines = oracle.stdout.trim_end().lines().count() as u64;
    assert!(
        oracle_lines > 0,
        "the independent tmux capture should be non-empty; got: {:?}",
        oracle.stdout
    );
    assert_eq!(
        actual, oracle_lines,
        "reported lines must match an independent tmux capture of the fixture pane"
    );
    assert!(
        payload.get("scrollback_available").is_none(),
        "a --lines capture makes no scrollback claim; payload: {}",
        out.stdout
    );

    let raw = server.cli(&[
        "capture",
        "--target",
        &name,
        "--lines",
        &requested.to_string(),
        "--format",
        "raw",
    ]);
    raw.assert_success("capture --lines raw on a short pane");
    assert!(
        raw.stderr.is_empty(),
        "a --lines shortfall must stay silent in raw format too; got: {:?}",
        raw.stderr
    );
}

/// `--bare` opts out of the wrap. The pane should disappear once the launched
/// command exits.
#[test]
fn launch_bare_pane_closes_when_cmd_exits() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let pid = std::process::id();
    let name = format!("bare-{pid}");

    // `sleep 0.3` keeps the pane alive long enough for `launch` to register
    // `@tt-name` before tmux reaps it.
    let launched = server.cli(&[
        "launch",
        "--cmd",
        "sleep 0.3",
        "--bare",
        "--name",
        &name,
        "--format",
        "json",
    ]);
    launched.assert_success("launch --bare");

    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if pane_id_by_name(&server, &name).is_none() {
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }

    panic!(
        "bare pane {name} should have closed after the command exited; \
         it was still listed after 3s"
    );
}

// ---------------------------------------------------------------------------
// P2/P3 — surface model, selection, recording, and the pane-state classifier.
//
// These tests drive the feature-gated `tt-fake-tui` fixture and inject a
// throwaway `agents.toml` through `XDG_CONFIG_HOME`, so they compile and run
// only under the documented `--features test-fixtures` command.
// ---------------------------------------------------------------------------

#[cfg(feature = "test-fixtures")]
struct AgentsConfig {
    dir: std::path::PathBuf,
}

#[cfg(feature = "test-fixtures")]
impl AgentsConfig {
    fn new() -> Self {
        let suffix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("tt-agents-{}-{suffix}", std::process::id()));
        std::fs::create_dir_all(dir.join("tmux-tools")).unwrap();
        Self { dir }
    }

    fn xdg(&self) -> &std::path::Path {
        &self.dir
    }

    fn write_agents_toml(&self, contents: &str) {
        std::fs::write(self.dir.join("tmux-tools").join("agents.toml"), contents).unwrap();
    }

    fn write_executable(&self, name: &str, body: &str) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;

        let path = self.dir.join(name);
        std::fs::write(&path, body).unwrap();
        let mut permissions = std::fs::metadata(&path).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&path, permissions).unwrap();
        path
    }
}

#[cfg(feature = "test-fixtures")]
impl Drop for AgentsConfig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[cfg(feature = "test-fixtures")]
fn pane_option(server: &IsolatedTmuxServer, name: &str, key: &str) -> String {
    let pane = pane_id_by_name(server, name).expect("pane should exist");
    let out = server.tmux(&["display-message", "-p", "-t", &pane, &format!("#{{{key}}}")]);
    out.assert_success("display pane option");
    out.stdout.trim().to_owned()
}

/// Wait with the injected registry and return `(reason, final_capture)`.
#[cfg(feature = "test-fixtures")]
fn wait_idle_json(
    server: &IsolatedTmuxServer,
    name: &str,
    xdg: &std::path::Path,
    extra: &[&str],
) -> (String, String) {
    let mut args = vec![
        "wait-idle",
        "--target",
        name,
        "--format",
        "json",
        "--timeout",
        "10",
    ];
    args.extend_from_slice(extra);
    let out = server.cli_env(&args, xdg);
    out.assert_success("wait-idle");
    let payload: serde_json::Value =
        serde_json::from_str(out.stdout.trim()).expect("wait-idle JSON should parse");
    (
        payload
            .get("reason")
            .and_then(|v| v.as_str())
            .expect("wait-idle JSON should carry reason")
            .to_owned(),
        payload
            .get("final_capture")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_owned(),
    )
}

/// The custom agent used by the default-resolution acceptance items: its default
/// surface (`flat`) is not its pre-surface rendering (`rich`), each surface renders a
/// distinguishable ready/busy footer through its own launch arguments, and `flat`
/// carries a validated pattern pair so it is actually promoted.
#[cfg(feature = "test-fixtures")]
fn surface_agent_toml() -> String {
    format!(
        r#"
[surfagent]
binary = "{fake}"
default_surface = "flat"
pre_surface_rendering = "rich"

[surfagent.surfaces.rich]
args = ["--ready", "RICH-SURFACE-READY", "--busy", "RICH-SURFACE-BUSY"]
ready_regex = "^tt-fake-tui: ready: RICH-SURFACE-READY$"

[surfagent.surfaces.flat]
args = ["--ready", "FLAT-SURFACE-READY", "--busy", "FLAT-SURFACE-BUSY"]
ready_regex = "^tt-fake-tui: ready: FLAT-SURFACE-READY$"
busy_regex = "^tt-fake-tui: busy: FLAT-SURFACE-BUSY$"
validated_version = "surfagent 1.0"

[surfagent.access.default]
args = []
"#,
        fake = FAKE_TUI_BIN
    )
}

#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_no_surface_settles_on_default_not_pre_surface() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    config.write_agents_toml(&surface_agent_toml());

    let name = format!("surface-default-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "surfagent",
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent surfagent on default surface");
    assert_eq!(pane_option(&server, &name, "@tt-surface"), "flat");
    wait_for_pane_ready(&server, &name, Duration::from_secs(5));

    let (reason, capture) = wait_idle_json(
        &server,
        &name,
        config.xdg(),
        &["--ready-stable-seconds", "0"],
    );
    assert_eq!(
        reason, "ready_matched",
        "the default surface's ready footer must match; capture: {capture:?}"
    );
    assert!(
        capture.contains("FLAT-SURFACE-READY"),
        "the default (flat) surface's footer must be on screen; capture: {capture:?}"
    );
    assert!(
        !capture.contains("RICH-SURFACE-READY"),
        "the pre-surface footer must not have been rendered; capture: {capture:?}"
    );
}

/// P2's promotion bar: a flat surface named as the default is only honored once it
/// carries a validated `ready_regex`/`busy_regex` pair stamped with the agent version.
/// Otherwise `spawn-agent` keeps the agent's former (pre-surface) default.
#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_falls_back_to_pre_surface_when_flat_default_is_not_validated() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    config.write_agents_toml(&format!(
        r#"
[unstamped]
binary = "{fake}"
default_surface = "flat"
pre_surface_rendering = "rich"

[unstamped.surfaces.rich]
args = ["--ready", "UNSTAMPED-RICH-READY", "--busy", "UNSTAMPED-RICH-BUSY"]
ready_regex = "^tt-fake-tui: ready: UNSTAMPED-RICH-READY$"

# Both patterns are present, but the surface carries no validated_version, so it is
# not promoted and does not become the default.
[unstamped.surfaces.flat]
args = ["--ready", "UNSTAMPED-FLAT-READY", "--busy", "UNSTAMPED-FLAT-BUSY"]
ready_regex = "^tt-fake-tui: ready: UNSTAMPED-FLAT-READY$"
busy_regex = "^tt-fake-tui: busy: UNSTAMPED-FLAT-BUSY$"

[unstamped.access.default]
args = []

[nobusy]
binary = "{fake}"
default_surface = "flat"
pre_surface_rendering = "rich"

[nobusy.surfaces.rich]
args = ["--ready", "NOBUSY-RICH-READY", "--busy", "NOBUSY-RICH-BUSY"]
ready_regex = "^tt-fake-tui: ready: NOBUSY-RICH-READY$"

# No busy_regex at all: the pair is incomplete, so the flat surface is not promoted.
[nobusy.surfaces.flat]
args = ["--ready", "NOBUSY-FLAT-READY", "--busy", "NOBUSY-FLAT-BUSY"]
ready_regex = "^tt-fake-tui: ready: NOBUSY-FLAT-READY$"
validated_version = "nobusy 1.0"

[nobusy.access.default]
args = []
"#,
        fake = FAKE_TUI_BIN
    ));

    for (agent, marker, missing) in [
        ("unstamped", "UNSTAMPED", "validated_version"),
        ("nobusy", "NOBUSY", "busy_regex"),
    ] {
        let name = format!("surface-fallback-{agent}-{}", std::process::id());

        let spawn = server.cli_env(
            &[
                "spawn-agent",
                agent,
                "--split",
                "v",
                "--bare",
                "--name",
                &name,
                "--format",
                "json",
            ],
            config.xdg(),
        );
        spawn.assert_success("spawn-agent on an unvalidated flat default");
        assert_eq!(
            pane_option(&server, &name, "@tt-surface"),
            "rich",
            "{agent}: an unvalidated flat default must fall back to the pre-surface rendering"
        );
        assert!(
            spawn.stderr.contains("warning:")
                && spawn.stderr.contains("default_surface \"flat\"")
                && spawn.stderr.contains("recording \"rich\""),
            "{agent}: the declared default must be reported as replaced; stderr: {:?}",
            spawn.stderr
        );
        assert!(
            spawn.stderr.contains(missing),
            "{agent}: the warning must name the missing {missing}; stderr: {:?}",
            spawn.stderr
        );

        wait_for_pane_ready(&server, &name, Duration::from_secs(5));
        let (reason, capture) = wait_idle_json(
            &server,
            &name,
            config.xdg(),
            &["--ready-stable-seconds", "0"],
        );
        assert_eq!(
            reason, "ready_matched",
            "{agent}: the pre-surface rendering's own pattern must match; capture: {capture:?}"
        );
        assert!(
            capture.contains(&format!("{marker}-RICH-READY")),
            "{agent}: the pre-surface footer must be rendered; capture: {capture:?}"
        );
        assert!(
            !capture.contains(&format!("{marker}-FLAT-READY")),
            "{agent}: the unpromoted flat rendering must not have launched; capture: {capture:?}"
        );
    }
}

#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_records_surface_and_marks_caller_args_unvalidated() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    config.write_agents_toml(&surface_agent_toml());

    // A named surface that supplies its own launch arguments is still validated.
    let named = format!("surface-named-{}", std::process::id());
    let caller = format!("surface-caller-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "surfagent",
            "--surface",
            "rich",
            "--bare",
            "--name",
            &named,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent with --surface rich");
    assert_eq!(pane_option(&server, &named, "@tt-surface"), "rich");
    assert_eq!(
        pane_option(&server, &named, "@tt-surface-unvalidated"),
        "",
        "surface-supplied arguments must not set the unvalidated mark"
    );

    // Caller-supplied trailing arguments mark the pane surface-unvalidated.
    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "surfagent",
            "--bare",
            "--name",
            &caller,
            "--",
            "--caller-supplied",
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent with trailing caller arguments");
    assert_eq!(pane_option(&server, &caller, "@tt-surface"), "flat");
    assert_eq!(
        pane_option(&server, &caller, "@tt-surface-unvalidated"),
        "1",
        "caller-supplied arguments must mark the pane surface-unvalidated"
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn pane_without_surface_record_resolves_to_pre_surface_rendering() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    config.write_agents_toml(&surface_agent_toml());

    let name = format!("surface-absent-{}", std::process::id());

    // Launch on the pre-surface rendering, then strip the record: only a pane created
    // before surfaces existed looks like this.
    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "surfagent",
            "--surface",
            "rich",
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent on rich surface");
    let pane = pane_id_by_name(&server, &name).expect("spawned pane should exist");
    let unset = server.tmux(&["set-option", "-p", "-u", "-t", &pane, "@tt-surface"]);
    unset.assert_success("unset @tt-surface");

    let (reason, capture) = wait_idle_json(
        &server,
        &name,
        config.xdg(),
        &["--ready-stable-seconds", "0"],
    );
    assert_eq!(
        reason, "ready_matched",
        "an absent record must resolve to the pre-surface rendering; capture: {capture:?}"
    );
    assert!(
        capture.contains("RICH-SURFACE-READY"),
        "the pre-surface footer must be on screen; capture: {capture:?}"
    );
    assert!(
        !capture.contains("FLAT-SURFACE-READY"),
        "the default surface's footer must not be rendered; capture: {capture:?}"
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn pre_surface_agents_toml_binds_readiness_to_pre_surface_after_flat_promotion() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    // A promoted custom agent: its validated `flat` surface is the default, its
    // pre-surface rendering is `rich`, and an agent-level readiness override targets
    // the rich rendering. Built-in claude cannot play this role — its flat rendering
    // has no native patterns and stays unpromoted (see `builtin.rs`).
    let stub = config.write_executable(
        "binding-stub.sh",
        &format!(
            "#!/bin/sh\n\
             for arg in \"$@\"; do\n\
               if [ \"$arg\" = \"--flat-surface\" ]; then\n\
                 exec '{fake}' --ready FLAT-SHIPPED-READY --busy FLAT-SHIPPED-BUSY\n\
               fi\n\
             done\n\
             exec '{fake}' --ready RICH-OVERRIDE-READY --busy RICH-OVERRIDE-BUSY\n",
            fake = FAKE_TUI_BIN
        ),
    );
    // Pre-surface shape for the override: agent-level readiness fields, which bind to
    // `rich`, the pre-surface rendering — not to the promoted `flat` default.
    config.write_agents_toml(&format!(
        r#"
[bindingagent]
binary = "{stub}"
default_surface = "flat"
pre_surface_rendering = "rich"
ready_regex = "^tt-fake-tui: ready: RICH-OVERRIDE-READY$"
ready_lines = 1

[bindingagent.surfaces.rich]
args = []

[bindingagent.surfaces.flat]
args = ["--flat-surface"]
ready_regex = "^tt-fake-tui: ready: FLAT-SHIPPED-READY$"
busy_regex = "^tt-fake-tui: busy: FLAT-SHIPPED-BUSY$"
validated_version = "bindingagent 1.0"

[bindingagent.access.default]
args = []
"#,
        stub = stub.display()
    ));

    let flat = format!("promoted-flat-{}", std::process::id());
    let rich = format!("pre-surface-rich-{}", std::process::id());

    // No surface named: the promoted flat default is recorded, and its shipped pattern
    // — not the agent-level override — governs its readiness.
    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "bindingagent",
            "--split",
            "v",
            "--bare",
            "--name",
            &flat,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent bindingagent (promoted flat default)");
    assert_eq!(pane_option(&server, &flat, "@tt-surface"), "flat");
    assert!(
        !spawn.stderr.contains("warning:"),
        "a validated default must not warn; stderr: {:?}",
        spawn.stderr
    );
    let (reason, capture) = wait_idle_json(
        &server,
        &flat,
        config.xdg(),
        &["--ready-stable-seconds", "0"],
    );
    assert_eq!(
        reason, "ready_matched",
        "the promoted flat surface must keep its shipped pattern; capture: {capture:?}"
    );
    assert!(
        capture.contains("FLAT-SHIPPED-READY"),
        "the flat stub rendering must be on screen; capture: {capture:?}"
    );

    // The pre-surface rendering is still reachable and the agent-level override
    // governs it.
    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "bindingagent",
            "--surface",
            "rich",
            "--split",
            "v",
            "--bare",
            "--name",
            &rich,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent bindingagent --surface rich");
    assert_eq!(pane_option(&server, &rich, "@tt-surface"), "rich");
    let (reason, capture) = wait_idle_json(
        &server,
        &rich,
        config.xdg(),
        &["--ready-stable-seconds", "0"],
    );
    assert_eq!(
        reason, "ready_matched",
        "the pre-surface override must govern the pre-surface rendering; capture: {capture:?}"
    );
    assert!(
        capture.contains("RICH-OVERRIDE-READY"),
        "the rich stub rendering must be on screen; capture: {capture:?}"
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn pre_surface_custom_agent_without_surfaces_loads_and_governs_readiness() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    config.write_agents_toml(&format!(
        r#"
[precustom]
binary = "{fake}"
ready_regex = "^tt-fake-tui: ready on the normal screen$"
ready_lines = 1

[precustom.access.default]
args = []
"#,
        fake = FAKE_TUI_BIN
    ));

    let name = format!("precustom-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "precustom",
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent precustom");
    assert_eq!(pane_option(&server, &name, "@tt-surface"), "default");
    let (reason, capture) = wait_idle_json(
        &server,
        &name,
        config.xdg(),
        &["--ready-stable-seconds", "0"],
    );
    assert_eq!(
        reason, "ready_matched",
        "a synthesized surface must carry the agent-level readiness fields; capture: {capture:?}"
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn agents_toml_unvalidated_default_surface_warns_and_records_pre_surface() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    // Naming built-in claude's flat surface as the default fails P2's promotion bar —
    // `--ax-screen-reader` ships no validated ready/busy pair — so `spawn-agent` must
    // warn and record the pre-surface rendering (`rich`) instead.
    config.write_agents_toml(&format!(
        r#"
[claude]
binary = "{fake}"
default_surface = "flat"

[claude.access.default]
args = []
"#,
        fake = FAKE_TUI_BIN
    ));

    let name = format!("builtin-default-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "claude",
            "--split",
            "v",
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent claude with an overridden default");
    assert_eq!(
        pane_option(&server, &name, "@tt-surface"),
        "rich",
        "an unvalidated declared default must fall back to the pre-surface rendering"
    );
    assert!(
        spawn.stderr.contains("warning:"),
        "the silent replacement must become a warning; stderr: {:?}",
        spawn.stderr
    );
    assert!(
        spawn.stderr.contains("default_surface \"flat\"")
            && spawn.stderr.contains("recording \"rich\""),
        "the warning must name the declared default and the surface actually used; stderr: {:?}",
        spawn.stderr
    );
    assert!(
        spawn.stderr.contains("ready_regex") && spawn.stderr.contains("busy_regex"),
        "the warning must name the missing validation; stderr: {:?}",
        spawn.stderr
    );
}

/// H1: built-in claude's flat surface ships no native ready/busy chrome, so it is not
/// promoted and claude resolves and records its pre-surface rendering (`rich`) with no
/// surface named and no warning.
#[cfg(feature = "test-fixtures")]
#[test]
fn builtin_claude_no_surface_records_rich_pre_surface() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    // Only the binary is overridden; the built-in surfaces and default are unchanged.
    config.write_agents_toml(&format!("[claude]\nbinary = \"{FAKE_TUI_BIN}\"\n"));

    let name = format!("builtin-claude-rich-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "claude",
            "--split",
            "v",
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent claude with no surface named");
    assert_eq!(
        pane_option(&server, &name, "@tt-surface"),
        "rich",
        "an unpromoted flat surface must not become claude's default"
    );
    assert!(
        !spawn.stderr.contains("warning:"),
        "the shipped default needs no warning; stderr: {:?}",
        spawn.stderr
    );
}

/// ISSUE-260801-1310-03 acceptance: `spawn-agent --split window` from a calling pane
/// in a numeric-named session (`0`, which already has window `0`) creates the agent's
/// window in that session and records `@tt-agent`. Uses `tt-fake-tui` as the agent
/// binary, so no vendor agent is needed.
#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_split_window_from_numeric_session_lands_in_callers_session() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();
    let calling = new_session_pane(&server, "0");
    assert_eq!(
        window_indexes(&server, "0"),
        ["0"],
        "session 0 must have window 0"
    );

    let config = AgentsConfig::new();
    config.write_agents_toml(&format!("[claude]\nbinary = \"{FAKE_TUI_BIN}\"\n"));
    let name = format!("spawn-split-window-numeric-{}", std::process::id());

    let spawn = server.cli_from_pane(
        &[
            "spawn-agent",
            "claude",
            "--split",
            "window",
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        &calling,
        Some(config.xdg()),
    );
    let pane = launched_pane_id(
        &spawn,
        "spawn-agent --split window from a pane in session 0",
    );

    assert_eq!(
        tmux_format(&server, &pane, "#{session_id}"),
        tmux_format(&server, &calling, "#{session_id}"),
        "the agent's window must be in the calling pane's session 0"
    );
    assert_eq!(
        tmux_format(&server, &pane, "#{@tt-agent}"),
        "claude",
        "the created pane must carry @tt-agent"
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn wait_idle_falls_back_to_idle_detection_without_patterns() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    config.write_agents_toml(&format!(
        r#"
[nopattern]
binary = "{fake}"

[nopattern.surfaces.default]
args = []

[nopattern.access.default]
args = []
"#,
        fake = FAKE_TUI_BIN
    ));

    let agent_pane = format!("nopattern-{}", std::process::id());
    let launch_pane = format!("nopattern-launch-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "nopattern",
            "--bare",
            "--name",
            &agent_pane,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent nopattern");
    wait_for_pane_ready(&server, &agent_pane, Duration::from_secs(5));
    let (reason, _) = wait_idle_json(&server, &agent_pane, config.xdg(), &["--idle-seconds", "1"]);
    assert_eq!(
        reason, "idle",
        "a surface that supplies no patterns falls back to idle detection"
    );

    // A `launch` pane has no agent and therefore no surface: idle detection as well.
    let quoted = format!("'{}'", FAKE_TUI_BIN.replace('\'', "'\\''"));
    let launched = server.cli(&["launch", "--cmd", &quoted, "--name", &launch_pane, "--bare"]);
    launched.assert_success("launch fixture");
    wait_for_pane_ready(&server, &launch_pane, Duration::from_secs(5));
    let (reason, _) = wait_idle_json(
        &server,
        &launch_pane,
        config.xdg(),
        &["--idle-seconds", "1"],
    );
    assert_eq!(
        reason, "idle",
        "a launch pane with no surface falls back to idle detection"
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn builtin_single_surface_reads_resolved_readiness_fields() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    // The built-in cursor surface is replaced with fixture-renderable patterns so the
    // resolved single surface's readiness fields are exercised end to end.
    config.write_agents_toml(&format!(
        r#"
[cursor]
binary = "{fake}"

[cursor.surfaces.default]
args = ["--ready", "CURSOR-SURFACE-READY", "--busy", "CURSOR-SURFACE-BUSY"]
ready_regex = "^tt-fake-tui: ready: CURSOR-SURFACE-READY$"

[cursor.access.default]
args = []
"#,
        fake = FAKE_TUI_BIN
    ));

    let name = format!("builtin-cursor-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "cursor",
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent cursor");
    assert_eq!(pane_option(&server, &name, "@tt-surface"), "default");
    let (reason, _) = wait_idle_json(
        &server,
        &name,
        config.xdg(),
        &["--ready-stable-seconds", "0"],
    );
    assert_eq!(
        reason, "ready_matched",
        "cursor's single surface must carry the resolved readiness fields"
    );
}

// ---------------------------------------------------------------------------
// P6 — resume is surface-owned and fails loudly.
//
// `spawn-agent --resume <ID>` maps the identifier through the resolved
// surface's declared syntax and validates it against that surface's declared
// identifier shape before any pane is created. The resume argument the surface
// supplies does not mark the pane surface-unvalidated.
// ---------------------------------------------------------------------------

/// The `agents.toml` block README documents for `dsh`, extracted verbatim so the
/// test exercises exactly the surfaces the documentation declares.
#[cfg(feature = "test-fixtures")]
fn readme_dsh_surfaces_toml() -> String {
    let readme = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md"))
        .expect("README should be readable");
    let heading = readme
        .find("#### `dsh` surfaces")
        .expect("README should document the dsh surfaces");
    let after_heading = &readme[heading..];
    let fence_open = after_heading
        .find("```toml")
        .expect("the dsh section should open a toml fence")
        + "```toml".len();
    let body = &after_heading[fence_open..];
    let fence_close = body.find("```").expect("the dsh toml fence should close");
    body[..fence_close].to_owned()
}

/// The line the stub agent writes after every argument, so a reader can tell a
/// complete argv from a prefix of one still being appended.
#[cfg(feature = "test-fixtures")]
const ARGV_STUB_SENTINEL: &str = "__argv-stub-argv-complete__";

/// A stub agent that appends each received argument to `log`, one per line,
/// then a sentinel line marking the argv complete, then blocks so the pane
/// stays alive for registration assertions. It stands in for a real agent
/// binary, which the suite never launches.
#[cfg(feature = "test-fixtures")]
fn write_argv_stub(config: &AgentsConfig, log: &std::path::Path) -> std::path::PathBuf {
    config.write_executable(
        "argv-stub.sh",
        &format!(
            "#!/bin/sh\n\
             for arg in \"$@\"; do printf '%s\\n' \"$arg\" >> '{log}'; done\n\
             printf '%s\\n' '{sentinel}' >> '{log}'\n\
             exec sleep 300\n",
            log = log.display(),
            sentinel = ARGV_STUB_SENTINEL
        ),
    )
}

/// The complete arguments the stub agent reported, or `None` until it has
/// finished publishing them. A read that catches the log mid-append (the log
/// has no sentinel yet) is treated as not ready, so the returned arguments are
/// never a prefix of the real argv; the sentinel itself is excluded.
#[cfg(feature = "test-fixtures")]
fn argv_stub_args(log: &std::path::Path) -> Option<Vec<String>> {
    let contents = std::fs::read_to_string(log).ok()?;
    let mut args: Vec<String> = contents.lines().map(str::to_owned).collect();
    if args.last().map(String::as_str) != Some(ARGV_STUB_SENTINEL) {
        return None;
    }
    args.pop();
    Some(args)
}

/// Wait until the stub agent has reported its complete arguments.
#[cfg(feature = "test-fixtures")]
fn wait_for_argv_stub(log: &std::path::Path, timeout: Duration) -> Vec<String> {
    let started = Instant::now();
    while started.elapsed() < timeout {
        if let Some(args) = argv_stub_args(log) {
            return args;
        }
        thread::sleep(Duration::from_millis(50));
    }
    panic!(
        "stub agent never reported its arguments at {}",
        log.display()
    );
}

/// The position of `flag` in `args` and its immediate value.
#[cfg(feature = "test-fixtures")]
fn flag_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    let index = args.iter().position(|arg| arg == flag)?;
    args.get(index + 1).map(String::as_str)
}

#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_rejects_malformed_resume_identifier_without_a_pane() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let log = config.xdg().join("argv.log");
    let stub = write_argv_stub(&config, &log);
    config.write_agents_toml(&format!("[claude]\nbinary = \"{}\"\n", stub.display()));

    let name = format!("resume-bad-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "claude",
            "--resume",
            "not-a-session-id",
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    assert_ne!(
        spawn.status, 0,
        "a malformed resume identifier must fail; stdout: {:?}",
        spawn.stdout
    );
    assert!(
        spawn.stderr.contains("not-a-session-id"),
        "the failure must name the offending identifier; stderr: {:?}",
        spawn.stderr
    );
    assert!(
        !spawn.stderr.contains("unexpected argument"),
        "the --resume flag must be a real option; stderr: {:?}",
        spawn.stderr
    );
    assert!(
        pane_id_by_name(&server, &name).is_none(),
        "a malformed identifier must create no pane"
    );
    assert!(
        !log.exists(),
        "the agent binary must not be launched for a malformed identifier"
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_maps_resume_through_surface_syntax_without_unvalidated_mark() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let log = config.xdg().join("argv.log");
    let stub = write_argv_stub(&config, &log);
    config.write_agents_toml(&format!("[claude]\nbinary = \"{}\"\n", stub.display()));

    let uuid = "0123abcd-4567-89ab-cdef-0123456789ab";
    let name = format!("resume-good-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "claude",
            "--surface",
            "rich",
            "--resume",
            uuid,
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent claude --resume <uuid>");

    let args = wait_for_argv_stub(&log, Duration::from_secs(5));
    assert_eq!(
        flag_value(&args, "--resume"),
        Some(uuid),
        "the launch command must carry the surface's resume syntax; argv: {args:?}"
    );
    assert_eq!(pane_option(&server, &name, "@tt-surface"), "rich");
    assert_eq!(
        pane_option(&server, &name, "@tt-surface-unvalidated"),
        "",
        "the surface-supplied resume argument must not mark the pane surface-unvalidated"
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_maps_resume_through_a_subcommand_syntax() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let log = config.xdg().join("argv.log");
    let stub = write_argv_stub(&config, &log);
    config.write_agents_toml(&format!("[codex]\nbinary = \"{}\"\n", stub.display()));

    let uuid = "0123abcd-4567-89ab-cdef-0123456789ab";
    let name = format!("resume-codex-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "codex",
            "--resume",
            uuid,
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent codex --resume <uuid>");

    let args = wait_for_argv_stub(&log, Duration::from_secs(5));
    assert_eq!(
        flag_value(&args, "resume"),
        Some(uuid),
        "the launch command must carry codex's positional resume syntax; argv: {args:?}"
    );
    assert_eq!(
        pane_option(&server, &name, "@tt-surface-unvalidated"),
        "",
        "the surface-supplied resume argument must not mark the pane surface-unvalidated"
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_rejects_resume_when_the_resolved_surface_declares_none() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let log = config.xdg().join("argv.log");
    let stub = write_argv_stub(&config, &log);
    config.write_agents_toml(&format!(
        r#"
[noresume]
binary = "{stub}"

[noresume.surfaces.default]
args = []

[noresume.access.default]
args = []
"#,
        stub = stub.display()
    ));

    let name = format!("resume-none-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "noresume",
            "--resume",
            "0123abcd-4567-89ab-cdef-0123456789ab",
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    assert_ne!(
        spawn.status, 0,
        "resuming a surface that declares no resume syntax must fail"
    );
    assert!(
        spawn.stderr.contains("does not support resume"),
        "the failure must say the surface has no resume syntax; stderr: {:?}",
        spawn.stderr
    );
    assert!(
        !spawn.stderr.contains("unexpected argument"),
        "the --resume flag must be a real option; stderr: {:?}",
        spawn.stderr
    );
    assert!(
        pane_id_by_name(&server, &name).is_none(),
        "an unsupported resume must create no pane"
    );
    assert!(
        !log.exists(),
        "the agent binary must not be launched for an unsupported resume"
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn readme_dsh_rich_surface_rejects_identifier_outside_its_settled_shape() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    config.write_agents_toml(&readme_dsh_surfaces_toml());

    // A `dsh` stub earlier on PATH than any real binary: if validation were bypassed,
    // it would record that a live `dsh` had been launched.
    let dsh_log = config.xdg().join("dsh.log");
    config.write_executable(
        "dsh",
        &format!(
            "#!/bin/sh\nprintf 'launched\\n' >> '{log}'\nexec sleep 300\n",
            log = dsh_log.display()
        ),
    );

    let name = format!("resume-dsh-{}", std::process::id());

    // `dshline-<uuid>` is the flat surface's shape, not the rich surface's; the rich
    // surface is selected explicitly (the README promotes the flat surface to default).
    // It must fail before any pane exists, so no live `dsh` binary is needed.
    let flat_shaped = "dshline-0123abcd-4567-89ab-cdef-0123456789ab";
    let spawn = server.cli_env_path(
        &[
            "spawn-agent",
            "dsh",
            "--surface",
            "rich",
            "--resume",
            flat_shaped,
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
        config.xdg(),
    );
    assert_ne!(
        spawn.status, 0,
        "an identifier outside the rich surface's shape must fail"
    );
    assert!(
        spawn.stderr.contains(flat_shaped),
        "the failure must name the identifier outside the rich surface's shape; stderr: {:?}",
        spawn.stderr
    );
    assert!(
        !spawn.stderr.contains("unexpected argument"),
        "the --resume flag must be a real option; stderr: {:?}",
        spawn.stderr
    );
    assert!(
        pane_id_by_name(&server, &name).is_none(),
        "no pane may be created when the identifier does not match the shape"
    );
    assert!(
        !dsh_log.exists(),
        "a rejected identifier must not launch the dsh binary"
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn readme_dsh_surfaces_accept_their_settled_resume_shapes() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    // A stub stands in for the real binary so the README-declared shapes can be
    // exercised end to end without a live `dsh`.
    // Each case keeps its pane until the server is torn down, so each needs its own
    // name.
    for (case, (surface, id)) in [
        ("rich", "session-0123abcd-4567-89ab-cdef-0123456789ab"),
        ("rich", "0123abcd-4567-89ab-cdef-0123456789ab"),
        ("flat", "dshline-0123abcd-4567-89ab-cdef-0123456789ab"),
    ]
    .into_iter()
    .enumerate()
    {
        let config = AgentsConfig::new();
        let log = config.xdg().join("argv.log");
        let stub = write_argv_stub(&config, &log);
        let toml = readme_dsh_surfaces_toml().replace(
            "binary = \"dsh\"",
            &format!("binary = \"{}\"", stub.display()),
        );
        config.write_agents_toml(&toml);

        let name = format!("resume-dsh-ok-{surface}-{case}-{}", std::process::id());

        let spawn = server.cli_env(
            &[
                "spawn-agent",
                "dsh",
                "--surface",
                surface,
                "--resume",
                id,
                "--bare",
                "--name",
                &name,
                "--format",
                "json",
            ],
            config.xdg(),
        );
        spawn.assert_success(&format!(
            "spawn-agent dsh --surface {surface} --resume {id}"
        ));

        let args = wait_for_argv_stub(&log, Duration::from_secs(5));
        assert_eq!(
            flag_value(&args, "--resume"),
            Some(id),
            "the README-documented {surface} surface must accept {id}; argv: {args:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// H1 — idle detection is the completion fallback whenever the classifier cannot
// decide (no patterns, no surface, or `unknown`), never overrides `busy`.
// ---------------------------------------------------------------------------

#[cfg(feature = "test-fixtures")]
#[test]
fn pattern_surface_without_ready_footer_settles_by_idle_detection() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    // The surface declares a pattern, but the fixture never renders a matching footer.
    // The classifier returns `unknown`, so idle detection must still complete the wait.
    config.write_agents_toml(&format!(
        r#"
[patternidle]
binary = "{fake}"

[patternidle.surfaces.default]
args = []
ready_regex = "^NEVER-MATCHES$"

[patternidle.access.default]
args = []
"#,
        fake = FAKE_TUI_BIN
    ));

    let name = format!("pattern-idle-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "patternidle",
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent patternidle");
    wait_for_pane_ready(&server, &name, Duration::from_secs(5));

    let (reason, capture) = wait_idle_json(&server, &name, config.xdg(), &["--idle-seconds", "1"]);
    assert_eq!(
        reason, "idle",
        "a pattern-bearing surface whose ready footer never matches must fall back to idle \
         detection; capture: {capture:?}"
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn busy_only_surface_settles_by_idle_detection_once_busy_footer_gone() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    config.write_agents_toml(&format!(
        r#"
[busyonly]
binary = "{fake}"

[busyonly.surfaces.default]
args = ["--busy", "BUSY-ONLY"]
busy_regex = "tt-fake-tui: busy: BUSY-ONLY"

[busyonly.access.default]
args = []
"#,
        fake = FAKE_TUI_BIN
    ));

    let name = format!("busy-only-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "busyonly",
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent busyonly");
    wait_for_pane_ready(&server, &name, Duration::from_secs(5));

    // Show the busy footer, then clear it: the fixture redraws a single footer row, so a
    // state report removes the active busy footer.
    fake_tui_command(&server, &name, "busy");
    wait_for_pane_text(&server, &name, "busy: BUSY-ONLY", Duration::from_secs(5));
    fake_tui_command(&server, &name, "normal");
    wait_for_pane_text_absent(&server, &name, "busy: BUSY-ONLY", Duration::from_secs(5));

    let (reason, capture) = wait_idle_json(&server, &name, config.xdg(), &["--idle-seconds", "1"]);
    assert_eq!(
        reason, "idle",
        "a busy-only surface with no busy footer on screen classifies unknown and must settle \
         by idle detection; capture: {capture:?}"
    );
    assert!(
        !capture.contains("BUSY-ONLY"),
        "the busy footer must be gone before idle completes; capture: {capture:?}"
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn static_busy_footer_does_not_settle_as_idle() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    config.write_agents_toml(&format!(
        r#"
[busystatic]
binary = "{fake}"

[busystatic.surfaces.default]
args = ["--busy", "STATIC-BUSY"]
busy_regex = "tt-fake-tui: busy: STATIC-BUSY"

[busystatic.access.default]
args = []
"#,
        fake = FAKE_TUI_BIN
    ));

    let name = format!("busy-static-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "busystatic",
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent busystatic");
    wait_for_pane_ready(&server, &name, Duration::from_secs(5));

    fake_tui_command(&server, &name, "busy");
    wait_for_pane_text(&server, &name, "busy: STATIC-BUSY", Duration::from_secs(5));

    // `wait_idle_json` pins `--timeout 10`, so build the shorter-timeout invocation here.
    let out = server.cli_env(
        &[
            "wait-idle",
            "--target",
            &name,
            "--format",
            "json",
            "--idle-seconds",
            "1",
            "--timeout",
            "2",
        ],
        config.xdg(),
    );
    out.assert_success("wait-idle static busy");
    let payload: serde_json::Value =
        serde_json::from_str(out.stdout.trim()).expect("wait-idle JSON should parse");
    let reason = payload
        .get("reason")
        .and_then(|v| v.as_str())
        .expect("wait-idle JSON should carry reason");
    assert_eq!(
        reason, "timed_out",
        "a static busy footer classifies busy and must suppress idle detection until timeout; \
         stdout: {}",
        out.stdout
    );
}

// ---------------------------------------------------------------------------
// M1 — a present record that names an unknown surface resolves to no surface.
// ---------------------------------------------------------------------------

#[cfg(feature = "test-fixtures")]
#[test]
fn stale_recorded_surface_resolves_to_no_surface() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    config.write_agents_toml(&surface_agent_toml());

    let name = format!("surface-stale-{}", std::process::id());

    // Launch on the rich rendering, whose ready footer is on screen, then point the record at
    // a surface the registry does not have. The record must not be reinterpreted as the
    // pre-surface rendering (which would apply the rich patterns).
    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "surfagent",
            "--surface",
            "rich",
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent surfagent on rich surface");
    wait_for_pane_ready(&server, &name, Duration::from_secs(5));
    let pane = pane_id_by_name(&server, &name).expect("spawned pane should exist");
    let stale = server.tmux(&["set-option", "-p", "-t", &pane, "@tt-surface", "gone"]);
    stale.assert_success("point @tt-surface at a missing surface");

    let (reason, capture) = wait_idle_json(&server, &name, config.xdg(), &["--idle-seconds", "1"]);
    assert_eq!(
        reason, "idle",
        "a record naming an unknown surface must resolve to no surface and use idle detection, \
         never another rendering's patterns; capture: {capture:?}"
    );
    assert!(
        capture.contains("RICH-SURFACE-READY"),
        "the rich footer stays on screen but must be ignored; capture: {capture:?}"
    );
}

// ---------------------------------------------------------------------------
// M2 — `prompt` validates surface patterns before it sends anything.
// ---------------------------------------------------------------------------

#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_invalid_surface_regex_sends_nothing() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    config.write_agents_toml(&format!(
        r#"
[badsurf]
binary = "{fake}"

[badsurf.surfaces.default]
args = ["--ready", "BAD-READY"]
busy_regex = "(unclosed"

[badsurf.access.default]
args = []
"#,
        fake = FAKE_TUI_BIN
    ));

    let name = format!("prompt-badregex-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "badsurf",
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent badsurf");
    wait_for_pane_ready(&server, &name, Duration::from_secs(5));

    // The surface's `busy_regex` is invalid. `prompt` must fail while resolving patterns,
    // before it sends the text, so a retry cannot submit the prompt twice.
    let text = "SHOULD-NOT-BE-SENT";
    let out = server.cli_env(&["prompt", "--target", &name, text], config.xdg());
    assert_ne!(
        out.status, 0,
        "prompt with an invalid surface regex must fail; stdout: {}\nstderr: {}",
        out.stdout, out.stderr
    );
    let capture = capture_pane_text(&server, &name);
    assert!(
        !capture.contains(text),
        "prompt must not deliver text when surface patterns fail to compile; capture: {capture:?}"
    );
}

// ---------------------------------------------------------------------------
// M3 — `tt-fake-tui` redraws one footer row, so ready→busy→ready leaves no stale
// footer behind.
// ---------------------------------------------------------------------------

#[cfg(feature = "test-fixtures")]
#[test]
fn fake_tui_redraws_single_footer_through_ready_busy_ready() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    config.write_agents_toml(&format!(
        r#"
[bothfoot]
binary = "{fake}"

[bothfoot.surfaces.default]
args = ["--ready", "BOTH-READY", "--busy", "BOTH-BUSY"]
ready_regex = "^tt-fake-tui: ready: BOTH-READY$"
busy_regex = "tt-fake-tui: busy: BOTH-BUSY"

[bothfoot.access.default]
args = []
"#,
        fake = FAKE_TUI_BIN
    ));

    let name = format!("both-footer-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "bothfoot",
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent bothfoot");
    wait_for_pane_ready(&server, &name, Duration::from_secs(5));
    wait_for_pane_text(&server, &name, "ready: BOTH-READY", Duration::from_secs(5));

    fake_tui_command(&server, &name, "busy");
    wait_for_pane_text(&server, &name, "busy: BOTH-BUSY", Duration::from_secs(5));
    let busy_capture = capture_pane_text(&server, &name);
    assert!(
        !busy_capture.contains("ready: BOTH-READY"),
        "the busy footer must replace the ready footer, not append below it; capture: \
         {busy_capture:?}"
    );

    fake_tui_command(&server, &name, "ready");
    wait_for_pane_text(&server, &name, "ready: BOTH-READY", Duration::from_secs(5));
    let ready_capture = capture_pane_text(&server, &name);
    assert!(
        !ready_capture.contains("busy: BOTH-BUSY"),
        "the ready footer must replace the busy footer, not append below it; capture: \
         {ready_capture:?}"
    );

    let (reason, capture) = wait_idle_json(
        &server,
        &name,
        config.xdg(),
        &["--ready-stable-seconds", "0"],
    );
    assert_eq!(
        reason, "ready_matched",
        "after ready→busy→ready the pane must classify idle on the ready footer; capture: \
         {capture:?}"
    );
}

// ---------------------------------------------------------------------------
// M4 — acceptance item 8 at the CLI for the built-in codex, cursor and agy
// surfaces, keeping each surface's shipped readiness fields.
// ---------------------------------------------------------------------------

#[cfg(feature = "test-fixtures")]
#[test]
fn builtin_codex_settles_by_idle_detection() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    // Only the launched binary is swapped; codex's built-in surface ships no readiness
    // patterns, so idle detection is the only completion signal.
    config.write_agents_toml(&format!(
        r#"
[codex]
binary = "{fake}"
"#,
        fake = FAKE_TUI_BIN
    ));

    let name = format!("builtin-codex-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "codex",
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent codex");
    assert_eq!(pane_option(&server, &name, "@tt-surface"), "default");
    wait_for_pane_ready(&server, &name, Duration::from_secs(5));

    let (reason, capture) = wait_idle_json(&server, &name, config.xdg(), &["--idle-seconds", "1"]);
    assert_eq!(
        reason, "idle",
        "codex ships no readiness patterns and must settle by idle detection; capture: {capture:?}"
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn builtin_cursor_shipped_ready_regex_matches_fixture_footer() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    // Only the binary is swapped: cursor's shipped ready_regex keys off its input-prompt
    // placeholder, which this stub renders verbatim.
    let cursor_stub = config.write_executable(
        "cursor-stub.sh",
        "#!/bin/sh\nprintf '  → Plan, search, build anything\\n'\nexec cat\n",
    );
    config.write_agents_toml(&format!(
        r#"
[cursor]
binary = "{stub}"
"#,
        stub = cursor_stub.display()
    ));

    let name = format!("builtin-cursor-shipped-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "cursor",
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent cursor");
    assert_eq!(pane_option(&server, &name, "@tt-surface"), "default");
    wait_for_pane_ready(&server, &name, Duration::from_secs(5));

    let (reason, capture) = wait_idle_json(
        &server,
        &name,
        config.xdg(),
        &["--ready-stable-seconds", "0"],
    );
    assert_eq!(
        reason, "ready_matched",
        "cursor's shipped ready_regex must match the fixture footer; capture: {capture:?}"
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn builtin_agy_shipped_ready_regex_matches_fixture_footer() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    // Only the binary is swapped: agy's shipped ready_regex keys off its bottom-line footer.
    let agy_stub = config.write_executable(
        "agy-stub.sh",
        "#!/bin/sh\nprintf '? for shortcuts\\n'\nexec cat\n",
    );
    config.write_agents_toml(&format!(
        r#"
[agy]
binary = "{stub}"
"#,
        stub = agy_stub.display()
    ));

    let name = format!("builtin-agy-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "agy",
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent agy");
    assert_eq!(pane_option(&server, &name, "@tt-surface"), "default");
    wait_for_pane_ready(&server, &name, Duration::from_secs(5));

    let (reason, capture) = wait_idle_json(
        &server,
        &name,
        config.xdg(),
        &["--ready-stable-seconds", "0"],
    );
    assert_eq!(
        reason, "ready_matched",
        "agy's shipped ready_regex must match the fixture footer; capture: {capture:?}"
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn builtin_cursor_quiet_pane_falls_back_to_idle() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    // cursor's shipped ready_regex never matches this quiet pane, so the classifier returns
    // unknown and idle detection must complete the wait (acceptance item 8 fallback).
    let quiet_stub = config.write_executable(
        "cursor-quiet.sh",
        "#!/bin/sh\nprintf 'working on it...\\n'\nexec cat\n",
    );
    config.write_agents_toml(&format!(
        r#"
[cursor]
binary = "{stub}"
"#,
        stub = quiet_stub.display()
    ));

    let name = format!("builtin-cursor-quiet-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "cursor",
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent cursor");
    wait_for_pane_ready(&server, &name, Duration::from_secs(5));

    let (reason, capture) = wait_idle_json(&server, &name, config.xdg(), &["--idle-seconds", "1"]);
    assert_eq!(
        reason, "idle",
        "a quiet pane whose shipped ready_regex does not match must fall back to idle detection; \
         capture: {capture:?}"
    );
}

// ---------------------------------------------------------------------------
// P1 — bracketed-paste transport: one prompt is one submission.
//
// `prompt` loads the text into a uniquely-named tmux buffer from stdin and
// pastes it with `paste-buffer -p -d`. The one-submission guarantee is keyed to
// the pane's live `bracket_paste_flag`, read immediately before pasting, and
// every outcome is reported on stderr (raw/concise) and as a JSON field.
// ---------------------------------------------------------------------------

#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_bracketed_paste_delivers_one_submission_and_reports_guaranteed() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let report = config.xdg().join("bracketed-report.bin");
    let name = format!("prompt-bracketed-{}", std::process::id());

    launch_fake_tui_with(&server, &name, &["--report", report.to_str().unwrap()]);
    wait_for_bracket_paste_flag(&server, &name, true, Duration::from_secs(5));

    let payload = large_multiline_prompt();
    assert!(
        payload.len() > 20_000,
        "the payload must exceed tmux's send-keys ceiling; got {} bytes",
        payload.len()
    );

    // JSON reports the structured outcome; the fixture's report is the oracle for
    // the text, never the pane's rendered bytes (tmux renders pastes itself).
    let json_out = server.cli_env(
        &[
            "prompt",
            "--target",
            &name,
            &payload,
            "--format",
            "json",
            "--idle-seconds",
            "0.5",
            "--timeout",
            "15",
        ],
        config.xdg(),
    );
    json_out.assert_success("prompt bracketed json");
    let parsed: serde_json::Value =
        serde_json::from_str(json_out.stdout.trim()).expect("prompt JSON should parse");
    assert_eq!(
        parsed["one_submission_delivery"].as_str(),
        Some("guaranteed"),
        "live bracketed paste must report a guaranteed one-submission delivery; payload: {}",
        json_out.stdout
    );

    let events = wait_for_report(&report, Duration::from_secs(5), |events| {
        events
            .iter()
            .filter(|event| event.kind == "submission")
            .count()
            == 1
    });
    let submissions: Vec<&ReportEvent> = events
        .iter()
        .filter(|event| event.kind == "submission")
        .collect();
    assert_eq!(
        submissions.len(),
        1,
        "one prompt must be exactly one submission; events: {events:?}"
    );
    assert_eq!(
        submissions[0].bytes.as_slice(),
        payload.as_bytes(),
        "the fixture's reported submission must match what was sent"
    );

    assert_no_prompt_buffer(&server);

    // Raw and concise carry the guarantee on stderr, where they have no field.
    let concise = server.cli_env(
        &[
            "prompt",
            "--target",
            &name,
            &payload,
            "--format",
            "concise",
            "--idle-seconds",
            "0.5",
            "--timeout",
            "15",
        ],
        config.xdg(),
    );
    concise.assert_success("prompt bracketed concise");
    assert!(
        concise
            .stderr
            .contains("one-submission delivery guaranteed"),
        "concise stderr should report the guarantee; got: {:?}",
        concise.stderr
    );

    let raw = server.cli_env(
        &[
            "prompt",
            "--target",
            &name,
            &payload,
            "--format",
            "raw",
            "--idle-seconds",
            "0.5",
            "--timeout",
            "15",
        ],
        config.xdg(),
    );
    raw.assert_success("prompt bracketed raw");
    assert!(
        raw.stderr.contains("one-submission delivery guaranteed"),
        "raw stderr should report the guarantee; got: {:?}",
        raw.stderr
    );

    // Three runs, three one-submission deliveries.
    wait_for_report(&report, Duration::from_secs(5), |events| {
        events
            .iter()
            .filter(|event| event.kind == "submission")
            .count()
            == 3
    });
    assert_no_prompt_buffer(&server);
}

#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_transport_failure_after_load_buffer_leaves_no_prompt_buffer() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let report = config.xdg().join("transport-report.bin");
    let name = format!("prompt-transport-failure-{}", std::process::id());

    launch_fake_tui_with(&server, &name, &["--report", report.to_str().unwrap()]);
    wait_for_bracket_paste_flag(&server, &name, true, Duration::from_secs(5));

    // Interpose a fake `tmux` that fails `paste-buffer`; `load-buffer` and the
    // buffer cleanup still reach the real server.
    config.write_executable("tmux", &tmux_wrapper_failing("paste-buffer"));

    let text = "transport failure payload\nsecond line\n";
    let out = server.cli_env_path(
        &[
            "prompt",
            "--target",
            &name,
            text,
            "--format",
            "json",
            "--idle-seconds",
            "0.5",
            "--timeout",
            "15",
        ],
        config.xdg(),
        config.xdg(),
    );

    assert_ne!(
        out.status, 0,
        "a transport failure must exit non-zero; stdout: {}\nstderr: {}",
        out.stdout, out.stderr
    );
    assert!(
        out.stderr.contains("injected paste-buffer failure"),
        "the original transport error must be reported unchanged; stderr: {:?}",
        out.stderr
    );

    let events = read_report(&report);
    assert!(
        !events.iter().any(|event| event.kind == "submission"),
        "paste-buffer failed, so no submission should have reached the fixture; events: {events:?}"
    );
    assert_no_prompt_buffer(&server);
}

#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_refuses_multiline_when_live_flag_clear_but_surface_declares_capability() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let report = config.xdg().join("refusal-report.bin");
    config.write_agents_toml(&format!(
        r#"
[refuser]
binary = "{fake}"

[refuser.surfaces.default]
args = ["--no-bracketed-paste", "--report", "{report}"]
bracketed_paste = true

[refuser.access.default]
args = []
"#,
        fake = FAKE_TUI_BIN,
        report = report.display()
    ));

    let name = format!("prompt-refusal-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "refuser",
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent refuser");
    assert_eq!(pane_option(&server, &name, "@tt-surface"), "default");
    wait_for_pane_ready(&server, &name, Duration::from_secs(5));
    wait_for_bracket_paste_flag(&server, &name, false, Duration::from_secs(5));

    let text = "first line\nsecond line\nthird line";

    // JSON reports the refusal field; the command still exits non-zero.
    let json_out = server.cli_env(
        &[
            "prompt",
            "--target",
            &name,
            text,
            "--format",
            "json",
            "--timeout",
            "15",
        ],
        config.xdg(),
    );
    assert_ne!(
        json_out.status, 0,
        "the refusal must exit non-zero; stdout: {}\nstderr: {}",
        json_out.stdout, json_out.stderr
    );
    let refusal: serde_json::Value =
        serde_json::from_str(json_out.stdout.trim()).expect("refusal JSON should parse");
    assert_eq!(
        refusal["one_submission_delivery"].as_str(),
        Some("refused"),
        "the JSON field must report the refusal; payload: {}",
        json_out.stdout
    );
    assert_host_tmux(&refusal, "prompt refusal");
    assert_single_host_key(&json_out.stdout, "prompt refusal");
    assert_host_state_null(&refusal, "prompt refusal");
    assert!(
        refusal.get("submit").is_none(),
        "a refusal submits nothing, so it must carry no submit: {}",
        json_out.stdout
    );
    assert!(
        json_out.stderr.to_lowercase().contains("refus"),
        "the refusal must be reported on stderr; got: {:?}",
        json_out.stderr
    );

    for format in ["concise", "raw"] {
        let out = server.cli_env(
            &[
                "prompt",
                "--target",
                &name,
                text,
                "--format",
                format,
                "--timeout",
                "15",
            ],
            config.xdg(),
        );
        assert_ne!(out.status, 0, "{format} refusal must exit non-zero");
        assert!(
            out.stderr.to_lowercase().contains("refus"),
            "{format} stderr must report the refusal; got: {:?}",
            out.stderr
        );
    }

    assert!(
        read_report(&report).is_empty(),
        "a refusal must not deliver anything to the fixture"
    );
    assert_no_prompt_buffer(&server);
}

#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_without_surface_and_no_bracketed_paste_delivers_and_reports_unavailable() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let report = config.xdg().join("unavailable-report.bin");
    let name = format!("prompt-unavailable-{}", std::process::id());

    launch_fake_tui_with(
        &server,
        &name,
        &["--no-bracketed-paste", "--report", report.to_str().unwrap()],
    );
    wait_for_bracket_paste_flag(&server, &name, false, Duration::from_secs(5));

    let text = "alpha line one\nbeta line two\ngamma line three";

    let json_out = server.cli_env(
        &[
            "prompt",
            "--target",
            &name,
            text,
            "--format",
            "json",
            "--idle-seconds",
            "0.5",
            "--timeout",
            "15",
        ],
        config.xdg(),
    );
    json_out.assert_success("prompt unavailable json");
    let parsed: serde_json::Value =
        serde_json::from_str(json_out.stdout.trim()).expect("prompt JSON should parse");
    assert_eq!(
        parsed["one_submission_delivery"].as_str(),
        Some("unavailable"),
        "a pane with no surface and no bracketed paste must report delivery unavailable; payload: {}",
        json_out.stdout
    );

    // Bracketed paste is off, so the payload arrives as ordinary lines (tmux
    // translates LF to CR). Each CR submits the line it terminates, so the
    // fixture still reports receiving every line.
    let events = wait_for_report(&report, Duration::from_secs(5), |events| {
        events
            .iter()
            .filter(|event| event.kind == "submission")
            .count()
            >= 3
    });
    let submissions: Vec<String> = events
        .iter()
        .filter(|event| event.kind == "submission")
        .map(|event| String::from_utf8_lossy(&event.bytes).into_owned())
        .collect();
    for line in ["alpha line one", "beta line two", "gamma line three"] {
        assert!(
            submissions.iter().any(|received| received == line),
            "the fixture should report receiving {line:?}; got: {submissions:?}"
        );
    }

    for format in ["concise", "raw"] {
        let out = server.cli_env(
            &[
                "prompt",
                "--target",
                &name,
                text,
                "--format",
                format,
                "--idle-seconds",
                "0.5",
                "--timeout",
                "15",
            ],
            config.xdg(),
        );
        out.assert_success(&format!("prompt unavailable {format}"));
        assert!(
            out.stderr.contains("one-submission delivery unavailable"),
            "{format} stderr must report delivery unavailable; got: {:?}",
            out.stderr
        );
    }

    assert_no_prompt_buffer(&server);
}

#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_empty_text_still_submits_with_enter_and_leaves_no_buffer() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let report = config.xdg().join("empty-report.bin");
    let name = format!("prompt-empty-{}", std::process::id());

    launch_fake_tui_with(&server, &name, &["--report", report.to_str().unwrap()]);
    wait_for_bracket_paste_flag(&server, &name, true, Duration::from_secs(5));

    // Empty text has no buffer to load; it must still submit with Enter and
    // report the live outcome instead of failing in paste-buffer.
    let out = server.cli_env(
        &[
            "prompt",
            "--target",
            &name,
            "",
            "--format",
            "json",
            "--idle-seconds",
            "0.5",
            "--timeout",
            "15",
        ],
        config.xdg(),
    );
    out.assert_success("prompt empty json");
    let parsed: serde_json::Value =
        serde_json::from_str(out.stdout.trim()).expect("prompt JSON should parse");
    assert_eq!(
        parsed["prompt_sent"].as_str(),
        Some(""),
        "the JSON must report the empty prompt; payload: {}",
        out.stdout
    );
    assert_eq!(
        parsed["one_submission_delivery"].as_str(),
        Some("guaranteed"),
        "the live bracketed paste flag must still be reported; payload: {}",
        out.stdout
    );

    // The fixture observes the Enter even though the composer was empty; nothing
    // is composed, so the report carries no submission.
    wait_for_pane_text(&server, &name, "tt-fake-tui: enter", Duration::from_secs(5));
    assert!(
        read_report(&report).is_empty(),
        "an empty prompt must not create a submission record"
    );

    assert_no_prompt_buffer(&server);
}

#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_refuses_when_flag_clears_between_load_and_paste() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let report = config.xdg().join("flip-report.bin");
    config.write_agents_toml(&format!(
        r#"
[flipper]
binary = "{fake}"

[flipper.surfaces.default]
args = ["--report", "{report}"]
bracketed_paste = true

[flipper.access.default]
args = []
"#,
        fake = FAKE_TUI_BIN,
        report = report.display()
    ));

    let name = format!("prompt-flip-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "flipper",
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent flipper");
    assert_eq!(pane_option(&server, &name, "@tt-surface"), "default");
    wait_for_pane_ready(&server, &name, Duration::from_secs(5));
    wait_for_bracket_paste_flag(&server, &name, true, Duration::from_secs(5));

    let pane = pane_id_by_name(&server, &name).expect("fixture pane should exist");
    config.write_executable("tmux", &tmux_wrapper_flipping_bracket_paste(&pane));

    // The pre-load read sees the flag set, so the prompt loads. The interposed
    // wrapper clears the flag during `load-buffer`; the read immediately before
    // pasting must now refuse and discard the loaded buffer.
    let text = "first line\nsecond line\n";
    let out = server.cli_env_path(
        &[
            "prompt",
            "--target",
            &name,
            text,
            "--format",
            "json",
            "--timeout",
            "15",
        ],
        config.xdg(),
        config.xdg(),
    );

    assert_ne!(
        out.status, 0,
        "the post-load refusal must exit non-zero; stdout: {}\nstderr: {}",
        out.stdout, out.stderr
    );
    let refusal: serde_json::Value =
        serde_json::from_str(out.stdout.trim()).expect("refusal JSON should parse");
    assert_eq!(
        refusal["one_submission_delivery"].as_str(),
        Some("refused"),
        "the refusal decided before pasting must be reported; payload: {}",
        out.stdout
    );
    assert!(
        out.stderr.to_lowercase().contains("refus"),
        "the refusal must be reported on stderr; got: {:?}",
        out.stderr
    );

    assert!(
        read_report(&report).is_empty(),
        "a refusal before pasting must deliver nothing to the fixture"
    );
    assert_no_prompt_buffer(&server);
}

#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_post_load_flag_read_failure_leaves_no_prompt_buffer() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let report = config.xdg().join("flag-read-report.bin");
    let name = format!("prompt-flag-read-failure-{}", std::process::id());

    launch_fake_tui_with(&server, &name, &["--report", report.to_str().unwrap()]);
    wait_for_bracket_paste_flag(&server, &name, true, Duration::from_secs(5));

    // Make only the `display-message` that follows `load-buffer` fail, so the
    // already-loaded buffer must be cleaned up on the error path.
    let state = config.xdg().join("flag-read-load-marker");
    config.write_executable("tmux", &tmux_wrapper_failing_post_load_flag_read(&state));

    let text = "post-load read failure payload\nsecond line\n";
    let out = server.cli_env_path(
        &[
            "prompt",
            "--target",
            &name,
            text,
            "--format",
            "json",
            "--timeout",
            "15",
        ],
        config.xdg(),
        config.xdg(),
    );

    assert_ne!(
        out.status, 0,
        "the failed post-load read must exit non-zero; stdout: {}\nstderr: {}",
        out.stdout, out.stderr
    );
    assert!(
        out.stderr.contains("injected post-load flag read failure"),
        "the original read error must be reported unchanged; stderr: {:?}",
        out.stderr
    );

    // Nothing was pasted, and the buffer loaded before the failed read is gone.
    let events = read_report(&report);
    assert!(
        !events.iter().any(|event| event.kind == "submission"),
        "no paste should have reached the fixture; events: {events:?}"
    );
    assert_no_prompt_buffer(&server);
}

// ---------------------------------------------------------------------------
// P7 — `prompt` returns from a pre-submission history mark and reports turn
// observation and completeness independently. Driven at the CLI seam against
// `tt-fake-tui`; session retention is observed on a test-owned tmux server that
// never touches the user's default or current one.
// ---------------------------------------------------------------------------

/// The `prompt --format json` argument vector, with caller-supplied `--idle-seconds`
/// and `--timeout` honoured instead of the defaults.
#[cfg(feature = "test-fixtures")]
fn prompt_json_args<'a>(name: &'a str, text: &'a str, extra: &'a [&'a str]) -> Vec<&'a str> {
    let mut args = vec!["prompt", "--target", name, text, "--format", "json"];
    if !extra.contains(&"--idle-seconds") {
        args.extend_from_slice(&["--idle-seconds", "0.5"]);
    }
    if !extra.contains(&"--timeout") {
        args.extend_from_slice(&["--timeout", "10"]);
    }
    args.extend_from_slice(extra);
    args
}

/// Run `prompt` with the injected registry and return the parsed JSON payload.
#[cfg(feature = "test-fixtures")]
fn prompt_json(
    server: &IsolatedTmuxServer,
    name: &str,
    text: &str,
    xdg: &std::path::Path,
    extra: &[&str],
) -> serde_json::Value {
    let args = prompt_json_args(name, text, extra);
    let out = server.cli_env(&args, xdg);
    out.assert_success("prompt json");
    serde_json::from_str(out.stdout.trim()).expect("prompt JSON should parse")
}

/// Like [`prompt_json`], but with `dir` prepended to `PATH` so a fake `tmux` can
/// rewrite the P7 probe.
#[cfg(feature = "test-fixtures")]
fn prompt_json_path(
    server: &IsolatedTmuxServer,
    name: &str,
    text: &str,
    xdg: &std::path::Path,
    extra: &[&str],
    dir: &std::path::Path,
) -> serde_json::Value {
    let args = prompt_json_args(name, text, extra);
    let out = server.cli_env_path(&args, xdg, dir);
    out.assert_success("prompt json");
    serde_json::from_str(out.stdout.trim()).expect("prompt JSON should parse")
}

/// Run `prompt` at a chosen format, returning the raw command output so a test can
/// inspect the stderr dimension notices.
#[cfg(feature = "test-fixtures")]
fn prompt_at_format(
    server: &IsolatedTmuxServer,
    name: &str,
    text: &str,
    format: &str,
    xdg: &std::path::Path,
) -> CmdOutput {
    server.cli_env(
        &[
            "prompt",
            "--target",
            name,
            text,
            "--format",
            format,
            "--idle-seconds",
            "0.5",
            "--timeout",
            "10",
        ],
        xdg,
    )
}

/// Like [`prompt_at_format`], but with `dir` prepended to `PATH` so a fake `tmux`
/// can rewrite the P7 probe.
#[cfg(feature = "test-fixtures")]
fn prompt_at_format_path(
    server: &IsolatedTmuxServer,
    name: &str,
    text: &str,
    format: &str,
    xdg: &std::path::Path,
    dir: &std::path::Path,
) -> CmdOutput {
    server.cli_env_path(
        &[
            "prompt",
            "--target",
            name,
            text,
            "--format",
            format,
            "--idle-seconds",
            "0.5",
            "--timeout",
            "10",
        ],
        xdg,
        dir,
    )
}

/// A registry with one `turn` agent whose surface carries distinguishable ready and
/// busy footers. `extra` appends fixture flags such as `--busy-on-submit`.
#[cfg(feature = "test-fixtures")]
fn observation_agents_toml(report: &std::path::Path, extra: &[&str]) -> String {
    let mut args = vec![
        "--ready".to_owned(),
        "TURN-READY".to_owned(),
        "--busy".to_owned(),
        "TURN-BUSY".to_owned(),
        "--report".to_owned(),
        report.display().to_string(),
    ];
    args.extend(extra.iter().map(|arg| (*arg).to_owned()));
    let args = args
        .iter()
        .map(|arg| format!("\"{arg}\""))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        r#"
[turn]
binary = "{fake}"

[turn.surfaces.default]
args = [{args}]
ready_regex = "^tt-fake-tui: ready: TURN-READY$"
busy_regex = "tt-fake-tui: busy: TURN-BUSY"

[turn.access.default]
args = []
"#,
        fake = FAKE_TUI_BIN,
    )
}

/// Spawn the `turn` observation agent bare and wait for its ready footer.
#[cfg(feature = "test-fixtures")]
fn spawn_turn_agent(
    server: &IsolatedTmuxServer,
    name: &str,
    config: &AgentsConfig,
    report: &std::path::Path,
    busy_on_submit: bool,
) {
    let extra: &[&str] = if busy_on_submit {
        &["--busy-on-submit"]
    } else {
        &[]
    };
    spawn_turn_agent_with(server, name, config, report, extra);
}

/// Spawn the `turn` observation agent bare with extra fixture flags.
#[cfg(feature = "test-fixtures")]
fn spawn_turn_agent_with(
    server: &IsolatedTmuxServer,
    name: &str,
    config: &AgentsConfig,
    report: &std::path::Path,
    extra: &[&str],
) {
    config.write_agents_toml(&observation_agents_toml(report, extra));
    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "turn",
            "--bare",
            "--name",
            name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent turn");
    wait_for_pane_text(server, name, "ready: TURN-READY", Duration::from_secs(5));
}

/// A registry with one `gate` agent whose readiness patterns the caller controls, so a
/// fixture capture can be made to match neither or both.
#[cfg(feature = "test-fixtures")]
fn gating_agents_toml(ready: &str, busy: &str) -> String {
    format!(
        r#"
[gate]
binary = "{fake}"

[gate.surfaces.default]
args = ["--ready", "GATE-FOOTER"]
ready_regex = "{ready}"
busy_regex = "{busy}"

[gate.access.default]
args = []
"#,
        fake = FAKE_TUI_BIN,
    )
}

/// How a fake `tmux` answers the P7 probe's `#{history_collected}` field.
#[cfg(feature = "test-fixtures")]
enum ProbeCounter<'a> {
    /// Strip the field and force `history_size`/`history_limit` to a floor-crossing
    /// `950`/`1000`, so the CLI takes the 90% fallback and reports incomplete.
    Absent,
    /// Strip the field and force `history_size`/`history_limit` below the 90% floor, so
    /// the CLI takes the fallback and reports complete.
    AbsentBelowFloor,
    /// Report a supported counter that never moves.
    Constant(u64),
    /// Report a strictly increasing counter persisted in the state file.
    Increment(&'a std::path::Path),
}

/// A fake `tmux` that rewrites the P7 probe's `#{history_collected}` field while
/// preserving the real `cursor_y`, `alternate_on` and `pane_width`, so both eviction paths are
/// exercised regardless of whether the host tmux provides the counter.
#[cfg(feature = "test-fixtures")]
fn tmux_wrapper_probe(counter: ProbeCounter<'_>) -> String {
    let real = real_tmux_path();
    let probe_body = match counter {
        ProbeCounter::Absent => "printf '%s\\n' \"950 1000 $3 $4 $5\"\n".to_owned(),
        ProbeCounter::AbsentBelowFloor => "printf '%s\\n' \"100 1000 $3 $4 $5\"\n".to_owned(),
        ProbeCounter::Constant(value) => format!("printf '%s\\n' \"$1 $2 $3 $4 $5 {value}\"\n"),
        ProbeCounter::Increment(state) => format!(
            "n=0\n[ -f '{state}' ] && n=$(cat '{state}')\nn=$((n+1))\nprintf '%s' \"$n\" > \
             '{state}'\nprintf '%s\\n' \"$1 $2 $3 $4 $5 $n\"\n",
            state = state.display(),
        ),
    };
    format!(
        "#!/bin/sh\n\
         REAL='{real}'\n\
         if [ \"$1\" = \"display-message\" ]; then\n\
         case \"$5\" in\n\
         *'#{{history_collected}}'*)\n\
         base=$(\"$REAL\" \"$1\" \"$2\" \"$3\" \"$4\" '#{{history_size}} #{{history_limit}} \
         #{{cursor_y}} #{{alternate_on}} #{{pane_width}}')\n\
         set -- $base\n\
         {probe_body}\
         exit 0 ;;\n\
         esac\n\
         fi\n\
         exec \"$REAL\" \"$@\"\n",
        real = real,
        probe_body = probe_body,
    )
}

/// Poll an isolated server's pane until its history contains `needle`.
#[cfg(feature = "test-fixtures")]
fn wait_for_isolated_pane_text(
    server: &IsolatedTmuxServer,
    name: &str,
    needle: &str,
    timeout: Duration,
) {
    let started = Instant::now();
    while started.elapsed() < timeout {
        if let Some(pane) = pane_id_by_name(server, name) {
            let cap = server.tmux(&["capture-pane", "-p", "-S", "-", "-t", &pane]);
            if cap.status == 0 && cap.stdout.contains(needle) {
                return;
            }
        }
        thread::sleep(Duration::from_millis(100));
    }
    panic!("isolated pane {name} did not render {needle:?} within {timeout:?}");
}

/// Acceptance: a multi-line prompt wider than the pane still returns the fixture's
/// response and a recognizable echo of the prompt. The pre-submission history mark
/// makes the anchor independent of the prompt's rendering, which the removed
/// text-anchored extractor could not do.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_returns_the_fixture_response_and_echo_for_a_wide_multiline_prompt() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let name = format!("p7-wide-{}", std::process::id());

    launch_fake_tui_with(&server, &name, &["--ready", "WIDE-READY", "--echo-submit"]);
    wait_for_bracket_paste_flag(&server, &name, true, Duration::from_secs(5));

    let payload = large_multiline_prompt();
    let out = prompt_at_format(&server, &name, &payload, "raw", config.xdg());
    out.assert_success("prompt wide multiline raw");

    assert!(
        out.stdout.contains("PROMPT-BEGIN"),
        "the result must contain a recognizable echo of the prompt; stdout: {:?}",
        out.stdout
    );
    assert!(
        out.stdout.contains("submission #1"),
        "the result must contain the fixture's response; stdout: {:?}",
        out.stdout
    );
}

/// Acceptance: distinctive normal-screen output above the submission point that the
/// turn does not redraw is absent from the result, even though it remains in history.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_excludes_unchanged_output_above_the_submission_point() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let name = format!("p7-preexisting-{}", std::process::id());

    launch_fake_tui_with(&server, &name, &["--ready", "PRE-READY", "--echo-submit"]);
    wait_for_bracket_paste_flag(&server, &name, true, Duration::from_secs(5));

    // Fill the pane with history above the submission point; line 1 is far above it.
    fake_tui_command(&server, &name, "lines 60");
    wait_for_pane_text(
        &server,
        &name,
        "tt-fake-tui: line 60",
        Duration::from_secs(5),
    );

    let out = prompt_at_format(&server, &name, "DISTINCT-PROMPT-ECHO", "raw", config.xdg());
    out.assert_success("prompt pre-existing raw");

    assert!(
        out.stdout.contains("DISTINCT-PROMPT-ECHO"),
        "the fingerprint echo must be present; stdout: {:?}",
        out.stdout
    );
    assert!(
        out.stdout.contains("submission #1"),
        "the fixture's response must be present; stdout: {:?}",
        out.stdout
    );
    assert!(
        !out.stdout.contains("tt-fake-tui: line 1\n"),
        "output from before submission that the turn did not redraw must be absent; stdout: {:?}",
        out.stdout
    );
}

/// Acceptance: a normal-screen fixture whose composer row is redrawn in place has its
/// echo start above the submission point, and the result still contains it and the
/// turn's output.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_keeps_an_echo_redrawn_above_the_submission_point() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let name = format!("p7-redraw-{}", std::process::id());

    // The ready footer is the composer row, directly above the cursor mark. Echoing
    // through it redraws the row that the pre-submission capture saw.
    launch_fake_tui_with(
        &server,
        &name,
        &["--ready", "REDRAW-READY", "--echo-submit"],
    );
    wait_for_bracket_paste_flag(&server, &name, true, Duration::from_secs(5));
    wait_for_pane_text(
        &server,
        &name,
        "ready: REDRAW-READY",
        Duration::from_secs(5),
    );

    let parsed = prompt_json(&server, &name, "REDRAW-ECHO-CONTENT", config.xdg(), &[]);
    let output = parsed["output_since_prompt"].as_str().unwrap_or_default();
    assert!(
        output.contains("REDRAW-ECHO-CONTENT"),
        "the redrawn echo must be kept; output: {output:?}"
    );
    assert!(
        output.contains("submission #1"),
        "the turn's output must be kept; output: {output:?}"
    );
}

/// Acceptance: a fixture on the alternate screen still returns the recognizable echo
/// of the prompt.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_on_the_alternate_screen_still_contains_the_echo() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let name = format!("p7-alt-echo-{}", std::process::id());

    launch_fake_tui_with(
        &server,
        &name,
        &["--ready", "ALT-ECHO-READY", "--echo-submit"],
    );
    wait_for_bracket_paste_flag(&server, &name, true, Duration::from_secs(5));
    set_fake_tui_alternate(&server, &name, true);

    let out = prompt_at_format(&server, &name, "ALT-SCREEN-ECHO", "raw", config.xdg());
    out.assert_success("prompt alternate echo raw");
    assert!(
        out.stdout.contains("ALT-SCREEN-ECHO"),
        "the alternate screen must still return a recognizable echo; stdout: {:?}",
        out.stdout
    );
    assert!(
        out.stdout.contains("submission #1"),
        "the turn's output must be returned; stdout: {:?}",
        out.stdout
    );
}

/// Acceptance: a pane that emits the turn on the alternate screen and leaves it before
/// settling is still reported incomplete, because that output had no scrollback.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_reports_incomplete_when_the_alternate_screen_is_left_before_settle() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let name = format!("p7-alt-left-{}", std::process::id());

    launch_fake_tui_with(&server, &name, &["--ready", "ALT-LEFT-READY", "--alt-turn"]);

    // `--until` settles only after the fixture has left the alternate screen and printed
    // its normal-screen marker, so the alternate screen was observed only mid-wait.
    let parsed = prompt_json(
        &server,
        &name,
        "alternate turn",
        config.xdg(),
        &[
            "--until",
            "alt-turn done",
            "--ready-stable-seconds",
            "0",
            "--idle-seconds",
            "5",
            "--timeout",
            "8",
        ],
    );
    assert_eq!(
        parsed["complete"].as_bool(),
        Some(false),
        "a turn emitted on the alternate screen must be reported incomplete; payload: {parsed}"
    );

    for format in ["raw", "concise"] {
        let out = server.cli_env(
            &[
                "prompt",
                "--target",
                &name,
                "alternate turn again",
                "--format",
                format,
                "--until",
                "alt-turn done",
                "--ready-stable-seconds",
                "0",
                "--idle-seconds",
                "5",
                "--timeout",
                "8",
            ],
            config.xdg(),
        );
        out.assert_success(&format!("prompt alternate-left {format}"));
        assert!(
            out.stderr
                .contains("tmux-tools: prompt: completeness: incomplete:"),
            "{format} stderr must report incompleteness; got: {:?}",
            out.stderr
        );
        assert!(
            out.stderr.contains("scrollback"),
            "{format} stderr must name the alternate-screen ceiling; got: {:?}",
            out.stderr
        );
        assert!(
            !out.stderr.contains("completeness: complete"),
            "{format} stderr must not report complete; got: {:?}",
            out.stderr
        );
    }
}

/// Acceptance: on the alternate screen the result starts at the visible screen, excluding
/// the main-screen history `capture-pane -S -` still carries.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_excludes_pre_alternate_history_from_the_result() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let name = format!("p7-pre-alt-{}", std::process::id());

    launch_fake_tui_with(
        &server,
        &name,
        &["--ready", "PRE-ALT-READY", "--echo-submit"],
    );
    wait_for_bracket_paste_flag(&server, &name, true, Duration::from_secs(5));

    // Build main-screen history that the alternate screen keeps but must not return.
    fake_tui_command(&server, &name, "lines 40");
    wait_for_pane_text(
        &server,
        &name,
        "tt-fake-tui: line 40",
        Duration::from_secs(5),
    );
    set_fake_tui_alternate(&server, &name, true);

    let out = prompt_at_format(&server, &name, "PRE-ALT-ECHO", "raw", config.xdg());
    out.assert_success("prompt pre-alternate raw");
    assert!(
        out.stdout.contains("PRE-ALT-ECHO"),
        "the alternate-screen echo must be returned; stdout: {:?}",
        out.stdout
    );
    assert!(
        !out.stdout.contains("tt-fake-tui: line "),
        "main-screen history must not be returned on the alternate screen; stdout: {:?}",
        out.stdout
    );
}

/// Acceptance: a busy footer visible only during the Enter delivery is still reported as
/// the turn being observed.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_observes_a_busy_footer_seen_only_during_delivery() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let report = config.xdg().join("p7-busy-paste-report.bin");
    let name = format!("p7-busy-paste-{}", std::process::id());

    // The busy footer is rendered as soon as the prompt is pasted and restored to ready
    // on submit, so only the Enter delivery's own frames see it.
    spawn_turn_agent_with(&server, &name, &config, &report, &["--busy-on-paste"]);

    let parsed = prompt_json(
        &server,
        &name,
        "briefly busy",
        config.xdg(),
        &["--timeout", "5"],
    );
    assert_eq!(
        parsed["turn_observed"].as_bool(),
        Some(true),
        "a busy footer seen during delivery must report the turn observed; payload: {parsed}"
    );
    assert_eq!(
        parsed["complete"].as_bool(),
        Some(true),
        "payload: {parsed}"
    );
}

/// Acceptance: output emitted before the busy footer is returned, and the turn is
/// reported observed. The busy footer persists, so the wait ends at the timeout.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_returns_output_before_the_busy_footer_and_reports_the_turn_observed() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let report = config.xdg().join("p7-observed-report.bin");
    let name = format!("p7-observed-{}", std::process::id());

    spawn_turn_agent(&server, &name, &config, &report, true);

    let out = server.cli_env(
        &[
            "prompt",
            "--target",
            &name,
            "observed payload",
            "--format",
            "json",
            "--idle-seconds",
            "0.5",
            "--timeout",
            "2",
        ],
        config.xdg(),
    );
    out.assert_success("prompt observed json");
    let parsed: serde_json::Value =
        serde_json::from_str(out.stdout.trim()).expect("prompt JSON should parse");
    assert_eq!(
        parsed["turn_observed"].as_bool(),
        Some(true),
        "the busy footer seen between submission and settle must report the turn observed; \
         payload: {}",
        out.stdout
    );
    assert_eq!(
        parsed["complete"].as_bool(),
        Some(true),
        "payload: {}",
        out.stdout
    );
    let output = parsed["output_since_prompt"].as_str().unwrap_or_default();
    assert!(
        output.contains("submission #1"),
        "output emitted before the busy footer must be returned; output: {output:?}"
    );

    // Raw and concise state the observed polarity; the opposite notice must be absent.
    for format in ["raw", "concise"] {
        let out = server.cli_env(
            &[
                "prompt",
                "--target",
                &name,
                "observed again",
                "--format",
                format,
                "--idle-seconds",
                "0.5",
                "--timeout",
                "2",
            ],
            config.xdg(),
        );
        out.assert_success(&format!("prompt observed {format}"));
        assert!(
            out.stderr.contains("tmux-tools: prompt: turn observed:"),
            "{format} stderr must state the observed polarity; got: {:?}",
            out.stderr
        );
        assert!(
            !out.stderr.contains("turn unobserved:"),
            "{format} stderr must not state the opposite polarity; got: {:?}",
            out.stderr
        );
        assert!(
            out.stderr
                .contains("tmux-tools: prompt: completeness: complete"),
            "{format} stderr must state the exact complete notice; got: {:?}",
            out.stderr
        );
        assert!(
            !out.stderr.contains("completeness: incomplete"),
            "{format} stderr must not report incomplete; got: {:?}",
            out.stderr
        );
    }
}

/// Acceptance: with the busy footer suppressed the same content is returned and the
/// turn is reported unobserved.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_returns_the_same_output_and_reports_the_turn_unobserved_when_busy_is_suppressed() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let report = config.xdg().join("p7-unobserved-report.bin");
    let name = format!("p7-unobserved-{}", std::process::id());

    spawn_turn_agent(&server, &name, &config, &report, false);

    let parsed = prompt_json(
        &server,
        &name,
        "unobserved payload",
        config.xdg(),
        &["--ready-stable-seconds", "0"],
    );
    assert_eq!(
        parsed["turn_observed"].as_bool(),
        Some(false),
        "a suppressed busy footer must report the turn unobserved; payload: {parsed}"
    );
    assert_eq!(
        parsed["complete"].as_bool(),
        Some(true),
        "payload: {parsed}"
    );
    let output = parsed["output_since_prompt"].as_str().unwrap_or_default();
    assert!(
        output.contains("submission #1"),
        "the same fixture response must be returned; output: {output:?}"
    );

    // Raw and concise state the unobserved polarity; the opposite notice must be absent.
    for format in ["raw", "concise"] {
        let out = server.cli_env(
            &[
                "prompt",
                "--target",
                &name,
                "unobserved again",
                "--format",
                format,
                "--idle-seconds",
                "0.5",
                "--ready-stable-seconds",
                "0",
                "--timeout",
                "10",
            ],
            config.xdg(),
        );
        out.assert_success(&format!("prompt unobserved {format}"));
        assert!(
            out.stderr.contains("tmux-tools: prompt: turn unobserved:"),
            "{format} stderr must state the unobserved polarity; got: {:?}",
            out.stderr
        );
        assert!(
            !out.stderr.contains("turn observed:"),
            "{format} stderr must not state the opposite polarity; got: {:?}",
            out.stderr
        );
    }
}

/// Acceptance: with both patterns present, a capture matching neither never settles as
/// idle — the wait must end at the timeout instead.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_does_not_treat_neither_match_as_idle_with_patterns_present() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    config.write_agents_toml(&gating_agents_toml("^GATE-NEVER-READY$", "GATE-NEVER-BUSY"));
    let name = format!("p7-neither-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "gate",
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent gate");
    wait_for_pane_text(&server, &name, "ready: GATE-FOOTER", Duration::from_secs(5));

    let parsed = prompt_json(
        &server,
        &name,
        "neither match",
        config.xdg(),
        &["--timeout", "2"],
    );
    assert_ne!(
        parsed["reason"].as_str(),
        Some("idle"),
        "a neither-matching capture must not settle as idle; payload: {parsed}"
    );
}

/// Acceptance: with both patterns present, a capture matching both never settles as
/// idle — the wait must end at the timeout instead.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_does_not_treat_both_match_as_idle_with_patterns_present() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    config.write_agents_toml(&gating_agents_toml("tt-fake-tui", "tt-fake-tui"));
    let name = format!("p7-both-{}", std::process::id());

    let spawn = server.cli_env(
        &[
            "spawn-agent",
            "gate",
            "--bare",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawn.assert_success("spawn-agent gate");
    wait_for_pane_text(&server, &name, "ready: GATE-FOOTER", Duration::from_secs(5));

    let parsed = prompt_json(
        &server,
        &name,
        "both match",
        config.xdg(),
        &["--timeout", "2"],
    );
    assert_ne!(
        parsed["reason"].as_str(),
        Some("idle"),
        "a both-matching capture must not settle as idle; payload: {parsed}"
    );
}

/// Acceptance: a normal-screen fixture whose output fits in history is reported
/// complete, on stderr and in JSON.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_reports_complete_when_output_fits_in_history() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let name = format!("p7-complete-{}", std::process::id());

    launch_fake_tui_with(&server, &name, &["--ready", "FITS-READY"]);

    let parsed = prompt_json(&server, &name, "output that fits", config.xdg(), &[]);
    assert_eq!(
        parsed["complete"].as_bool(),
        Some(true),
        "payload: {parsed}"
    );

    for format in ["raw", "concise"] {
        let out = prompt_at_format(
            &server,
            &name,
            "output that fits again",
            format,
            config.xdg(),
        );
        out.assert_success(&format!("prompt complete {format}"));
        assert!(
            out.stderr
                .contains("tmux-tools: prompt: completeness: complete"),
            "{format} stderr must state the complete dimension; got: {:?}",
            out.stderr
        );
        assert!(
            !out.stderr.contains("completeness: incomplete"),
            "{format} stderr must not call a fitting result incomplete; got: {:?}",
            out.stderr
        );
    }
}

/// Acceptance: an alternate-screen fixture is reported incomplete on stderr and in JSON.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_reports_incomplete_on_the_alternate_screen() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let name = format!("p7-alt-incomplete-{}", std::process::id());

    launch_fake_tui_with(&server, &name, &["--ready", "ALT-P7-READY"]);
    set_fake_tui_alternate(&server, &name, true);

    let parsed = prompt_json(&server, &name, "alternate prompt", config.xdg(), &[]);
    assert_eq!(
        parsed["complete"].as_bool(),
        Some(false),
        "the alternate screen has no scrollback; payload: {parsed}"
    );

    for format in ["raw", "concise"] {
        let out = prompt_at_format(
            &server,
            &name,
            "alternate prompt again",
            format,
            config.xdg(),
        );
        out.assert_success(&format!("prompt alternate {format}"));
        assert!(
            out.stderr
                .contains("tmux-tools: prompt: completeness: incomplete:"),
            "{format} stderr must report the alternate-screen ceiling; got: {:?}",
            out.stderr
        );
        assert!(
            out.stderr.contains("scrollback"),
            "{format} stderr must name the missing scrollback; got: {:?}",
            out.stderr
        );
        assert!(
            !out.stderr.contains("completeness: complete"),
            "{format} stderr must not report complete; got: {:?}",
            out.stderr
        );
    }
}

/// Acceptance: when the running tmux provides `history_collected` and it increases
/// between mark and settle, the result is incomplete, on stderr and in JSON.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_reports_incomplete_when_the_history_counter_increases() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let state = config.xdg().join("p7-counter-state");
    config.write_executable("tmux", &tmux_wrapper_probe(ProbeCounter::Increment(&state)));
    let name = format!("p7-counter-{}", std::process::id());

    launch_fake_tui_with(&server, &name, &["--ready", "COUNTER-READY"]);

    let parsed = prompt_json_path(
        &server,
        &name,
        "counter eviction",
        config.xdg(),
        &[],
        config.xdg(),
    );
    assert_eq!(
        parsed["complete"].as_bool(),
        Some(false),
        "an increasing history counter must report eviction; payload: {parsed}"
    );

    for format in ["raw", "concise"] {
        let out = prompt_at_format_path(
            &server,
            &name,
            "counter eviction again",
            format,
            config.xdg(),
            config.xdg(),
        );
        out.assert_success(&format!("prompt counter {format}"));
        assert!(
            out.stderr
                .contains("tmux-tools: prompt: completeness: incomplete:"),
            "{format} stderr must report eviction; got: {:?}",
            out.stderr
        );
        assert!(
            out.stderr.contains("evicted"),
            "{format} stderr must name eviction; got: {:?}",
            out.stderr
        );
        assert!(
            !out.stderr.contains("completeness: complete"),
            "{format} stderr must not report complete; got: {:?}",
            out.stderr
        );
    }
}

/// Acceptance: a pane without the counter whose `history_size` is at or above the 90%
/// floor is reported incomplete, on stderr and in JSON.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_reports_incomplete_at_the_ninety_percent_floor_without_the_counter() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    config.write_executable("tmux", &tmux_wrapper_probe(ProbeCounter::Absent));
    let name = format!("p7-floor-{}", std::process::id());

    launch_fake_tui_with(&server, &name, &["--ready", "FLOOR-READY"]);

    let parsed = prompt_json_path(
        &server,
        &name,
        "floor eviction",
        config.xdg(),
        &[],
        config.xdg(),
    );
    assert_eq!(
        parsed["complete"].as_bool(),
        Some(false),
        "history at the 90% floor must report eviction; payload: {parsed}"
    );

    for format in ["raw", "concise"] {
        let out = prompt_at_format_path(
            &server,
            &name,
            "floor eviction again",
            format,
            config.xdg(),
            config.xdg(),
        );
        out.assert_success(&format!("prompt floor {format}"));
        assert!(
            out.stderr
                .contains("tmux-tools: prompt: completeness: incomplete:"),
            "{format} stderr must report eviction; got: {:?}",
            out.stderr
        );
        assert!(
            out.stderr.contains("evicted"),
            "{format} stderr must name eviction; got: {:?}",
            out.stderr
        );
        assert!(
            !out.stderr.contains("completeness: complete"),
            "{format} stderr must not report complete; got: {:?}",
            out.stderr
        );
    }
}

/// Acceptance: an alternate screen together with eviction is reported incomplete, with
/// both conditions named on stderr.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_reports_incomplete_when_alternate_and_evicted_together() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    config.write_executable("tmux", &tmux_wrapper_probe(ProbeCounter::Absent));
    let name = format!("p7-both-incomplete-{}", std::process::id());

    launch_fake_tui_with(&server, &name, &["--ready", "BOTH-P7-READY"]);
    set_fake_tui_alternate(&server, &name, true);

    let parsed = prompt_json_path(
        &server,
        &name,
        "alternate and evicted",
        config.xdg(),
        &[],
        config.xdg(),
    );
    assert_eq!(
        parsed["complete"].as_bool(),
        Some(false),
        "both conditions at once must be reported incomplete; payload: {parsed}"
    );

    for format in ["raw", "concise"] {
        let out = prompt_at_format_path(
            &server,
            &name,
            "alternate and evicted again",
            format,
            config.xdg(),
            config.xdg(),
        );
        out.assert_success(&format!("prompt alternate and evicted {format}"));
        assert!(
            out.stderr
                .contains("tmux-tools: prompt: completeness: incomplete:"),
            "{format} stderr must report incompleteness; got: {:?}",
            out.stderr
        );
        assert!(
            out.stderr.contains("scrollback") && out.stderr.contains("evicted"),
            "{format} stderr must name both conditions; got: {:?}",
            out.stderr
        );
        assert!(
            !out.stderr.contains("completeness: complete"),
            "{format} stderr must not report complete; got: {:?}",
            out.stderr
        );
    }
}

/// Acceptance: a supported counter that never moves, on a pane below the floor, is
/// reported complete.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_reports_complete_when_the_history_counter_is_unchanged() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    config.write_executable("tmux", &tmux_wrapper_probe(ProbeCounter::Constant(0)));
    let name = format!("p7-counter-clean-{}", std::process::id());

    launch_fake_tui_with(&server, &name, &["--ready", "COUNTER-CLEAN-READY"]);

    let parsed = prompt_json_path(
        &server,
        &name,
        "counter unchanged",
        config.xdg(),
        &[],
        config.xdg(),
    );
    assert_eq!(
        parsed["complete"].as_bool(),
        Some(true),
        "an unchanged counter below the floor must report complete; payload: {parsed}"
    );

    for format in ["raw", "concise"] {
        let out = prompt_at_format_path(
            &server,
            &name,
            "counter unchanged again",
            format,
            config.xdg(),
            config.xdg(),
        );
        out.assert_success(&format!("prompt counter-clean {format}"));
        assert!(
            out.stderr
                .contains("tmux-tools: prompt: completeness: complete"),
            "{format} stderr must state the exact complete notice; got: {:?}",
            out.stderr
        );
        assert!(
            !out.stderr.contains("completeness: incomplete"),
            "{format} stderr must not report incomplete; got: {:?}",
            out.stderr
        );
    }
}

/// Acceptance: a pane without the counter whose `history_size` is below the 90% floor is
/// reported complete, on stderr and in JSON, regardless of whether the host tmux provides
/// the counter.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_reports_complete_below_the_floor_without_the_counter() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    config.write_executable("tmux", &tmux_wrapper_probe(ProbeCounter::AbsentBelowFloor));
    let name = format!("p7-below-floor-{}", std::process::id());

    launch_fake_tui_with(&server, &name, &["--ready", "BELOW-FLOOR-READY"]);

    let parsed = prompt_json_path(
        &server,
        &name,
        "below the floor",
        config.xdg(),
        &[],
        config.xdg(),
    );
    assert_eq!(
        parsed["complete"].as_bool(),
        Some(true),
        "history below the 90% floor must report complete; payload: {parsed}"
    );

    for format in ["raw", "concise"] {
        let out = prompt_at_format_path(
            &server,
            &name,
            "below the floor again",
            format,
            config.xdg(),
            config.xdg(),
        );
        out.assert_success(&format!("prompt below-floor {format}"));
        assert!(
            out.stderr
                .contains("tmux-tools: prompt: completeness: complete"),
            "{format} stderr must state the exact complete notice; got: {:?}",
            out.stderr
        );
        assert!(
            !out.stderr.contains("completeness: incomplete"),
            "{format} stderr must not report incomplete; got: {:?}",
            out.stderr
        );
    }
}

/// Run `prompt` at `format` against the named fixture with a settle window long enough to
/// act in, call `during` once the fixture has reported the submission (so `prompt` has
/// taken its mark and is still waiting for settle), then return the command output.
#[cfg(feature = "test-fixtures")]
fn prompt_across_settle(
    server: &IsolatedTmuxServer,
    name: &str,
    text: &str,
    format: &str,
    xdg: &std::path::Path,
    during: impl FnOnce(),
) -> CmdOutput {
    let submissions_before = capture_history_text(server, name)
        .matches("tt-fake-tui: submission #")
        .count();
    let child = server
        .command_with_cli_env(
            BIN,
            &CliOptions {
                xdg: Some(xdg),
                ..CliOptions::default()
            },
        )
        .args([
            "prompt",
            "--target",
            name,
            text,
            "--format",
            format,
            "--idle-seconds",
            "3",
            "--timeout",
            "30",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn prompt");
    let needle = format!("tt-fake-tui: submission #{}", submissions_before + 1);
    wait_for_isolated_pane_text(server, name, &needle, Duration::from_secs(10));
    during();
    wait_for_child(
        child,
        &format!("prompt {format} across the settle window"),
        Duration::from_secs(60),
    )
}

/// The named pane's full history text on the private server.
#[cfg(feature = "test-fixtures")]
fn capture_history_text(server: &IsolatedTmuxServer, name: &str) -> String {
    let pane = pane_id_by_name(server, name).expect("pane should exist");
    let cap = server.tmux(&["capture-pane", "-p", "-S", "-", "-t", &pane]);
    cap.assert_success("capture pane history");
    cap.stdout
}

/// Narrow the pane by splitting a sibling beside it, as a retile would, and assert its
/// width really changed.
#[cfg(feature = "test-fixtures")]
fn narrow_pane(server: &IsolatedTmuxServer, pane: &str) {
    let before = tmux_format(server, pane, "#{pane_width}");
    let split = server.tmux(&["split-window", "-h", "-d", "-t", pane, "sleep 600"]);
    split.assert_success("split a sibling beside the fixture pane");
    let after = tmux_format(server, pane, "#{pane_width}");
    assert_ne!(
        before, after,
        "the split must change the fixture pane's width"
    );
}

/// Acceptance: a main-screen fixture pane whose width changes while `prompt` waits for
/// settle is reported incomplete, in JSON and on stderr for raw.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_reports_incomplete_when_the_pane_width_changes_before_settle() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let name = format!("p7-width-{}", std::process::id());

    launch_fake_tui_with(&server, &name, &["--ready", "WIDTH-READY"]);
    let pane = pane_id_by_name(&server, &name).expect("fixture pane should exist");
    assert_eq!(
        tmux_format(&server, &pane, "#{alternate_on}"),
        "0",
        "the fixture must be on the main screen"
    );

    let out = prompt_across_settle(&server, &name, "width change", "json", config.xdg(), || {
        narrow_pane(&server, &pane)
    });
    out.assert_success("prompt json across a width change");
    let parsed: serde_json::Value =
        serde_json::from_str(out.stdout.trim()).expect("prompt JSON should parse");
    assert_eq!(
        parsed["complete"].as_bool(),
        Some(false),
        "a width change between mark and settle must report incomplete; payload: {parsed}"
    );

    let out = prompt_across_settle(
        &server,
        &name,
        "width change again",
        "raw",
        config.xdg(),
        || narrow_pane(&server, &pane),
    );
    out.assert_success("prompt raw across a width change");
    assert!(
        out.stderr
            .contains("tmux-tools: prompt: completeness: incomplete:"),
        "raw stderr must report incompleteness; got: {:?}",
        out.stderr
    );
    assert!(
        out.stderr.contains("width"),
        "raw stderr must name the width change; got: {:?}",
        out.stderr
    );
}

/// Acceptance: the same fixture and exchange with the width unchanged is reported
/// complete.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_reports_complete_when_the_pane_width_is_unchanged() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let name = format!("p7-width-same-{}", std::process::id());

    launch_fake_tui_with(&server, &name, &["--ready", "WIDTH-READY"]);
    let pane = pane_id_by_name(&server, &name).expect("fixture pane should exist");
    let width = tmux_format(&server, &pane, "#{pane_width}");

    let out = prompt_across_settle(&server, &name, "width change", "json", config.xdg(), || {});
    out.assert_success("prompt json with the width unchanged");
    assert_eq!(
        tmux_format(&server, &pane, "#{pane_width}"),
        width,
        "the fixture pane's width must not change"
    );
    let parsed: serde_json::Value =
        serde_json::from_str(out.stdout.trim()).expect("prompt JSON should parse");
    assert_eq!(
        parsed["complete"].as_bool(),
        Some(true),
        "an unchanged width must report complete; payload: {parsed}"
    );
}

/// Acceptance: a fixture that prints nothing after the mark returns an empty result in
/// raw, concise and JSON, while both dimensions are still stated.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_reports_an_empty_result_with_both_dimensions_on_every_format() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let name = format!("p7-empty-{}", std::process::id());

    launch_fake_tui_with(&server, &name, &["--quiet-submit"]);

    let parsed = prompt_json(&server, &name, "", config.xdg(), &[]);
    assert_eq!(
        parsed["output_since_prompt"].as_str(),
        Some(""),
        "a fixture that prints nothing must yield an empty JSON result; payload: {parsed}"
    );
    assert!(
        parsed
            .get("turn_observed")
            .is_some_and(|value| value.is_boolean()),
        "JSON must always carry the turn-observation field; payload: {parsed}"
    );
    assert!(
        parsed
            .get("complete")
            .is_some_and(|value| value.is_boolean()),
        "JSON must always carry the completeness field; payload: {parsed}"
    );

    for format in ["raw", "concise"] {
        let out = prompt_at_format(&server, &name, "", format, config.xdg());
        out.assert_success(&format!("prompt empty {format}"));
        assert!(
            out.stdout.is_empty(),
            "{format} stdout must be empty for a silent turn; got: {:?}",
            out.stdout
        );
        assert!(
            out.stderr.contains("tmux-tools: prompt: turn unobserved:"),
            "{format} stderr must state the turn-observation dimension; got: {:?}",
            out.stderr
        );
        assert!(
            out.stderr
                .contains("tmux-tools: prompt: completeness: complete"),
            "{format} stderr must state the completeness dimension; got: {:?}",
            out.stderr
        );
    }
}

/// Acceptance: after real eviction, the result still starts at the mark (the echo), not at
/// the oldest retained pre-submission line. Runs on a test-owned tmux server.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_excludes_pre_submission_output_after_real_eviction() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_outside();
    let name = format!("p7-evict-{}", std::process::id());
    let cmd = format!("{} --echo-submit", shell_quote(FAKE_TUI_BIN));
    let launched = server.cli(&[
        "launch", "--cmd", &cmd, "--name", &name, "--bare", "--format", "json",
    ]);
    launched.assert_success("launch eviction fixture");
    wait_for_isolated_pane_text(
        &server,
        &name,
        "tt-fake-tui: ready on the normal screen",
        Duration::from_secs(5),
    );

    // Shrink the session the fixture lives in so the turn overruns history.
    let shrink = server.tmux(&["set-option", "-t", "tmux-tools", "history-limit", "100"]);
    shrink.assert_success("shrink managed session history-limit");

    let sent = server.cli(&[
        "send",
        "--target",
        &name,
        "lines 200",
        "--literal",
        "--enter",
    ]);
    sent.assert_success("emit pre-submission history");
    wait_for_isolated_pane_text(
        &server,
        &name,
        "tt-fake-tui: line 200",
        Duration::from_secs(10),
    );

    let payload = (1..=80)
        .map(|index| format!("TURN-ECHO-{index:02}"))
        .collect::<Vec<_>>()
        .join("\n");
    let out = server.cli(&[
        "prompt",
        "--target",
        &name,
        &payload,
        "--format",
        "raw",
        "--idle-seconds",
        "0.5",
        "--timeout",
        "10",
    ]);
    out.assert_success("prompt after eviction");

    let pane = pane_id_by_name(&server, &name).expect("eviction pane should exist");
    let full = server.cli(&["capture", "--all", "--target", &pane, "--format", "raw"]);
    full.assert_success("capture retained history");
    assert!(
        full.stdout.contains("tt-fake-tui: line "),
        "the setup must retain pre-submission history; capture: {:?}",
        full.stdout
    );
    assert!(
        out.stdout.contains("TURN-ECHO-01"),
        "the echo must survive eviction; stdout: {:?}",
        out.stdout
    );
    assert!(
        !out.stdout.contains("tt-fake-tui: line "),
        "retained pre-submission output must be excluded; stdout: {:?}",
        out.stdout
    );
}

/// Acceptance: `launch` creating a session raises its `history-limit` before the
/// command's window exists, so a command that overruns the server's global limit
/// keeps its first line. Runs on a test-owned, config-isolated tmux server.
#[cfg(feature = "test-fixtures")]
#[test]
fn launch_created_session_retains_more_history_than_the_global_limit() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_outside();
    let global = server.tmux(&["set-option", "-g", "history-limit", "1000"]);
    global.assert_success("set isolated global history-limit");

    let launched = server.cli(&[
        "launch",
        "--cmd",
        "seq 1 5000; sleep 600",
        "--name",
        "retained",
        "--bare",
        "--format",
        "json",
    ]);
    launched.assert_success("launch retained pane");
    let pane = serde_json::from_str::<serde_json::Value>(launched.stdout.trim())
        .expect("launch JSON should parse")
        .get("pane_id")
        .and_then(|value| value.as_str())
        .expect("launch JSON should carry pane_id")
        .to_owned();

    // The managed session the CLI created carries the raised limit.
    let limit = server.tmux(&["show-options", "-t", "tmux-tools", "history-limit"]);
    limit.assert_success("show managed session history-limit");
    assert!(
        limit.stdout.contains("50000"),
        "the created session must carry history-limit 50000; got: {:?}",
        limit.stdout
    );

    // Wait for the command to finish printing, then read the full history back.
    let started = Instant::now();
    loop {
        let cap = server.tmux(&["capture-pane", "-p", "-S", "-", "-t", &pane]);
        if cap.status == 0 && cap.stdout.contains("5000") {
            break;
        }
        if started.elapsed() > Duration::from_secs(15) {
            panic!(
                "seq output did not reach the pane; last capture: {:?}",
                cap.stdout
            );
        }
        thread::sleep(Duration::from_millis(100));
    }

    let captured = server.cli(&["capture", "--all", "--target", &pane, "--format", "raw"]);
    captured.assert_success("capture --all on the retained pane");
    assert!(
        captured.stdout.lines().any(|line| line.trim() == "1"),
        "the command's first line must survive in scrollback; stdout head: {:?}",
        captured.stdout.lines().take(5).collect::<Vec<_>>()
    );
}

/// Acceptance: even when every tmux subprocess carries a `TMUX`/`TMUX_PANE` caller
/// context, the created session gets `history-limit` 50000 and the caller session is
/// untouched. Runs on an isolated server whose `tmux` wrapper injects that caller context
/// (the CLI itself keeps `TMUX` removed, so it takes the session-creation path).
#[cfg(feature = "test-fixtures")]
#[test]
fn launch_created_session_ignores_a_caller_tmux_context() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_outside();
    let global = server.tmux(&["set-option", "-g", "history-limit", "1000"]);
    global.assert_success("set isolated global history-limit");

    // A session tmux-tools did not create, with a distinctive history limit.
    let caller = server.tmux(&["new-session", "-d", "-s", "caller", "sleep", "600"]);
    caller.assert_success("create caller session");
    let caller_limit = server.tmux(&["set-option", "-t", "caller", "history-limit", "777"]);
    caller_limit.assert_success("set caller history-limit");
    let caller_pane = server
        .tmux(&["display-message", "-p", "-t", "caller", "#{pane_id}"])
        .stdout
        .trim()
        .to_owned();

    // Build the caller context the tmux subprocesses will see. The wrapper injects it for
    // every subprocess; the CLI's own environment never carries it, so `launch` still
    // creates the managed session.
    let socket = server.tmux(&["display-message", "-p", "#{socket_path}"]);
    socket.assert_success("query socket path");
    let server_pid = server.tmux(&["display-message", "-p", "#{pid}"]);
    server_pid.assert_success("query server pid");
    let session_id = server.tmux(&["display-message", "-p", "-t", "caller", "#{session_id}"]);
    session_id.assert_success("query caller session id");
    let tmux_env = format!(
        "{},{},{}",
        socket.stdout.trim(),
        server_pid.stdout.trim(),
        session_id.stdout.trim().trim_start_matches('$')
    );
    server.install_wrapper_with_context(&tmux_env, &caller_pane);

    let launched = server.cli(&[
        "launch",
        "--cmd",
        "seq 1 5000; sleep 600",
        "--name",
        "retained",
        "--bare",
        "--format",
        "json",
    ]);
    launched.assert_success("launch with a caller context");
    let pane = serde_json::from_str::<serde_json::Value>(launched.stdout.trim())
        .expect("launch JSON should parse")
        .get("pane_id")
        .and_then(|value| value.as_str())
        .expect("launch JSON should carry pane_id")
        .to_owned();

    // The caller session (and its pane) keep their limit...
    let caller_after = server.tmux(&["show-options", "-t", "caller", "history-limit"]);
    caller_after.assert_success("show caller history-limit");
    assert!(
        caller_after.stdout.contains("777"),
        "the caller session must keep its history-limit; got: {:?}",
        caller_after.stdout
    );
    let caller_pane_limit = server.tmux(&[
        "display-message",
        "-p",
        "-t",
        &caller_pane,
        "#{history_limit}",
    ]);
    assert_eq!(
        caller_pane_limit.stdout.trim(),
        "777",
        "the caller pane must keep its effective history-limit"
    );

    // ...while the created session and the launched command's pane get 50000.
    let managed = server.tmux(&["show-options", "-t", "tmux-tools", "history-limit"]);
    managed.assert_success("show managed session history-limit");
    assert!(
        managed.stdout.contains("50000"),
        "the created session must carry history-limit 50000; got: {:?}",
        managed.stdout
    );
    let pane_limit = server.tmux(&["display-message", "-p", "-t", &pane, "#{history_limit}"]);
    pane_limit.assert_success("show launched pane history-limit");
    assert_eq!(
        pane_limit.stdout.trim(),
        "50000",
        "the launched command's pane must carry the raised effective limit"
    );

    // The first line survives the overrun of the server's global limit.
    let started = Instant::now();
    loop {
        let cap = server.tmux(&["capture-pane", "-p", "-S", "-", "-t", &pane]);
        if cap.status == 0 && cap.stdout.contains("5000") {
            break;
        }
        if started.elapsed() > Duration::from_secs(15) {
            panic!(
                "seq output did not reach the pane; last capture: {:?}",
                cap.stdout
            );
        }
        thread::sleep(Duration::from_millis(100));
    }

    let captured = server.cli(&["capture", "--all", "--target", &pane, "--format", "raw"]);
    captured.assert_success("capture --all on the retained pane");
    assert!(
        captured.stdout.lines().any(|line| line.trim() == "1"),
        "the command's first line must survive in scrollback; stdout head: {:?}",
        captured.stdout.lines().take(5).collect::<Vec<_>>()
    );
}

/// Acceptance: a stray `tmux-tools-*` session (as batch 2 could leak) is never mistaken
/// for the managed session, because the managed session is resolved by exact name.
/// `launch` creates the exact `tmux-tools` session and its pane gets `history-limit` 50000.
#[cfg(feature = "test-fixtures")]
#[test]
fn launch_creates_managed_session_despite_a_stray_pending_session() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_outside();
    let global = server.tmux(&["set-option", "-g", "history-limit", "1000"]);
    global.assert_success("set isolated global history-limit");

    // A leaked pending session whose name starts with the managed name: a bare
    // `-t tmux-tools` lookup would prefix-match it.
    let stray = server.tmux(&[
        "new-session",
        "-d",
        "-s",
        "tmux-tools-pending-999-999",
        "sleep",
        "600",
    ]);
    stray.assert_success("create stray pending session");

    let launched = server.cli(&[
        "launch",
        "--cmd",
        "seq 1 5000; sleep 600",
        "--name",
        "retained",
        "--bare",
        "--format",
        "json",
    ]);
    launched.assert_success("launch with a stray pending session present");
    let pane = serde_json::from_str::<serde_json::Value>(launched.stdout.trim())
        .expect("launch JSON should parse")
        .get("pane_id")
        .and_then(|value| value.as_str())
        .expect("launch JSON should carry pane_id")
        .to_owned();

    // The exact managed session exists, the stray is untouched, and the launched pane
    // lives in the managed session with the raised limit.
    let managed = server.tmux(&["has-session", "-t", "=tmux-tools"]);
    managed.assert_success("the exact managed session must exist");
    let stray_limit = server.tmux(&[
        "display-message",
        "-p",
        "-t",
        "tmux-tools-pending-999-999:",
        "#{history_limit}",
    ]);
    assert_eq!(
        stray_limit.stdout.trim(),
        "1000",
        "the stray session must keep the global limit"
    );
    let pane_session = server.tmux(&["display-message", "-p", "-t", &pane, "#{session_name}"]);
    assert_eq!(
        pane_session.stdout.trim(),
        "tmux-tools",
        "the launched pane must be in the created managed session"
    );
    let pane_limit = server.tmux(&["display-message", "-p", "-t", &pane, "#{history_limit}"]);
    assert_eq!(
        pane_limit.stdout.trim(),
        "50000",
        "the launched pane must carry the raised effective limit"
    );

    // The first line survives the overrun of the server's global limit.
    let started = Instant::now();
    loop {
        let cap = server.tmux(&["capture-pane", "-p", "-S", "-", "-t", &pane]);
        if cap.status == 0 && cap.stdout.contains("5000") {
            break;
        }
        if started.elapsed() > Duration::from_secs(15) {
            panic!(
                "seq output did not reach the pane; last capture: {:?}",
                cap.stdout
            );
        }
        thread::sleep(Duration::from_millis(100));
    }
    let captured = server.cli(&["capture", "--all", "--target", &pane, "--format", "raw"]);
    captured.assert_success("capture --all on the retained pane");
    assert!(
        captured.stdout.lines().any(|line| line.trim() == "1"),
        "the command's first line must survive in scrollback; stdout head: {:?}",
        captured.stdout.lines().take(5).collect::<Vec<_>>()
    );
}

/// Acceptance: if a post-creation tmux call times out, its `Err` propagates through `?`
/// but the created private session is still removed rather than leaked.
#[cfg(feature = "test-fixtures")]
#[test]
fn launch_removes_its_pending_session_when_a_post_creation_step_times_out() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_outside();
    // Hang the `set-option history-limit` invocation past tmux-tools' command timeout, so
    // `tmux::run` returns an `Err` through `?` after the private session was created.
    server.install_wrapper_script(&format!(
        "#!/bin/sh\nfor arg in \"$@\"; do\n\tif [ \"$arg\" = \"history-limit\" ];\n\t\tthen exec sleep 30\n\tfi\ndone\nexec '{}' -L '{}' \"$@\"\n",
        real_tmux_path(),
        server.label
    ));

    let launched = server.cli(&[
        "launch", "--cmd", "sleep 60", "--name", "leaky", "--bare", "--format", "raw",
    ]);
    assert_ne!(
        launched.status, 0,
        "launch must fail when a post-creation step times out"
    );

    let sessions = server.tmux(&["list-sessions", "-F", "#{session_name}"]);
    sessions.assert_success("list sessions after the failed launch");
    assert!(
        !sessions
            .stdout
            .lines()
            .any(|line| line.starts_with("tt-pending-")),
        "a failed launch must not leak its private session; sessions: {:?}",
        sessions.stdout
    );
    assert!(
        !sessions.stdout.lines().any(|line| line == "tmux-tools"),
        "a failed launch must not publish the managed session; sessions: {:?}",
        sessions.stdout
    );
}

/// Acceptance: `launch` placing a pane in a session tmux-tools did not create leaves
/// that session's `history-limit` unchanged. Runs on a test-owned tmux server.
#[cfg(feature = "test-fixtures")]
#[test]
fn launch_into_a_foreign_session_leaves_its_history_limit_unchanged() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_outside();
    let created = server.tmux(&["new-session", "-d", "-s", "foreign", "sleep", "600"]);
    created.assert_success("create foreign session");
    let set = server.tmux(&["set-option", "-t", "foreign", "history-limit", "1234"]);
    set.assert_success("set foreign session history-limit");

    let launched = server.cli(&[
        "launch",
        "--session",
        "foreign",
        "--cmd",
        "sleep 600",
        "--name",
        "foreign-pane",
        "--bare",
        "--format",
        "raw",
    ]);
    launched.assert_success("launch into the foreign session");

    let after = server.tmux(&["show-options", "-t", "foreign", "history-limit"]);
    after.assert_success("show foreign session history-limit");
    assert!(
        after.stdout.contains("1234"),
        "a session tmux-tools did not create must keep its history-limit; got: {:?}",
        after.stdout
    );
}

/// Acceptance: `spawn-agent` creating a session also raises the session's
/// `history-limit`. Runs on a test-owned tmux server.
#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_created_session_gets_the_raised_limit() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_outside();
    let config = AgentsConfig::new();
    let report = config.xdg().join("foreign-report.bin");
    config.write_agents_toml(&observation_agents_toml(&report, &[]));

    let spawned = server.cli_env(
        &[
            "spawn-agent",
            "turn",
            "--bare",
            "--name",
            "isolated-turn",
            "--format",
            "json",
        ],
        config.xdg(),
    );
    spawned.assert_success("spawn-agent turn on the isolated server");

    let limit = server.tmux(&["show-options", "-t", "tmux-tools", "history-limit"]);
    limit.assert_success("show managed session history-limit");
    assert!(
        limit.stdout.contains("50000"),
        "a spawn-agent-created session must carry history-limit 50000; got: {:?}",
        limit.stdout
    );
}

/// Acceptance: `spawn-agent` placing a pane in a session tmux-tools did not create
/// leaves that session's `history-limit` unchanged. Runs on a test-owned tmux server.
#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_into_a_foreign_session_leaves_its_history_limit_unchanged() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_outside();
    let created = server.tmux(&["new-session", "-d", "-s", "foreign", "sleep", "600"]);
    created.assert_success("create foreign session");
    let set = server.tmux(&["set-option", "-t", "foreign", "history-limit", "4321"]);
    set.assert_success("set foreign session history-limit");

    let config = AgentsConfig::new();
    let report = config.xdg().join("foreign-spawn-report.bin");
    config.write_agents_toml(&observation_agents_toml(&report, &[]));

    let spawned = server.cli_env(
        &[
            "spawn-agent",
            "turn",
            "--session",
            "foreign",
            "--bare",
            "--name",
            "foreign-turn",
            "--format",
            "raw",
        ],
        config.xdg(),
    );
    spawned.assert_success("spawn-agent into the foreign session");

    let after = server.tmux(&["show-options", "-t", "foreign", "history-limit"]);
    after.assert_success("show foreign session history-limit");
    assert!(
        after.stdout.contains("4321"),
        "a session tmux-tools did not create must keep its history-limit; got: {:?}",
        after.stdout
    );
}

// ---------------------------------------------------------------------------
// P5 — `interrupt` sends the surface's declared key and refuses whenever that
// key could quit the agent. Driven at the CLI seam against `tt-fake-tui`, whose
// `--report` file is the oracle for which key (if any) reached the fixture.
// ---------------------------------------------------------------------------

#[cfg(feature = "test-fixtures")]
const KEY_C_C: u8 = 0x03;

#[cfg(feature = "test-fixtures")]
const KEY_C_U: u8 = 0x15;

/// The registry used by the interrupt tests. `hazard` declares `C-u` as its
/// interrupt key and that the key quits while idle; `calm` declares the same key
/// with no quit hazard. Each captures a `watched` surface whose patterns match the
/// fixture's footers and an `unknown` surface that supplies no patterns. The
/// `malformed*` agents carry a `busy_regex` that does not compile: one with no quit
/// hazard, one hazardous.
#[cfg(feature = "test-fixtures")]
fn interrupt_agents_toml(report: &std::path::Path) -> String {
    format!(
        r#"
[hazard]
binary = "{fake}"
default_surface = "watched"
pre_surface_rendering = "watched"

[hazard.surfaces.watched]
args = ["--ready", "HAZ-READY", "--busy", "HAZ-BUSY", "--report", "{report}"]
ready_regex = "^tt-fake-tui: ready: HAZ-READY$"
busy_regex = "tt-fake-tui: busy: HAZ-BUSY"
interrupt_key = "C-u"
quit_when_idle = true

[hazard.surfaces.unknown]
args = ["--ready", "HAZ-READY", "--busy", "HAZ-BUSY", "--report", "{report}"]
interrupt_key = "C-u"
quit_when_idle = true

[hazard.access.default]
args = []

[calm]
binary = "{fake}"
default_surface = "watched"
pre_surface_rendering = "watched"

[calm.surfaces.watched]
args = ["--ready", "CALM-READY", "--busy", "CALM-BUSY", "--report", "{report}"]
ready_regex = "^tt-fake-tui: ready: CALM-READY$"
busy_regex = "tt-fake-tui: busy: CALM-BUSY"
interrupt_key = "C-u"
quit_when_idle = false

[calm.surfaces.unknown]
args = ["--ready", "CALM-READY", "--busy", "CALM-BUSY", "--report", "{report}"]
interrupt_key = "C-u"
quit_when_idle = false

[calm.access.default]
args = []

[malformed]
binary = "{fake}"
default_surface = "only"
pre_surface_rendering = "only"

[malformed.surfaces.only]
args = ["--ready", "MAL-READY", "--busy", "MAL-BUSY", "--report", "{report}"]
ready_regex = "^tt-fake-tui: ready: MAL-READY$"
busy_regex = "(unclosed"
interrupt_key = "C-u"
quit_when_idle = false

[malformed.access.default]
args = []

[malformed_hazard]
binary = "{fake}"
default_surface = "only"
pre_surface_rendering = "only"

[malformed_hazard.surfaces.only]
args = ["--ready", "MALH-READY", "--busy", "MALH-BUSY", "--report", "{report}"]
ready_regex = "^tt-fake-tui: ready: MALH-READY$"
busy_regex = "(unclosed"
interrupt_key = "C-u"
quit_when_idle = true

[malformed_hazard.access.default]
args = []
"#,
        fake = FAKE_TUI_BIN,
        report = report.display()
    )
}

/// Spawn an interrupt-test pane and wait until its fixture is rendering.
#[cfg(feature = "test-fixtures")]
fn spawn_interrupt_pane(
    server: &IsolatedTmuxServer,
    config: &AgentsConfig,
    agent: &str,
    surface: Option<&str>,
    name: &str,
    caller_args: &[&str],
) {
    let mut args = vec![
        "spawn-agent",
        agent,
        "--bare",
        "--name",
        name,
        "--format",
        "json",
    ];
    if let Some(surface) = surface {
        args.push("--surface");
        args.push(surface);
    }
    if !caller_args.is_empty() {
        args.push("--");
        args.extend_from_slice(caller_args);
    }
    let out = server.cli_env(&args, config.xdg());
    out.assert_success("spawn-agent for interrupt");
    wait_for_pane_ready(server, name, Duration::from_secs(5));
}

/// A control key that is never an interrupt target: `C-g` (0x07). Sending it through
/// the pane after an interrupt and waiting for it to appear in the report guarantees
/// the report is readable and that every key sent earlier has been written and
/// processed, so the observed key sequence is complete. A missing report never
/// satisfies this wait, so the test fails instead of reading as "no key".
#[cfg(feature = "test-fixtures")]
const KEY_SENTINEL: u8 = 0x07;

/// How many sentinels the fixture has reported so far.
#[cfg(feature = "test-fixtures")]
fn sentinel_count(events: &[ReportEvent]) -> usize {
    events
        .iter()
        .filter(|event| event.kind == "key" && event.bytes == [KEY_SENTINEL])
        .count()
}

/// Send the sentinel through the pane's input path and block until the fixture reports
/// this new sentinel, not one left by an earlier barrier.
#[cfg(feature = "test-fixtures")]
fn send_sentinel_and_wait(server: &IsolatedTmuxServer, name: &str, report: &std::path::Path) {
    let before = sentinel_count(&read_report(report));
    let pane = pane_id_by_name(server, name).expect("pane should exist");
    let sent = server.tmux(&["send-keys", "-t", &pane, "C-g"]);
    sent.assert_success("send sentinel key");
    wait_for_report(report, Duration::from_secs(5), |events| {
        sentinel_count(events) > before
    });
}

/// The interrupt-test keys the fixture reported before the most recent sentinel, in
/// order. Sentinels themselves are excluded.
#[cfg(feature = "test-fixtures")]
fn keys_before_last_sentinel(report: &std::path::Path) -> Vec<u8> {
    let events = read_report(report);
    let last = events
        .iter()
        .rposition(|event| event.kind == "key" && event.bytes == [KEY_SENTINEL])
        .expect("the sentinel must be present in the report");
    events[..last]
        .iter()
        .filter(|event| event.kind == "key" && event.bytes != [KEY_SENTINEL])
        .flat_map(|event| event.bytes.iter().copied())
        .collect()
}

/// Assert `text` carries each required lowercase substring.
#[cfg(feature = "test-fixtures")]
fn assert_guidance(text: &str, required: &[&str], context: &str) {
    let lowered = text.to_lowercase();
    for needle in required {
        assert!(
            lowered.contains(needle),
            "{context}: expected guidance {needle:?}; got: {text:?}"
        );
    }
}

/// Run `interrupt` in concise and JSON form, asserting both are refused with the
/// expected guidance, and settle each with a sentinel.
#[cfg(feature = "test-fixtures")]
fn assert_interrupt_refused(
    server: &IsolatedTmuxServer,
    config: &AgentsConfig,
    name: &str,
    report: &std::path::Path,
    guidance: &[&str],
) {
    let concise = server.cli_env(&["interrupt", "--target", name], config.xdg());
    assert_ne!(
        concise.status, 0,
        "interrupt must be refused; stdout: {}\nstderr: {}",
        concise.stdout, concise.stderr
    );
    assert_guidance(&concise.stderr, guidance, "concise refusal");
    send_sentinel_and_wait(server, name, report);

    let json = server.cli_env(
        &["interrupt", "--target", name, "--format", "json"],
        config.xdg(),
    );
    assert_ne!(
        json.status, 0,
        "the JSON refusal must exit non-zero; stdout: {}",
        json.stdout
    );
    let refusal: serde_json::Value =
        serde_json::from_str(json.stdout.trim()).expect("refusal JSON should parse");
    assert_guidance(
        refusal["error"].as_str().unwrap_or_default(),
        guidance,
        "JSON refusal error",
    );
    send_sentinel_and_wait(server, name, report);
}

/// Run `interrupt`, assert success and its concise key naming, then settle with a
/// sentinel and assert the fixture received exactly `expected`.
#[cfg(feature = "test-fixtures")]
fn assert_interrupt_sends(
    server: &IsolatedTmuxServer,
    config: &AgentsConfig,
    name: &str,
    report: &std::path::Path,
    expected: &[u8],
    concise_fragment: &str,
) {
    let out = server.cli_env(&["interrupt", "--target", name], config.xdg());
    out.assert_success("interrupt must send");
    assert!(
        out.stdout.contains(concise_fragment),
        "the concise output must name the sent key; got: {:?}",
        out.stdout
    );
    send_sentinel_and_wait(server, name, report);
    assert_eq!(
        keys_before_last_sentinel(report),
        expected,
        "the fixture must receive exactly the declared key sequence"
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn interrupt_on_quit_hazard_surface_refuses_while_idle() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let report = config.xdg().join("interrupt-hazard-idle-report.bin");
    config.write_agents_toml(&interrupt_agents_toml(&report));

    let name = format!("interrupt-hazard-idle-{}", std::process::id());

    // The fixture's ready footer is on screen and matches the surface.
    spawn_interrupt_pane(&server, &config, "hazard", None, &name, &[]);
    wait_for_pane_text(&server, &name, "ready: HAZ-READY", Duration::from_secs(5));

    assert_interrupt_refused(
        &server,
        &config,
        &name,
        &report,
        &["refus", "idle", "wait", "retry"],
    );
    assert!(
        keys_before_last_sentinel(&report).is_empty(),
        "no key may reach the fixture on an idle quit-hazard refusal"
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn interrupt_on_quit_hazard_surface_refuses_while_unknown() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let report = config.xdg().join("interrupt-hazard-unknown-report.bin");
    config.write_agents_toml(&interrupt_agents_toml(&report));

    let name = format!("interrupt-hazard-unknown-{}", std::process::id());

    // The surface supplies no patterns, so P3 cannot decide and the refusal must name
    // that cause and a workable action rather than "wait and retry".
    spawn_interrupt_pane(&server, &config, "hazard", Some("unknown"), &name, &[]);
    wait_for_pane_text(&server, &name, "ready: HAZ-READY", Duration::from_secs(5));

    assert_interrupt_refused(
        &server,
        &config,
        &name,
        &report,
        &["refus", "busy", "configure"],
    );
    assert!(
        keys_before_last_sentinel(&report).is_empty(),
        "no key may reach the fixture on an unknown-state quit-hazard refusal"
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn interrupt_on_quit_hazard_surface_sends_declared_key_when_busy() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let report = config.xdg().join("interrupt-busy-report.bin");
    config.write_agents_toml(&interrupt_agents_toml(&report));

    let name = format!("interrupt-hazard-busy-{}", std::process::id());

    spawn_interrupt_pane(&server, &config, "hazard", None, &name, &[]);
    wait_for_pane_text(&server, &name, "ready: HAZ-READY", Duration::from_secs(5));

    fake_tui_command(&server, &name, "busy");
    wait_for_pane_text(&server, &name, "busy: HAZ-BUSY", Duration::from_secs(5));

    assert_interrupt_sends(&server, &config, &name, &report, &[KEY_C_U], "sent C-u");
}

#[cfg(feature = "test-fixtures")]
#[test]
fn interrupt_refuses_surface_unvalidated_pane_even_when_busy() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let report = config.xdg().join("interrupt-unvalidated-report.bin");
    config.write_agents_toml(&interrupt_agents_toml(&report));

    let name = format!("interrupt-unvalidated-{}", std::process::id());

    // Caller-supplied trailing arguments mark the pane `@tt-surface-unvalidated`.
    spawn_interrupt_pane(
        &server,
        &config,
        "hazard",
        None,
        &name,
        &["--caller-supplied"],
    );
    assert_eq!(
        pane_option(&server, &name, "@tt-surface-unvalidated"),
        "1",
        "caller-supplied arguments must mark the pane surface-unvalidated"
    );
    wait_for_pane_text(&server, &name, "ready: HAZ-READY", Duration::from_secs(5));

    // Even a positively busy rendering is refused: it is not the rendering whose
    // quit hazard was declared.
    fake_tui_command(&server, &name, "busy");
    wait_for_pane_text(&server, &name, "busy: HAZ-BUSY", Duration::from_secs(5));

    assert_interrupt_refused(
        &server,
        &config,
        &name,
        &report,
        &["refus", "caller-supplied", "respawn"],
    );
    assert!(
        keys_before_last_sentinel(&report).is_empty(),
        "no key may reach a surface-unvalidated pane"
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn interrupt_on_no_hazard_surface_sends_declared_key_while_idle() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let report = config.xdg().join("interrupt-calm-idle-report.bin");
    config.write_agents_toml(&interrupt_agents_toml(&report));

    let name = format!("interrupt-calm-idle-{}", std::process::id());

    // The ready footer matches, but a no-hazard surface sends regardless.
    spawn_interrupt_pane(&server, &config, "calm", None, &name, &[]);
    wait_for_pane_text(&server, &name, "ready: CALM-READY", Duration::from_secs(5));
    assert_interrupt_sends(&server, &config, &name, &report, &[KEY_C_U], "sent C-u");
}

#[cfg(feature = "test-fixtures")]
#[test]
fn interrupt_on_no_hazard_surface_sends_declared_key_while_unknown() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let report = config.xdg().join("interrupt-calm-unknown-report.bin");
    config.write_agents_toml(&interrupt_agents_toml(&report));

    let name = format!("interrupt-calm-unknown-{}", std::process::id());

    // Neither pattern matches, but there is no hazard to guard against.
    spawn_interrupt_pane(&server, &config, "calm", Some("unknown"), &name, &[]);
    wait_for_pane_text(&server, &name, "ready: CALM-READY", Duration::from_secs(5));
    assert_interrupt_sends(&server, &config, &name, &report, &[KEY_C_U], "sent C-u");
}

#[cfg(feature = "test-fixtures")]
#[test]
fn interrupt_on_no_hazard_surface_sends_declared_key_on_unvalidated_pane() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let report = config.xdg().join("interrupt-calm-unvalidated-report.bin");
    config.write_agents_toml(&interrupt_agents_toml(&report));

    let name = format!("interrupt-calm-unvalidated-{}", std::process::id());

    // Surface-unvalidated: still no hazard, so the key is sent.
    spawn_interrupt_pane(
        &server,
        &config,
        "calm",
        None,
        &name,
        &["--caller-supplied"],
    );
    assert_eq!(
        pane_option(&server, &name, "@tt-surface-unvalidated"),
        "1",
        "caller-supplied arguments must mark the pane surface-unvalidated"
    );
    wait_for_pane_text(&server, &name, "ready: CALM-READY", Duration::from_secs(5));
    assert_interrupt_sends(&server, &config, &name, &report, &[KEY_C_U], "sent C-u");
}

#[cfg(feature = "test-fixtures")]
#[test]
fn interrupt_launched_pane_sends_c_c() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let report = config.xdg().join("interrupt-launch-report.bin");
    let name = format!("interrupt-launch-{}", std::process::id());

    // A `launch`ed pane has no agent and therefore no surface: `interrupt` keeps
    // today's unconditional `C-c`.
    launch_fake_tui_with(&server, &name, &["--report", report.to_str().unwrap()]);
    let out = server.cli(&["interrupt", "--target", &name]);
    out.assert_success("interrupt a launched pane");
    assert!(
        out.stdout.contains("sent C-c"),
        "a launched pane must be sent C-c; got: {:?}",
        out.stdout
    );
    send_sentinel_and_wait(&server, &name, &report);
    assert_eq!(
        keys_before_last_sentinel(&report),
        vec![KEY_C_C],
        "a launched (no-surface) pane must receive C-c"
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn interrupt_on_no_hazard_surface_with_malformed_regex_still_sends() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let report = config.xdg().join("interrupt-malformed-calm-report.bin");
    config.write_agents_toml(&interrupt_agents_toml(&report));

    let name = format!("interrupt-malformed-calm-{}", std::process::id());

    // The surface declares no quit hazard, so its malformed `busy_regex` must not be
    // compiled and must not stop the declared key from being sent.
    spawn_interrupt_pane(&server, &config, "malformed", None, &name, &[]);
    wait_for_pane_text(&server, &name, "ready: MAL-READY", Duration::from_secs(5));
    assert_interrupt_sends(&server, &config, &name, &report, &[KEY_C_U], "sent C-u");
}

#[cfg(feature = "test-fixtures")]
#[test]
fn interrupt_malformed_hazardous_unvalidated_pane_uses_unvalidated_refusal() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let report = config
        .xdg()
        .join("interrupt-malformed-unvalidated-report.bin");
    config.write_agents_toml(&interrupt_agents_toml(&report));

    let name = format!("interrupt-malformed-unvalidated-{}", std::process::id());

    // A hazardous surface-unvalidated pane is refused before its malformed pattern is
    // ever compiled, so the refusal names the unvalidated rendering, not the regex.
    spawn_interrupt_pane(
        &server,
        &config,
        "malformed_hazard",
        None,
        &name,
        &["--caller-supplied"],
    );
    assert_eq!(
        pane_option(&server, &name, "@tt-surface-unvalidated"),
        "1",
        "caller-supplied arguments must mark the pane surface-unvalidated"
    );
    wait_for_pane_text(&server, &name, "ready: MALH-READY", Duration::from_secs(5));

    assert_interrupt_refused(
        &server,
        &config,
        &name,
        &report,
        &["refus", "caller-supplied", "respawn"],
    );
    assert!(
        keys_before_last_sentinel(&report).is_empty(),
        "no key may reach a malformed surface-unvalidated pane"
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn interrupt_on_validated_hazardous_surface_with_malformed_regex_refuses() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let report = config.xdg().join("interrupt-malformed-hazard-report.bin");
    config.write_agents_toml(&interrupt_agents_toml(&report));

    let name = format!("interrupt-malformed-hazard-{}", std::process::id());

    // A validated hazardous surface whose pattern cannot compile is refused: the pane
    // cannot be confirmed positively busy, so nothing is sent.
    spawn_interrupt_pane(&server, &config, "malformed_hazard", None, &name, &[]);
    wait_for_pane_text(&server, &name, "ready: MALH-READY", Duration::from_secs(5));

    assert_interrupt_refused(
        &server,
        &config,
        &name,
        &report,
        &["refus", "malformed", "fix"],
    );
    assert!(
        keys_before_last_sentinel(&report).is_empty(),
        "a malformed hazardous surface must send no key"
    );
}

// ---------------------------------------------------------------------------
// ISSUE-260802-0628-01 — every pane `launch` / `spawn-agent` creates carries a
// non-empty `@tt-name`: the `--name` value, or one derived from the launched
// command plus a random suffix.
//
// These tests deliberately carry no "tmux not on PATH" skip: when the behavior or
// tmux is absent they fail.
// ---------------------------------------------------------------------------

/// The pane's user options as `tmux show-options -p -t <pane>` lists them.
fn pane_user_options(server: &IsolatedTmuxServer, pane: &str) -> Vec<(String, String)> {
    let out = server.tmux(&["show-options", "-p", "-t", pane]);
    out.assert_success("show-options -p");
    out.stdout
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once(' ').unwrap_or((line, ""));
            key.starts_with('@')
                .then(|| (key.to_owned(), value.trim_matches('"').to_owned()))
        })
        .collect()
}

/// The pane's `@tt-name` as `tmux show-options -p` reports it (empty when unset).
fn registered_name(server: &IsolatedTmuxServer, pane: &str) -> String {
    pane_user_options(server, pane)
        .into_iter()
        .find(|(key, _)| key == "@tt-name")
        .map(|(_, value)| value)
        .unwrap_or_default()
}

/// Parse a spawning verb's `--format json` stdout into `(pane_id, name)`.
fn json_pane_and_name(out: &CmdOutput) -> (String, serde_json::Value) {
    let payload: serde_json::Value =
        serde_json::from_str(out.stdout.trim()).expect("spawning verb JSON should parse");
    let pane = payload
        .get("pane_id")
        .and_then(|value| value.as_str())
        .expect("JSON should carry pane_id")
        .to_owned();
    let name = payload.get("name").cloned().unwrap_or_default();
    (pane, name)
}

/// The `key=value` field of a concise output line.
fn concise_field(out: &CmdOutput, key: &str) -> Option<String> {
    let prefix = format!("{key}=");
    out.stdout
        .split_whitespace()
        .find_map(|field| field.strip_prefix(&prefix).map(str::to_owned))
}

/// Flagless `launch --cmd <cmd> --format json`; returns the created pane id.
fn launch_flagless_json(server: &IsolatedTmuxServer, cmd: &str) -> String {
    let out = server.cli(&["launch", "--cmd", cmd, "--format", "json"]);
    out.assert_success("flagless launch");
    json_pane_and_name(&out).0
}

/// Kill `target` from the creating cwd without `--any` and assert exactly that pane
/// left the server.
fn assert_guarded_kill_removes_exactly(server: &IsolatedTmuxServer, target: &str, pane: &str) {
    let before = all_pane_ids(server);
    assert!(before.contains(&pane.to_owned()), "pane {pane} must exist");
    let killed = server.cli(&["kill", "--target", target]);
    killed.assert_success("kill --target <derived name> without --any");
    let expected: Vec<String> = before.into_iter().filter(|p| p != pane).collect();
    assert_eq!(
        all_pane_ids(server),
        expected,
        "kill --target {target} must remove exactly pane {pane}"
    );
}

#[test]
fn flagless_launch_registers_a_non_empty_name() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();

    let pane = launch_flagless_json(&server, "sh");

    assert!(
        !registered_name(&server, &pane).is_empty(),
        "a flagless launch pane must carry a non-empty @tt-name; options: {:?}",
        pane_user_options(&server, &pane)
    );
}

#[test]
fn flagless_launch_name_derives_from_the_command_first_word() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();

    let pane = launch_flagless_json(&server, "cargo --version");

    let name = registered_name(&server, &pane);
    assert!(
        name.starts_with("cargo-"),
        "a flagless `launch --cmd 'cargo --version'` must be named cargo-<suffix>; got {name:?}"
    );
}

#[test]
fn flagless_launch_registers_name_launched_at_and_cwd() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();

    let pane = launch_flagless_json(&server, "sleep 600");

    let keys: Vec<String> = pane_user_options(&server, &pane)
        .into_iter()
        .map(|(key, _)| key)
        .collect();
    for key in ["@tt-name", "@tt-launched-at", "@tt-cwd"] {
        assert!(
            keys.iter().any(|k| k == key),
            "show-options -p must list {key} on a flagless launch pane; got {keys:?}"
        );
    }
}

#[test]
fn flagless_launch_with_no_usable_first_word_uses_the_fixed_stem_and_resolves_by_name() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();

    // `:` yields no letter or digit, so the stem falls back to `pane`.
    let pane = launch_flagless_json(&server, ": ; sleep 600");

    let name = registered_name(&server, &pane);
    assert!(
        name.starts_with("pane-"),
        "a first word without a letter or digit must give the fixed stem; got {name:?}"
    );
    assert_guarded_kill_removes_exactly(&server, &name, &pane);
}

#[test]
fn flagless_launch_json_and_concise_report_the_registered_name() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();

    let json = server.cli(&["launch", "--cmd", "sleep 600", "--format", "json"]);
    json.assert_success("flagless launch --format json");
    let (pane, name) = json_pane_and_name(&json);
    let registered = registered_name(&server, &pane);
    assert!(!registered.is_empty(), "the pane must carry @tt-name");
    assert_eq!(
        name.as_str(),
        Some(registered.as_str()),
        "launch JSON name must equal the pane's @tt-name; stdout: {}",
        json.stdout
    );

    let concise = server.cli(&["launch", "--cmd", "sleep 600"]);
    concise.assert_success("flagless concise launch");
    let pane = concise_field(&concise, "pane").expect("concise output must carry pane=");
    let registered = registered_name(&server, &pane);
    assert!(!registered.is_empty(), "the pane must carry @tt-name");
    assert_eq!(
        concise_field(&concise, "name"),
        Some(registered),
        "concise launch must print name=<@tt-name>; stdout: {}",
        concise.stdout
    );
}

#[test]
fn three_concurrent_flagless_launches_get_distinct_names() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();

    let children: Vec<_> = (0..3)
        .map(|_| {
            server
                .command_with_cli_env(BIN, &CliOptions::default())
                .args(["launch", "--cmd", "sleep 600", "--format", "json"])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("spawn concurrent launch")
        })
        .collect();
    let outputs: Vec<CmdOutput> = children
        .into_iter()
        .enumerate()
        .map(|(i, child)| {
            wait_for_child(
                child,
                &format!("concurrent launch {i}"),
                Duration::from_secs(60),
            )
        })
        .collect();

    let mut names = Vec::new();
    for (i, out) in outputs.iter().enumerate() {
        out.assert_success(&format!("concurrent launch {i}"));
        let (pane, _) = json_pane_and_name(out);
        let name = registered_name(&server, &pane);
        assert!(!name.is_empty(), "concurrent launch {i} pane must be named");
        names.push(name);
    }
    names.sort();
    names.dedup();
    assert_eq!(
        names.len(),
        3,
        "three concurrent same-command launches must get pairwise distinct names: {names:?}"
    );
}

/// A per-test working directory under the server's private tmpdir, canonicalized
/// (on macOS `/tmp` is a symlink, and the CLI records the resolved cwd).
fn private_cwd(server: &IsolatedTmuxServer, leaf: &str) -> std::path::PathBuf {
    let dir = server.tmpdir().join(leaf);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::canonicalize(&dir).unwrap()
}

fn cli_in(server: &IsolatedTmuxServer, args: &[&str], cwd: &std::path::Path) -> CmdOutput {
    server.run_cli(
        args,
        CliOptions {
            cwd: Some(cwd),
            ..CliOptions::default()
        },
    )
}

#[test]
fn kill_without_any_acts_on_a_flagless_launch_pane_from_the_creating_cwd() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let cwd_a = private_cwd(&server, "cwd-a");

    let launched = cli_in(
        &server,
        &["launch", "--cmd", "sleep 600", "--format", "json"],
        &cwd_a,
    );
    launched.assert_success("flagless launch from cwd A");
    let (pane, _) = json_pane_and_name(&launched);

    let killed = cli_in(&server, &["kill", "--target", &pane], &cwd_a);
    killed.assert_success("kill --target <pane id> from cwd A without --any");
    assert!(
        !all_pane_ids(&server).contains(&pane),
        "pane {pane} must be gone after kill"
    );
}

#[test]
fn kill_from_another_cwd_is_denied_naming_the_creating_cwd() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let cwd_a = private_cwd(&server, "cwd-a");
    let cwd_b = private_cwd(&server, "cwd-b");

    let launched = cli_in(
        &server,
        &["launch", "--cmd", "sleep 600", "--format", "json"],
        &cwd_a,
    );
    launched.assert_success("flagless launch from cwd A");
    let (pane, _) = json_pane_and_name(&launched);

    let killed = cli_in(&server, &["kill", "--target", &pane], &cwd_b);
    assert_ne!(killed.status, 0, "kill from cwd B must be denied");
    let cwd_a = cwd_a.to_string_lossy();
    assert!(
        killed
            .stderr
            .contains(&format!("owned by another cwd ({cwd_a})")),
        "the denial must name cwd A as the other cwd; stderr: {}",
        killed.stderr
    );
    assert!(
        !killed.stderr.contains("not created by tmux-tools"),
        "the denial must not claim the pane is foreign; stderr: {}",
        killed.stderr
    );
    assert!(
        all_pane_ids(&server).contains(&pane),
        "pane {pane} must survive"
    );
}

#[test]
fn explicit_name_collision_and_raw_output_are_preserved() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let name = format!("explicit-{}", std::process::id());

    let first = server.cli(&[
        "launch",
        "--cmd",
        "sleep 600",
        "--name",
        &name,
        "--format",
        "json",
    ]);
    first.assert_success("launch --name");
    let (pane, reported) = json_pane_and_name(&first);
    assert_eq!(
        registered_name(&server, &pane),
        name,
        "--name registers exactly"
    );
    assert_eq!(reported.as_str(), Some(name.as_str()));

    let second = server.cli(&["launch", "--cmd", "sleep 600", "--name", &name]);
    assert_ne!(second.status, 0, "a second launch --name {name} must fail");
    assert!(
        second
            .stderr
            .contains(&format!("name '{name}' is already used by pane {pane}")),
        "the existing name-collision error must be reported; stderr: {}",
        second.stderr
    );

    let raw = server.cli(&["launch", "--cmd", "sleep 600", "--format", "raw"]);
    raw.assert_success("flagless launch --format raw");
    let pane_id = raw.stdout.strip_suffix('\n').unwrap_or_default();
    assert!(
        pane_id.starts_with('%')
            && pane_id.len() > 1
            && pane_id[1..].chars().all(|c| c.is_ascii_digit()),
        "raw stdout must be exactly the bare pane id and a newline; got {:?}",
        raw.stdout
    );
}

/// The registry the auto-name `spawn-agent` criteria use: one agent, `tt-fake-tui`,
/// whose binary is the fixture (no installed vendor agent).
#[cfg(feature = "test-fixtures")]
fn fake_tui_agent_config() -> AgentsConfig {
    let config = AgentsConfig::new();
    config.write_agents_toml(&format!(
        r#"
[tt-fake-tui]
binary = "{fake}"

[tt-fake-tui.access.default]
args = []
"#,
        fake = FAKE_TUI_BIN
    ));
    config
}

#[cfg(feature = "test-fixtures")]
#[test]
fn flagless_spawn_agent_registers_a_non_empty_name() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let config = fake_tui_agent_config();

    let spawned = server.cli_env(
        &["spawn-agent", "tt-fake-tui", "--bare", "--format", "json"],
        config.xdg(),
    );
    spawned.assert_success("flagless spawn-agent");
    let (pane, _) = json_pane_and_name(&spawned);

    assert!(
        !registered_name(&server, &pane).is_empty(),
        "a flagless spawn-agent pane must carry a non-empty @tt-name; options: {:?}",
        pane_user_options(&server, &pane)
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn flagless_spawn_agent_name_derives_from_the_agent_command_and_resolves_by_name() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let config = fake_tui_agent_config();

    let spawned = server.cli_env(
        &["spawn-agent", "tt-fake-tui", "--bare", "--format", "json"],
        config.xdg(),
    );
    spawned.assert_success("flagless spawn-agent");
    let (pane, _) = json_pane_and_name(&spawned);

    let name = registered_name(&server, &pane);
    assert!(
        name.starts_with("tt-fake-tui-"),
        "the name must derive from the agent binary's basename; got {name:?}"
    );
    assert_guarded_kill_removes_exactly(&server, &name, &pane);
}

#[cfg(feature = "test-fixtures")]
#[test]
fn flagless_spawn_agent_json_and_concise_report_the_registered_name() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let config = fake_tui_agent_config();

    let json = server.cli_env(
        &["spawn-agent", "tt-fake-tui", "--bare", "--format", "json"],
        config.xdg(),
    );
    json.assert_success("flagless spawn-agent --format json");
    let (pane, name) = json_pane_and_name(&json);
    let registered = registered_name(&server, &pane);
    assert!(!registered.is_empty(), "the pane must carry @tt-name");
    assert_eq!(
        name.as_str(),
        Some(registered.as_str()),
        "spawn-agent JSON name must equal the pane's @tt-name; stdout: {}",
        json.stdout
    );

    let concise = server.cli_env(&["spawn-agent", "tt-fake-tui", "--bare"], config.xdg());
    concise.assert_success("flagless concise spawn-agent");
    let pane = concise_field(&concise, "pane").expect("concise output must carry pane=");
    let registered = registered_name(&server, &pane);
    assert!(!registered.is_empty(), "the pane must carry @tt-name");
    assert_eq!(
        concise_field(&concise, "name"),
        Some(registered),
        "concise spawn-agent must print name=<@tt-name>; stdout: {}",
        concise.stdout
    );
}

// ---------------------------------------------------------------------------
// ISSUE-260801-1310-04 — the core layout module owns placement, and both spawning
// verbs report the measured geometry of the window the pane landed in.
//
// These tests deliberately carry no "tmux not on PATH" skip: when the behavior or
// tmux is absent they fail.
// ---------------------------------------------------------------------------

/// The landing a spawning verb's `--format json` stdout reports:
/// `(pane_id, window_id, min_pane_cols, min_pane_rows)`.
fn json_landing(out: &CmdOutput, ctx: &str) -> (String, String, u64, u64) {
    out.assert_success(ctx);
    let payload: serde_json::Value = serde_json::from_str(out.stdout.trim())
        .unwrap_or_else(|e| panic!("{ctx}: JSON should parse ({e}): {:?}", out.stdout));
    let text = |key: &str| {
        payload
            .get(key)
            .and_then(|value| value.as_str())
            .unwrap_or_else(|| panic!("{ctx}: JSON must carry string {key}: {}", out.stdout))
            .to_owned()
    };
    let number = |key: &str| {
        payload
            .get(key)
            .and_then(|value| value.as_u64())
            .unwrap_or_else(|| panic!("{ctx}: JSON must carry numeric {key}: {}", out.stdout))
    };
    (
        text("pane_id"),
        text("window_id"),
        number("min_pane_cols"),
        number("min_pane_rows"),
    )
}

/// The landing as tmux itself reports it for `pane`: the pane's `#{window_id}` and
/// the componentwise minimum of `list-panes -t <window_id> -F '#{pane_width}
/// #{pane_height}'`.
fn tmux_landing(server: &IsolatedTmuxServer, pane: &str) -> (String, u64, u64) {
    let window = tmux_format(server, pane, "#{window_id}");
    let out = server.tmux(&[
        "list-panes",
        "-t",
        &window,
        "-F",
        "#{pane_width} #{pane_height}",
    ]);
    out.assert_success("list-panes of the landing window");
    let sizes: Vec<(u64, u64)> = out
        .stdout
        .lines()
        .map(|line| {
            let (cols, rows) = line.split_once(' ').expect("width height");
            (cols.parse().unwrap(), rows.parse().unwrap())
        })
        .collect();
    assert!(!sizes.is_empty(), "the landing window must list panes");
    let cols = sizes.iter().map(|(cols, _)| *cols).min().unwrap();
    let rows = sizes.iter().map(|(_, rows)| *rows).min().unwrap();
    (window, cols, rows)
}

/// Assert a concise line carries the landing tmux reports for its `pane=`.
fn assert_concise_landing(server: &IsolatedTmuxServer, out: &CmdOutput, ctx: &str) {
    out.assert_success(ctx);
    let pane = concise_field(out, "pane")
        .unwrap_or_else(|| panic!("{ctx}: concise must carry pane=: {}", out.stdout));
    let (window, cols, rows) = tmux_landing(server, &pane);
    assert!(
        out.stdout.contains(&window),
        "{ctx}: concise must contain the pane's window id {window}: {}",
        out.stdout
    );
    assert_eq!(
        concise_field(out, "window_id"),
        Some(window),
        "{ctx}: concise must carry window_id=<the pane's window id>: {}",
        out.stdout
    );
    assert_eq!(
        concise_field(out, "min_pane_cols"),
        Some(cols.to_string()),
        "{ctx}: concise must carry the measured minimum width: {}",
        out.stdout
    );
    assert_eq!(
        concise_field(out, "min_pane_rows"),
        Some(rows.to_string()),
        "{ctx}: concise must carry the measured minimum height: {}",
        out.stdout
    );
}

/// The pane's `@tt-*` registration keys, sorted, asserting that none is present with
/// an empty value.
fn tt_registration_keys(server: &IsolatedTmuxServer, pane: &str) -> Vec<String> {
    let mut keys = Vec::new();
    for (key, value) in pane_user_options(server, pane) {
        if !key.starts_with("@tt-") {
            continue;
        }
        assert!(
            !value.is_empty(),
            "registration key {key} on {pane} must not be present with an empty value"
        );
        keys.push(key);
    }
    keys.sort();
    keys
}

fn sorted_keys(keys: &[&str]) -> Vec<String> {
    let mut keys: Vec<String> = keys.iter().map(|key| (*key).to_owned()).collect();
    keys.sort();
    keys
}

/// Preservation: a flagless `launch` from a window holding only the (not owned)
/// caller pane is still the horizontal split that gives the new pane 70% of the
/// window width, with both panes at full height, and `@tt-tiled` stays absent.
#[test]
fn flagless_launch_inside_tmux_splits_horizontally_giving_the_new_pane_seventy_percent() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();

    let pane = launch_flagless_json(&server, "sh");

    let window = tmux_format(&server, &pane, "#{window_id}");
    assert_eq!(
        window,
        tmux_format(&server, server.pane(), "#{window_id}"),
        "a flagless launch must split the calling pane's window"
    );
    let width: i64 = tmux_format(&server, &window, "#{window_width}")
        .parse()
        .unwrap();
    let height: i64 = tmux_format(&server, &window, "#{window_height}")
        .parse()
        .unwrap();
    let out = server.tmux(&[
        "list-panes",
        "-t",
        &window,
        "-F",
        "#{pane_id} #{pane_left} #{pane_top} #{pane_width} #{pane_height}",
    ]);
    out.assert_success("list-panes of the split window");
    let panes: Vec<Vec<String>> = out
        .stdout
        .lines()
        .map(|line| line.split(' ').map(str::to_owned).collect())
        .collect();
    assert_eq!(panes.len(), 2, "the window must hold two panes: {panes:?}");
    let field = |row: &[String], i: usize| -> i64 { row[i].parse().unwrap() };
    let new = panes.iter().find(|row| row[0] == pane).expect("new pane");
    let old = panes
        .iter()
        .find(|row| row[0] != pane)
        .expect("calling pane");
    for row in [new, old] {
        assert_eq!(
            field(row, 2),
            0,
            "both panes must start at the top: {panes:?}"
        );
        assert_eq!(
            field(row, 4),
            height,
            "both panes must span the full window height: {panes:?}"
        );
    }
    assert!(
        field(new, 1) > field(old, 1),
        "the split must be horizontal, new pane to the right: {panes:?}"
    );
    assert!(
        (field(new, 3) - width * 70 / 100).abs() <= 1,
        "the new pane must have 70% of the {width}-column window: {panes:?}"
    );
    // The calling pane is not ours, so the window was not ours before the split: the
    // first placement is not a tiling one and records no layout intent.
    assert!(
        !tiled_marker_present(&server, &window),
        "the first placement into a window not owned must leave @tt-tiled absent"
    );
}

/// `launch --format json` reports the landing window's id and its componentwise
/// measured minima, here taken from two different panes.
#[test]
fn launch_json_reports_the_landing_window_and_its_measured_minima() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    // A short full-width pane below the calling pane: the window's minimum height then
    // comes from it, and its minimum width from the narrowed calling pane.
    server
        .tmux(&[
            "split-window",
            "-v",
            "-l",
            "10",
            "-d",
            "-t",
            server.pane(),
            "sleep",
            "600",
        ])
        .assert_success("add a short pane below the calling pane");

    let out = server.cli(&["launch", "--cmd", "sleep 600", "--format", "json"]);
    let (pane, window, cols, rows) = json_landing(&out, "launch --format json");

    assert_eq!(
        window,
        tmux_format(&server, &pane, "#{window_id}"),
        "window_id must be the pane's window id"
    );
    assert_eq!(
        tmux_landing(&server, &pane),
        (window, cols, rows),
        "the minima must be the componentwise minimum of the window's panes; stdout: {}",
        out.stdout
    );
    assert_eq!(rows, 10, "the minimum height must come from the short pane");
}

#[test]
fn launch_concise_reports_the_landing_window_and_its_measured_minima() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();

    let out = server.cli(&["launch", "--cmd", "sleep 600", "--format", "concise"]);
    assert_concise_landing(&server, &out, "launch --format concise");
}

#[test]
fn launch_raw_output_is_exactly_the_pane_id() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();

    let out = server.cli(&["launch", "--cmd", "sleep 600", "--format", "raw"]);
    out.assert_success("launch --format raw");
    let pane = out.stdout.strip_suffix('\n').unwrap_or_default();
    assert!(
        pane.starts_with('%') && pane[1..].parse::<u32>().is_ok(),
        "raw stdout must be exactly the pane id and a newline; got {:?}",
        out.stdout
    );
    assert!(all_pane_ids(&server).contains(&pane.to_owned()));
}

#[test]
fn flagless_launch_registers_exactly_name_launched_at_and_cwd() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();

    let pane = launch_flagless_json(&server, "sleep 600");

    assert_eq!(
        tt_registration_keys(&server, &pane),
        sorted_keys(&["@tt-name", "@tt-launched-at", "@tt-cwd"]),
        "a flagless launch registers exactly name, launched-at and cwd"
    );
}

/// Outside tmux, `launch` lands in a window of the managed `tmux-tools` session.
#[test]
fn outside_tmux_launch_reports_a_window_in_the_managed_session() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_outside();

    let out = server.cli(&["launch", "--cmd", "sleep 600", "--format", "json"]);
    let (pane, window, cols, rows) = json_landing(&out, "outside-tmux launch --format json");

    assert_eq!(
        tmux_format(&server, &window, "#{session_name}"),
        "tmux-tools"
    );
    assert_eq!(tmux_landing(&server, &pane), (window, cols, rows));
}

/// `launch --session <s>` without `--target` reports a new window in session `<s>`.
#[test]
fn launch_with_session_scope_reports_a_new_window_in_that_session() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_outside();
    let session_target = format!("={HARNESS_SESSION}");
    let before = server.tmux(&["list-windows", "-t", &session_target, "-F", "#{window_id}"]);
    before.assert_success("list harness session windows");

    let out = server.cli(&[
        "launch",
        "--cmd",
        "sleep 600",
        "--session",
        HARNESS_SESSION,
        "--format",
        "json",
    ]);
    let (pane, window, cols, rows) = json_landing(&out, "launch --session --format json");

    assert!(
        !before.stdout.lines().any(|line| line == window),
        "the reported window {window} must be new; windows before: {:?}",
        before.stdout
    );
    assert_eq!(
        tmux_format(&server, &window, "#{session_name}"),
        HARNESS_SESSION
    );
    assert_eq!(tmux_landing(&server, &pane), (window, cols, rows));
}

#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_json_reports_the_landing_window_and_its_measured_minima() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let config = fake_tui_agent_config();

    let out = server.cli_env(
        &["spawn-agent", "tt-fake-tui", "--bare", "--format", "json"],
        config.xdg(),
    );
    let (pane, window, cols, rows) = json_landing(&out, "spawn-agent --format json");

    assert_eq!(window, tmux_format(&server, &pane, "#{window_id}"));
    assert_eq!(
        tmux_landing(&server, &pane),
        (window, cols, rows),
        "spawn-agent minima must be the window's measured minima; stdout: {}",
        out.stdout
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_concise_reports_the_landing_window_and_its_measured_minima() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let config = fake_tui_agent_config();

    let out = server.cli_env(
        &[
            "spawn-agent",
            "tt-fake-tui",
            "--bare",
            "--format",
            "concise",
        ],
        config.xdg(),
    );
    assert_concise_landing(&server, &out, "spawn-agent --format concise");
}

#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_raw_output_is_exactly_the_pane_id() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let config = fake_tui_agent_config();

    let out = server.cli_env(
        &["spawn-agent", "tt-fake-tui", "--bare", "--format", "raw"],
        config.xdg(),
    );
    out.assert_success("spawn-agent --format raw");
    let pane = out.stdout.strip_suffix('\n').unwrap_or_default();
    assert!(
        pane.starts_with('%') && pane[1..].parse::<u32>().is_ok(),
        "raw stdout must be exactly the pane id and a newline; got {:?}",
        out.stdout
    );
    assert!(all_pane_ids(&server).contains(&pane.to_owned()));
}

#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_without_access_or_trailing_args_registers_exactly_the_agent_set() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let config = fake_tui_agent_config();

    let out = server.cli_env(
        &["spawn-agent", "tt-fake-tui", "--bare", "--format", "json"],
        config.xdg(),
    );
    out.assert_success("flagless spawn-agent");
    let (pane, _) = json_pane_and_name(&out);

    assert_eq!(
        tt_registration_keys(&server, &pane),
        sorted_keys(&[
            "@tt-name",
            "@tt-launched-at",
            "@tt-cwd",
            "@tt-agent",
            "@tt-surface",
        ]),
        "spawn-agent without --access or trailing arguments registers neither @tt-access nor the unvalidated mark"
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_with_access_and_trailing_args_registers_access_and_unvalidated_mark() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let config = fake_tui_agent_config();

    let out = server.cli_env(
        &[
            "spawn-agent",
            "--access",
            "default",
            "--bare",
            "--format",
            "json",
            "tt-fake-tui",
            "--",
            "--quiet-submit",
        ],
        config.xdg(),
    );
    out.assert_success("spawn-agent --access default tt-fake-tui -- --quiet-submit");
    let (pane, _) = json_pane_and_name(&out);

    assert_eq!(
        tt_registration_keys(&server, &pane),
        sorted_keys(&[
            "@tt-name",
            "@tt-launched-at",
            "@tt-cwd",
            "@tt-agent",
            "@tt-surface",
            "@tt-access",
            "@tt-surface-unvalidated",
        ]),
        "--access and trailing caller arguments add @tt-access and @tt-surface-unvalidated"
    );
}

// ---------------------------------------------------------------------------
// ISSUE-260801-1310-05 — per-surface floors and the `below_floor` verdict.
//
// Every case injects its own `XDG_CONFIG_HOME` (empty unless the test writes an
// `agents.toml`), so the developer's registry never decides a verdict. The cases carry
// no "tmux not on PATH" skip: when the behavior or tmux is absent they fail.
// ---------------------------------------------------------------------------

/// An agent no registry knows: its panes resolve to the 58x16 default floor.
const FLOOR_PROBE_AGENT: &str = "tt-floor-probe";

/// A throwaway `XDG_CONFIG_HOME` holding no `agents.toml` until a test writes one.
struct FloorXdg {
    dir: std::path::PathBuf,
}

impl FloorXdg {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "tt-floor-xdg-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("tmux-tools")).unwrap();
        Self { dir }
    }

    fn path(&self) -> &std::path::Path {
        &self.dir
    }

    fn write_agents_toml(&self, contents: &str) {
        std::fs::write(self.dir.join("tmux-tools").join("agents.toml"), contents).unwrap();
    }
}

impl Drop for FloorXdg {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Parse `--format json` stdout of a successful command.
fn json_payload(out: &CmdOutput, ctx: &str) -> serde_json::Value {
    out.assert_success(ctx);
    serde_json::from_str(out.stdout.trim())
        .unwrap_or_else(|e| panic!("{ctx}: JSON should parse ({e}): {:?}", out.stdout))
}

/// The JSON `below_floor` field, which must be present and boolean.
fn json_below_floor(payload: &serde_json::Value, ctx: &str) -> bool {
    payload
        .get("below_floor")
        .and_then(|value| value.as_bool())
        .unwrap_or_else(|| panic!("{ctx}: JSON must carry boolean below_floor: {payload}"))
}

/// Register `pane` with `@tt-agent` directly through tmux (no spawn involved).
fn register_agent_directly(server: &IsolatedTmuxServer, pane: &str, agent: &str) {
    server
        .tmux(&["set-option", "-p", "-t", pane, "@tt-agent", agent])
        .assert_success("set @tt-agent directly");
}

/// Crowd the harness window: a 200-column pane to the right of the calling pane, which
/// leaves the calling pane 79 columns wide, so a 70% split of it yields panes narrower
/// than 58 columns. Returns the new right-hand pane.
fn crowd_calling_pane(server: &IsolatedTmuxServer) -> String {
    let out = server.tmux(&[
        "split-window",
        "-h",
        "-d",
        "-l",
        "200",
        "-t",
        server.pane(),
        "-P",
        "-F",
        "#{pane_id}",
        "sleep",
        "600",
    ]);
    out.assert_success("crowd the calling pane");
    out.stdout.trim().to_owned()
}

/// Assert a spawning verb's verdict (`below`) in the given format.
fn assert_spawn_verdict(out: &CmdOutput, format: &str, below: bool, ctx: &str) {
    match format {
        "json" => {
            let payload = json_payload(out, ctx);
            assert_eq!(
                json_below_floor(&payload, ctx),
                below,
                "{ctx}: below_floor; stdout: {}",
                out.stdout
            );
        }
        "concise" => {
            out.assert_success(ctx);
            assert_eq!(
                concise_field(out, "below_floor"),
                Some(below.to_string()),
                "{ctx}: concise must carry below_floor={below}; stdout: {}",
                out.stdout
            );
        }
        other => panic!("unexpected format {other}"),
    }
}

/// `launch` into a window whose agent pane's floor (58x16) the landing breaks. The
/// agent pane makes the window owned, so the setup's 70% split of the calling pane is
/// the explicit opt-out `--split h --size 70` rather than a (tiling) flagless launch.
fn launch_into_crowded_agent_window(format: &str) {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let xdg = FloorXdg::new();
    let agent_pane = crowd_calling_pane(&server);
    register_agent_directly(&server, &agent_pane, FLOOR_PROBE_AGENT);

    let out = server.cli_env(
        &[
            "launch",
            "--cmd",
            "sleep 600",
            "--split",
            "h",
            "--size",
            "70",
            "--format",
            format,
        ],
        xdg.path(),
    );
    assert_spawn_verdict(
        &out,
        format,
        true,
        &format!("launch --format {format} (crowded)"),
    );
}

/// `launch` into a window holding an agent pane, with room for its floor.
fn launch_into_roomy_agent_window(format: &str) {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let xdg = FloorXdg::new();
    register_agent_directly(&server, server.pane(), FLOOR_PROBE_AGENT);

    let out = server.cli_env(
        &["launch", "--cmd", "sleep 600", "--format", format],
        xdg.path(),
    );
    assert_spawn_verdict(
        &out,
        format,
        false,
        &format!("launch --format {format} (roomy)"),
    );
}

#[test]
fn launch_json_reports_below_floor_in_a_crowded_agent_window() {
    launch_into_crowded_agent_window("json");
}

#[test]
fn launch_concise_reports_below_floor_in_a_crowded_agent_window() {
    launch_into_crowded_agent_window("concise");
}

#[test]
fn launch_json_reports_not_below_floor_in_a_roomy_agent_window() {
    launch_into_roomy_agent_window("json");
}

#[test]
fn launch_concise_reports_not_below_floor_in_a_roomy_agent_window() {
    launch_into_roomy_agent_window("concise");
}

/// A window with no `@tt-agent` pane has no effective floor: however crowded, the
/// verdict is present and false.
#[test]
fn launch_json_into_a_crowded_window_without_agents_reports_below_floor_false() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let xdg = FloorXdg::new();
    crowd_calling_pane(&server);

    let out = server.cli_env(
        &["launch", "--cmd", "sleep 600", "--format", "json"],
        xdg.path(),
    );
    let (pane, _, cols, _) = json_landing(&out, "launch --format json (crowded, no agents)");
    assert!(
        cols < 58,
        "the window must be crowded below 58 columns; got {cols}"
    );
    assert!(
        tt_registration_keys(&server, &pane)
            .iter()
            .all(|key| key != "@tt-agent"),
        "launch registers no agent"
    );
    let payload = json_payload(&out, "launch --format json");
    assert!(
        !json_below_floor(&payload, "launch --format json (crowded, no agents)"),
        "a window without agent panes is never below floor: {}",
        out.stdout
    );
}

/// `spawn-agent` lands its own agent pane (the fixture agent, default floor 58x16)
/// either in a crowded window or with room.
#[cfg(feature = "test-fixtures")]
fn spawn_agent_verdict(format: &str, crowded: bool) {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let config = fake_tui_agent_config();
    if crowded {
        crowd_calling_pane(&server);
    }

    let out = server.cli_env(
        &["spawn-agent", "tt-fake-tui", "--bare", "--format", format],
        config.xdg(),
    );
    assert_spawn_verdict(
        &out,
        format,
        crowded,
        &format!("spawn-agent --format {format} (crowded: {crowded})"),
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_json_reports_below_floor_in_a_crowded_window() {
    spawn_agent_verdict("json", true);
}

#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_concise_reports_below_floor_in_a_crowded_window() {
    spawn_agent_verdict("concise", true);
}

#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_json_reports_not_below_floor_in_a_roomy_window() {
    spawn_agent_verdict("json", false);
}

#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_concise_reports_not_below_floor_in_a_roomy_window() {
    spawn_agent_verdict("concise", false);
}

/// A new detached window in the harness session; returns its pane.
fn new_window_pane(server: &IsolatedTmuxServer) -> String {
    let target = format!("={HARNESS_SESSION}:");
    let out = server.tmux(&[
        "new-window",
        "-d",
        "-t",
        &target,
        "-P",
        "-F",
        "#{pane_id}",
        "sleep",
        "600",
    ]);
    out.assert_success("create a window");
    out.stdout.trim().to_owned()
}

/// A window holding one `@tt-agent` pane, crowded below 58 columns by direct
/// `tmux split-window` calls. Returns the agent pane.
fn crowded_window_with_agent(server: &IsolatedTmuxServer) -> String {
    let pane = new_window_pane(server);
    register_agent_directly(server, &pane, FLOOR_PROBE_AGENT);
    for _ in 0..3 {
        server
            .tmux(&["split-window", "-h", "-d", "-t", &pane, "sleep", "600"])
            .assert_success("crowd the window by a direct split");
    }
    pane
}

/// A window holding one `@tt-agent` pane and nothing else. Returns the agent pane.
fn roomy_window_with_agent(server: &IsolatedTmuxServer) -> String {
    let pane = new_window_pane(server);
    register_agent_directly(server, &pane, FLOOR_PROBE_AGENT);
    pane
}

/// A `key: value` line of `status --format concise`.
fn status_concise_field(out: &CmdOutput, key: &str) -> Option<String> {
    let prefix = format!("{key}: ");
    out.stdout
        .lines()
        .find_map(|line| line.strip_prefix(&prefix).map(str::to_owned))
}

/// `status` pointed at `pane` reports its window's measured minima (as tmux reports
/// them) and the expected verdict, in `json` and `concise`.
fn assert_status_verdict(server: &IsolatedTmuxServer, xdg: &FloorXdg, pane: &str, below: bool) {
    let (_, cols, rows) = tmux_landing(server, pane);

    let json = server.cli_env(
        &["status", "--target", pane, "--format", "json"],
        xdg.path(),
    );
    let payload = json_payload(&json, "status --format json");
    assert_eq!(
        json_below_floor(&payload, "status --format json"),
        below,
        "status json below_floor for {pane}: {}",
        json.stdout
    );
    assert_eq!(
        payload.get("min_pane_cols").and_then(|v| v.as_u64()),
        Some(cols),
        "status json min_pane_cols: {}",
        json.stdout
    );
    assert_eq!(
        payload.get("min_pane_rows").and_then(|v| v.as_u64()),
        Some(rows),
        "status json min_pane_rows: {}",
        json.stdout
    );
    assert!(
        payload.get("min_cols").is_none() && payload.get("min_rows").is_none(),
        "status must not reuse the registry's floor names: {}",
        json.stdout
    );

    let concise = server.cli_env(
        &["status", "--target", pane, "--format", "concise"],
        xdg.path(),
    );
    concise.assert_success("status --format concise");
    assert_eq!(
        status_concise_field(&concise, "below_floor"),
        Some(below.to_string()),
        "status concise below_floor for {pane}: {}",
        concise.stdout
    );
    assert_eq!(
        status_concise_field(&concise, "min_pane_cols"),
        Some(cols.to_string()),
        "status concise min_pane_cols: {}",
        concise.stdout
    );
    assert_eq!(
        status_concise_field(&concise, "min_pane_rows"),
        Some(rows.to_string()),
        "status concise min_pane_rows: {}",
        concise.stdout
    );
}

#[test]
fn status_reports_a_window_crowded_by_direct_splits_below_floor() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let xdg = FloorXdg::new();
    let pane = crowded_window_with_agent(&server);
    let (_, cols, _) = tmux_landing(&server, &pane);
    assert!(
        cols < 58,
        "the window must be crowded below 58 columns; got {cols}"
    );

    assert_status_verdict(&server, &xdg, &pane, true);
}

#[test]
fn status_reports_a_roomy_window_with_the_same_registration_not_below_floor() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let xdg = FloorXdg::new();
    let pane = roomy_window_with_agent(&server);

    assert_status_verdict(&server, &xdg, &pane, false);
}

/// The tmux format `status --format raw` passes through, as it stood before floors.
fn status_raw_format() -> String {
    [
        "#{session_name}",
        "#{window_index}.#{window_name}",
        "#{pane_index}.#{pane_id}",
        "#{@tt-name}",
        "#{@tt-agent}",
        "#{@tt-access}",
        "#{@tt-launched-at}",
        "#{@tt-cwd}",
    ]
    .join("\x1f")
}

#[test]
fn status_raw_is_byte_for_byte_the_unchanged_passthrough() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let xdg = FloorXdg::new();
    let pane = crowded_window_with_agent(&server);

    let raw = server.cli_env(
        &["status", "--target", &pane, "--format", "raw"],
        xdg.path(),
    );
    raw.assert_success("status --format raw");
    let expected = server.tmux(&["display-message", "-p", "-t", &pane, &status_raw_format()]);
    expected.assert_success("display the status format directly");
    assert_eq!(
        raw.stdout, expected.stdout,
        "raw must be the passthrough, byte for byte"
    );
    assert_eq!(raw.stderr, "", "raw prints nothing on stderr");
}

/// The unparsable `agents.toml` the load-failure criteria inject.
const UNPARSABLE_AGENTS_TOML: &str = "[codex\nmin_cols = 50\n";

fn assert_registry_warning(out: &CmdOutput, ctx: &str) {
    let warnings: Vec<&str> = out
        .stderr
        .lines()
        .filter(|line| line.starts_with("warning: agent registry"))
        .collect();
    assert_eq!(
        warnings.len(),
        1,
        "{ctx}: stderr must carry exactly one registry warning line: {:?}",
        out.stderr
    );
    assert!(
        warnings[0].ends_with("; using built-in floors"),
        "{ctx}: the warning must say the built-in floors are used: {:?}",
        warnings[0]
    );
    assert!(
        warnings[0].contains("agents.toml"),
        "{ctx}: the warning must name the file: {:?}",
        warnings[0]
    );
}

#[test]
fn unparsable_agents_toml_warns_and_launch_and_status_still_report_floors() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let broken = FloorXdg::new();
    broken.write_agents_toml(UNPARSABLE_AGENTS_TOML);
    let empty = FloorXdg::new();

    let before = all_pane_ids(&server);
    let launch = server.cli_env(
        &["launch", "--cmd", "sh", "--format", "json"],
        broken.path(),
    );
    let payload = json_payload(&launch, "launch with an unparsable agents.toml");
    json_below_floor(&payload, "launch with an unparsable agents.toml");
    assert_registry_warning(&launch, "launch");
    let pane = payload["pane_id"].as_str().expect("pane_id").to_owned();
    let after = all_pane_ids(&server);
    assert_eq!(
        after.len(),
        before.len() + 1,
        "launch must create exactly one pane: before {before:?}, after {after:?}"
    );
    assert!(after.contains(&pane));

    let status = server.cli_env(
        &["status", "--target", &pane, "--format", "json"],
        broken.path(),
    );
    let payload = json_payload(
        &status,
        "status --format json with an unparsable agents.toml",
    );
    json_below_floor(&payload, "status --format json");
    assert_registry_warning(&status, "status --format json");

    let concise = server.cli_env(
        &["status", "--target", &pane, "--format", "concise"],
        broken.path(),
    );
    concise.assert_success("status --format concise with an unparsable agents.toml");
    assert!(status_concise_field(&concise, "below_floor").is_some());
    assert_registry_warning(&concise, "status --format concise");

    // Pin the window name: automatic-rename could otherwise rename the window between
    // the two raw calls and make their stdout differ for a reason unrelated to agents.toml.
    server
        .tmux(&["set-window-option", "-t", &pane, "automatic-rename", "off"])
        .assert_success("set-window-option automatic-rename off");
    let raw_broken = server.cli_env(
        &["status", "--target", &pane, "--format", "raw"],
        broken.path(),
    );
    let raw_empty = server.cli_env(
        &["status", "--target", &pane, "--format", "raw"],
        empty.path(),
    );
    raw_broken.assert_success("status --format raw with an unparsable agents.toml");
    raw_empty.assert_success("status --format raw without agents.toml");
    assert_eq!(
        raw_broken.stdout, raw_empty.stdout,
        "raw stdout must not change"
    );
    assert_eq!(
        raw_broken.stderr, raw_empty.stderr,
        "raw stderr must not change"
    );
}

/// `status --target` with `TMUX` unset still renders a pane, so it loads the registry.
#[test]
fn status_target_outside_tmux_loads_the_registry_and_reports_the_verdict() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_outside();
    let broken = FloorXdg::new();
    broken.write_agents_toml(UNPARSABLE_AGENTS_TOML);
    let empty = FloorXdg::new();
    let pane = crowded_window_with_agent(&server);

    let json = server.cli_env(
        &["status", "--target", &pane, "--format", "json"],
        empty.path(),
    );
    let payload = json_payload(&json, "status --target outside tmux");
    assert!(json_below_floor(&payload, "status --target outside tmux"));

    let warned = server.cli_env(
        &["status", "--target", &pane, "--format", "json"],
        broken.path(),
    );
    json_payload(
        &warned,
        "status --target outside tmux, unparsable agents.toml",
    );
    assert_registry_warning(&warned, "status --target outside tmux");
}

/// The not-in-tmux output never loads the registry.
#[test]
fn status_not_in_tmux_output_is_unchanged_and_loads_no_registry() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_outside();
    let broken = FloorXdg::new();
    broken.write_agents_toml(UNPARSABLE_AGENTS_TOML);

    for (format, expected) in [
        ("concise", "not in tmux\n"),
        ("raw", "not in tmux\n"),
        // ISSUE-261107-0921-02 adds `host` and `host_state`, PRD-261109-2223-01
        // P6.3 adds `host_word`, and PRD-261212-0226-01 P4 adds `resume_command`;
        // nothing else changes.
        (
            "json",
            "{\n  \"host\": \"tmux\",\n  \"in_tmux\": false,\n  \"host_state\": null,\n  \"host_word\": null,\n  \"resume_command\": null\n}\n",
        ),
    ] {
        let out = server.cli_env(&["status", "--format", format], broken.path());
        out.assert_success(&format!("status --format {format} outside tmux"));
        assert_eq!(
            out.stdout, expected,
            "status --format {format} not-in-tmux output"
        );
        assert_eq!(
            out.stderr, "",
            "status --format {format} must not load the registry"
        );
    }
}

#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_and_wait_idle_still_fail_on_an_unparsable_agents_toml() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let broken = FloorXdg::new();
    broken.write_agents_toml(UNPARSABLE_AGENTS_TOML);

    let before = all_pane_ids(&server);
    let spawned = server.cli_env(
        &["spawn-agent", "codex", "--bare", "--format", "json"],
        broken.path(),
    );
    assert_ne!(spawned.status, 0, "spawn-agent must fail: {spawned:?}");
    assert_eq!(
        all_pane_ids(&server),
        before,
        "spawn-agent must create no pane"
    );

    // wait-idle reads the registry for a pane that names an agent.
    let agent_pane = roomy_window_with_agent(&server);
    let waited = server.cli_env(
        &["wait-idle", "--target", &agent_pane, "--timeout", "2"],
        broken.path(),
    );
    assert_ne!(waited.status, 0, "wait-idle must fail: {waited:?}");
}

/// The README section documenting floors (`### Floors` up to the next heading).
fn readme_floor_section() -> String {
    let readme = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md"))
        .expect("README should be readable");
    let start = readme
        .find("### Floors")
        .expect("README must document floors under a `### Floors` heading");
    let body = &readme[start + "### Floors".len()..];
    let end = body
        .find("\n## ")
        .into_iter()
        .chain(body.find("\n### "))
        .min()
        .unwrap_or(body.len());
    body[..end].to_owned()
}

#[test]
fn readme_documents_surface_floors_and_their_limits() {
    let section = readme_floor_section();
    let normalized = section.split_whitespace().collect::<Vec<_>>().join(" ");
    for needle in [
        "`min_cols`",
        "`min_rows`",
        "pre-surface rendering",
        "58×16",
        "assumption",
        "`codex` `default`",
        "`cursor` `default`",
        "`claude` `rich`",
        "`agy` `default` | 16×9",
        "status-line pattern",
        "`ready_regex`",
        "`ready_lines`",
        "does not enforce",
        "agent versions",
        "`validated_version`",
    ] {
        assert!(
            normalized.contains(needle),
            "README's floor section must mention {needle:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// ISSUE-260802-0128-01 — tile is the default placement inside tmux: split, then
// retile the window with tmux's `tiled` layout when it held an owned pane before the
// split, recorded by the `@tt-tiled` window marker; explicit sizing opts out.
//
// "Retiled" means the window's pane geometry equals what an explicit
// `select-layout tiled` of the same panes produces. These cases carry no "tmux not on
// PATH" skip: when the behavior or tmux is absent they fail.
// ---------------------------------------------------------------------------

/// The `@tt-tiled` window marker.
const TILED_MARKER: &str = "@tt-tiled";

/// One pane's rectangle: `(pane_id, left, top, width, height)`.
type PaneRect = (String, i64, i64, i64, i64);

/// Every pane of `window` (any window target) with its rectangle, in pane order.
fn window_rects(server: &IsolatedTmuxServer, window: &str) -> Vec<PaneRect> {
    let out = server.tmux(&[
        "list-panes",
        "-t",
        window,
        "-F",
        "#{pane_id} #{pane_left} #{pane_top} #{pane_width} #{pane_height}",
    ]);
    out.assert_success(&format!("list-panes -t {window}"));
    out.stdout
        .lines()
        .map(|line| {
            let fields: Vec<&str> = line.split(' ').collect();
            let number = |i: usize| -> i64 { fields[i].parse().unwrap() };
            (
                fields[0].to_owned(),
                number(1),
                number(2),
                number(3),
                number(4),
            )
        })
        .collect()
}

/// Whether `tmux show-options -w -t <window>` lists `@tt-tiled`.
fn tiled_marker_present(server: &IsolatedTmuxServer, window: &str) -> bool {
    let out = server.tmux(&["show-options", "-w", "-t", window]);
    out.assert_success(&format!("show-options -w -t {window}"));
    out.stdout
        .lines()
        .any(|line| line.split_whitespace().next() == Some(TILED_MARKER))
}

/// Assert `window` is retiled: an explicit `select-layout tiled` of its panes changes
/// no pane's rectangle.
fn assert_retiled(server: &IsolatedTmuxServer, window: &str, ctx: &str) {
    let placed = window_rects(server, window);
    server
        .tmux(&["select-layout", "-t", window, "tiled"])
        .assert_success("explicit select-layout tiled");
    let tiled = window_rects(server, window);
    assert_eq!(
        placed, tiled,
        "{ctx}: the window must already be in tmux's tiled arrangement"
    );
}

/// The window id of `pane`.
fn window_of(server: &IsolatedTmuxServer, pane: &str) -> String {
    tmux_format(server, pane, "#{window_id}")
}

/// Register `pane` directly through tmux with `@tt-name` and `@tt-cwd`.
fn register_name_and_cwd(server: &IsolatedTmuxServer, pane: &str, name: &str, cwd: &str) {
    server
        .tmux(&["set-option", "-p", "-t", pane, "@tt-name", name])
        .assert_success("set @tt-name directly");
    server
        .tmux(&["set-option", "-p", "-t", pane, "@tt-cwd", cwd])
        .assert_success("set @tt-cwd directly");
}

/// The cwd the CLI runs in under the harness (the test process's own).
fn harness_cwd() -> String {
    std::env::current_dir()
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

/// Assert the window holds three panes whose heights are within one row of each
/// other, none spanning the full window height.
fn assert_three_tiled_rows(server: &IsolatedTmuxServer, window: &str, ctx: &str) {
    let panes = window_rects(server, window);
    assert_eq!(
        panes.len(),
        3,
        "{ctx}: the window must hold three panes: {panes:?}"
    );
    let window_height: i64 = tmux_format(server, window, "#{window_height}")
        .parse()
        .unwrap();
    let heights: Vec<i64> = panes.iter().map(|pane| pane.4).collect();
    let (min, max) = (
        *heights.iter().min().unwrap(),
        *heights.iter().max().unwrap(),
    );
    assert!(
        max - min <= 1,
        "{ctx}: pane heights must be within one row of each other: {panes:?}"
    );
    assert!(
        heights.iter().all(|height| *height < window_height),
        "{ctx}: no pane may span the full {window_height}-row window height: {panes:?}"
    );
}

/// Acceptance: two flagless `spawn-agent` placements from a window holding only the
/// caller pane tile it, and the second reports the window's measured minima.
#[cfg(feature = "test-fixtures")]
#[test]
fn two_flagless_spawn_agents_tile_the_callers_window() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let config = fake_tui_agent_config();
    let args = ["spawn-agent", "tt-fake-tui", "--bare", "--format", "json"];

    server
        .cli_env(&args, config.xdg())
        .assert_success("first flagless spawn-agent");
    let second = server.cli_env(&args, config.xdg());
    let (pane, window, cols, rows) = json_landing(&second, "second flagless spawn-agent");

    assert_eq!(window, window_of(&server, server.pane()));
    assert_three_tiled_rows(&server, &window, "two flagless spawn-agents");
    assert_eq!(
        tmux_landing(&server, &pane),
        (window, cols, rows),
        "the second placement must report the window's measured minima: {}",
        second.stdout
    );
}

/// Acceptance: two flagless, unnamed `launch` placements tile the caller's window.
#[test]
fn two_flagless_launches_tile_the_callers_window() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();

    launch_flagless_json(&server, "sh");
    let pane = launch_flagless_json(&server, "sh");

    let window = window_of(&server, &pane);
    assert_eq!(window, window_of(&server, server.pane()));
    assert_three_tiled_rows(&server, &window, "two flagless launches");
}

/// Acceptance: a flagless placement into a window whose panes carry a different
/// `@tt-cwd` neither retiles nor marks it; one into an owned window does both.
#[test]
fn flagless_launch_tiles_an_owned_window_but_not_a_foreign_cwd_one() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();

    // A window whose two panes were registered from another project's cwd.
    let foreign = new_window_pane(&server);
    let sibling = server.tmux(&[
        "split-window",
        "-v",
        "-d",
        "-t",
        &foreign,
        "-P",
        "-F",
        "#{pane_id}",
        "sleep",
        "600",
    ]);
    sibling.assert_success("add a sibling to the foreign window");
    let sibling = sibling.stdout.trim().to_owned();
    register_name_and_cwd(&server, &foreign, "foreign-a", "/nonexistent/other-project");
    register_name_and_cwd(&server, &sibling, "foreign-b", "/nonexistent/other-project");
    let foreign_window = window_of(&server, &foreign);
    let sibling_rect = |server: &IsolatedTmuxServer| {
        window_rects(server, &foreign_window)
            .into_iter()
            .find(|rect| rect.0 == sibling)
            .unwrap()
    };
    let sibling_before = sibling_rect(&server);

    let out = server.cli(&[
        "launch",
        "--cmd",
        "sleep 600",
        "--target",
        &foreign,
        "--format",
        "json",
    ]);
    let (_, landed, _, _) = json_landing(&out, "flagless launch --target <foreign pane>");
    assert_eq!(
        landed, foreign_window,
        "the pane must land in the foreign window"
    );
    assert_eq!(window_rects(&server, &foreign_window).len(), 3);
    assert_eq!(
        sibling_rect(&server),
        sibling_before,
        "the foreign window's other pane must keep its geometry"
    );
    assert!(
        !tiled_marker_present(&server, &foreign_window),
        "a foreign-cwd window must not be marked tiled"
    );

    // A window holding one pane registered from this cwd.
    let owned = new_window_pane(&server);
    register_name_and_cwd(&server, &owned, "owned-a", &harness_cwd());
    let owned_window = window_of(&server, &owned);
    let out = server.cli(&[
        "launch",
        "--cmd",
        "sleep 600",
        "--target",
        &owned,
        "--format",
        "json",
    ]);
    let (_, landed, _, _) = json_landing(&out, "flagless launch --target <owned pane>");
    assert_eq!(landed, owned_window);
    assert_eq!(window_rects(&server, &owned_window).len(), 2);
    assert!(
        tiled_marker_present(&server, &owned_window),
        "a flagless placement into an owned window must mark it tiled"
    );
    assert_retiled(
        &server,
        &owned_window,
        "flagless launch into an owned window",
    );
}

/// Acceptance: the marker is set by tiling, cleared by an explicit `--split v`, and
/// set again by the next flagless placement, which tiles the window again.
#[test]
fn tiled_marker_is_cleared_by_an_explicit_split_and_restored_by_a_flagless_placement() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let window = window_of(&server, server.pane());

    // The harness pane is not ours, so the first placement splits; the second tiles.
    launch_flagless_json(&server, "sleep 600");
    launch_flagless_json(&server, "sleep 600");
    assert!(
        tiled_marker_present(&server, &window),
        "a flagless placement into an owned window must mark it tiled"
    );
    assert_retiled(&server, &window, "first tiling placement");

    let split = server.cli(&[
        "launch",
        "--cmd",
        "sleep 600",
        "--split",
        "v",
        "--format",
        "json",
    ]);
    let (_, landed, _, _) = json_landing(&split, "launch --split v");
    assert_eq!(landed, window);
    assert!(
        !tiled_marker_present(&server, &window),
        "an explicit --split v must clear the marker"
    );

    launch_flagless_json(&server, "sleep 600");
    assert!(
        tiled_marker_present(&server, &window),
        "a later flagless placement into the owned window must mark it again"
    );
    assert_retiled(&server, &window, "flagless placement after --split v");
}

/// A tiled harness window (three panes, marker present); returns its window id.
fn tiled_harness_window(server: &IsolatedTmuxServer) -> String {
    launch_flagless_json(server, "sleep 600");
    let pane = launch_flagless_json(server, "sleep 600");
    let window = window_of(server, &pane);
    assert!(
        tiled_marker_present(server, &window),
        "setup: the second flagless placement must mark the window tiled"
    );
    window
}

/// Acceptance: a sizing opt-out into a tiled window divides only the target pane's
/// rectangle (horizontally unless `vertical`; the new pane `percent`% when given),
/// keeps every other pane's geometry, and clears the marker.
fn assert_opt_out_divides_only_the_target(flags: &[&str], vertical: bool, percent: Option<i64>) {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let window = tiled_harness_window(&server);
    let before = window_rects(&server, &window);
    // The widest pane: tiled's full-width last row.
    let target = before.iter().max_by_key(|rect| rect.3).unwrap().clone();

    let mut args = vec![
        "launch",
        "--cmd",
        "sleep 600",
        "--target",
        target.0.as_str(),
        "--format",
        "json",
    ];
    args.extend_from_slice(flags);
    let out = server.cli(&args);
    let (new_pane, landed, _, _) = json_landing(&out, &format!("launch {flags:?}"));
    assert_eq!(landed, window);

    let after = window_rects(&server, &window);
    for rect in before.iter().filter(|rect| rect.0 != target.0) {
        assert!(
            after.contains(rect),
            "{flags:?}: pane {} must keep its geometry; before {before:?}, after {after:?}",
            rect.0
        );
    }
    let find = |id: &str| after.iter().find(|rect| rect.0 == id).unwrap().clone();
    let (old, new) = (find(&target.0), find(&new_pane));
    let (_, left, top, width, height) = target.clone();
    if vertical {
        for rect in [&old, &new] {
            assert_eq!((rect.1, rect.3), (left, width), "{flags:?}: {after:?}");
        }
        assert_eq!(old.2, top, "{flags:?}: {after:?}");
        assert!(new.2 > top, "{flags:?}: new pane below: {after:?}");
        assert_eq!(old.4 + new.4 + 1, height, "{flags:?}: {after:?}");
    } else {
        for rect in [&old, &new] {
            assert_eq!((rect.2, rect.4), (top, height), "{flags:?}: {after:?}");
        }
        assert_eq!(old.1, left, "{flags:?}: {after:?}");
        assert!(new.1 > left, "{flags:?}: new pane to the right: {after:?}");
        assert_eq!(old.3 + new.3 + 1, width, "{flags:?}: {after:?}");
    }
    if let Some(percent) = percent {
        assert!(
            (new.3 - width * percent / 100).abs() <= 1,
            "{flags:?}: the new pane must have {percent}% of the {width}-column rectangle: {after:?}"
        );
    }
    assert!(
        !tiled_marker_present(&server, &window),
        "{flags:?} must clear the marker"
    );
}

#[test]
fn split_h_into_a_tiled_window_divides_only_the_target_and_clears_the_marker() {
    assert_opt_out_divides_only_the_target(&["--split", "h"], false, None);
}

#[test]
fn split_v_into_a_tiled_window_divides_only_the_target_and_clears_the_marker() {
    assert_opt_out_divides_only_the_target(&["--split", "v"], true, None);
}

#[test]
fn size_alone_into_a_tiled_window_divides_only_the_target_and_clears_the_marker() {
    assert_opt_out_divides_only_the_target(&["--size", "40"], false, Some(40));
}

/// Acceptance: an explicit `--split tile` into an owned window tiles and marks it.
#[test]
fn explicit_split_tile_into_an_owned_window_tiles_and_marks_it() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let window = window_of(&server, server.pane());
    launch_flagless_json(&server, "sleep 600");

    let out = server.cli(&[
        "launch", "--cmd", "sh", "--split", "tile", "--format", "json",
    ]);
    let (_, landed, _, _) = json_landing(&out, "launch --split tile");
    assert_eq!(landed, window);
    assert_retiled(&server, &window, "launch --split tile");
    assert!(tiled_marker_present(&server, &window));
}

/// Acceptance: `--split tile --size N` is rejected before any pane is created, with a
/// diagnostic naming both flags.
#[test]
fn split_tile_with_size_is_rejected_naming_both_flags() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let before = all_pane_ids(&server);

    let out = server.cli(&["launch", "--cmd", "sh", "--split", "tile", "--size", "50"]);

    assert_ne!(out.status, 0, "--split tile --size must fail: {out:?}");
    assert!(
        out.stderr.contains("--split") && out.stderr.contains("--size"),
        "stderr must name --split and --size: {:?}",
        out.stderr
    );
    assert_eq!(all_pane_ids(&server), before, "no pane may be created");
}

/// Acceptance: a flagless `--session S` placement makes a new single-pane window W;
/// `--session S --window W --split tile` then splits W and tiles it.
#[test]
fn split_tile_with_session_and_window_scope_tiles_the_scoped_window() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let windows_before = window_indexes(&server, HARNESS_SESSION);

    let first = server.cli(&[
        "launch",
        "--session",
        HARNESS_SESSION,
        "--cmd",
        "sleep 600",
        "--format",
        "json",
    ]);
    let (pane, window, _, _) = json_landing(&first, "flagless launch --session");
    let windows = window_indexes(&server, HARNESS_SESSION);
    assert_eq!(
        windows.len(),
        windows_before.len() + 1,
        "S must gain one window"
    );
    assert_eq!(window_rects(&server, &window).len(), 1);
    let index = tmux_format(&server, &pane, "#{window_index}");

    let second = server.cli(&[
        "launch",
        "--session",
        HARNESS_SESSION,
        "--window",
        &index,
        "--split",
        "tile",
        "--cmd",
        "sleep 600",
        "--format",
        "json",
    ]);
    let (_, landed, _, _) = json_landing(&second, "launch --session --window --split tile");
    assert_eq!(landed, window, "the pane must land in W");
    assert_eq!(
        window_rects(&server, &window).len(),
        2,
        "W must hold two panes"
    );
    assert_eq!(
        window_indexes(&server, HARNESS_SESSION),
        windows,
        "S's window count must not change"
    );
    assert_retiled(&server, &window, "--split tile into the scoped window");
    assert!(tiled_marker_present(&server, &window));
}

/// Acceptance: a tiled placement's `raw` output is exactly the pane id and a newline.
#[test]
fn tiled_launch_raw_output_is_exactly_the_pane_id() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let window = window_of(&server, server.pane());
    launch_flagless_json(&server, "sleep 600");
    let before = all_pane_ids(&server);

    let out = server.cli(&["launch", "--cmd", "sleep 600", "--format", "raw"]);
    out.assert_success("tiled launch --format raw");

    let created: Vec<String> = all_pane_ids(&server)
        .into_iter()
        .filter(|pane| !before.contains(pane))
        .collect();
    assert_eq!(created.len(), 1, "exactly one pane must be created");
    assert_eq!(out.stdout, format!("{}\n", created[0]));
    assert!(
        tiled_marker_present(&server, &window),
        "the placement must have tiled the window"
    );
}

/// Acceptance: the `rebalance` operation retiles a ragged window and returns the
/// geometry tmux reports for it. The Host port is tested only through the CLI binary,
/// so the window is marked and owned for the verb's window guard.
#[test]
fn core_rebalance_retiles_a_ragged_window_and_returns_its_measured_geometry() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let window = window_of(&server, server.pane());
    register_name_and_cwd(&server, server.pane(), "core-rebalance", &harness_cwd());
    server
        .tmux(&["set-option", "-w", "-t", &window, TILED_MARKER, "1"])
        .assert_success("mark the window tiled");
    for split in [["-h", "70"], ["-h", "70"], ["-v", "20"]] {
        server
            .tmux(&[
                "split-window",
                split[0],
                "-p",
                split[1],
                "-d",
                "-t",
                server.pane(),
                "sleep",
                "600",
            ])
            .assert_success("make the window ragged");
    }
    let ragged = window_rects(&server, &window);

    let out = rebalance_cli(&server, &window, "json");
    let geometry = json_payload(&out, "rebalance must succeed");

    assert_ne!(
        window_rects(&server, &window),
        ragged,
        "rebalance must change the ragged window"
    );
    assert_retiled(&server, &window, "core rebalance");
    let (measured_window, cols, rows) = tmux_landing(&server, server.pane());
    assert_eq!(
        (
            geometry["window_id"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            geometry["min_pane_cols"].as_u64().unwrap_or_default(),
            geometry["min_pane_rows"].as_u64().unwrap_or_default()
        ),
        (measured_window, cols, rows),
        "rebalance must return the window id and minima tmux reports"
    );
    assert_eq!(window_rects(&server, &window).len(), 4);
}

/// Acceptance: `launch --help` and `spawn-agent --help` list `tile` and no longer
/// say the implicit default is a horizontal split.
#[test]
fn spawning_verb_help_lists_tile_and_not_the_horizontal_split_default() {
    for verb in ["launch", "spawn-agent"] {
        let out = Command::new(BIN)
            .args([verb, "--help"])
            .output()
            .expect("run --help");
        assert!(out.status.success(), "{verb} --help must succeed");
        let help = String::from_utf8_lossy(&out.stdout);
        assert!(
            help.split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .any(|word| word == "tile"),
            "{verb} --help must list tile: {help}"
        );
        assert!(
            !help.contains("now a horizontal split"),
            "{verb} --help must not say the default is a horizontal split: {help}"
        );
    }
}

// ---------------------------------------------------------------------------
// ISSUE-261102-0329-01 — `launch` and `spawn-agent` succeed, without window
// geometry, when their new pane no longer exists at a placement step after the
// split; every other failure at those steps still fails the verb.
// ---------------------------------------------------------------------------

/// A placement step after the split, as a fake `tmux` recognizes its first call that
/// targets the new pane.
#[cfg(feature = "test-fixtures")]
#[derive(Clone, Copy, Debug)]
enum PlacementStep {
    /// The registration's first `set-option -p -t <pane>`.
    Registration,
    /// `select-layout -t <pane> tiled`.
    Retile,
    /// The `@tt-tiled` window marker's `set-option -w -t <pane>`.
    Marker,
    /// The measurement's `list-panes -t <pane>` (its format reads `#{pane_width}`).
    Measurement,
}

/// What a fake `tmux` does to the first call of a [`PlacementStep`].
#[cfg(feature = "test-fixtures")]
#[derive(Clone, Copy, Debug)]
enum StepFault {
    /// Kill the call's target pane, then pass the call to real tmux unchanged, so the
    /// CLI gets tmux's own error and exit status.
    PaneGone,
    /// Leave the pane alive and make the call exit 1 with an error message.
    InjectedError,
    /// Leave the pane alive and answer the call with output that cannot be parsed.
    UnparsableOutput,
}

/// A fake `tmux` that applies `fault` to the first call of `step` and delegates every
/// other call to the real binary. It records the call's target pane in `state`, which
/// therefore exists only once the fault fired.
#[cfg(feature = "test-fixtures")]
fn tmux_wrapper_at_placement_step(
    step: PlacementStep,
    fault: StepFault,
    state: &std::path::Path,
) -> String {
    let matches = match step {
        PlacementStep::Registration => "[ \"$1\" = set-option ] && [ $has_p = 1 ]",
        PlacementStep::Retile => "[ \"$1\" = select-layout ]",
        PlacementStep::Marker => "[ \"$1\" = set-option ] && [ $has_w = 1 ]",
        PlacementStep::Measurement => "[ \"$1\" = list-panes ] && [ $has_width = 1 ]",
    };
    let action = match fault {
        StepFault::PaneGone => "\t\"$REAL\" kill-pane -t \"$target\" || exit 99\n".to_owned(),
        StepFault::InjectedError => {
            format!("\tprintf '%s\\n' 'injected {step:?} failure' >&2\n\texit 1\n")
        }
        StepFault::UnparsableOutput => {
            "\tprintf '%s\\n' 'not a pane geometry line'\n\texit 0\n".to_owned()
        }
    };
    format!(
        "#!/bin/sh\n\
         REAL='{real}'\n\
         STATE='{state}'\n\
         target=\n\
         has_p=0\n\
         has_w=0\n\
         has_width=0\n\
         prev=\n\
         for arg in \"$@\"; do\n\
         \t[ \"$prev\" = -t ] && target=$arg\n\
         \tcase \"$arg\" in\n\
         \t\t-p) has_p=1 ;;\n\
         \t\t-w) has_w=1 ;;\n\
         \t\t*'#{{pane_width}}'*) has_width=1 ;;\n\
         \tesac\n\
         \tprev=$arg\n\
         done\n\
         if {matches} && [ ! -e \"$STATE\" ]; then\n\
         \tprintf '%s\\n' \"$target\" > \"$STATE\"\n\
         {action}\
         fi\n\
         exec \"$REAL\" \"$@\"\n",
        real = real_tmux_path(),
        state = state.display(),
    )
}

/// The fields a spawning verb leaves out when its pane is gone before measurement.
#[cfg(feature = "test-fixtures")]
const UNMEASURED_KEYS: [&str; 4] = ["window_id", "min_pane_cols", "min_pane_rows", "below_floor"];

/// Install a fake `tmux` applying `fault` at `step` in `config`'s directory; returns
/// the path of its state file.
#[cfg(feature = "test-fixtures")]
fn install_step_fault(
    config: &AgentsConfig,
    step: PlacementStep,
    fault: StepFault,
) -> std::path::PathBuf {
    let state = config.xdg().join("step-fault-fired");
    config.write_executable("tmux", &tmux_wrapper_at_placement_step(step, fault, &state));
    state
}

/// The pane id the fake `tmux` recorded when its fault fired.
#[cfg(feature = "test-fixtures")]
fn faulted_pane(state: &std::path::Path, ctx: &str) -> String {
    std::fs::read_to_string(state)
        .unwrap_or_else(|e| panic!("{ctx}: the step fault must have fired ({e})"))
        .trim()
        .to_owned()
}

/// Assert the pane-gone result's stderr and that `pane` really left the server.
#[cfg(feature = "test-fixtures")]
fn assert_pane_gone_warning(server: &IsolatedTmuxServer, out: &CmdOutput, pane: &str, ctx: &str) {
    let warning = format!("warning: pane {pane} no longer exists; window geometry not measured");
    assert_eq!(
        out.stderr.lines().filter(|line| *line == warning).count(),
        1,
        "{ctx}: stderr must carry the warning line {warning:?} once; stderr: {:?}",
        out.stderr
    );
    assert!(
        !all_pane_ids(server).contains(&pane.to_owned()),
        "{ctx}: the test must have removed pane {pane}"
    );
}

/// Assert the pane-gone `--format json` result: exit 0, `pane_id` is the faulted
/// pane, the four geometry keys are absent, and the warning is on stderr. Returns the
/// parsed payload.
#[cfg(feature = "test-fixtures")]
fn assert_pane_gone_json(
    server: &IsolatedTmuxServer,
    out: &CmdOutput,
    state: &std::path::Path,
    ctx: &str,
) -> serde_json::Value {
    out.assert_success(ctx);
    let pane = faulted_pane(state, ctx);
    let payload: serde_json::Value = serde_json::from_str(out.stdout.trim())
        .unwrap_or_else(|e| panic!("{ctx}: JSON should parse ({e}): {:?}", out.stdout));
    assert_eq!(
        payload.get("pane_id").and_then(|value| value.as_str()),
        Some(pane.as_str()),
        "{ctx}: JSON must carry the new pane's pane_id; stdout: {}",
        out.stdout
    );
    for key in UNMEASURED_KEYS {
        assert!(
            payload.get(key).is_none(),
            "{ctx}: JSON must leave out {key}; stdout: {}",
            out.stdout
        );
    }
    assert_pane_gone_warning(server, out, &pane, ctx);
    payload
}

/// Acceptance: the pane gone at measurement — `launch --format json` exits 0 with the
/// pane id and without the window geometry, and warns on stderr.
#[cfg(feature = "test-fixtures")]
#[test]
fn launch_json_succeeds_without_geometry_when_the_pane_is_gone_at_measurement() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let config = AgentsConfig::new();
    let state = install_step_fault(&config, PlacementStep::Measurement, StepFault::PaneGone);

    let out = server.cli_env_path(
        &["launch", "--cmd", "sleep 600", "--format", "json"],
        config.xdg(),
        config.xdg(),
    );

    assert_pane_gone_json(
        &server,
        &out,
        &state,
        "launch json, pane gone at measurement",
    );
}

/// Acceptance: with the pane gone at measurement, `concise` exits 0 without the four
/// geometry keys and `raw` prints exactly the pane id and a newline.
#[cfg(feature = "test-fixtures")]
#[test]
fn launch_concise_and_raw_succeed_when_the_pane_is_gone_at_measurement() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let state = install_step_fault(&config, PlacementStep::Measurement, StepFault::PaneGone);
    let concise = server.cli_env_path(
        &["launch", "--cmd", "sleep 600", "--format", "concise"],
        config.xdg(),
        config.xdg(),
    );
    concise.assert_success("launch concise, pane gone at measurement");
    let pane = faulted_pane(&state, "launch concise");
    assert_eq!(
        concise_field(&concise, "pane"),
        Some(pane.clone()),
        "concise must carry pane=<the new pane>; stdout: {}",
        concise.stdout
    );
    for key in UNMEASURED_KEYS {
        assert!(
            !concise.stdout.contains(key),
            "concise must not print {key}; stdout: {}",
            concise.stdout
        );
    }
    assert_pane_gone_warning(&server, &concise, &pane, "launch concise");
    drop(config);

    let config = AgentsConfig::new();
    let state = install_step_fault(&config, PlacementStep::Measurement, StepFault::PaneGone);
    let raw = server.cli_env_path(
        &["launch", "--cmd", "sleep 600", "--format", "raw"],
        config.xdg(),
        config.xdg(),
    );
    raw.assert_success("launch raw, pane gone at measurement");
    let pane = faulted_pane(&state, "launch raw");
    assert_eq!(
        raw.stdout,
        format!("{pane}\n"),
        "raw stdout must be exactly the pane id and a newline"
    );
    assert_pane_gone_warning(&server, &raw, &pane, "launch raw");
}

/// Acceptance: the pane gone at registration — `launch --name <n>` exits 0 with the
/// same result and reports `name` as `<n>`; without `--name` it reports the derived
/// name.
#[cfg(feature = "test-fixtures")]
#[test]
fn launch_succeeds_and_reports_the_chosen_name_when_the_pane_is_gone_at_registration() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();

    let config = AgentsConfig::new();
    let state = install_step_fault(&config, PlacementStep::Registration, StepFault::PaneGone);
    let name = format!("gone-at-registration-{}", std::process::id());
    let named = server.cli_env_path(
        &[
            "launch",
            "--cmd",
            "sleep 600",
            "--name",
            &name,
            "--format",
            "json",
        ],
        config.xdg(),
        config.xdg(),
    );
    let payload = assert_pane_gone_json(
        &server,
        &named,
        &state,
        "launch --name, gone at registration",
    );
    assert_eq!(
        payload.get("name").and_then(|value| value.as_str()),
        Some(name.as_str()),
        "name must be the --name value; stdout: {}",
        named.stdout
    );
    drop(config);

    let config = AgentsConfig::new();
    let state = install_step_fault(&config, PlacementStep::Registration, StepFault::PaneGone);
    let derived = server.cli_env_path(
        &["launch", "--cmd", "sleep 600", "--format", "json"],
        config.xdg(),
        config.xdg(),
    );
    let payload = assert_pane_gone_json(&server, &derived, &state, "launch, gone at registration");
    let name = payload
        .get("name")
        .and_then(|value| value.as_str())
        .unwrap_or_else(|| panic!("JSON must carry name; stdout: {}", derived.stdout));
    let suffix = name
        .strip_prefix("sleep-")
        .unwrap_or_else(|| panic!("name must be derived from `sleep`; got {name:?}"));
    assert!(
        suffix.len() == 4 && suffix.chars().all(|c| c.is_ascii_hexdigit()),
        "name must be the derived sleep-<4 hex digits>; got {name:?}"
    );
}

/// Make the caller's window owned: one flagless launch registers a pane in it, so the
/// next flagless launch tiles it.
#[cfg(feature = "test-fixtures")]
fn own_the_harness_window(server: &IsolatedTmuxServer) {
    launch_flagless_json(server, "sleep 600");
}

/// Acceptance: in an owned window, the pane gone at retile — a flagless `launch`
/// exits 0 with the pane-gone result.
#[cfg(feature = "test-fixtures")]
#[test]
fn flagless_launch_succeeds_when_the_pane_is_gone_at_retile() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    own_the_harness_window(&server);
    let config = AgentsConfig::new();
    let state = install_step_fault(&config, PlacementStep::Retile, StepFault::PaneGone);

    let out = server.cli_env_path(
        &["launch", "--cmd", "sleep 600", "--format", "json"],
        config.xdg(),
        config.xdg(),
    );

    assert_pane_gone_json(
        &server,
        &out,
        &state,
        "flagless launch, pane gone at retile",
    );
}

/// Acceptance: in an owned window, the pane gone at the `@tt-tiled` marker step — a
/// flagless `launch` exits 0 with the pane-gone result.
#[cfg(feature = "test-fixtures")]
#[test]
fn flagless_launch_succeeds_when_the_pane_is_gone_at_the_tiled_marker() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    own_the_harness_window(&server);
    let config = AgentsConfig::new();
    let state = install_step_fault(&config, PlacementStep::Marker, StepFault::PaneGone);

    let out = server.cli_env_path(
        &["launch", "--cmd", "sleep 600", "--format", "json"],
        config.xdg(),
        config.xdg(),
    );

    assert_pane_gone_json(
        &server,
        &out,
        &state,
        "flagless launch, pane gone at marker",
    );
}

/// Acceptance: the pane gone at measurement — `spawn-agent --format json` exits 0 with
/// the pane-gone result.
#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_json_succeeds_without_geometry_when_the_pane_is_gone_at_measurement() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let config = fake_tui_agent_config();
    let state = install_step_fault(&config, PlacementStep::Measurement, StepFault::PaneGone);

    let out = server.cli_env_path(
        &["spawn-agent", "tt-fake-tui", "--format", "json"],
        config.xdg(),
        config.xdg(),
    );

    let payload = assert_pane_gone_json(
        &server,
        &out,
        &state,
        "spawn-agent, pane gone at measurement",
    );
    assert_eq!(
        payload.get("agent").and_then(|value| value.as_str()),
        Some("tt-fake-tui"),
        "spawn-agent JSON keeps its other fields; stdout: {}",
        out.stdout
    );
}

/// Run `launch --format json` with `fault` at `step` while the pane stays alive, and
/// assert it fails.
#[cfg(feature = "test-fixtures")]
fn assert_launch_fails_with_live_pane_fault(step: PlacementStep, fault: StepFault) {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let config = AgentsConfig::new();
    let state = install_step_fault(&config, step, fault);

    let out = server.cli_env_path(
        &["launch", "--cmd", "sleep 600", "--format", "json"],
        config.xdg(),
        config.xdg(),
    );

    let pane = faulted_pane(&state, &format!("{fault:?} at {step:?}"));
    assert!(
        all_pane_ids(&server).contains(&pane),
        "{fault:?} at {step:?}: the pane must still exist"
    );
    assert_ne!(
        out.status, 0,
        "{fault:?} at {step:?} with the pane alive must fail launch; stdout: {} stderr: {}",
        out.stdout, out.stderr
    );
}

/// Acceptance: a live pane whose measurement output cannot be parsed fails `launch`.
#[cfg(feature = "test-fixtures")]
#[test]
fn launch_fails_when_the_measurement_output_cannot_be_parsed() {
    assert_launch_fails_with_live_pane_fault(
        PlacementStep::Measurement,
        StepFault::UnparsableOutput,
    );
}

/// Acceptance: an injected measurement error with the pane alive fails `launch`.
#[cfg(feature = "test-fixtures")]
#[test]
fn launch_fails_on_an_injected_measurement_error_with_the_pane_alive() {
    assert_launch_fails_with_live_pane_fault(PlacementStep::Measurement, StepFault::InjectedError);
}

/// Acceptance: an injected registration error with the pane alive fails `launch`.
#[cfg(feature = "test-fixtures")]
#[test]
fn launch_fails_on_an_injected_registration_error_with_the_pane_alive() {
    assert_launch_fails_with_live_pane_fault(PlacementStep::Registration, StepFault::InjectedError);
}

// ---------------------------------------------------------------------------
// ISSUE-260801-1310-06 — kill-time reclamation: `kill` retiles a window that carries
// `@tt-tiled` and holds a pane this invocation owns, in the same tmux command
// sequence as the removal, so the surviving panes reclaim the removed pane's space.
//
// "Retiled" means the remaining panes' geometry equals what an explicit
// `select-layout tiled` of the same panes produces; "not retiled" means it differs.
// Every fixture is built directly through tmux in tmux's tiled arrangement with five
// or six panes, so tiled and untiled geometry differ after a kill.
// ---------------------------------------------------------------------------

/// How a reclamation fixture pane is registered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FixturePane {
    /// `@tt-name` and `@tt-cwd` set to the fixture's owned cwd.
    Owned,
    /// `@tt-name` and a `@tt-cwd` of another project.
    ForeignCwd,
    /// No registration at all.
    Unregistered,
}

/// The `@tt-cwd` of a fixture pane registered from another project.
const FOREIGN_PROJECT_CWD: &str = "/nonexistent/other-project";

/// A tiled fixture window: its id and its panes in pane order (row-major).
struct TiledFixture {
    window: String,
    panes: Vec<String>,
}

/// A new window in the harness session holding one pane per `layout` entry in tmux's
/// tiled arrangement, registered as `layout` says against the harness cwd, carrying
/// `@tt-tiled` when `marked`.
fn tiled_fixture(
    server: &IsolatedTmuxServer,
    layout: &[FixturePane],
    marked: bool,
) -> TiledFixture {
    tiled_fixture_in(server, layout, marked, &harness_cwd(), "sleep 600")
}

/// [`tiled_fixture`] with every pane started in `owned_cwd`, `Owned` panes recording
/// it as `@tt-cwd`, and the first pane running `first_cmd`.
fn tiled_fixture_in(
    server: &IsolatedTmuxServer,
    layout: &[FixturePane],
    marked: bool,
    owned_cwd: &str,
    first_cmd: &str,
) -> TiledFixture {
    let session = format!("={HARNESS_SESSION}:");
    let first = server.tmux(&[
        "new-window",
        "-d",
        "-t",
        &session,
        "-c",
        owned_cwd,
        "-P",
        "-F",
        "#{pane_id}",
        first_cmd,
    ]);
    first.assert_success("fixture: create a window");
    let first = first.stdout.trim().to_owned();
    let window = window_of(server, &first);
    for _ in 1..layout.len() {
        server
            .tmux(&[
                "split-window",
                "-d",
                "-t",
                &window,
                "-c",
                owned_cwd,
                "sleep",
                "600",
            ])
            .assert_success("fixture: split the window");
        server
            .tmux(&["select-layout", "-t", &window, "tiled"])
            .assert_success("fixture: tile the window");
    }
    let panes: Vec<String> = window_rects(server, &window)
        .into_iter()
        .map(|rect| rect.0)
        .collect();
    assert_eq!(panes.len(), layout.len(), "fixture: pane count");
    assert_eq!(panes[0], first, "fixture: the first pane keeps index 0");
    for (index, (pane, kind)) in panes.iter().zip(layout).enumerate() {
        let name = format!("reclaim-{}-{index}", window.trim_start_matches('@'));
        match kind {
            FixturePane::Owned => register_name_and_cwd(server, pane, &name, owned_cwd),
            FixturePane::ForeignCwd => {
                register_name_and_cwd(server, pane, &name, FOREIGN_PROJECT_CWD)
            }
            FixturePane::Unregistered => {}
        }
    }
    if marked {
        server
            .tmux(&["set-option", "-w", "-t", &window, TILED_MARKER, "1"])
            .assert_success("fixture: mark the window tiled");
    }
    TiledFixture { window, panes }
}

/// `n` owned fixture panes.
fn owned_panes(n: usize) -> Vec<FixturePane> {
    vec![FixturePane::Owned; n]
}

/// Assert `window` is not retiled: an explicit `select-layout tiled` of its panes
/// changes some pane's rectangle.
fn assert_not_retiled(server: &IsolatedTmuxServer, window: &str, ctx: &str) {
    let placed = window_rects(server, window);
    server
        .tmux(&["select-layout", "-t", window, "tiled"])
        .assert_success("explicit select-layout tiled");
    let tiled = window_rects(server, window);
    assert_ne!(
        placed, tiled,
        "{ctx}: the window must not be in tmux's tiled arrangement"
    );
}

/// `tmux-tools kill --target <pane>` plus `extra`; asserts exit 0 and that the pane
/// left the server.
fn kill_and_assert_gone(server: &IsolatedTmuxServer, pane: &str, extra: &[&str]) -> CmdOutput {
    let mut args = vec!["kill", "--target", pane];
    args.extend_from_slice(extra);
    let out = server.cli(&args);
    out.assert_success(&format!("kill --target {pane} {extra:?}"));
    assert!(
        !all_pane_ids(server).contains(&pane.to_owned()),
        "kill --target {pane} must remove the pane"
    );
    out
}

/// Acceptance: in a marked, owned window of six tiled panes, killing any two panes
/// leaves four panes each at least 40 rows tall.
#[test]
fn kill_of_any_two_panes_of_six_leaves_four_panes_at_least_forty_rows_tall() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    for first in 0..6 {
        for second in first + 1..6 {
            let fixture = tiled_fixture(&server, &owned_panes(6), true);
            kill_and_assert_gone(&server, &fixture.panes[first], &[]);
            kill_and_assert_gone(&server, &fixture.panes[second], &[]);
            let rects = window_rects(&server, &fixture.window);
            assert_eq!(rects.len(), 4, "panes {first} and {second}: four remain");
            assert!(
                rects.iter().all(|rect| rect.4 >= 40),
                "killing panes {first} and {second}: every remaining pane must be at least \
                 40 rows tall: {rects:?}"
            );
        }
    }
}

/// Acceptance: in a marked, owned window of six tiled panes, killing one pane outside
/// the last row retiles the window.
#[test]
fn kill_of_a_pane_outside_the_last_row_of_six_retiles_the_window() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let probe = tiled_fixture(&server, &owned_panes(6), true);
    let rects = window_rects(&server, &probe.window);
    let last_row_top = rects.iter().map(|rect| rect.2).max().unwrap();
    let outside_last_row: Vec<usize> = (0..rects.len())
        .filter(|&index| rects[index].2 < last_row_top)
        .collect();
    assert_eq!(outside_last_row.len(), 4, "fixture: three rows of two");

    for index in outside_last_row {
        let fixture = tiled_fixture(&server, &owned_panes(6), true);
        kill_and_assert_gone(&server, &fixture.panes[index], &[]);
        assert_retiled(
            &server,
            &fixture.window,
            &format!("kill of pane {index} of six"),
        );
    }
}

/// Acceptance: of two windows that differ only in `@tt-tiled`, each holding owned
/// panes, killing the corresponding pane retiles only the marked window.
#[test]
fn kill_retiles_only_the_marked_one_of_two_owned_windows() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let marked = tiled_fixture(&server, &owned_panes(5), true);
    let unmarked = tiled_fixture(&server, &owned_panes(5), false);

    kill_and_assert_gone(&server, &marked.panes[0], &[]);
    kill_and_assert_gone(&server, &unmarked.panes[0], &[]);

    assert_retiled(&server, &marked.window, "kill in the marked window");
    assert_not_retiled(&server, &unmarked.window, "kill in the unmarked window");
}

/// Acceptance: a marked window whose only owned pane is the target is retiled when
/// that pane is killed: ownership is read before the pane and its options vanish.
#[test]
fn kill_of_the_only_owned_pane_retiles_its_marked_window() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let mut layout = vec![FixturePane::Unregistered; 5];
    layout[0] = FixturePane::Owned;
    let fixture = tiled_fixture(&server, &layout, true);

    kill_and_assert_gone(&server, &fixture.panes[0], &[]);

    assert_retiled(&server, &fixture.window, "kill of the only owned pane");
}

/// Acceptance: `kill --any` of an unowned target in a marked window holding an owned
/// sibling retiles the window.
#[test]
fn kill_any_of_an_unowned_target_beside_an_owned_sibling_retiles_the_window() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let mut layout = vec![FixturePane::Unregistered; 5];
    layout[1] = FixturePane::Owned;
    let fixture = tiled_fixture(&server, &layout, true);

    kill_and_assert_gone(&server, &fixture.panes[0], &["--any"]);

    assert_retiled(&server, &fixture.window, "kill --any of an unowned target");
}

/// Acceptance: `kill --any` in a marked window whose panes carry a foreign `@tt-cwd`
/// does not retile it; the control window, differing only in `@tt-cwd`, is retiled.
#[test]
fn kill_any_does_not_retile_a_foreign_cwd_window_but_retiles_its_owned_control() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let foreign = tiled_fixture(&server, &[FixturePane::ForeignCwd; 5], true);
    let control = tiled_fixture(&server, &owned_panes(5), true);

    kill_and_assert_gone(&server, &foreign.panes[0], &["--any"]);
    kill_and_assert_gone(&server, &control.panes[0], &["--any"]);

    assert_not_retiled(&server, &foreign.window, "kill --any in the foreign window");
    assert_retiled(&server, &control.window, "kill --any in the control window");
}

/// Acceptance: a process in one pane of a marked, owned five-pane window that runs
/// `kill --force` on its own pane is hung up with it, and the remaining panes are
/// still retiled.
#[test]
fn kill_force_of_the_callers_own_pane_retiles_the_remaining_panes() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    // The pane process runs from this cwd and the fixture records it as `@tt-cwd`; it
    // is canonical so the kill's own cwd reads back the same.
    let cwd = std::fs::canonicalize(harness_cwd())
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let go = server.tmpdir().join("self-kill-go");
    let quote = |value: &str| format!("'{}'", value.replace('\'', "'\\''"));
    // Waits until the fixture is complete, then kills its own pane; prints the exit
    // status and stays alive only if the kill did not take the pane.
    let command = format!(
        "while [ ! -e {go} ]; do sleep 0.05; done; {bin} kill --force --target \"$TMUX_PANE\"; \
         echo kill-exit=$?; sleep 600",
        go = quote(&go.to_string_lossy()),
        bin = quote(BIN),
    );
    let fixture = tiled_fixture_in(&server, &owned_panes(5), true, &cwd, &command);
    let caller = fixture.panes[0].clone();

    std::fs::write(&go, "").unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while all_pane_ids(&server).contains(&caller) {
        if Instant::now() > deadline {
            let screen = server.tmux(&["capture-pane", "-p", "-t", &caller]);
            panic!(
                "the pane's own kill --force must remove it; pane shows:\n{}",
                screen.stdout
            );
        }
        thread::sleep(Duration::from_millis(50));
    }

    assert_eq!(window_rects(&server, &fixture.window).len(), 4);
    assert_retiled(
        &server,
        &fixture.window,
        "kill --force of the caller's own pane",
    );
}

/// Acceptance: killing the single, owned pane of a marked window exits 0, removes the
/// window, and emits no error (no retile is attempted on a window that is gone).
#[test]
fn kill_of_the_last_pane_of_a_marked_window_removes_it_without_error() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let fixture = tiled_fixture(&server, &[FixturePane::Owned], true);

    let out = kill_and_assert_gone(&server, &fixture.panes[0], &[]);

    assert_eq!(out.stderr, "", "kill of the last pane must emit no error");
    let windows = server.tmux(&["list-windows", "-a", "-F", "#{window_id}"]);
    windows.assert_success("list windows");
    assert!(
        !windows.stdout.lines().any(|line| line == fixture.window),
        "the window {} must be gone: {}",
        fixture.window,
        windows.stdout
    );
}

/// Acceptance: a retiling kill prints exactly what `kill` printed before, in every
/// format, and nothing on stderr.
#[test]
fn retiling_kill_output_is_unchanged_in_every_format() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    for format in ["concise", "json", "raw"] {
        let fixture = tiled_fixture(&server, &owned_panes(5), true);
        let pane = fixture.panes[0].clone();
        let name = registered_name(&server, &pane);

        let out = kill_and_assert_gone(&server, &pane, &["--format", format]);

        let expected = match format {
            "concise" => format!("killed pane={pane} name={name}\n"),
            // ISSUE-261107-0921-02 adds `host`, and PRD-261212-0226-01 P4 adds
            // `resume_command` (`null` on tmux); nothing else changes.
            "json" => format!(
                "{{\"host\":\"tmux\",\"pane_id\":\"{pane}\",\"name\":\"{name}\",\"agent\":null,\"resume_command\":null}}\n"
            ),
            _ => format!("{pane}\n"),
        };
        assert_eq!(out.stdout, expected, "kill --format {format} stdout");
        assert_eq!(out.stderr, "", "kill --format {format} stderr");
        assert_retiled(&server, &fixture.window, &format!("kill --format {format}"));
    }
}

/// Acceptance: in a marked, owned window the safety guards still deny an unowned and a
/// foreign-cwd target without `--any`, with the unchanged messages, and neither the
/// pane nor the window's geometry changes.
#[test]
fn kill_denials_in_a_marked_owned_window_are_unchanged_and_touch_nothing() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let mut layout = owned_panes(5);
    layout[0] = FixturePane::Unregistered;
    layout[1] = FixturePane::ForeignCwd;
    let fixture = tiled_fixture(&server, &layout, true);
    let before = window_rects(&server, &fixture.window);

    let unowned = &fixture.panes[0];
    let out = server.cli(&["kill", "--target", unowned]);
    assert_ne!(out.status, 0, "kill of an unowned pane without --any");
    assert!(
        out.stderr.contains(&format!(
            "refusing to kill pane {unowned} not created by tmux-tools (no @tt-name or \
             @tt-agent set); pass --any to override"
        )),
        "stderr: {}",
        out.stderr
    );
    assert_eq!(out.stdout, "");

    let foreign = &fixture.panes[1];
    let out = server.cli(&["kill", "--target", foreign]);
    assert_ne!(out.status, 0, "kill of a foreign-cwd pane without --any");
    assert!(
        out.stderr.contains(&format!(
            "refusing to kill pane {foreign} owned by another cwd ({FOREIGN_PROJECT_CWD}); \
             pass --any to override"
        )),
        "stderr: {}",
        out.stderr
    );
    assert_eq!(out.stdout, "");

    assert_eq!(
        window_rects(&server, &fixture.window),
        before,
        "a denied kill must leave every pane and its geometry as it was"
    );
}

/// The core window guard names which guard failed: the marker, or ownership. The Host
/// port is tested only through the CLI binary, so the guard is read through
/// `rebalance`: it succeeds when the guard holds and its refusal names the failed guard.
#[test]
fn core_window_guard_reports_which_guard_failed() {
    use tmux_tools_core::layout::WindowGuard;

    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let mut one_owned = vec![FixturePane::Unregistered; 3];
    one_owned[2] = FixturePane::Owned;
    let cases = [
        (tiled_fixture(&server, &one_owned, true), WindowGuard::Holds),
        (
            tiled_fixture(&server, &owned_panes(3), false),
            WindowGuard::MarkerAbsent,
        ),
        (
            tiled_fixture(&server, &[FixturePane::ForeignCwd; 3], false),
            WindowGuard::MarkerAbsent,
        ),
        (
            tiled_fixture(
                &server,
                &[FixturePane::ForeignCwd, FixturePane::Unregistered],
                true,
            ),
            WindowGuard::NoOwnedPane,
        ),
    ];
    for (fixture, expected) in cases {
        for target in [&fixture.window, &fixture.panes[0]] {
            let out = rebalance_cli(&server, target, "concise");
            let guard = if out.status == 0 {
                WindowGuard::Holds
            } else if out.stderr.contains(": layout intent: ") {
                WindowGuard::MarkerAbsent
            } else if out.stderr.contains(": ownership: ") {
                WindowGuard::NoOwnedPane
            } else {
                panic!("the window guard must read the window: {out:?}")
            };
            assert_eq!(guard, expected, "window guard for {target}");
        }
    }
}

// ---------------------------------------------------------------------------
// ISSUE-260801-1310-07 — overflow relocation: a tiled placement that leaves its window
// below the effective floor moves the new pane to an eligible marked window of the
// target window's session that has room, or to a fresh marked window there, retiles
// the origin, keeps focus, and reports `relocated` and the final window.
//
// Every scenario runs `tt-fake-tui` as a registry agent whose floor is 140x21, so on
// the 280x82 server a tiled window holds two of its panes (280x41 over 280x40) and a
// third breaches (139 columns); a 70% horizontal split of a full-width pane (83
// columns) and a vertical split of a 41-row pane (20 rows) breach as well. These cases
// carry no "tmux not on PATH" skip: when the behavior or tmux is absent they fail.
// ---------------------------------------------------------------------------

#[cfg(feature = "test-fixtures")]
mod overflow_relocation {
    use super::*;

    /// The agent every overflow scenario spawns (and registers on agent fixture panes).
    const AGENT: &str = "tt-fake-tui";

    /// The floor's width: a third tiled pane on the 280-column server is 139 wide.
    const MIN_COLS: u64 = 140;

    /// The registry: `tt-fake-tui` with an agent-level floor of 140x21, which binds to
    /// its one surface.
    fn floor_config() -> AgentsConfig {
        let config = AgentsConfig::new();
        config.write_agents_toml(&format!(
            r#"
[tt-fake-tui]
binary = "{fake}"
min_cols = 140
min_rows = 21

[tt-fake-tui.access.default]
args = []
"#,
            fake = FAKE_TUI_BIN
        ));
        config
    }

    /// How an overflow fixture pane is registered.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Pane {
        /// `@tt-name` and `@tt-cwd` (the harness cwd): owned, no floor.
        Owned,
        /// [`Pane::Owned`] plus `@tt-agent tt-fake-tui`: owned, with the 140x21 floor.
        OwnedAgent,
        /// No registration: not owned.
        Unregistered,
    }

    /// A fixture window: its id and its panes in pane order.
    struct Window {
        id: String,
        panes: Vec<String>,
    }

    /// A marked, owned window of two agent panes: full, so one more tiled pane breaches.
    const FULL: [Pane; 2] = [Pane::OwnedAgent, Pane::OwnedAgent];
    /// A marked, owned window of one agent pane: room for one more.
    const ROOMY: [Pane; 1] = [Pane::OwnedAgent];

    /// A new detached 280x82 session `name` whose first window is a fixture window
    /// (see [`fill_window`]).
    fn session_with_window(
        server: &IsolatedTmuxServer,
        name: &str,
        layout: &[Pane],
        marked: bool,
    ) -> Window {
        let out = server.tmux(&[
            "new-session",
            "-d",
            "-s",
            name,
            "-x",
            SERVER_WIDTH,
            "-y",
            SERVER_HEIGHT,
            "-P",
            "-F",
            "#{pane_id}",
            "sleep",
            "600",
        ]);
        out.assert_success(&format!("fixture: create session {name}"));
        fill_window(server, out.stdout.trim(), layout, marked)
    }

    /// A new detached fixture window at the next index of session `name`.
    fn add_window(
        server: &IsolatedTmuxServer,
        name: &str,
        layout: &[Pane],
        marked: bool,
    ) -> Window {
        let target = format!("={name}:");
        let out = server.tmux(&[
            "new-window",
            "-d",
            "-t",
            &target,
            "-P",
            "-F",
            "#{pane_id}",
            "sleep",
            "600",
        ]);
        out.assert_success(&format!("fixture: add a window to {name}"));
        fill_window(server, out.stdout.trim(), layout, marked)
    }

    /// Split the window of `first` into one pane per `layout` entry in tmux's tiled
    /// arrangement, register each as `layout` says, and mark it `@tt-tiled` when
    /// `marked`.
    fn fill_window(
        server: &IsolatedTmuxServer,
        first: &str,
        layout: &[Pane],
        marked: bool,
    ) -> Window {
        let id = window_of(server, first);
        assert_eq!(
            (
                tmux_format(server, &id, "#{window_width}"),
                tmux_format(server, &id, "#{window_height}")
            ),
            (SERVER_WIDTH.to_owned(), SERVER_HEIGHT.to_owned()),
            "fixture: the window must be 280x82"
        );
        for _ in 1..layout.len() {
            server
                .tmux(&["split-window", "-d", "-t", &id, "sleep", "600"])
                .assert_success("fixture: split the window");
            server
                .tmux(&["select-layout", "-t", &id, "tiled"])
                .assert_success("fixture: tile the window");
        }
        let panes: Vec<String> = window_rects(server, &id)
            .into_iter()
            .map(|rect| rect.0)
            .collect();
        assert_eq!(panes.len(), layout.len(), "fixture: pane count");
        for (pane, kind) in panes.iter().zip(layout) {
            register(server, pane, *kind);
        }
        if marked {
            server
                .tmux(&["set-option", "-w", "-t", &id, TILED_MARKER, "1"])
                .assert_success("fixture: mark the window tiled");
        }
        Window { id, panes }
    }

    fn register(server: &IsolatedTmuxServer, pane: &str, kind: Pane) {
        if kind == Pane::Unregistered {
            return;
        }
        let name = format!("ovf-{}", pane.trim_start_matches('%'));
        register_name_and_cwd(server, pane, &name, &harness_cwd());
        if kind == Pane::OwnedAgent {
            register_agent_directly(server, pane, AGENT);
        }
    }

    /// Which spawning verb places the pane.
    #[derive(Clone, Copy, Debug)]
    enum Verb {
        Launch,
        SpawnAgent,
    }

    /// Place a pane with `verb` from the harness pane, `--target <target>` and `extra`,
    /// in `format`, with the floor registry.
    fn place(
        server: &IsolatedTmuxServer,
        config: &AgentsConfig,
        verb: Verb,
        target: &str,
        format: &str,
        extra: &[&str],
    ) -> CmdOutput {
        let mut args = match verb {
            Verb::Launch => vec!["launch", "--cmd", "sleep 600"],
            Verb::SpawnAgent => vec!["spawn-agent", AGENT, "--bare"],
        };
        args.extend(["--target", target, "--format", format]);
        args.extend_from_slice(extra);
        server.cli_env(&args, config.xdg())
    }

    /// What a spawning verb reported.
    #[derive(Debug)]
    struct Reported {
        pane: String,
        relocated: Option<bool>,
        window_id: Option<String>,
        min_pane_cols: Option<u64>,
        min_pane_rows: Option<u64>,
        below_floor: Option<bool>,
    }

    fn reported_from_payload(payload: &serde_json::Value) -> Reported {
        Reported {
            pane: payload["pane_id"]
                .as_str()
                .expect("JSON must carry pane_id")
                .to_owned(),
            relocated: payload.get("relocated").and_then(|v| v.as_bool()),
            window_id: payload
                .get("window_id")
                .and_then(|v| v.as_str())
                .map(str::to_owned),
            min_pane_cols: payload.get("min_pane_cols").and_then(|v| v.as_u64()),
            min_pane_rows: payload.get("min_pane_rows").and_then(|v| v.as_u64()),
            below_floor: payload.get("below_floor").and_then(|v| v.as_bool()),
        }
    }

    /// What a successful spawning verb reported in `json` or `concise`.
    fn reported(out: &CmdOutput, format: &str, ctx: &str) -> Reported {
        out.assert_success(ctx);
        match format {
            "json" => reported_from_payload(&json_payload(out, ctx)),
            "concise" => Reported {
                pane: concise_field(out, "pane")
                    .unwrap_or_else(|| panic!("{ctx}: concise must carry pane=: {}", out.stdout)),
                relocated: concise_field(out, "relocated").map(|v| v == "true"),
                window_id: concise_field(out, "window_id"),
                min_pane_cols: concise_field(out, "min_pane_cols").map(|v| v.parse().unwrap()),
                min_pane_rows: concise_field(out, "min_pane_rows").map(|v| v.parse().unwrap()),
                below_floor: concise_field(out, "below_floor").map(|v| v == "true"),
            },
            other => panic!("unexpected format {other}"),
        }
    }

    /// Assert the placement moved its pane out of `origin`: `relocated` is true, and
    /// the reported `window_id` is the pane's window as tmux reports it, not `origin`.
    /// Returns the reported window id.
    fn assert_relocated_from(
        server: &IsolatedTmuxServer,
        reported: &Reported,
        origin: &str,
        ctx: &str,
    ) -> String {
        assert_eq!(
            reported.relocated,
            Some(true),
            "{ctx}: relocated must be true: {reported:?}"
        );
        let window = reported
            .window_id
            .clone()
            .unwrap_or_else(|| panic!("{ctx}: window_id must be reported: {reported:?}"));
        assert_ne!(window, origin, "{ctx}: the pane must leave the origin");
        assert_eq!(
            window_of(server, &reported.pane),
            window,
            "{ctx}: window_id must be the window the pane is in"
        );
        window
    }

    /// Assert a placement stayed in `target` below its floor: `relocated` false,
    /// `below_floor` true, and the target's `window_id`.
    fn assert_stayed_below_floor(
        server: &IsolatedTmuxServer,
        reported: &Reported,
        target: &Window,
        ctx: &str,
    ) {
        assert_eq!(reported.relocated, Some(false), "{ctx}: {reported:?}");
        assert_eq!(reported.below_floor, Some(true), "{ctx}: {reported:?}");
        assert_eq!(
            reported.window_id.as_deref(),
            Some(target.id.as_str()),
            "{ctx}: window_id must be the target's"
        );
        assert_eq!(
            window_of(server, &reported.pane),
            target.id,
            "{ctx}: the pane must stay in the target"
        );
    }

    /// Assert `window`'s `#{window_layout}` equals what `select-layout tiled` of its
    /// panes produces.
    fn assert_layout_tiled(server: &IsolatedTmuxServer, window: &str, ctx: &str) {
        let placed = tmux_format(server, window, "#{window_layout}");
        server
            .tmux(&["select-layout", "-t", window, "tiled"])
            .assert_success("explicit select-layout tiled");
        assert_eq!(
            tmux_format(server, window, "#{window_layout}"),
            placed,
            "{ctx}: window {window} must be in tmux's tiled layout"
        );
    }

    fn window_ids(server: &IsolatedTmuxServer, session: &str) -> Vec<String> {
        let target = format!("={session}");
        let out = server.tmux(&["list-windows", "-t", &target, "-F", "#{window_id}"]);
        out.assert_success(&format!("list windows of {session}"));
        out.stdout.lines().map(str::to_owned).collect()
    }

    fn pane_count(server: &IsolatedTmuxServer, window: &str) -> usize {
        window_rects(server, window).len()
    }

    /// The session's current window: `display -p -t =<session>: '#{window_id}'` (the
    /// `:` makes the target the session; without it tmux prints nothing here).
    fn current_window(server: &IsolatedTmuxServer, session: &str) -> String {
        let window = tmux_format(server, &format!("={session}:"), "#{window_id}");
        assert!(
            window.starts_with('@'),
            "session {session} must report its current window: {window:?}"
        );
        window
    }

    /// `spawn-agent --target <target> --format json` through the fake `tmux` in
    /// `config`'s directory.
    fn spawn_through_wrapper(
        server: &IsolatedTmuxServer,
        config: &AgentsConfig,
        target: &str,
    ) -> CmdOutput {
        server.cli_env_path(
            &[
                "spawn-agent",
                AGENT,
                "--bare",
                "--target",
                target,
                "--format",
                "json",
            ],
            config.xdg(),
            config.xdg(),
        )
    }

    /// Acceptance: a breaching placement into an owned `@tt-tiled` window with no other
    /// window in its session moves the new pane to a different window and retiles the
    /// origin's surviving panes.
    #[test]
    fn breaching_spawn_agent_with_no_other_window_moves_out_and_retiles_the_origin() {
        let _serial = serial_guard();
        let server = IsolatedTmuxServer::start_inside();
        let config = floor_config();
        let origin = session_with_window(&server, "ovf-alone", &FULL, true);
        assert_eq!(
            window_ids(&server, "ovf-alone"),
            std::slice::from_ref(&origin.id)
        );

        let out = place(
            &server,
            &config,
            Verb::SpawnAgent,
            &origin.panes[0],
            "json",
            &[],
        );
        let reported = reported(&out, "json", "spawn-agent into a full window");

        assert_relocated_from(&server, &reported, &origin.id, "no other window");
        assert_eq!(
            pane_count(&server, &origin.id),
            2,
            "the origin keeps its survivors"
        );
        assert_layout_tiled(&server, &origin.id, "the origin after the move");
    }

    /// Acceptance: a breaching placement joins the session's eligible marked window
    /// with room, and the session gains no window.
    #[test]
    fn breaching_spawn_agent_joins_an_eligible_window_with_room() {
        let _serial = serial_guard();
        let server = IsolatedTmuxServer::start_inside();
        let config = floor_config();
        let origin = session_with_window(&server, "ovf-join", &FULL, true);
        let roomy = add_window(&server, "ovf-join", &ROOMY, true);
        let before = window_ids(&server, "ovf-join");

        let out = place(
            &server,
            &config,
            Verb::SpawnAgent,
            &origin.panes[0],
            "json",
            &[],
        );
        let reported = reported(&out, "json", "spawn-agent with a roomy candidate");

        let window = assert_relocated_from(&server, &reported, &origin.id, "roomy candidate");
        assert_eq!(window, roomy.id, "the pane must join the eligible window");
        assert_eq!(
            window_ids(&server, "ovf-join"),
            before,
            "the session must gain no window"
        );
    }

    /// Acceptance: candidates are tried in ascending index; the lowest breaches with
    /// one more pane, so the pane moves on to the middle one, and the rejected one is
    /// restored to its layout.
    #[test]
    fn breaching_spawn_agent_tries_candidates_in_index_order_and_restores_a_rejected_one() {
        let _serial = serial_guard();
        let server = IsolatedTmuxServer::start_inside();
        let config = floor_config();
        let origin = session_with_window(&server, "ovf-order", &FULL, true);
        let lowest = add_window(&server, "ovf-order", &FULL, true);
        let middle = add_window(&server, "ovf-order", &ROOMY, true);
        let highest = add_window(&server, "ovf-order", &ROOMY, true);
        let lowest_layout = tmux_format(&server, &lowest.id, "#{window_layout}");

        let out = place(
            &server,
            &config,
            Verb::SpawnAgent,
            &origin.panes[0],
            "json",
            &[],
        );
        let reported = reported(&out, "json", "spawn-agent with three candidates");

        let window = assert_relocated_from(&server, &reported, &origin.id, "three candidates");
        assert_eq!(
            window, middle.id,
            "the pane must land in the middle candidate"
        );
        assert_eq!(
            tmux_format(&server, &lowest.id, "#{window_layout}"),
            lowest_layout,
            "the rejected candidate must be retiled back to its layout"
        );
        assert_eq!(
            pane_count(&server, &highest.id),
            1,
            "the highest candidate is not needed"
        );
    }

    /// Acceptance: with no candidate that has room, the pane lands in a fresh window of
    /// the session, which carries `@tt-tiled`.
    #[test]
    fn breaching_spawn_agent_without_room_breaks_into_a_fresh_marked_window() {
        let _serial = serial_guard();
        let server = IsolatedTmuxServer::start_inside();
        let config = floor_config();
        let origin = session_with_window(&server, "ovf-fresh", &FULL, true);
        let full = add_window(&server, "ovf-fresh", &FULL, true);
        let before = window_ids(&server, "ovf-fresh");

        let out = place(
            &server,
            &config,
            Verb::SpawnAgent,
            &origin.panes[0],
            "json",
            &[],
        );
        let reported = reported(&out, "json", "spawn-agent without room");

        let window = assert_relocated_from(&server, &reported, &origin.id, "no room");
        assert!(
            !before.contains(&window),
            "the pane must land in a window that did not exist: {window} in {before:?}"
        );
        let marker = server.tmux(&["show-options", "-w", "-t", &window, TILED_MARKER]);
        marker.assert_success("show-options -w @tt-tiled");
        assert!(
            !marker.stdout.trim().is_empty(),
            "the fresh window must carry @tt-tiled"
        );
        assert_eq!(
            pane_count(&server, &full.id),
            2,
            "the full candidate keeps its panes"
        );
    }

    /// One relocating `spawn-agent --format json`, into a fresh session's full origin
    /// (its current window): with a roomy candidate when `join`, with none otherwise.
    /// Returns the session name, the origin, the candidate, the payload and the
    /// session's current window before the placement.
    fn relocating_spawn(
        server: &IsolatedTmuxServer,
        config: &AgentsConfig,
        join: bool,
    ) -> (String, Window, Option<Window>, serde_json::Value, String) {
        let session = if join {
            "ovf-move-join"
        } else {
            "ovf-move-break"
        };
        let origin = session_with_window(server, session, &FULL, true);
        let roomy = join.then(|| add_window(server, session, &ROOMY, true));
        server
            .tmux(&["select-window", "-t", &origin.id])
            .assert_success("make the origin the session's current window");
        let current = current_window(server, session);
        let out = place(
            server,
            config,
            Verb::SpawnAgent,
            &origin.panes[0],
            "json",
            &[],
        );
        let payload = json_payload(&out, &format!("relocating spawn-agent (join: {join})"));
        (session.to_owned(), origin, roomy, payload, current)
    }

    fn move_name(join: bool) -> &'static str {
        if join {
            "join-pane"
        } else {
            "break-pane"
        }
    }

    /// Acceptance: a move by `join-pane` and one by `break-pane` each report
    /// `relocated: true` and a window other than the target's, leave the session's
    /// current window as it was, and keep the pane's registration.
    #[test]
    fn relocation_keeps_focus_and_the_moved_panes_registration() {
        let _serial = serial_guard();
        let server = IsolatedTmuxServer::start_inside();
        let config = floor_config();
        for join in [true, false] {
            let ctx = format!("relocation by {}", move_name(join));
            let (session, origin, roomy, payload, current) =
                relocating_spawn(&server, &config, join);
            let reported = reported_from_payload(&payload);

            let window = assert_relocated_from(&server, &reported, &origin.id, &ctx);
            if let Some(roomy) = roomy {
                assert_eq!(window, roomy.id, "{ctx}: must join the roomy candidate");
            }
            assert_eq!(
                current_window(&server, &session),
                current,
                "{ctx}: the session's current window must not change"
            );
            let options = pane_user_options(&server, &reported.pane);
            let option = |key: &str| {
                options
                    .iter()
                    .find(|(k, _)| k == key)
                    .map(|(_, v)| v.clone())
                    .unwrap_or_else(|| {
                        panic!("{ctx}: the moved pane must carry {key}: {options:?}")
                    })
            };
            assert_eq!(
                Some(option("@tt-name").as_str()),
                payload["name"].as_str(),
                "{ctx}: @tt-name"
            );
            assert_eq!(option("@tt-agent"), AGENT, "{ctx}: @tt-agent");
            let surface = payload["surface"].as_str().expect("JSON carries surface");
            assert!(!surface.is_empty(), "{ctx}: a resolved surface");
            assert_eq!(option("@tt-surface"), surface, "{ctx}: @tt-surface");
            assert_eq!(option("@tt-cwd"), harness_cwd(), "{ctx}: @tt-cwd");
        }
    }

    /// Acceptance: after a move by `join-pane` and one by `break-pane`, the reported
    /// minima are the smallest pane width and height of the reported window as tmux
    /// reads them, and `below_floor` is false.
    #[test]
    fn relocated_landing_reports_the_final_windows_measured_geometry() {
        let _serial = serial_guard();
        let server = IsolatedTmuxServer::start_inside();
        let config = floor_config();
        for join in [true, false] {
            let ctx = format!("geometry after {}", move_name(join));
            let (_, origin, _, payload, _) = relocating_spawn(&server, &config, join);
            let reported = reported_from_payload(&payload);

            let window = assert_relocated_from(&server, &reported, &origin.id, &ctx);
            let (tmux_window, cols, rows) = tmux_landing(&server, &reported.pane);
            assert_eq!(tmux_window, window, "{ctx}");
            assert_eq!(reported.min_pane_cols, Some(cols), "{ctx}: min_pane_cols");
            assert_eq!(reported.min_pane_rows, Some(rows), "{ctx}: min_pane_rows");
            assert_eq!(reported.below_floor, Some(false), "{ctx}: below_floor");
        }
    }

    /// Acceptance: with `--target` in a session other than the caller's, the pane
    /// relocates within the target's session, never into the caller's eligible window.
    #[test]
    fn relocation_stays_in_the_target_windows_session() {
        let _serial = serial_guard();
        let server = IsolatedTmuxServer::start_inside();
        let config = floor_config();
        // The caller (the harness pane) is in the harness session, which gets an
        // eligible marked window with room.
        let callers = add_window(&server, HARNESS_SESSION, &ROOMY, true);
        let origin = session_with_window(&server, "ovf-other", &FULL, true);
        assert_eq!(
            tmux_format(&server, server.pane(), "#{session_name}"),
            HARNESS_SESSION
        );

        let out = place(
            &server,
            &config,
            Verb::SpawnAgent,
            &origin.panes[0],
            "json",
            &[],
        );
        let reported = reported(&out, "json", "spawn-agent into another session");

        let window = assert_relocated_from(&server, &reported, &origin.id, "other session");
        assert_eq!(
            tmux_format(&server, &window, "#{session_name}"),
            "ovf-other",
            "the pane must stay in the target window's session"
        );
        assert_eq!(
            pane_count(&server, &callers.id),
            1,
            "the caller's eligible window is untouched"
        );
    }

    /// Acceptance: both verbs report `relocated` and the final `window_id` in `concise`
    /// and `json`, after a breach and without one.
    #[test]
    fn both_verbs_report_relocated_and_the_final_window_in_concise_and_json() {
        let _serial = serial_guard();
        let server = IsolatedTmuxServer::start_inside();
        let config = floor_config();
        let mut n = 0;
        for verb in [Verb::Launch, Verb::SpawnAgent] {
            for format in ["json", "concise"] {
                n += 1;
                let ctx = format!("{verb:?} --format {format}");

                let full = session_with_window(&server, &format!("ovf-r{n}"), &FULL, true);
                let out = place(&server, &config, verb, &full.panes[0], format, &[]);
                let breached = reported(&out, format, &format!("{ctx}, breaching"));
                assert_relocated_from(&server, &breached, &full.id, &format!("{ctx}, breaching"));

                let roomy = session_with_window(&server, &format!("ovf-s{n}"), &ROOMY, true);
                let out = place(&server, &config, verb, &roomy.panes[0], format, &[]);
                let stayed = reported(&out, format, &format!("{ctx}, roomy"));
                assert_eq!(stayed.relocated, Some(false), "{ctx}, roomy: {stayed:?}");
                assert_eq!(
                    stayed.window_id.as_deref(),
                    Some(roomy.id.as_str()),
                    "{ctx}, roomy: window_id must be the target's"
                );
            }
        }
    }

    /// Acceptance: an explicit `--split v` into an owned window, and a first placement
    /// into a window not owned before the split, stay below the floor in place, even
    /// with an eligible window with room in the session.
    #[test]
    fn opt_out_and_unowned_placements_stay_below_floor_in_the_target() {
        let _serial = serial_guard();
        let server = IsolatedTmuxServer::start_inside();
        let config = floor_config();

        // Two stacked 41- and 40-row panes: a vertical split of the first leaves 20 rows.
        let owned = session_with_window(&server, "ovf-split-v", &FULL, true);
        let roomy = add_window(&server, "ovf-split-v", &ROOMY, true);
        let out = place(
            &server,
            &config,
            Verb::SpawnAgent,
            &owned.panes[0],
            "json",
            &["--split", "v"],
        );
        let split_v = reported(&out, "json", "spawn-agent --split v");
        assert_stayed_below_floor(&server, &split_v, &owned, "--split v");
        assert_eq!(
            pane_count(&server, &roomy.id),
            1,
            "--split v: nothing joined"
        );

        let unowned = session_with_window(&server, "ovf-unowned", &[Pane::Unregistered], false);
        let roomy = add_window(&server, "ovf-unowned", &ROOMY, true);
        let out = place(
            &server,
            &config,
            Verb::SpawnAgent,
            &unowned.panes[0],
            "json",
            &[],
        );
        let first = reported(&out, "json", "first placement into an unowned window");
        assert_stayed_below_floor(&server, &first, &unowned, "unowned window");
        assert_eq!(pane_count(&server, &roomy.id), 1, "unowned: nothing joined");
    }

    /// Acceptance: a window already below its floor before the placement is not
    /// repaired: the new pane leaves, and `status` still reports the origin below.
    #[test]
    fn an_over_full_origin_loses_only_the_new_pane_and_stays_below_floor() {
        let _serial = serial_guard();
        let server = IsolatedTmuxServer::start_inside();
        let config = floor_config();
        let origin = session_with_window(&server, "ovf-over", &[Pane::OwnedAgent; 3], true);
        assert_layout_tiled(&server, &origin.id, "the over-full origin before");
        let (_, cols, _) = tmux_landing(&server, &origin.panes[0]);
        assert!(
            cols < MIN_COLS,
            "the origin must be below {MIN_COLS} columns before: {cols}"
        );

        let out = place(
            &server,
            &config,
            Verb::SpawnAgent,
            &origin.panes[0],
            "json",
            &[],
        );
        let reported = reported(&out, "json", "spawn-agent into an over-full window");
        assert_relocated_from(&server, &reported, &origin.id, "over-full origin");
        assert_eq!(
            pane_count(&server, &origin.id),
            3,
            "only the new pane leaves"
        );

        let status = server.cli_env(
            &["status", "--target", &origin.panes[0], "--format", "json"],
            config.xdg(),
        );
        let payload = json_payload(&status, "status of the origin");
        assert!(
            json_below_floor(&payload, "status of the origin"),
            "status must report the origin below floor: {}",
            status.stdout
        );
    }

    /// Acceptance: a candidate tmux refuses to join (its active pane has no space for a
    /// new pane) is a rejected trial, and the pane joins the next candidate with room.
    #[test]
    fn a_refused_join_is_a_rejected_trial_and_the_search_goes_on() {
        let _serial = serial_guard();
        let server = IsolatedTmuxServer::start_inside();
        let config = floor_config();
        let origin = session_with_window(&server, "ovf-refuse", &FULL, true);
        // The lowest candidate: an owned, marked window whose active pane is one row
        // tall, so `join-pane` (a split of that pane) has no space.
        let refusing = add_window(&server, "ovf-refuse", &ROOMY, true);
        let tiny = server.tmux(&[
            "split-window",
            "-d",
            "-v",
            "-l",
            "1",
            "-t",
            &refusing.panes[0],
            "-P",
            "-F",
            "#{pane_id}",
            "sleep",
            "600",
        ]);
        tiny.assert_success("fixture: a one-row pane");
        let tiny = tiny.stdout.trim().to_owned();
        register(&server, &tiny, Pane::Owned);
        server
            .tmux(&["select-pane", "-t", &tiny])
            .assert_success("fixture: make the one-row pane active");
        let roomy = add_window(&server, "ovf-refuse", &ROOMY, true);
        // Not tiled: a join that succeeded and was then rejected would retile it.
        let refusing_layout = tmux_format(&server, &refusing.id, "#{window_layout}");

        let out = place(
            &server,
            &config,
            Verb::SpawnAgent,
            &origin.panes[0],
            "json",
            &[],
        );
        let reported = reported(&out, "json", "spawn-agent past a refusing candidate");

        let window = assert_relocated_from(&server, &reported, &origin.id, "refused join");
        assert_eq!(window, roomy.id, "the pane must join the next candidate");
        assert_eq!(
            pane_count(&server, &refusing.id),
            2,
            "the refusing candidate's pane count must not change"
        );
        assert_eq!(
            tmux_format(&server, &refusing.id, "#{window_layout}"),
            refusing_layout,
            "the refused join must leave the candidate as it was"
        );
    }

    /// A fake `tmux` that, on the first `join-pane`, records its `-s` pane in `state`,
    /// kills that pane, and passes the call to real tmux.
    fn tmux_wrapper_killing_the_joined_pane(state: &std::path::Path) -> String {
        format!(
            "#!/bin/sh\n\
             REAL='{real}'\n\
             STATE='{state}'\n\
             if [ \"$1\" = join-pane ] && [ ! -e \"$STATE\" ]; then\n\
             \tsource=\n\
             \tprev=\n\
             \tfor arg in \"$@\"; do\n\
             \t\t[ \"$prev\" = -s ] && source=$arg\n\
             \t\tprev=$arg\n\
             \tdone\n\
             \tprintf '%s\\n' \"$source\" > \"$STATE\"\n\
             \t\"$REAL\" kill-pane -t \"$source\" || exit 99\n\
             fi\n\
             exec \"$REAL\" \"$@\"\n",
            real = real_tmux_path(),
            state = state.display(),
        )
    }

    /// A fake `tmux` that refuses every `break-pane` (recording each in `state`) and
    /// passes every other call to real tmux.
    fn tmux_wrapper_refusing_break_pane(state: &std::path::Path) -> String {
        format!(
            "#!/bin/sh\n\
             REAL='{real}'\n\
             STATE='{state}'\n\
             if [ \"$1\" = break-pane ]; then\n\
             \tprintf '%s\\n' refused >> \"$STATE\"\n\
             \tprintf '%s\\n' 'injected break-pane refusal' >&2\n\
             \texit 1\n\
             fi\n\
             exec \"$REAL\" \"$@\"\n",
            real = real_tmux_path(),
            state = state.display(),
        )
    }

    /// Acceptance: the new pane killed when its `join-pane` runs gives the pane-gone
    /// result with `relocated: false`.
    #[test]
    fn a_pane_gone_at_join_gives_the_pane_gone_result_not_relocated() {
        let _serial = serial_guard();
        let server = IsolatedTmuxServer::start_inside();
        let config = floor_config();
        let origin = session_with_window(&server, "ovf-gone", &FULL, true);
        add_window(&server, "ovf-gone", &ROOMY, true);
        let state = config.xdg().join("join-fault-fired");
        config.write_executable("tmux", &tmux_wrapper_killing_the_joined_pane(&state));

        let out = spawn_through_wrapper(&server, &config, &origin.panes[0]);

        let payload = assert_pane_gone_json(&server, &out, &state, "pane gone at join-pane");
        assert_eq!(
            payload.get("relocated").and_then(|v| v.as_bool()),
            Some(false),
            "relocated must be false: {}",
            out.stdout
        );
        assert_eq!(
            out.stderr.lines().count(),
            1,
            "stderr must be exactly one warning line: {:?}",
            out.stderr
        );
    }

    /// Acceptance: a `break-pane` that fails while the pane exists leaves the pane in
    /// the origin, reported below floor and not relocated, with exit 0.
    #[test]
    fn a_failed_break_pane_leaves_the_pane_in_the_origin_below_floor() {
        let _serial = serial_guard();
        let server = IsolatedTmuxServer::start_inside();
        let config = floor_config();
        let origin = session_with_window(&server, "ovf-nobreak", &FULL, true);
        let state = config.xdg().join("break-refused");
        config.write_executable("tmux", &tmux_wrapper_refusing_break_pane(&state));

        let out = spawn_through_wrapper(&server, &config, &origin.panes[0]);

        let reported = reported(&out, "json", "spawn-agent with break-pane refused");
        assert!(
            state.exists(),
            "the placement must have attempted break-pane"
        );
        assert_stayed_below_floor(&server, &reported, &origin, "break-pane refused");
    }
}

// ---------------------------------------------------------------------------
// ISSUE-260802-0205-01 — `rebalance` retiles one window through the tool, under the
// window guard `kill` uses (`@tt-tiled` present, an owned pane in the window), and
// reports the window's measured geometry and floor verdict.
//
// "Retiled" means the window's pane geometry equals what an explicit
// `select-layout tiled` of the same panes produces; "ragged" means it differs from
// that geometry. These cases carry no "tmux not on PATH" skip: when the behavior or
// tmux is absent they fail.
// ---------------------------------------------------------------------------

/// Assert `window` is ragged: an explicit `select-layout tiled` of its panes changes
/// some pane's rectangle. The window's arrangement is restored after the probe.
fn assert_ragged(server: &IsolatedTmuxServer, window: &str, ctx: &str) {
    let layout = tmux_format(server, window, "#{window_layout}");
    let ragged = window_rects(server, window);
    server
        .tmux(&["select-layout", "-t", window, "tiled"])
        .assert_success("probe: explicit select-layout tiled");
    let tiled = window_rects(server, window);
    server
        .tmux(&["select-layout", "-t", window, &layout])
        .assert_success("probe: restore the ragged layout");
    assert_eq!(
        window_rects(server, window),
        ragged,
        "{ctx}: the probe must restore the ragged arrangement"
    );
    assert_ne!(
        ragged, tiled,
        "{ctx}: the window must not be in tmux's tiled arrangement"
    );
}

/// Make the window of `pane` ragged with a raw `tmux split-window -h` of `pane`, and
/// assert it is. Returns the window id.
fn make_ragged(server: &IsolatedTmuxServer, pane: &str) -> String {
    let window = window_of(server, pane);
    server
        .tmux(&["split-window", "-h", "-d", "-t", pane, "sleep", "600"])
        .assert_success("make the window ragged by a raw split");
    assert_ragged(server, &window, "fixture: after a raw split");
    window
}

/// A [`tiled_fixture`] window made ragged by a raw `tmux split-window`.
fn ragged_fixture(
    server: &IsolatedTmuxServer,
    layout: &[FixturePane],
    marked: bool,
) -> TiledFixture {
    let fixture = tiled_fixture(server, layout, marked);
    make_ragged(server, &fixture.panes[0]);
    fixture
}

/// A marked window of two owned panes, made ragged by a raw split.
fn ragged_owned_marked(server: &IsolatedTmuxServer) -> TiledFixture {
    ragged_fixture(server, &owned_panes(2), true)
}

/// A ragged window without `@tt-tiled` holding owned panes.
fn ragged_owned_unmarked(server: &IsolatedTmuxServer) -> TiledFixture {
    ragged_fixture(server, &owned_panes(2), false)
}

/// A ragged, marked window in which no pane is owned for the harness cwd.
fn ragged_unowned_marked(server: &IsolatedTmuxServer) -> TiledFixture {
    ragged_fixture(
        server,
        &[FixturePane::ForeignCwd, FixturePane::Unregistered],
        true,
    )
}

/// `tmux-tools rebalance --target <target> --format <format>`.
fn rebalance_cli(server: &IsolatedTmuxServer, target: &str, format: &str) -> CmdOutput {
    server.cli(&["rebalance", "--target", target, "--format", format])
}

/// Assert `rebalance` of `window` exited 0 and left it retiled.
fn assert_rebalanced(server: &IsolatedTmuxServer, out: &CmdOutput, window: &str, ctx: &str) {
    out.assert_success(ctx);
    assert_retiled(server, window, ctx);
}

/// Rebalance `fixture` (ragged); assert a non-zero exit and every pane's geometry
/// unchanged. Returns the refusal's stderr.
fn assert_rebalance_refused(
    server: &IsolatedTmuxServer,
    fixture: &TiledFixture,
    ctx: &str,
) -> String {
    let before = window_rects(server, &fixture.window);
    let out = rebalance_cli(server, &fixture.window, "concise");
    assert_ne!(
        out.status, 0,
        "{ctx}: rebalance must refuse; stdout: {:?}",
        out.stdout
    );
    assert_eq!(
        window_rects(server, &fixture.window),
        before,
        "{ctx}: a refused rebalance must leave every pane's geometry unchanged"
    );
    out.stderr
}

/// Acceptance (ISSUE-261118-0307-01): `tmux-tools send --help` says that an argument in
/// tmux key grammar is sent as a key, that `--literal` text must be typeable on the
/// host, what the Herdr typeable set is (and that the README Herdr section states it),
/// and that tmux, Orca, and Rex send any text.
#[test]
fn send_help_documents_keys_and_the_per_host_typeable_rule() {
    let out = Command::new(BIN)
        .args(["send", "--help"])
        .output()
        .expect("run send --help");
    assert!(out.status.success(), "send --help must succeed");
    let help = String::from_utf8_lossy(&out.stdout);
    for statement in [
        "An argument in tmux key grammar (Escape, Enter, C-c, ...) is sent as that key",
        "With --literal, the argument is always text",
        "Text must be typeable on the host",
        "On Herdr, the typeable set is: space, a-z, A-Z, 0-9, and ' , - . / ; = [ \\ ] `",
        "the README Herdr section",
        "tmux, Orca, and Rex send any text",
    ] {
        assert!(
            help.contains(statement),
            "send --help must state {statement:?}: {help}"
        );
    }
}

/// Acceptance: `tmux-tools rebalance --help` exits 0 and `tmux-tools --help` lists
/// `rebalance`.
#[test]
fn rebalance_help_exits_zero_and_top_level_help_lists_it() {
    let help = Command::new(BIN)
        .args(["rebalance", "--help"])
        .output()
        .expect("run rebalance --help");
    assert_eq!(
        help.status.code(),
        Some(0),
        "rebalance --help must exit 0; stderr: {}",
        String::from_utf8_lossy(&help.stderr)
    );

    let top = Command::new(BIN)
        .arg("--help")
        .output()
        .expect("run --help");
    assert!(top.status.success(), "tmux-tools --help must succeed");
    let listed = String::from_utf8_lossy(&top.stdout);
    assert!(
        listed
            .lines()
            .any(|line| line.split_whitespace().next() == Some("rebalance")),
        "tmux-tools --help must list rebalance: {listed}"
    );
}

/// Acceptance: a marked, owned window made ragged by a raw `tmux split-window` is
/// retiled by `rebalance`, with exit 0.
#[test]
fn rebalance_retiles_a_marked_owned_window_made_ragged_by_a_raw_split() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let fixture = ragged_owned_marked(&server);

    let out = rebalance_cli(&server, &fixture.window, "concise");

    assert_rebalanced(
        &server,
        &out,
        &fixture.window,
        "rebalance of a ragged owned window",
    );
}

/// Inside tmux with no selector, `rebalance` acts on the calling pane's window.
#[test]
fn rebalance_without_a_selector_inside_tmux_retiles_the_calling_panes_window() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let window = window_of(&server, server.pane());
    register_name_and_cwd(&server, server.pane(), "rb-caller", &harness_cwd());
    server
        .tmux(&["split-window", "-d", "-t", server.pane(), "sleep", "600"])
        .assert_success("add a second pane");
    server
        .tmux(&["select-layout", "-t", &window, "tiled"])
        .assert_success("tile the calling window");
    server
        .tmux(&["set-option", "-w", "-t", &window, TILED_MARKER, "1"])
        .assert_success("mark the calling window tiled");
    make_ragged(&server, server.pane());

    let out = server.cli(&["rebalance", "--format", "raw"]);

    assert_rebalanced(&server, &out, &window, "selector-less rebalance");
    assert_eq!(out.stdout, format!("{window}\n"));
}

/// Acceptance: the reported `window_id`, `min_pane_cols` and `min_pane_rows` equal the
/// window id and the minima `tmux list-panes` reports after the call, in `json` and
/// `concise` (which also carries `below_floor`); `raw` is exactly the window id.
#[test]
fn rebalance_reports_the_retiled_window_id_and_minima_in_every_format() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();

    let fixture = ragged_owned_marked(&server);
    let json = rebalance_cli(&server, &fixture.window, "json");
    let payload = json_payload(&json, "rebalance --format json");
    let (window, cols, rows) = tmux_landing(&server, &fixture.panes[0]);
    assert_eq!(window, fixture.window);
    assert_eq!(
        (
            payload.get("window_id").and_then(|v| v.as_str()),
            payload.get("min_pane_cols").and_then(|v| v.as_u64()),
            payload.get("min_pane_rows").and_then(|v| v.as_u64()),
        ),
        (Some(window.as_str()), Some(cols), Some(rows)),
        "rebalance json must report the window and the minima tmux lists: {}",
        json.stdout
    );
    assert!(
        !json_below_floor(&payload, "rebalance --format json"),
        "a window without agent panes is never below floor: {}",
        json.stdout
    );
    assert_retiled(&server, &fixture.window, "rebalance --format json");

    let fixture = ragged_owned_marked(&server);
    let concise = rebalance_cli(&server, &fixture.window, "concise");
    concise.assert_success("rebalance --format concise");
    let (window, cols, rows) = tmux_landing(&server, &fixture.panes[0]);
    assert_eq!(
        (
            concise_field(&concise, "window_id"),
            concise_field(&concise, "min_pane_cols"),
            concise_field(&concise, "min_pane_rows"),
            concise_field(&concise, "below_floor"),
        ),
        (
            Some(window),
            Some(cols.to_string()),
            Some(rows.to_string()),
            Some("false".to_owned()),
        ),
        "rebalance concise must carry the four fields: {}",
        concise.stdout
    );
    assert_retiled(&server, &fixture.window, "rebalance --format concise");

    let fixture = ragged_owned_marked(&server);
    let raw = rebalance_cli(&server, &fixture.window, "raw");
    raw.assert_success("rebalance --format raw");
    assert_eq!(raw.stdout, format!("{}\n", fixture.window));
    assert_retiled(&server, &fixture.window, "rebalance --format raw");
}

/// Acceptance: a ragged window without `@tt-tiled` that holds an owned pane is
/// refused with its geometry unchanged; a ragged, marked, owned window is retiled.
#[test]
fn rebalance_refuses_an_unmarked_owned_window_and_retiles_a_marked_one() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let unmarked = ragged_owned_unmarked(&server);
    let marked = ragged_owned_marked(&server);

    assert_rebalance_refused(&server, &unmarked, "rebalance of an unmarked window");
    assert_ragged(&server, &unmarked.window, "the refused window");

    let out = rebalance_cli(&server, &marked.window, "concise");
    assert_rebalanced(
        &server,
        &out,
        &marked.window,
        "rebalance of the marked control",
    );
}

/// Acceptance: a ragged, marked window in which no pane is owned for the invoking cwd
/// is refused with its geometry unchanged; a ragged, marked, owned window is retiled.
#[test]
fn rebalance_refuses_a_marked_window_without_an_owned_pane_and_retiles_an_owned_one() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let unowned = ragged_unowned_marked(&server);
    let owned = ragged_owned_marked(&server);

    assert_rebalance_refused(&server, &unowned, "rebalance of an unowned window");
    assert_ragged(&server, &unowned.window, "the refused window");

    let out = rebalance_cli(&server, &owned.window, "concise");
    assert_rebalanced(
        &server,
        &out,
        &owned.window,
        "rebalance of the owned control",
    );
}

/// Acceptance: the two refusals' diagnostics differ, and each names its guard.
#[test]
fn rebalance_refusal_diagnostics_differ_and_name_their_guard() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let unmarked = ragged_owned_unmarked(&server);
    let unowned = ragged_unowned_marked(&server);

    let marker = assert_rebalance_refused(&server, &unmarked, "unmarked window");
    let ownership = assert_rebalance_refused(&server, &unowned, "unowned window");

    assert_ne!(marker, ownership, "the two refusals must be told apart");
    assert!(
        marker.contains(TILED_MARKER) && marker.contains("layout intent"),
        "the marker refusal must name the layout-intent guard (@tt-tiled): {marker:?}"
    );
    assert!(
        !marker.contains("ownership"),
        "the marker refusal must not name the ownership guard: {marker:?}"
    );
    assert!(
        ownership.contains("ownership"),
        "the ownership refusal must name the ownership guard: {ownership:?}"
    );
    assert!(
        !ownership.contains(TILED_MARKER) && !ownership.contains("layout intent"),
        "the ownership refusal must not name the layout-intent guard: {ownership:?}"
    );
}

/// Acceptance: outside tmux (`TMUX` unset, then empty) with no `--target`, `--session`
/// or `--window`, `rebalance` exits non-zero and creates no session; outside tmux,
/// `rebalance --session <S>` retiles a marked, owned, ragged window.
#[test]
fn rebalance_outside_tmux_needs_a_selector_and_creates_no_session() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_outside();
    let sessions = || {
        let out = server.tmux(&["list-sessions", "-F", "#{session_id} #{session_name}"]);
        out.assert_success("list-sessions");
        out.stdout
    };
    let before = sessions();
    assert!(
        !before.lines().any(|line| line.ends_with(" tmux-tools")),
        "no managed session may exist before the runs: {before}"
    );

    let unset = server.cli(&["rebalance"]);
    assert_ne!(
        unset.status, 0,
        "rebalance with TMUX unset and no selector must fail; stdout: {:?}",
        unset.stdout
    );
    assert_eq!(sessions(), before, "TMUX unset: no session may be created");

    let empty = server
        .command_with_cli_env(BIN, &CliOptions::default())
        .env("TMUX", "")
        .arg("rebalance")
        .output()
        .expect("run rebalance with TMUX empty");
    assert_ne!(
        empty.status.code(),
        Some(0),
        "rebalance with TMUX empty and no selector must fail; stdout: {:?}",
        String::from_utf8_lossy(&empty.stdout)
    );
    assert_eq!(sessions(), before, "TMUX empty: no session may be created");

    let session = "rb-outside";
    let first = server.tmux(&[
        "new-session",
        "-d",
        "-s",
        session,
        "-x",
        SERVER_WIDTH,
        "-y",
        SERVER_HEIGHT,
        "-P",
        "-F",
        "#{pane_id}",
        "sleep",
        "600",
    ]);
    first.assert_success("create the scoped session");
    let first = first.stdout.trim().to_owned();
    let window = window_of(&server, &first);
    server
        .tmux(&["split-window", "-d", "-t", &first, "sleep", "600"])
        .assert_success("add a second pane");
    server
        .tmux(&["select-layout", "-t", &window, "tiled"])
        .assert_success("tile the scoped window");
    register_name_and_cwd(&server, &first, "rb-outside-0", &harness_cwd());
    server
        .tmux(&["set-option", "-w", "-t", &window, TILED_MARKER, "1"])
        .assert_success("mark the scoped window tiled");
    make_ragged(&server, &first);

    let out = server.cli(&["rebalance", "--session", session]);

    assert_rebalanced(&server, &out, &window, "outside-tmux rebalance --session");
}

/// The registry the agent-pane `rebalance` criteria use: `tt-fake-tui` (the fixture
/// binary) with one surface, `wide`, whose floor is 140x21. On the 280x82 server two
/// tiled panes (280x41 over 280x40) meet it; four (139 or 140 columns) do not.
#[cfg(feature = "test-fixtures")]
fn rebalance_floor_config() -> AgentsConfig {
    let config = AgentsConfig::new();
    config.write_agents_toml(&format!(
        r#"
[tt-fake-tui]
binary = "{fake}"
default_surface = "wide"

[tt-fake-tui.surfaces.wide]
min_cols = 140
min_rows = 21

[tt-fake-tui.access.default]
args = []
"#,
        fake = FAKE_TUI_BIN
    ));
    config
}

/// A marked window of `panes` owned panes whose first pane runs `tt-fake-tui`,
/// registered as that agent on its `wide` surface, made ragged by a raw split.
#[cfg(feature = "test-fixtures")]
fn ragged_fake_tui_window(server: &IsolatedTmuxServer, panes: usize) -> TiledFixture {
    let fixture = tiled_fixture_in(
        server,
        &owned_panes(panes),
        true,
        &harness_cwd(),
        &shell_quote(FAKE_TUI_BIN),
    );
    let agent = &fixture.panes[0];
    register_agent_directly(server, agent, "tt-fake-tui");
    server
        .tmux(&["set-option", "-p", "-t", agent, "@tt-surface", "wide"])
        .assert_success("record the agent pane's surface");
    make_ragged(server, agent);
    fixture
}

/// Rebalance `fixture` with the floor registry in json; assert exit 0, a retiled
/// window, no registry warning, and the `below_floor` verdict.
#[cfg(feature = "test-fixtures")]
fn assert_rebalance_verdict(server: &IsolatedTmuxServer, fixture: &TiledFixture, below: bool) {
    let config = rebalance_floor_config();
    let ctx = format!("rebalance --format json (expected below_floor {below})");
    let out = server.cli_env(
        &["rebalance", "--target", &fixture.window, "--format", "json"],
        config.xdg(),
    );
    let payload = json_payload(&out, &ctx);
    assert!(
        !out.stderr.contains("warning"),
        "{ctx}: the fixture registry must load cleanly: {:?}",
        out.stderr
    );
    assert_retiled(server, &fixture.window, &ctx);
    assert_eq!(
        json_below_floor(&payload, &ctx),
        below,
        "{ctx}: {}",
        out.stdout
    );
}

/// Acceptance: a marked, owned window holding a `tt-fake-tui` agent pane whose surface
/// floor its tiled pane cannot meet is rebalanced with exit 0 and `below_floor: true`.
#[cfg(feature = "test-fixtures")]
#[test]
fn rebalance_reports_below_floor_when_the_tiled_agent_pane_cannot_meet_its_surface_floor() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let fixture = ragged_fake_tui_window(&server, 3);

    assert_rebalance_verdict(&server, &fixture, true);
    let (_, cols, _) = tmux_landing(&server, &fixture.panes[0]);
    assert!(
        cols < 140,
        "four tiled panes must be narrower than 140: {cols}"
    );
}

/// Acceptance: a roomy marked, owned window holding a `tt-fake-tui` agent pane whose
/// surface floor its tiled pane meets is rebalanced with exit 0 and
/// `below_floor: false`.
#[cfg(feature = "test-fixtures")]
#[test]
fn rebalance_reports_not_below_floor_when_the_tiled_agent_pane_meets_its_surface_floor() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let fixture = ragged_fake_tui_window(&server, 1);
    let (_, ragged_cols, _) = tmux_landing(&server, &fixture.panes[0]);
    assert!(
        ragged_cols < 140,
        "the ragged window must start below the floor: {ragged_cols}"
    );

    assert_rebalance_verdict(&server, &fixture, false);
}

// ---------------------------------------------------------------------------
// ISSUE-261107-0921-02 — the `self` and `notify` verbs, exit 3 for an optional verb
// or option a host lacks, and the `host`, `host_state` and `submit` JSON fields, on
// tmux. A test-only capability override (`--features test-fixtures`) sets tmux
// capabilities false for one invocation.
// ---------------------------------------------------------------------------

/// The test-only environment variable that sets the named tmux capabilities false.
#[cfg(feature = "test-fixtures")]
const CAPABILITIES_OFF: &str = "TMUX_TOOLS_TEST_CAPABILITIES_OFF";

/// Run the CLI inside tmux with `env` added to its environment.
fn cli_with_env(server: &IsolatedTmuxServer, args: &[&str], env: &[(&str, &str)]) -> CmdOutput {
    server.run_cli(
        args,
        CliOptions {
            env,
            ..CliOptions::default()
        },
    )
}

/// Acceptance: `self --format json` in a pane `launch --name` created reports it driven,
/// with its name and a null agent, as one exact JSON object.
#[test]
fn self_in_a_launched_pane_reports_it_driven_with_its_name() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let launched = server.cli(&launch_args("selfie", &[]));
    let pane = launched_pane_id(&launched, "launch --name selfie");

    let out = server.cli_from_pane(&["self", "--format", "json"], &pane, None);

    out.assert_success("self --format json in a launched pane");
    assert_eq!(
        out.stdout.trim(),
        r#"{"host":"tmux","driven":true,"name":"selfie","agent":null,"team":null,"role":null,"parent":null}"#
    );
}

/// Acceptance: `self --format json` in a pane `spawn-agent` created reports its agent.
#[cfg(feature = "test-fixtures")]
#[test]
fn self_in_a_spawned_agent_pane_reports_its_name_and_agent() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let config = fake_tui_agent_config();
    let spawned = server.cli_env(
        &[
            "spawn-agent",
            "tt-fake-tui",
            "--bare",
            "--name",
            "self-agent",
            "--format",
            "json",
        ],
        config.xdg(),
    );
    let pane = launched_pane_id(&spawned, "spawn-agent --name self-agent");

    let out = server.cli_from_pane(&["self", "--format", "json"], &pane, None);

    out.assert_success("self --format json in a spawned pane");
    assert_eq!(
        out.stdout.trim(),
        r#"{"host":"tmux","driven":true,"name":"self-agent","agent":"tt-fake-tui","team":null,"role":null,"parent":null}"#
    );
}

/// Acceptance: in an unregistered pane `self` reports `driven: false` and `name: null`.
#[test]
fn self_in_an_unregistered_pane_reports_it_not_driven() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();

    let out = server.cli(&["self", "--format", "json"]);

    out.assert_success("self --format json in the unregistered harness pane");
    assert_eq!(
        out.stdout.trim(),
        r#"{"host":"tmux","driven":false,"name":null,"agent":null,"team":null,"role":null,"parent":null}"#
    );
}

/// Acceptance: without `$TMUX`, `self` reports `host: "tmux", driven: false`.
#[test]
fn self_outside_tmux_reports_host_tmux_not_driven() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_outside();

    let out = server.cli(&["self", "--format", "json"]);

    out.assert_success("self --format json outside tmux");
    assert_eq!(
        out.stdout.trim(),
        r#"{"host":"tmux","driven":false,"name":null,"agent":null,"team":null,"role":null,"parent":null}"#
    );
}

/// The session of the notify cases' pane, which an [`AttachedClient`] shows.
const NOTIFY_SESSION: &str = "notify-client";

/// The name registered on the notify cases' pane.
const NOTIFY_NAME: &str = "notify-pane";

/// The bytes tmux writes to the client tty for `notify --title T --body B`.
const NOTIFY_T_B: &[u8] = b"\x1b]777;notify;T;B\x07";

/// The prefix of every OSC 777 notify sequence.
const NOTIFY_PREFIX: &[u8] = b"]777;notify;";

/// Per-process counter for client output files and sentinels.
static NEXT_CLIENT: AtomicUsize = AtomicUsize::new(0);

/// A tmux client attached to one session of an [`IsolatedTmuxServer`] through a pty
/// that `script` records: every byte tmux writes to the client's tty lands in a file in
/// the server's `TMUX_TMPDIR`. Dropping it ends the client.
struct AttachedClient {
    child: std::process::Child,
    output: std::path::PathBuf,
}

impl AttachedClient {
    /// Attach a client to `session` and wait until tmux lists it.
    fn attach(server: &IsolatedTmuxServer, session: &str) -> Self {
        let n = NEXT_CLIENT.fetch_add(1, Ordering::SeqCst);
        let output = server.tmpdir().join(format!("client-{n}.bin"));
        let target = format!("={session}");
        let mut command = Command::new("script");
        #[cfg(target_os = "macos")]
        command
            .arg("-q")
            .arg("-F")
            .arg(&output)
            .arg(real_tmux_path())
            .args(["-L", server.label(), "attach-session", "-t", &target]);
        #[cfg(not(target_os = "macos"))]
        command
            .args(["-q", "-f", "-c"])
            .arg(format!(
                "'{}' -L '{}' attach-session -t '{target}'",
                real_tmux_path(),
                server.label()
            ))
            .arg(&output);
        let child = command
            .env("TERM", "xterm-256color")
            .env("TMUX_TMPDIR", server.tmpdir())
            .env_remove("TMUX")
            .env_remove("TMUX_PANE")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn script for an attached client");
        let client = Self { child, output };
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let clients = server.tmux(&["list-clients", "-t", &target, "-F", "#{client_tty}"]);
            if clients.status == 0 && !clients.stdout.trim().is_empty() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "a client must attach to {session}: {clients:?}"
            );
            thread::sleep(Duration::from_millis(50));
        }
        client
    }

    /// Every byte written to the client's tty so far.
    fn bytes(&self) -> Vec<u8> {
        std::fs::read(&self.output).unwrap_or_default()
    }

    /// Wait until the client's tty bytes contain `needle`; returns them.
    fn wait_for(&self, needle: &[u8], ctx: &str) -> Vec<u8> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let bytes = self.bytes();
            if contains(&bytes, needle) {
                return bytes;
            }
            assert!(
                Instant::now() < deadline,
                "{ctx}: the client's tty never received {:?}; it holds {:?}",
                String::from_utf8_lossy(needle),
                String::from_utf8_lossy(&bytes)
            );
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// Write a plain-text sentinel to the tty of `pane` and wait until the client shows
    /// it; returns the client's tty bytes. Bytes written to the pane's tty earlier have
    /// been processed by tmux once the sentinel arrives.
    fn after_sentinel(&self, server: &IsolatedTmuxServer, pane: &str) -> Vec<u8> {
        let sentinel = format!("TT-SENTINEL-{}", NEXT_CLIENT.fetch_add(1, Ordering::SeqCst));
        write_to_pane_tty(server, pane, format!("\r\n{sentinel}\r\n").as_bytes());
        self.wait_for(sentinel.as_bytes(), "sentinel")
    }
}

impl Drop for AttachedClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Whether `haystack` contains `needle`.
fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

/// Write `bytes` to the tty of `pane`, as an application running in it would.
fn write_to_pane_tty(server: &IsolatedTmuxServer, pane: &str, bytes: &[u8]) {
    use std::io::Write;
    let tty = tmux_format(server, pane, "#{pane_tty}");
    std::fs::OpenOptions::new()
        .write(true)
        .open(&tty)
        .and_then(|mut file| file.write_all(bytes))
        .unwrap_or_else(|e| panic!("write to the tty {tty} of {pane}: {e}"));
}

/// A detached session [`NOTIFY_SESSION`] whose one pane is registered as
/// [`NOTIFY_NAME`] and has `allow-passthrough` set to `passthrough`; returns the pane.
fn notify_pane(server: &IsolatedTmuxServer, passthrough: &str) -> String {
    let created = server.tmux(&[
        "new-session",
        "-d",
        "-s",
        NOTIFY_SESSION,
        "-x",
        "80",
        "-y",
        "24",
        "-P",
        "-F",
        "#{pane_id}",
        "sleep",
        "600",
    ]);
    created.assert_success("create the notify session");
    let pane = created.stdout.trim().to_owned();
    server
        .tmux(&[
            "set-option",
            "-p",
            "-t",
            &pane,
            "allow-passthrough",
            passthrough,
        ])
        .assert_success("set allow-passthrough");
    server
        .tmux(&["set-option", "-p", "-t", &pane, "@tt-name", NOTIFY_NAME])
        .assert_success("register the notify pane");
    pane
}

/// `notify --title T --body B --target <NOTIFY_NAME>`.
fn notify_t_b(server: &IsolatedTmuxServer, env: &[(&str, &str)]) -> CmdOutput {
    cli_with_env(
        server,
        &[
            "notify",
            "--title",
            "T",
            "--body",
            "B",
            "--target",
            NOTIFY_NAME,
        ],
        env,
    )
}

/// Acceptance: with `allow-passthrough on` and the pane in the current window of an
/// attached client, `notify` puts exactly `ESC ]777;notify;T;B BEL` on the client's
/// tty — no other BEL — and exits 0.
#[test]
fn notify_with_passthrough_on_reaches_the_attached_client() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let pane = notify_pane(&server, "on");
    let client = AttachedClient::attach(&server, NOTIFY_SESSION);

    let out = notify_t_b(&server, &[]);

    out.assert_success("notify with allow-passthrough on");
    assert_eq!(
        out.stderr, "",
        "a delivered notify prints nothing on stderr"
    );
    client.wait_for(NOTIFY_T_B, "notify with allow-passthrough on");
    let bytes = client.after_sentinel(&server, &pane);
    assert_eq!(
        bytes.iter().filter(|byte| **byte == 0x07).count(),
        1,
        "the only BEL on the client's tty must end the notify sequence: {:?}",
        String::from_utf8_lossy(&bytes)
    );
}

/// Acceptance: with `allow-passthrough off`, the sequence goes to the pane's tty and
/// tmux does not pass it to the client's tty.
#[test]
fn notify_with_passthrough_off_leaves_the_client_tty_without_the_sequence() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let pane = notify_pane(&server, "off");
    let client = AttachedClient::attach(&server, NOTIFY_SESSION);

    let out = notify_t_b(&server, &[]);

    out.assert_success("notify with allow-passthrough off");
    let bytes = client.after_sentinel(&server, &pane);
    assert!(
        !contains(&bytes, NOTIFY_PREFIX),
        "allow-passthrough off must keep the sequence off the client's tty: {:?}",
        String::from_utf8_lossy(&bytes)
    );
}

/// Acceptance: a pane whose session has no attached client is not delivered to.
#[test]
fn notify_without_an_attached_client_is_not_delivered() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    notify_pane(&server, "on");

    let out = notify_t_b(&server, &[]);

    out.assert_success("notify without an attached client");
    assert_eq!(out.stderr.trim_end(), "notify: not delivered on tmux");
}

/// Acceptance: with the override setting `notify` false, nothing reaches the client and
/// the verb reports it not delivered, with exit 0.
#[cfg(feature = "test-fixtures")]
#[test]
fn notify_without_the_notify_capability_is_not_delivered() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let pane = notify_pane(&server, "on");
    let client = AttachedClient::attach(&server, NOTIFY_SESSION);

    let out = notify_t_b(&server, &[(CAPABILITIES_OFF, "notify")]);

    out.assert_success("notify with the notify capability off");
    assert_eq!(out.stderr.trim_end(), "notify: not delivered on tmux");
    let bytes = client.after_sentinel(&server, &pane);
    assert!(
        !contains(&bytes, NOTIFY_PREFIX),
        "a host without notify must write no notify sequence: {:?}",
        String::from_utf8_lossy(&bytes)
    );
}

/// Acceptance: without `--target` and with `TMUX_PANE` unset, `notify` exits 1 and
/// names `TMUX_PANE`.
#[test]
fn notify_without_target_or_tmux_pane_exits_1_naming_tmux_pane() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();

    let out = server.cli_without_pane(
        &["notify", "--title", "T", "--body", "B"],
        HARNESS_SESSION,
        Duration::from_secs(30),
    );

    assert_eq!(out.status, 1, "stderr: {}", out.stderr);
    assert!(
        out.stderr.contains("TMUX_PANE"),
        "the error must name TMUX_PANE: {}",
        out.stderr
    );
}

/// Acceptance: without `--target`, `notify` run in a pane (`TMUX_PANE`) delivers for it.
#[test]
fn notify_without_target_delivers_for_the_calling_pane() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let pane = notify_pane(&server, "on");
    let client = AttachedClient::attach(&server, NOTIFY_SESSION);

    let out = server.cli_from_pane(&["notify", "--title", "T", "--body", "B"], &pane, None);

    out.assert_success("notify from the calling pane");
    client.wait_for(NOTIFY_T_B, "notify from the calling pane");
}

/// Acceptance: `;` in the title becomes `,`, and control bytes leave the body.
#[test]
fn notify_sanitises_the_title_and_body() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    notify_pane(&server, "on");
    let client = AttachedClient::attach(&server, NOTIFY_SESSION);

    let out = server.cli(&[
        "notify",
        "--title",
        "a;b",
        "--body",
        "x\x1by\x07z\x7f\x01w",
        "--target",
        NOTIFY_NAME,
    ]);

    out.assert_success("notify with a control-laden body");
    client.wait_for(b"\x1b]777;notify;a,b;xyzw\x07", "sanitised notify");
}

/// Assert `out` is the exit 3 refusal `unsupported: <feature> on tmux`.
#[cfg(feature = "test-fixtures")]
fn assert_unsupported(out: &CmdOutput, feature: &str, ctx: &str) {
    assert_eq!(
        out.status, 3,
        "{ctx}: expected exit 3\n--- stdout ---\n{}\n--- stderr ---\n{}",
        out.stdout, out.stderr
    );
    assert_eq!(
        out.stderr.trim_end(),
        format!("unsupported: {feature} on tmux"),
        "{ctx}: stderr"
    );
}

/// Acceptance: with the override setting `rebalance` false, `rebalance` exits 3 naming
/// itself and leaves the window's layout unchanged.
#[cfg(feature = "test-fixtures")]
#[test]
fn rebalance_without_the_rebalance_capability_exits_3_and_leaves_the_window() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let fixture = ragged_owned_marked(&server);
    let before = window_rects(&server, &fixture.window);

    let out = cli_with_env(
        &server,
        &["rebalance", "--target", &fixture.window, "--format", "json"],
        &[(CAPABILITIES_OFF, "rebalance")],
    );

    assert_unsupported(&out, "rebalance", "rebalance without rebalance");
    assert_eq!(
        window_rects(&server, &fixture.window),
        before,
        "an unsupported rebalance must leave the window's layout unchanged"
    );
}

/// Run `args` with the capability override `off` and assert exit 3 naming `feature`,
/// with no pane created.
#[cfg(feature = "test-fixtures")]
fn assert_unsupported_placement(
    server: &IsolatedTmuxServer,
    args: &[&str],
    xdg: Option<&std::path::Path>,
    off: &str,
    feature: &str,
) {
    let before = all_pane_ids(server);
    let out = server.run_cli(
        args,
        CliOptions {
            xdg,
            env: &[(CAPABILITIES_OFF, off)],
            ..CliOptions::default()
        },
    );
    let ctx = format!("{args:?} without {off}");
    assert_unsupported(&out, feature, &ctx);
    assert_eq!(
        all_pane_ids(server),
        before,
        "{ctx}: no pane may be created"
    );
}

/// Acceptance: `launch --split tile` without `tile` and `launch --size` without `size`
/// exit 3 and create no pane.
#[cfg(feature = "test-fixtures")]
#[test]
fn launch_split_tile_and_size_without_their_capabilities_exit_3_without_a_pane() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();

    assert_unsupported_placement(
        &server,
        &["launch", "--cmd", "sleep 600", "--split", "tile"],
        None,
        "tile",
        "--split tile",
    );
    assert_unsupported_placement(
        &server,
        &["launch", "--cmd", "sleep 600", "--size", "30"],
        None,
        "size",
        "--size",
    );
}

/// Acceptance: `spawn-agent --split tile` without `tile` and `spawn-agent --size`
/// without `size` exit 3 and create no pane.
#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_split_tile_and_size_without_their_capabilities_exit_3_without_a_pane() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let config = fake_tui_agent_config();

    assert_unsupported_placement(
        &server,
        &["spawn-agent", "tt-fake-tui", "--bare", "--split", "tile"],
        Some(config.xdg()),
        "tile",
        "--split tile",
    );
    assert_unsupported_placement(
        &server,
        &["spawn-agent", "tt-fake-tui", "--bare", "--size", "30"],
        Some(config.xdg()),
        "size",
        "--size",
    );
}

/// A new window whose one pane is registered from the harness cwd, without
/// `@tt-tiled`; returns `(pane, window)`.
#[cfg(feature = "test-fixtures")]
fn owned_untiled_window(server: &IsolatedTmuxServer, name: &str) -> (String, String) {
    let pane = new_window_pane(server);
    register_name_and_cwd(server, &pane, name, &harness_cwd());
    let window = window_of(server, &pane);
    assert!(
        !tiled_marker_present(server, &window),
        "fixture: no @tt-tiled"
    );
    (pane, window)
}

/// A flagless `launch` run in `pane` with `env`.
#[cfg(feature = "test-fixtures")]
fn flagless_launch_from(
    server: &IsolatedTmuxServer,
    pane: &str,
    env: &[(&str, &str)],
) -> CmdOutput {
    server.run_cli(
        &["launch", "--cmd", "sleep 600", "--format", "json"],
        CliOptions {
            caller_pane: Some(pane),
            env,
            ..CliOptions::default()
        },
    )
}

/// Acceptance: a flagless `launch` in a window holding an owned pane retiles it and
/// sets `@tt-tiled` with `tile`; without `tile` it exits 0 silently, does not retile,
/// and sets no `@tt-tiled`.
#[cfg(feature = "test-fixtures")]
#[test]
fn flagless_launch_skips_the_automatic_tile_without_the_tile_capability() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();

    let (pane, window) = owned_untiled_window(&server, "tile-on");
    let out = flagless_launch_from(&server, &pane, &[]);
    out.assert_success("flagless launch with tile");
    assert!(
        tiled_marker_present(&server, &window),
        "with tile the launch must set @tt-tiled"
    );
    assert_retiled(&server, &window, "flagless launch with tile");

    let (pane, window) = owned_untiled_window(&server, "tile-off");
    let out = flagless_launch_from(&server, &pane, &[(CAPABILITIES_OFF, "tile")]);
    out.assert_success("flagless launch without tile");
    assert_eq!(out.stderr, "", "skipping the tile prints nothing on stderr");
    assert_eq!(
        window_rects(&server, &window).len(),
        2,
        "the pane must land"
    );
    assert!(
        !tiled_marker_present(&server, &window),
        "without tile the window must keep no @tt-tiled"
    );
    assert_not_retiled(&server, &window, "flagless launch without tile");
}

/// Acceptance (P2.1, P2.2): without `tile`, `kill` in a marked, owned window closes the
/// pane without retiling and leaves the Layout intent record as it was.
#[cfg(feature = "test-fixtures")]
#[test]
fn kill_without_the_tile_capability_closes_the_pane_without_retiling() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let fixture = tiled_fixture(&server, &owned_panes(5), true);
    let pane = &fixture.panes[0];

    let out = cli_with_env(
        &server,
        &["kill", "--target", pane],
        &[(CAPABILITIES_OFF, "tile")],
    );
    out.assert_success("kill without tile");
    assert!(
        !all_pane_ids(&server).contains(pane),
        "kill without tile must remove the pane"
    );
    assert!(
        tiled_marker_present(&server, &fixture.window),
        "kill without tile must not touch @tt-tiled"
    );
    assert_not_retiled(&server, &fixture.window, "kill without tile");
}

/// Acceptance (P2.1): without `tile`, `launch --split h` into a marked window writes no
/// Layout intent: `@tt-tiled` stays set, where with `tile` it is cleared.
#[cfg(feature = "test-fixtures")]
#[test]
fn split_launch_without_the_tile_capability_writes_no_layout_intent() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();

    for (env, kept) in [(vec![], false), (vec![(CAPABILITIES_OFF, "tile")], true)] {
        let fixture = tiled_fixture(&server, &owned_panes(2), true);
        let out = server.run_cli(
            &["launch", "--cmd", "sleep 600", "--split", "h"],
            CliOptions {
                caller_pane: Some(&fixture.panes[0]),
                env: &env,
                ..CliOptions::default()
            },
        );
        out.assert_success(&format!("launch --split h with {env:?}"));
        assert_eq!(
            window_rects(&server, &fixture.window).len(),
            3,
            "{env:?}: the pane must land in the caller's window"
        );
        assert_eq!(
            tiled_marker_present(&server, &fixture.window),
            kept,
            "{env:?}: @tt-tiled after launch --split h"
        );
    }
}

/// Assert `payload` (a JSON object) has `host: "tmux"`.
fn assert_host_tmux(payload: &serde_json::Value, ctx: &str) {
    assert_eq!(
        payload.get("host").and_then(|value| value.as_str()),
        Some("tmux"),
        "{ctx}: the JSON object must carry host \"tmux\": {payload}"
    );
}

/// Assert `payload` has a `host_state` key whose value is `null`.
fn assert_host_state_null(payload: &serde_json::Value, ctx: &str) {
    assert!(
        payload
            .get("host_state")
            .is_some_and(|value| value.is_null()),
        "{ctx}: the JSON object must carry host_state null: {payload}"
    );
}

/// Assert raw JSON `stdout` names the `host` key exactly once: parsing into
/// `serde_json::Value` keeps only the last of duplicate keys and would hide a repeat.
fn assert_single_host_key(stdout: &str, ctx: &str) {
    assert_eq!(
        stdout.matches("\"host\":").count(),
        1,
        "{ctx}: the JSON object must carry exactly one host key: {stdout}"
    );
}

/// The parsed JSON object of a successful `args` run, with exactly one `host` key.
fn json_of(server: &IsolatedTmuxServer, args: &[&str], ctx: &str) -> serde_json::Value {
    let out = server.cli(args);
    let payload = json_payload(&out, ctx);
    assert!(
        payload.is_object(),
        "{ctx}: expected a JSON object: {payload}"
    );
    assert_single_host_key(&out.stdout, ctx);
    payload
}

/// Acceptance: every object result of a verb with `--format json` carries
/// `host: "tmux"`; `status`, `wait-idle` and `prompt` carry `host_state: null`, and
/// `prompt` carries `submit: "assumed"`.
#[test]
fn every_json_object_result_carries_host_and_the_waiting_verbs_host_state() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let name = "json-host";

    let launched = json_of(
        &server,
        &[
            "launch",
            "--cmd",
            "bash --norc --noprofile",
            "--name",
            name,
            "--bare",
            "--format",
            "json",
        ],
        "launch",
    );
    assert_host_tmux(&launched, "launch");
    wait_for_pane_ready(&server, name, Duration::from_secs(5));

    for (verb, args) in [
        ("send", vec!["send", "--target", name, "true", "--enter"]),
        ("capture", vec!["capture", "--target", name]),
        ("capture --all", vec!["capture", "--target", name, "--all"]),
        (
            "execute",
            vec!["execute", "--target", name, "true", "--timeout", "10"],
        ),
        (
            "execute --no-wait",
            vec!["execute", "--target", name, "true", "--no-wait"],
        ),
        ("escape", vec!["escape", "--target", name]),
        ("send-enter", vec!["send-enter", "--target", name]),
        ("interrupt", vec!["interrupt", "--target", name]),
        ("self", vec!["self"]),
    ] {
        let mut args = args;
        args.extend(["--format", "json"]);
        assert_host_tmux(&json_of(&server, &args, verb), verb);
    }

    let status = json_of(
        &server,
        &["status", "--target", name, "--format", "json"],
        "status",
    );
    assert_host_tmux(&status, "status");
    assert_host_state_null(&status, "status");
    // PRD-261212-0226-01 P4.3: tmux reports no Resume command.
    assert!(
        status
            .get("resume_command")
            .is_some_and(|value| value.is_null()),
        "status resume_command must be null: {status}"
    );

    let waited = json_of(
        &server,
        &[
            "wait-idle",
            "--target",
            name,
            "--idle-seconds",
            "0.5",
            "--timeout",
            "15",
            "--format",
            "json",
        ],
        "wait-idle",
    );
    assert_host_tmux(&waited, "wait-idle");
    assert_host_state_null(&waited, "wait-idle");

    let prompted = json_of(
        &server,
        &[
            "prompt",
            "--target",
            name,
            "echo prompted",
            "--idle-seconds",
            "0.5",
            "--timeout",
            "15",
            "--format",
            "json",
        ],
        "prompt",
    );
    assert_host_tmux(&prompted, "prompt");
    assert_host_state_null(&prompted, "prompt");
    assert_eq!(
        prompted.get("submit").and_then(|value| value.as_str()),
        Some("assumed"),
        "prompt without submit_confirmation must report submit \"assumed\": {prompted}"
    );

    // `rebalance` needs a marked window holding an owned pane.
    let fixture = tiled_fixture(&server, &owned_panes(2), true);
    let rebalanced = json_of(
        &server,
        &["rebalance", "--target", &fixture.window, "--format", "json"],
        "rebalance",
    );
    assert_host_tmux(&rebalanced, "rebalance");

    let killed = json_of(
        &server,
        &["kill", "--target", name, "--format", "json"],
        "kill",
    );
    assert_host_tmux(&killed, "kill");
}

/// Acceptance: `status --format json` outside tmux without `--target` carries `host`
/// and a null `host_state`.
#[test]
fn status_json_outside_tmux_carries_host_and_a_null_host_state() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_outside();

    let status = json_of(
        &server,
        &["status", "--format", "json"],
        "status outside tmux",
    );

    assert_host_tmux(&status, "status outside tmux");
    assert_host_state_null(&status, "status outside tmux");
}

/// Acceptance: `spawn-agent --format json` carries `host`.
#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_json_carries_host() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let config = fake_tui_agent_config();

    let out = server.cli_env(
        &["spawn-agent", "tt-fake-tui", "--bare", "--format", "json"],
        config.xdg(),
    );

    assert_host_tmux(&json_payload(&out, "spawn-agent"), "spawn-agent");
}

/// Acceptance: `list --format json` is a top-level array whose every row carries
/// `host: "tmux"` and `host_state: null`; with no rows it prints `[]`.
#[test]
fn list_json_rows_carry_host_and_host_state_and_an_empty_list_is_an_empty_array() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();

    let empty = server.cli(&["list", "--session", "no-such-session", "--format", "json"]);
    empty.assert_success("list of a session without panes");
    assert_eq!(empty.stdout.trim(), "[]");

    server
        .cli(&launch_args("listed-a", &[]))
        .assert_success("launch listed-a");
    server
        .cli(&launch_args("listed-b", &[]))
        .assert_success("launch listed-b");
    let listed = server.cli(&["list", "--all", "--format", "json"]);
    let rows = json_payload(&listed, "list --all");
    let rows = rows
        .as_array()
        .expect("list JSON must be a top-level array");
    assert!(rows.len() >= 3, "list --all must show every pane: {rows:?}");
    for row in rows {
        assert_host_tmux(row, "list row");
        assert_host_state_null(row, "list row");
    }
}

// --- The contract suite's live Orca run (P10.2), opt-in -------------------------------

#[cfg(feature = "test-fixtures")]
#[path = "contract/orca.rs"]
mod orca_contract;

// --- The Herdr backend (PRD-261109-2223-01 P8): fake `hc`, and the opt-in private core

#[path = "contract/herdr.rs"]
mod herdr_contract;

// --- The Rex backend (PRD-261112-2108-01 P8): fake `rex`, and the opt-in private server

#[path = "contract/rex.rs"]
mod rex_contract;

// --- P3 host selection and the P4.1 name check, on tmux (ISSUE-261107-0921-03) -------

/// Acceptance: on tmux, `launch --name <v>` and `spawn-agent <agent> --name <v>` with
/// an invalid name exit 1 with stderr exactly `invalid name: <v>`, and create no pane;
/// `--name A.b_c-9` is accepted.
#[cfg(feature = "test-fixtures")]
#[test]
fn an_invalid_name_fails_both_spawning_verbs_on_tmux_without_a_pane() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let config = fake_tui_agent_config();
    let before = all_pane_ids(&server);

    for name in ["a/b", "..", ".", "a b", ""] {
        let launched = server.cli(&["launch", "--name", name, "--cmd", "sleep 30"]);
        assert_eq!(launched.status, 1, "launch --name {name:?}: {launched:?}");
        assert_eq!(
            launched.stderr,
            format!("invalid name: {name}\n"),
            "launch --name {name:?}"
        );

        let spawned = server.cli_env(
            &["spawn-agent", "tt-fake-tui", "--bare", "--name", name],
            config.xdg(),
        );
        assert_eq!(
            spawned.status, 1,
            "spawn-agent --name {name:?}: {spawned:?}"
        );
        assert_eq!(
            spawned.stderr,
            format!("invalid name: {name}\n"),
            "spawn-agent --name {name:?}"
        );
    }
    assert_eq!(
        all_pane_ids(&server),
        before,
        "an invalid name must create no pane"
    );

    server
        .cli(&["launch", "--name", "A.b_c-9", "--cmd", "sleep 30"])
        .assert_success("launch --name A.b_c-9");
    assert!(pane_id_by_name(&server, "A.b_c-9").is_some());
}

/// Acceptance: `TMUX_TOOLS_HOST=foo` fails any verb with exit 1, and stderr names both
/// valid hosts.
#[test]
fn an_unknown_tmux_tools_host_fails_every_verb_naming_tmux_and_orca() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    for args in [
        vec!["list"],
        vec!["self", "--format", "json"],
        vec!["status"],
        vec!["launch", "--cmd", "true"],
    ] {
        let out = server.run_cli(
            &args,
            CliOptions {
                env: &[("TMUX_TOOLS_HOST", "foo")],
                ..CliOptions::default()
            },
        );
        assert_eq!(out.status, 1, "{args:?} with TMUX_TOOLS_HOST=foo: {out:?}");
        assert!(
            out.stderr.contains("tmux") && out.stderr.contains("orca"),
            "{args:?}: stderr must name tmux and orca: {}",
            out.stderr
        );
    }
}

/// Acceptance: `$TMUX` wins over `ORCA_TERMINAL_HANDLE`, and `TMUX_TOOLS_HOST=tmux`
/// wins over `ORCA_TERMINAL_HANDLE` alone.
#[test]
fn tmux_is_selected_over_orca_by_tmux_and_by_the_override() {
    let _serial = serial_guard();
    let inside = IsolatedTmuxServer::start_inside();
    let both = inside.run_cli(
        &["self", "--format", "json"],
        CliOptions {
            env: &[("ORCA_TERMINAL_HANDLE", "term_decoy")],
            ..CliOptions::default()
        },
    );
    both.assert_success("self with $TMUX and ORCA_TERMINAL_HANDLE");
    assert_eq!(json_payload(&both, "self")["host"], "tmux");

    let outside = IsolatedTmuxServer::start_outside();
    let overridden = outside.run_cli(
        &["self", "--format", "json"],
        CliOptions {
            env: &[
                ("TMUX_TOOLS_HOST", "tmux"),
                ("ORCA_TERMINAL_HANDLE", "term_decoy"),
            ],
            ..CliOptions::default()
        },
    );
    overridden.assert_success("self with TMUX_TOOLS_HOST=tmux and ORCA_TERMINAL_HANDLE");
    assert_eq!(json_payload(&overridden, "self")["host"], "tmux");
}

/// Acceptance: with only `ORCA_TERMINAL_HANDLE` set and no reachable Orca runtime (no
/// `orca` on `PATH`), `list` exits 1 naming `orca` and the selection source, and no
/// tmux pane or session is created.
#[test]
fn an_unreachable_orca_fails_list_naming_the_selection_source_without_falling_back() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_outside();
    let sessions = || {
        server
            .tmux(&["list-sessions", "-F", "#{session_id}"])
            .stdout
    };
    let before_sessions = sessions();
    let before_panes = all_pane_ids(&server);
    let state = tempfile_dir("orca-unreachable");

    let out = server.run_cli(
        &["list"],
        CliOptions {
            env: &[
                ("ORCA_TERMINAL_HANDLE", "term_decoy"),
                ("XDG_STATE_HOME", state.to_str().unwrap()),
            ],
            ..CliOptions::default()
        },
    );

    assert_eq!(out.status, 1, "list with an unreachable Orca: {out:?}");
    assert!(
        out.stderr.contains("orca") && out.stderr.contains("ORCA_TERMINAL_HANDLE"),
        "stderr must name orca and ORCA_TERMINAL_HANDLE: {}",
        out.stderr
    );
    assert_eq!(
        sessions(),
        before_sessions,
        "no tmux session may be created"
    );
    assert_eq!(
        all_pane_ids(&server),
        before_panes,
        "no tmux pane may be created"
    );
    let _ = std::fs::remove_dir_all(&state);
}

/// A fresh empty directory under the harness temp base.
fn tempfile_dir(label: &str) -> std::path::PathBuf {
    let dir = harness_tmp_base().join(format!(
        "tt-{label}-{}-{}",
        std::process::id(),
        NEXT_SERVER.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

// The acceptance that every child of the default suite runs without the host-selection
// variables and a real `orca` is `test_child_env::child_processes_see_no_host_selection_variables_and_no_orca`,
// which runs in every test executable that includes that module.

// --- Orca regressions against a fake `orca` CLI (default run, no real Orca) ---------

/// A stand-in `orca` CLI first on the CLI's `PATH`, its pane state, and the run's
/// registry. No real Orca runtime is reached.
struct FakeOrca {
    dir: std::path::PathBuf,
}

const FAKE_ORCA: &str = include_str!("contract/fake_orca.py");
const FAKE_RUNTIME: &str = "fake-runtime";

impl FakeOrca {
    fn start(label: &str) -> FakeOrca {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile_dir(label);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::create_dir_all(dir.join("state")).unwrap();
        std::fs::create_dir_all(dir.join("config")).unwrap();
        std::fs::create_dir_all(dir.join("work")).unwrap();
        let orca = dir.join("bin/orca");
        std::fs::write(&orca, FAKE_ORCA).unwrap();
        std::fs::set_permissions(&orca, std::fs::Permissions::from_mode(0o755)).unwrap();
        FakeOrca { dir }
    }

    fn registry(&self) -> std::path::PathBuf {
        self.dir.join("state/tmux-tools/orca").join(FAKE_RUNTIME)
    }

    fn record(&self, name: &str) -> Option<serde_json::Value> {
        let bytes = std::fs::read(self.registry().join(format!("{name}.json"))).ok()?;
        Some(serde_json::from_slice(&bytes).unwrap())
    }

    fn log(&self) -> Vec<Vec<String>> {
        std::fs::read_to_string(self.dir.join("log.jsonl"))
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn open_handles(&self) -> Vec<String> {
        let state: serde_json::Value = std::fs::read(self.dir.join("state.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or(serde_json::json!({"terminals": []}));
        state["terminals"]
            .as_array()
            .unwrap()
            .iter()
            .map(|terminal| terminal["handle"].as_str().unwrap().to_owned())
            .collect()
    }

    /// Run the CLI on Orca (selected by `ORCA_TERMINAL_HANDLE`) with `env` added.
    fn cli(&self, args: &[&str], env: &[(&str, &str)]) -> CmdOutput {
        let _ = sanitize_child_environment;
        let path = format!(
            "{}:{}",
            self.dir.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut command = Command::new(BIN);
        command
            .args(args)
            .current_dir(self.dir.join("work"))
            .env_remove("TMUX")
            .env_remove("TMUX_PANE")
            .env("PATH", path)
            .env("ORCA_TERMINAL_HANDLE", "term_caller")
            .env("ORCA_WORKTREE_ID", "fake-worktree")
            .env("XDG_STATE_HOME", self.dir.join("state"))
            .env("XDG_CONFIG_HOME", self.dir.join("config"))
            .env("FAKE_ORCA_STATE", self.dir.join("state.json"))
            .env("FAKE_ORCA_LOG", self.dir.join("log.jsonl"));
        for (key, value) in env {
            command.env(key, value);
        }
        let child = command
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn tmux-tools");
        wait_for_child(
            child,
            &format!("tmux-tools {args:?}"),
            Duration::from_secs(30),
        )
    }
}

impl Drop for FakeOrca {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(self.registry(), std::fs::Permissions::from_mode(0o755));
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Launch an anchor pane on the fake Orca and return its handle; a split needs one.
fn orca_split_anchor(fake: &FakeOrca) -> String {
    fake.cli(&["launch", "--name", "c-anchor", "--cmd", "sleep 30"], &[])
        .assert_success("launch the split anchor");
    fake.record("c-anchor").expect("the anchor's record")["handle"]
        .as_str()
        .expect("the anchor's handle")
        .to_owned()
}

/// The `--retry-split` value of every `terminal split` call the CLI made.
fn orca_retry_split_ids(fake: &FakeOrca) -> Vec<String> {
    fake.log()
        .into_iter()
        .filter(|call| call.starts_with(&["terminal".to_owned(), "split".to_owned()]))
        .filter_map(|call| {
            let at = call.iter().position(|arg| arg == "--retry-split")?;
            call.get(at + 1).cloned()
        })
        .collect()
}

/// P4.4: Orca's split-outcome error (`runtime_error` with `splitId` and
/// `splitMayStillComplete: true`) is recovered with `--retry-split <splitId>`; the
/// pane it returns is the spawned pane, and the split is never repeated.
#[test]
fn an_orca_split_that_may_still_complete_is_recovered_with_its_split_id() {
    let fake = FakeOrca::start("orca-split-pending");
    let anchor = orca_split_anchor(&fake);
    let out = fake.cli(
        &[
            "launch", "--name", "c-split", "--cmd", "sleep 30", "--split", "h", "--target", &anchor,
        ],
        &[("FAKE_ORCA_SPLIT_PENDING", "1")],
    );
    out.assert_success("launch --split h through a split that may still complete");
    assert_eq!(
        orca_retry_split_ids(&fake),
        vec!["split-pending".to_owned()],
        "one retry, with the splitId from the error: {:?}",
        fake.log()
    );
    let handles = fake.open_handles();
    assert_eq!(
        handles.len(),
        2,
        "the anchor and one split pane: {handles:?}"
    );
    let record = fake.record("c-split").expect("the record of c-split");
    assert_eq!(
        record["handle"],
        handles[1].as_str(),
        "the record holds the recovered pane's handle: {record}"
    );
}

/// P4.4: when the `--retry-split` answer still says the split may complete, the
/// outcome is unknown and the name stays reserved, so a pane that opens later is
/// never orphaned under a reused name.
#[test]
fn an_orca_split_still_pending_after_the_retry_keeps_the_reservation() {
    let fake = FakeOrca::start("orca-split-late");
    let anchor = orca_split_anchor(&fake);
    let out = fake.cli(
        &[
            "launch", "--name", "c-split", "--cmd", "sleep 30", "--split", "h", "--target", &anchor,
        ],
        &[("FAKE_ORCA_SPLIT_LATE", "8")],
    );
    assert_eq!(out.status, 1, "{out:?}");
    assert!(
        out.stderr.contains("spawn outcome unknown: c-split"),
        "{}",
        out.stderr
    );
    assert_eq!(
        orca_retry_split_ids(&fake),
        vec!["split-late".to_owned()],
        "one retry, with the splitId from the error: {:?}",
        fake.log()
    );
    let reservation = fake.record("c-split").expect("the reservation stays");
    assert!(reservation["handle"].is_null(), "{reservation}");
}

/// P3.1: a present but empty `TMUX_TOOLS_HOST` is an invalid value; it never selects
/// a host.
#[test]
fn an_empty_tmux_tools_host_fails_naming_tmux_and_orca() {
    let fake = FakeOrca::start("orca-empty-host");
    for args in [vec!["list"], vec!["self", "--format", "json"]] {
        let out = fake.cli(&args, &[("TMUX_TOOLS_HOST", "")]);
        assert_eq!(out.status, 1, "{args:?} with TMUX_TOOLS_HOST=\"\": {out:?}");
        assert!(
            out.stderr.contains("tmux") && out.stderr.contains("orca"),
            "{args:?}: stderr must name tmux and orca: {}",
            out.stderr
        );
    }
    assert!(
        fake.log().is_empty(),
        "no orca call may run: {:?}",
        fake.log()
    );
}

/// P4.1, P9.12: a valid leading-dot name is spawned, listed, resolved as a Target, and
/// killed with its record.
#[test]
fn a_leading_dot_name_works_through_spawn_list_target_and_kill_on_orca() {
    let fake = FakeOrca::start("orca-dot-name");
    fake.cli(&["launch", "--name", ".hidden", "--cmd", "sleep 30"], &[])
        .assert_success("launch --name .hidden");
    let handle = fake.record(".hidden").expect("the record of .hidden")["handle"]
        .as_str()
        .expect("the record holds the handle")
        .to_owned();

    let rows = json_payload(&fake.cli(&["list", "--format", "json"], &[]), "list");
    let names: Vec<&str> = rows
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["name"].as_str())
        .collect();
    assert_eq!(names, vec![".hidden"], "list shows .hidden: {rows}");

    let status = json_payload(
        &fake.cli(&["status", "--target", ".hidden", "--format", "json"], &[]),
        "status --target .hidden",
    );
    assert_eq!(status["pane_id"], handle.as_str(), "{status}");

    fake.cli(&["kill", "--target", ".hidden"], &[])
        .assert_success("kill --target .hidden");
    assert!(fake.open_handles().is_empty(), "the pane is closed");
    assert!(fake.record(".hidden").is_none(), "the record is deleted");
}

/// P4.4–P4.5: a record whose handle a concurrent spawn writes after the pane list was
/// taken is never judged dead against that list.
#[test]
fn reconciliation_keeps_the_record_of_a_concurrently_spawned_pane() {
    let fake = FakeOrca::start("orca-race");
    let out = fake.cli(
        &["list", "--format", "json"],
        &[("FAKE_ORCA_ON_LIST_SPAWN", "c-race")],
    );
    out.assert_success("list during a concurrent spawn");
    let record = fake
        .record("c-race")
        .expect("the concurrent spawn's record must survive the reconciliation");
    let handle = record["handle"].as_str().unwrap().to_owned();
    assert_eq!(fake.open_handles(), vec![handle.clone()]);

    let rows = json_payload(&fake.cli(&["list", "--format", "json"], &[]), "list");
    assert_eq!(rows[0]["name"], "c-race", "{rows}");
    assert_eq!(rows[0]["status"], "running", "{rows}");
    assert_eq!(rows[0]["pane"], handle.as_str(), "{rows}");
}

/// P3.4: an installed Orca CLI whose runtime is unreachable fails every verb naming
/// the host and the selection source, whichever orca call comes first.
#[test]
fn an_unreachable_orca_runtime_names_the_host_and_the_selection_source() {
    let fake = FakeOrca::start("orca-runtime-down");
    for args in [
        vec!["list"],
        vec!["list", "--format", "json"],
        vec!["status", "--format", "json"],
        vec!["self", "--format", "json"],
        vec!["capture", "--target", "term_x"],
        vec!["send", "--target", "term_x", "hi"],
        vec!["kill", "--target", "term_x", "--any"],
        vec!["launch", "--name", "c-down", "--cmd", "sleep 30"],
    ] {
        let out = fake.cli(&args, &[("FAKE_ORCA_UNAVAILABLE", "1")]);
        assert_eq!(out.status, 1, "{args:?} with the runtime down: {out:?}");
        assert!(
            out.stderr.contains("orca") && out.stderr.contains("ORCA_TERMINAL_HANDLE"),
            "{args:?}: stderr must name orca and ORCA_TERMINAL_HANDLE: {}",
            out.stderr
        );
    }
}

/// P4.4: when the handle cannot be written, the reservation is released only after
/// the pane is closed; a failed close keeps it and reports the pane.
#[test]
fn a_failed_handle_write_releases_the_reservation_only_after_a_close() {
    let fake = FakeOrca::start("orca-write-fails");
    let kept = fake.cli(
        &["launch", "--name", "c-keep", "--cmd", "sleep 30"],
        &[
            ("FAKE_ORCA_LOCK_REGISTRY", "1"),
            ("FAKE_ORCA_CLOSE_FAIL", "1"),
        ],
    );
    assert_eq!(kept.status, 1, "{kept:?}");
    let handle = fake.open_handles().pop().expect("the pane stays open");
    assert!(
        kept.stderr.contains(&handle) && kept.stderr.contains("could not close"),
        "stderr names the unresolved pane and the close failure: {}",
        kept.stderr
    );
    let reservation = fake.record("c-keep").expect("the reservation stays");
    assert!(reservation["handle"].is_null(), "{reservation}");

    let closed = fake.cli(
        &["launch", "--name", "c-close", "--cmd", "sleep 30"],
        &[("FAKE_ORCA_LOCK_REGISTRY", "1")],
    );
    assert_eq!(closed.status, 1, "{closed:?}");
    assert_eq!(fake.open_handles(), vec![handle], "the new pane is closed");
    assert!(
        fake.record("c-close").is_none(),
        "its reservation is released"
    );
}

/// `list --format json` on Orca reads `worktree ps` once and needs no `terminal show`
/// for listed panes.
#[test]
fn list_json_on_orca_reads_worktree_ps_once() {
    let fake = FakeOrca::start("orca-list-ps");
    for name in ["c-one", "c-two", "c-three"] {
        fake.cli(&["launch", "--name", name, "--cmd", "sleep 30"], &[])
            .assert_success(&format!("launch {name}"));
    }
    let _ = std::fs::remove_file(fake.dir.join("log.jsonl"));
    let rows = json_payload(&fake.cli(&["list", "--format", "json"], &[]), "list");
    assert_eq!(rows.as_array().unwrap().len(), 3, "{rows}");
    let log = fake.log();
    let count = |path: &[&str]| {
        log.iter()
            .filter(|call| call.len() >= path.len() && call[..path.len()] == *path)
            .count()
    };
    assert_eq!(count(&["worktree", "ps"]), 1, "{log:?}");
    assert_eq!(count(&["terminal", "show"]), 0, "{log:?}");
}

impl FakeOrca {
    fn write_agents_toml(&self, contents: &str) {
        std::fs::create_dir_all(self.dir.join("config/tmux-tools")).unwrap();
        std::fs::write(self.dir.join("config/tmux-tools/agents.toml"), contents).unwrap();
    }

    /// The `--command` of every `terminal create` and `terminal split` call.
    fn pane_commands(&self) -> Vec<String> {
        self.log()
            .iter()
            .filter(|call| {
                call.len() >= 2
                    && call[0] == "terminal"
                    && (call[1] == "create" || call[1] == "split")
            })
            .filter_map(|call| {
                let at = call.iter().position(|arg| arg == "--command")?;
                call.get(at + 1).cloned()
            })
            .collect()
    }
}

/// PRD-261108-0447-01 P9.1: on Orca, an agent whose binary basename is `claude` starts
/// through the Launcher; `orca claude-teams` is never used (P9.3), and the Pane
/// registration, `agent`, and Surface stay as before.
#[test]
fn spawn_agent_claude_on_orca_starts_claude_through_the_launcher() {
    let fake = FakeOrca::start("orca-spawn-claude");
    fake.cli(&["spawn-agent", "claude", "--name", "lead"], &[])
        .assert_success("spawn-agent claude --name lead");

    let tmux_tools = std::fs::canonicalize(BIN).unwrap();
    let work = std::fs::canonicalize(fake.dir.join("work")).unwrap();
    assert_eq!(
        fake.pane_commands(),
        vec![format!(
            "cd -- '{}' && '{}' 'claude-teams' '--claude' 'claude' '--' '--settings' '{{\"env\":{{\"CLAUDE_CODE_NO_FLICKER\":\"0\"}}}}' '--permission-mode' 'plan'",
            work.display(),
            tmux_tools.display()
        )],
        "{:?}",
        fake.log()
    );
    assert!(
        !fake
            .log()
            .iter()
            .any(|call| call.iter().any(|arg| arg == "claude-teams")),
        "no orca claude-teams call: {:?}",
        fake.log()
    );

    let rows = json_payload(&fake.cli(&["list", "--format", "json"], &[]), "list");
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["name"], "lead", "{rows:?}");
    assert_eq!(rows[0]["agent"], "claude", "{rows:?}");
    let record = fake.record("lead").expect("the record of lead");
    assert_eq!(record["surface"], "rich", "{record}");
    assert_eq!(record["agent"], "claude", "{record}");
}

/// P9.1: the trigger is the binary basename, not the agent name; any other binary
/// runs its own argv on Orca.
#[test]
fn spawn_agent_on_orca_keeps_the_pane_command_of_a_binary_not_named_claude() {
    let fake = FakeOrca::start("orca-spawn-other");
    fake.write_agents_toml(
        r#"
[claude]
binary = "/opt/tools/claude-wrapper"

[claude.access.default]
args = ["--x"]
"#,
    );
    fake.cli(&["spawn-agent", "claude", "--name", "lead"], &[])
        .assert_success("spawn-agent claude with a wrapper binary");
    let work = std::fs::canonicalize(fake.dir.join("work")).unwrap();
    assert_eq!(
        fake.pane_commands(),
        vec![format!(
            "cd -- '{}' && '/opt/tools/claude-wrapper' '--settings' '{{\"env\":{{\"CLAUDE_CODE_NO_FLICKER\":\"0\"}}}}' '--x'",
            work.display()
        )],
        "{:?}",
        fake.log()
    );
}

/// Orca --cwd fix and Orca cwd default: an Orca pane's shell starts in the worktree
/// root, not in the caller's cwd, so a relative `--cwd` is made absolute against the
/// caller's cwd before the pane command `cd`s to it, as tmux resolves it. An absolute
/// `--cwd` is kept. With no `--cwd`, `spawn-agent` and `launch` `cd` to the caller's
/// directory, where tmux starts the pane.
#[test]
fn spawn_agent_on_orca_cds_to_a_relative_cwd_resolved_against_the_caller() {
    let fake = FakeOrca::start("orca-spawn-cwd");
    fake.write_agents_toml(
        r#"
[ttpwd]
binary = "/opt/tools/pwd-agent"

[ttpwd.access.default]
args = []
"#,
    );
    let work = std::fs::canonicalize(fake.dir.join("work")).unwrap();
    std::fs::create_dir_all(work.join("sub dir")).unwrap();
    fake.cli(
        &["spawn-agent", "ttpwd", "--name", "rel", "--cwd", "sub dir"],
        &[],
    )
    .assert_success("spawn-agent --cwd <relative>");
    fake.cli(
        &[
            "spawn-agent",
            "ttpwd",
            "--name",
            "abs",
            "--cwd",
            "/opt/elsewhere",
        ],
        &[],
    )
    .assert_success("spawn-agent --cwd <absolute>");
    fake.cli(&["spawn-agent", "ttpwd", "--name", "none"], &[])
        .assert_success("spawn-agent without --cwd");
    // A logical $PWD through a symlink that names the caller's directory is kept, so
    // the pane's `cd` resolves `..` against it as a tmux pane would.
    let link = fake.dir.join("link");
    std::os::unix::fs::symlink(&work, &link).unwrap();
    let link_str = link.display().to_string();
    fake.cli(
        &["spawn-agent", "ttpwd", "--name", "logical", "--cwd", "../x"],
        &[("PWD", link_str.as_str())],
    )
    .assert_success("spawn-agent --cwd ../x with a symlinked PWD");
    fake.cli(
        &["spawn-agent", "ttpwd", "--name", "logical-none"],
        &[("PWD", link_str.as_str())],
    )
    .assert_success("spawn-agent without --cwd and a symlinked PWD");
    fake.cli(&["launch", "--name", "l-none", "--cmd", "sleep 30"], &[])
        .assert_success("launch");
    fake.cli(
        &["launch", "--name", "l-bare", "--cmd", "sleep 30", "--bare"],
        &[],
    )
    .assert_success("launch --bare");

    assert_eq!(
        fake.pane_commands(),
        vec![
            format!(
                "cd -- '{}' && '/opt/tools/pwd-agent'",
                work.join("sub dir").display()
            ),
            "cd -- '/opt/elsewhere' && '/opt/tools/pwd-agent'".to_owned(),
            format!("cd -- '{}' && '/opt/tools/pwd-agent'", work.display()),
            format!("cd -- '{link_str}/../x' && '/opt/tools/pwd-agent'"),
            format!("cd -- '{link_str}' && '/opt/tools/pwd-agent'"),
            format!("cd -- '{}' && eval 'sleep 30'", work.display()),
            format!("cd -- '{}' && eval 'exec sleep 30'", work.display()),
        ],
        "{:?}",
        fake.log()
    );
}

/// Orca cwd default: every part of a `launch --cmd` with a top-level `&` starts in the
/// caller's directory under a POSIX `sh`, as on tmux; the `cd` is not moved into the
/// background job.
#[test]
fn launch_on_orca_runs_a_backgrounded_cmd_in_the_caller_directory() {
    let fake = FakeOrca::start("orca-launch-amp");
    let work = std::fs::canonicalize(fake.dir.join("work")).unwrap();
    fake.cli(
        &[
            "launch",
            "--name",
            "l-amp",
            "--cmd",
            "pwd -P > one.txt & pwd -P > two.txt",
        ],
        &[],
    )
    .assert_success("launch with a top-level &");
    let command = fake.pane_commands().pop().expect("the pane command");
    // Orca starts the pane's shell elsewhere (the worktree root); `/` stands in for it.
    let out = Command::new("sh")
        .args(["-c", &format!("{command}; wait")])
        .current_dir("/")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    for file in ["one.txt", "two.txt"] {
        assert_eq!(
            std::fs::read_to_string(work.join(file))
                .unwrap_or_default()
                .trim(),
            work.display().to_string(),
            "{file} from {command}"
        );
    }
}

/// Lead decision of ISSUE-261108-2323-02: an `orca` call that exits 0 without a JSON
/// answer is retried, at most 5 attempts in total (Orca cwd default release), before
/// the existing error.
#[test]
fn list_on_orca_retries_an_empty_terminal_list_answer() {
    let fake = FakeOrca::start("orca-empty-answer");
    fake.cli(&["launch", "--name", "c-one", "--cmd", "sleep 30"], &[])
        .assert_success("launch c-one");

    let _ = std::fs::remove_file(fake.dir.join("log.jsonl"));
    let rows = json_payload(
        &fake.cli(
            &["list", "--format", "json"],
            &[("FAKE_ORCA_EMPTY_LISTS", "4")],
        ),
        "list after four empty answers",
    );
    assert_eq!(rows[0]["name"], "c-one", "{rows}");

    let state = fake.dir.join("state.json");
    let mut value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&state).unwrap()).unwrap();
    value["empty_lists"] = serde_json::json!(0);
    std::fs::write(&state, serde_json::to_vec(&value).unwrap()).unwrap();
    let _ = std::fs::remove_file(fake.dir.join("log.jsonl"));
    let out = fake.cli(
        &["list", "--format", "json"],
        &[("FAKE_ORCA_EMPTY_LISTS", "1000")],
    );
    assert_eq!(out.status, 1, "{out:?}");
    assert!(
        out.stderr
            .contains("orca terminal list exited 0 without a JSON answer"),
        "{}",
        out.stderr
    );
    let lists = fake
        .log()
        .iter()
        .filter(|call| call.len() >= 2 && call[0] == "terminal" && call[1] == "list")
        .count();
    assert_eq!(lists, 5, "at most 5 attempts: {:?}", fake.log());
}

/// Orca 1.4.263 cuts a terminal's `preview` at 300 UTF-16 units, so a cut through an
/// emoji leaves a lone surrogate escape (`"\\ud83d"`). The answer is still JSON that
/// Orca and Python accept; `list` and `capture` must still work, and the preview keeps
/// its other text.
#[test]
fn list_on_orca_accepts_a_preview_cut_through_an_emoji() {
    let fake = FakeOrca::start("orca-split-emoji-preview");
    fake.cli(&["launch", "--name", "c-one", "--cmd", "sleep 30"], &[])
        .assert_success("launch c-one");

    let preview = [("FAKE_ORCA_PREVIEW", r#""ok \ud83d\ude00 cut \ud83d""#)];
    let rows = json_payload(
        &fake.cli(&["list", "--format", "json"], &preview),
        "list with a lone surrogate in a preview",
    );
    assert_eq!(rows[0]["name"], "c-one", "{rows}");
    fake.cli(&["capture", "--target", "c-one"], &preview)
        .assert_success("capture with a lone surrogate in a preview");
}

/// PRD-261108-0447-01 P9.1/P9.2: the trigger is the binary basename, not the agent
/// name; on tmux an agent whose binary basename is not `claude` runs its own argv.
#[cfg(feature = "test-fixtures")]
#[test]
fn spawn_agent_on_tmux_keeps_the_pane_command_of_a_binary_not_named_claude() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();
    let config = AgentsConfig::new();
    std::fs::create_dir_all(config.xdg().join("bin")).unwrap();
    let argv_file = config.xdg().join("argv.txt");
    let claude = config.write_executable(
        "bin/claude-wrapper",
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$0\" \"$@\" > '{}'\nexec sleep 30\n",
            argv_file.display()
        ),
    );
    config.write_agents_toml(&format!("[claude]\nbinary = \"{}\"\n", claude.display()));

    let name = format!("tmux-lead-{}", std::process::id());
    server
        .cli_env(
            &["spawn-agent", "claude", "--split", "v", "--name", &name],
            config.xdg(),
        )
        .assert_success("spawn-agent claude with a wrapper binary on tmux");

    let deadline = Instant::now() + Duration::from_secs(10);
    while !argv_file.exists() {
        assert!(
            Instant::now() < deadline,
            "the wrapper binary never started"
        );
        thread::sleep(Duration::from_millis(50));
    }
    thread::sleep(Duration::from_millis(100));
    assert_eq!(
        std::fs::read_to_string(&argv_file).unwrap(),
        format!(
            "{}\n--settings\n{{\"env\":{{\"CLAUDE_CODE_NO_FLICKER\":\"0\"}}}}\n--permission-mode\nplan\n",
            claude.display()
        ),
    );
    let start = pane_option(&server, &name, "pane_start_command");
    assert!(
        start.starts_with(&format!(
            "\"('{}' '--settings' '{{\\\"env\\\":{{\\\"CLAUDE_CODE_NO_FLICKER\\\":\\\"0\\\"}}}}' '--permission-mode' 'plan'); exec ",
            claude.display()
        )),
        "{start}"
    );
    server
        .cli(&["kill", "--target", &name])
        .assert_success("kill the pane");
}

// ---------------------------------------------------------------------------
// ISSUE-261216-0520-01 — the `--for turn --fallback-until` match counts only on polls
// where the surface's `busy_regex` does not match (PRD-261212-0226-01 P2.3), and a
// plain `prompt` on a surface with only a `busy_regex` ends by Idle detection.
// The fixture echoes the submitted text, so a fallback regex naming that text stays
// on screen like a previous turn's ready line, while `--busy-on-submit` shows the
// busy footer until the test sends the `ready` control command.
// ---------------------------------------------------------------------------

/// The text the fallback regex matches: it stays on screen from the submission on.
#[cfg(feature = "test-fixtures")]
const STALE_READY: &str = "STALE-DONE-MARK";

/// How long the busy footer shows after submission; longer than the stable time.
#[cfg(feature = "test-fixtures")]
const BUSY_HOLD: Duration = Duration::from_secs(3);

/// A registry with one `bgate` agent whose surface declares the patterns asked for.
#[cfg(feature = "test-fixtures")]
fn busy_gate_agents_toml(ready_regex: bool, busy_regex: bool) -> String {
    let mut patterns = String::new();
    if ready_regex {
        patterns.push_str("ready_regex = \"^tt-fake-tui: ready: BG-READY$\"\n");
    }
    if busy_regex {
        patterns.push_str("busy_regex = \"tt-fake-tui: busy: BG-BUSY\"\n");
    }
    format!(
        r#"
[bgate]
binary = "{fake}"

[bgate.surfaces.default]
args = ["--ready", "BG-READY", "--busy", "BG-BUSY", "--busy-on-submit", "--echo-submit"]
{patterns}
[bgate.access.default]
args = []
"#,
        fake = FAKE_TUI_BIN,
    )
}

/// Spawn the `bgate` agent bare and wait for its ready footer.
#[cfg(feature = "test-fixtures")]
fn spawn_busy_gate_agent(
    server: &IsolatedTmuxServer,
    name: &str,
    config: &AgentsConfig,
    ready_regex: bool,
    busy_regex: bool,
) {
    config.write_agents_toml(&busy_gate_agents_toml(ready_regex, busy_regex));
    server
        .cli_env(
            &[
                "spawn-agent",
                "bgate",
                "--bare",
                "--name",
                name,
                "--format",
                "json",
            ],
            config.xdg(),
        )
        .assert_success("spawn-agent bgate");
    wait_for_pane_text(server, name, "ready: BG-READY", Duration::from_secs(5));
}

/// Run the CLI while a second thread ends the busy footer `hold` after the start.
/// Returns the output, the instant the `ready` command was sent, and the instant the
/// CLI returned.
#[cfg(feature = "test-fixtures")]
fn cli_while_busy_for(
    server: &IsolatedTmuxServer,
    name: &str,
    args: &[&str],
    xdg: &std::path::Path,
    hold: Duration,
) -> (CmdOutput, Instant, Instant) {
    let pane = pane_id_by_name(server, name).expect("pane should exist");
    thread::scope(|scope| {
        let ready = scope.spawn(|| {
            thread::sleep(hold);
            let sent_at = Instant::now();
            server
                .tmux(&["send-keys", "-t", &pane, "-l", "ready"])
                .assert_success("type the ready control command");
            server
                .tmux(&["send-keys", "-t", &pane, "Enter"])
                .assert_success("submit the ready control command");
            sent_at
        });
        let out = server.cli_env(args, xdg);
        let ended_at = Instant::now();
        let sent_at = ready.join().expect("ready thread should finish");
        (out, sent_at, ended_at)
    })
}

#[cfg(feature = "test-fixtures")]
fn parse_json(out: &CmdOutput, what: &str) -> serde_json::Value {
    out.assert_success(what);
    serde_json::from_str(out.stdout.trim())
        .unwrap_or_else(|error| panic!("{what} JSON should parse ({error}): {}", out.stdout))
}

/// Acceptance 1: with a `busy_regex`, the fallback match counts only once the busy
/// text is gone, and then only after `--ready-stable-seconds`.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_for_turn_fallback_does_not_end_while_the_busy_text_shows() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();
    let config = AgentsConfig::new();
    let name = format!("bgate-prompt-{}", std::process::id());
    spawn_busy_gate_agent(&server, &name, &config, true, true);

    let text = format!("go {STALE_READY}");
    let (out, ready_sent, ended) = cli_while_busy_for(
        &server,
        &name,
        &[
            "prompt",
            "--target",
            &name,
            &text,
            "--for",
            "turn",
            "--fallback-until",
            STALE_READY,
            "--ready-stable-seconds",
            "1",
            "--timeout",
            "20",
            "--format",
            "json",
        ],
        config.xdg(),
        BUSY_HOLD,
    );
    let parsed = parse_json(&out, "prompt --for turn --fallback-until");
    assert_eq!(
        parsed["completion_source"].as_str(),
        Some("fallback_regex"),
        "payload: {parsed}"
    );
    assert_eq!(
        parsed["turn_observed"].as_bool(),
        Some(true),
        "payload: {parsed}"
    );
    assert!(
        ended >= ready_sent + Duration::from_secs(1),
        "the wait must end no sooner than the stable time after the busy text is gone; \
         ended {:?} after the ready command; payload: {parsed}",
        ended.saturating_duration_since(ready_sent)
    );
}

/// Acceptance 2: with no `busy_regex`, the fallback match ends the wait after the
/// stable time while the busy text still shows, as before.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_for_turn_fallback_without_busy_regex_ends_while_the_busy_text_shows() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();
    let config = AgentsConfig::new();
    let name = format!("bgate-nobusy-{}", std::process::id());
    spawn_busy_gate_agent(&server, &name, &config, true, false);

    let text = format!("go {STALE_READY}");
    let (out, ready_sent, ended) = cli_while_busy_for(
        &server,
        &name,
        &[
            "prompt",
            "--target",
            &name,
            &text,
            "--for",
            "turn",
            "--fallback-until",
            STALE_READY,
            "--ready-stable-seconds",
            "1",
            "--timeout",
            "20",
            "--format",
            "json",
        ],
        config.xdg(),
        Duration::from_secs(6),
    );
    let parsed = parse_json(&out, "prompt --for turn --fallback-until");
    assert_eq!(
        parsed["completion_source"].as_str(),
        Some("fallback_regex"),
        "payload: {parsed}"
    );
    // The match is debounced: it ends no sooner than `--ready-stable-seconds 1`.
    let duration_ms = parsed["duration_ms"]
        .as_u64()
        .unwrap_or_else(|| panic!("duration_ms missing; payload: {parsed}"));
    assert!(
        duration_ms >= 1000,
        "the fallback match must hold for the stable time; payload: {parsed}"
    );
    assert!(
        ended < ready_sent,
        "without a busy_regex the wait must end while the busy text still shows; payload: {parsed}"
    );
}

/// Acceptance 3: `wait-idle --for turn --fallback-until` applies the same gate.
#[cfg(feature = "test-fixtures")]
#[test]
fn wait_idle_for_turn_fallback_does_not_end_while_the_busy_text_shows() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();
    let config = AgentsConfig::new();
    let name = format!("bgate-wait-{}", std::process::id());
    spawn_busy_gate_agent(&server, &name, &config, true, true);

    // Start a turn: the submitted text stays on screen and the busy footer shows.
    let pane = pane_id_by_name(&server, &name).expect("pane should exist");
    server
        .tmux(&["send-keys", "-t", &pane, "-l", &format!("go {STALE_READY}")])
        .assert_success("type the turn text");
    server
        .tmux(&["send-keys", "-t", &pane, "Enter"])
        .assert_success("submit the turn text");
    wait_for_pane_text(&server, &name, "busy: BG-BUSY", Duration::from_secs(5));

    let (out, ready_sent, ended) = cli_while_busy_for(
        &server,
        &name,
        &[
            "wait-idle",
            "--target",
            &name,
            "--for",
            "turn",
            "--fallback-until",
            STALE_READY,
            "--ready-stable-seconds",
            "1",
            "--timeout",
            "20",
            "--format",
            "json",
        ],
        config.xdg(),
        BUSY_HOLD,
    );
    let parsed = parse_json(&out, "wait-idle --for turn --fallback-until");
    assert_eq!(
        parsed["completion_source"].as_str(),
        Some("fallback_regex"),
        "payload: {parsed}"
    );
    assert!(
        ended >= ready_sent + Duration::from_secs(1),
        "the wait must end no sooner than the stable time after the busy text is gone; \
         ended {:?} after the ready command; payload: {parsed}",
        ended.saturating_duration_since(ready_sent)
    );
}

/// Acceptance 4: `prompt` without `--for` and `--until` on a surface with a
/// `busy_regex` and no `ready_regex` does not end while busy, and ends by Idle
/// detection once the screen is static without the busy text.
#[cfg(feature = "test-fixtures")]
#[test]
fn prompt_on_a_busy_only_surface_ends_by_idle_detection_after_busy() {
    let _serial = serial_guard();

    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("SKIP: tmux not on PATH");
        return;
    }

    let server = IsolatedTmuxServer::start_inside();
    let config = AgentsConfig::new();
    let name = format!("bgate-idle-{}", std::process::id());
    spawn_busy_gate_agent(&server, &name, &config, false, true);

    let (out, ready_sent, ended) = cli_while_busy_for(
        &server,
        &name,
        &[
            "prompt",
            "--target",
            &name,
            "go plain",
            "--idle-seconds",
            "1",
            "--timeout",
            "15",
            "--format",
            "json",
        ],
        config.xdg(),
        BUSY_HOLD,
    );
    let parsed = parse_json(&out, "prompt on a busy-only surface");
    assert_eq!(
        parsed["completion_source"].as_str(),
        Some("screen_idle"),
        "payload: {parsed}"
    );
    assert_eq!(
        parsed["turn_observed"].as_bool(),
        Some(true),
        "payload: {parsed}"
    );
    assert!(
        ended >= ready_sent + Duration::from_secs(1),
        "the wait must not end while the busy text shows; ended {:?} after the ready \
         command; payload: {parsed}",
        ended.saturating_duration_since(ready_sent)
    );
}

// ---------------------------------------------------------------------------
// ISSUE-261222-0718-01 — the built-in `agy` `default` surface: resume syntax, busy
// pattern, interrupt key and floor. A stub replaces the binary; every other value is
// the shipped one. The live CLI is checked by `tt-vendor-smoke agy.default`.
// ---------------------------------------------------------------------------

/// Acceptance 1: `--resume <uuid>` reaches `agy` as `--conversation <uuid>`.
#[cfg(feature = "test-fixtures")]
#[test]
fn builtin_agy_maps_resume_to_its_conversation_flag() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let config = AgentsConfig::new();
    let log = config.xdg().join("argv.log");
    let stub = write_argv_stub(&config, &log);
    config.write_agents_toml(&format!("[agy]\nbinary = \"{}\"\n", stub.display()));

    let uuid = "0123abcd-4567-89ab-cdef-0123456789ab";
    let name = format!("agy-resume-{}", std::process::id());
    server
        .cli_env(
            &[
                "spawn-agent",
                "agy",
                "--resume",
                uuid,
                "--bare",
                "--name",
                &name,
            ],
            config.xdg(),
        )
        .assert_success("spawn-agent agy --resume <uuid>");

    assert_eq!(
        wait_for_argv_stub(&log, Duration::from_secs(5)),
        vec!["--conversation".to_owned(), uuid.to_owned()]
    );
    assert_eq!(
        pane_option(&server, &name, "@tt-surface-unvalidated"),
        "",
        "the surface-supplied resume argument must not mark the pane surface-unvalidated"
    );
}

/// Acceptance 2: an identifier that is not a canonical UUID fails and creates no pane.
#[cfg(feature = "test-fixtures")]
#[test]
fn builtin_agy_rejects_a_resume_identifier_that_is_not_a_uuid() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let config = AgentsConfig::new();
    let log = config.xdg().join("argv.log");
    let stub = write_argv_stub(&config, &log);
    config.write_agents_toml(&format!("[agy]\nbinary = \"{}\"\n", stub.display()));

    let list = || {
        let out = server.cli_env(&["list", "--all", "--format", "json"], config.xdg());
        out.assert_success("list");
        out.stdout
    };
    let before = list();
    // The second identifier is a UUID without its last group: hex digits and hyphens only.
    for id in ["not-a-uuid", "0123abcd-4567-89ab-cdef"] {
        let spawn = server.cli_env(
            &["spawn-agent", "agy", "--resume", id, "--bare"],
            config.xdg(),
        );
        assert_ne!(spawn.status, 0, "{id}: stdout: {:?}", spawn.stdout);
        assert!(
            spawn.stderr.contains(id) && spawn.stderr.contains("shape"),
            "{id}: the failure must be the identifier-shape refusal; stderr: {:?}",
            spawn.stderr
        );
        assert_eq!(list(), before, "{id}: `list` must show no new pane");
        assert!(!log.exists(), "{id}: the agent binary must not be launched");
    }
}

/// Spawn an `agy` pane whose stub prints `screen` once and then never changes it, and
/// run `wait-idle --format json` with `extra` on it.
#[cfg(feature = "test-fixtures")]
fn wait_idle_on_static_agy_screen(tag: &str, screen: &str, extra: &[&str]) -> serde_json::Value {
    let server = IsolatedTmuxServer::start_inside();
    let config = AgentsConfig::new();
    let stub = config.write_executable(
        "agy-stub.sh",
        &format!("#!/bin/sh\ncat <<'SCREEN'\n{screen}\nSCREEN\nexec sleep 300\n"),
    );
    config.write_agents_toml(&format!("[agy]\nbinary = \"{}\"\n", stub.display()));
    let name = format!("agy-{tag}-{}", std::process::id());
    server
        .cli_env(
            &["spawn-agent", "agy", "--bare", "--name", &name],
            config.xdg(),
        )
        .assert_success("spawn-agent agy");
    let footer = screen.lines().last().unwrap().trim_end();
    wait_for_pane_text(&server, &name, footer, Duration::from_secs(5));

    let mut args = vec!["wait-idle", "--target", &name, "--format", "json"];
    args.extend_from_slice(extra);
    let out = server.cli_env(&args, config.xdg());
    parse_json(&out, "wait-idle on a static agy screen")
}

/// Acceptance 3: the generating footer keeps an unchanged pane busy to the timeout.
#[cfg(feature = "test-fixtures")]
#[test]
fn builtin_agy_generating_footer_suppresses_idle_detection() {
    let _serial = serial_guard();
    let parsed = wait_idle_on_static_agy_screen(
        "busy",
        "> count\n⡿ Generating...\n────\n>\n────\nesc to cancel          auto · Gemini Neon · high",
        &["--idle-seconds", "1", "--timeout", "4"],
    );
    assert_eq!(
        parsed["completion_source"].as_str(),
        Some("timeout"),
        "payload: {parsed}"
    );
}

/// Acceptance 4: the same words at the start of a conversation line do not hide the
/// ready footer.
#[cfg(feature = "test-fixtures")]
#[test]
fn builtin_agy_ready_footer_wins_over_a_conversation_line_with_the_busy_words() {
    let _serial = serial_guard();
    let parsed = wait_idle_on_static_agy_screen(
        "words",
        "> which key stops a turn?\nesc to cancel\nesc to cancel stops it.\n────\n>\n────\n\
         ? for shortcuts          auto · Gemini Neon · high",
        &["--timeout", "10"],
    );
    assert_eq!(
        parsed["reason"].as_str(),
        Some("ready_matched"),
        "payload: {parsed}"
    );
}

/// Acceptance 5: an approval prompt's footer is not the generating footer, so Idle
/// detection ends the wait.
#[cfg(feature = "test-fixtures")]
#[test]
fn builtin_agy_approval_prompt_settles_by_idle_detection() {
    let _serial = serial_guard();
    let parsed = wait_idle_on_static_agy_screen(
        "approval",
        "Allow this command?\n> 1. Yes\n  2. No\n────\n\
         esc to cancel          ⚑ 1 needs you · plan · Gemini Neon · high",
        &["--idle-seconds", "1", "--timeout", "10"],
    );
    assert_eq!(
        parsed["completion_source"].as_str(),
        Some("screen_idle"),
        "payload: {parsed}"
    );
}

/// `interrupt` sends `agy` its declared key, `Escape`, and no `C-c`.
#[cfg(feature = "test-fixtures")]
#[test]
fn builtin_agy_interrupt_sends_escape() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let config = AgentsConfig::new();
    let report = config.xdg().join("agy-interrupt-report.bin");
    config.write_agents_toml(&format!(
        "[agy]\nbinary = \"{FAKE_TUI_BIN}\"\n\n[agy.surfaces.default]\nargs = [\"--report\", \"{}\"]\n",
        report.display()
    ));
    let name = format!("agy-interrupt-{}", std::process::id());
    spawn_interrupt_pane(&server, &config, "agy", None, &name, &[]);

    let out = server.cli_env(
        &["interrupt", "--target", &name, "--format", "json"],
        config.xdg(),
    );
    let parsed = parse_json(&out, "interrupt agy");
    assert_eq!(parsed["key"].as_str(), Some("Escape"), "payload: {parsed}");
    send_sentinel_and_wait(&server, &name, &report);
    assert_eq!(keys_before_last_sentinel(&report), vec![0x1b]);
}

/// Acceptance 6: `agy`'s floor is 16x9. One column or one row less is below it.
#[test]
fn builtin_agy_floor_is_sixteen_columns_by_nine_rows() {
    let _serial = serial_guard();
    let server = IsolatedTmuxServer::start_inside();
    let xdg = FloorXdg::new();
    let pane = new_window_pane(&server);
    register_agent_directly(&server, &pane, "agy");

    for (cols, rows, below) in [(16, 9, false), (15, 9, true), (16, 8, true)] {
        server
            .tmux(&[
                "resize-window",
                "-t",
                &pane,
                "-x",
                &cols.to_string(),
                "-y",
                &rows.to_string(),
            ])
            .assert_success("resize the agy window");
        let (_, live_cols, live_rows) = tmux_landing(&server, &pane);
        assert_eq!((live_cols, live_rows), (cols, rows), "the pane's live size");
        assert_status_verdict(&server, &xdg, &pane, below);
    }
}
