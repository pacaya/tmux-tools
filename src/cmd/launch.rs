use anyhow::{anyhow, Result};
use clap::Args;
use serde::Serialize;
use std::path::PathBuf;
use tmux_tools_core::{
    format::Format,
    host,
    layout::{self, Destination, Landing, Registration, Split, WindowReport},
    names, target,
};

use crate::{
    cmd::{hosted, spawn_agent::shell_quote},
    util::{load_registry_for_floors, rfc3339_utc_now},
    CommonArgs,
};

#[derive(Args, Debug)]
pub struct LaunchArgs {
    #[arg(long, value_name = "SHELL")]
    pub(crate) cmd: String,
    #[arg(long, value_name = "NAME")]
    pub(crate) name: Option<String>,
    /// How to place the pane. Inside tmux the default is tile
    #[arg(long, value_enum, value_name = "tile|h|v|window")]
    pub(crate) split: Option<Split>,
    /// The new pane's percentage of the split pane. Alone it is a horizontal split at
    /// N% (no retile); rejected with --split tile
    #[arg(long, value_name = "N")]
    pub(crate) size: Option<u8>,
    /// Skip the keep-alive shell wrap and run the command bare. The pane closes
    /// the instant the command exits, just like raw `tmux split-window <cmd>`.
    #[arg(long, action = clap::ArgAction::SetTrue)]
    pub(crate) bare: bool,
    #[command(flatten)]
    pub(crate) common: CommonArgs,
}

#[derive(Serialize)]
struct LaunchJson<'a> {
    name: &'a str,
    pane_id: &'a str,
    launched_at: &'a str,
    relocated: bool,
    #[serde(flatten)]
    window: Option<WindowJson<'a>>,
}

/// The landing window's fields of the spawning verbs' JSON. Absent, keys and all,
/// when the pane was gone before its window was measured.
#[derive(Serialize)]
pub(crate) struct WindowJson<'a> {
    window_id: &'a str,
    min_pane_cols: u32,
    min_pane_rows: u32,
    below_floor: bool,
}

impl<'a> WindowJson<'a> {
    pub(crate) fn of(landing: &'a Landing) -> Option<Self> {
        landing.window.as_ref().map(WindowJson::from_report)
    }

    /// The JSON fields of a measured window, as `launch`, `spawn-agent` and
    /// `rebalance` report it.
    pub(crate) fn from_report(window: &'a WindowReport) -> Self {
        WindowJson {
            window_id: &window.window_id,
            min_pane_cols: window.min_pane_cols,
            min_pane_rows: window.min_pane_rows,
            below_floor: window.below_floor,
        }
    }
}

/// The landing's fields of the spawning verbs' concise line, each preceded by a space:
/// `relocated`, then the landing window's fields, which are left out when the pane was
/// gone before its window was measured.
pub(crate) fn concise_landing_fields(landing: &Landing) -> String {
    let window = landing
        .window
        .as_ref()
        .map(|window| format!(" {}", concise_window_fields(window)))
        .unwrap_or_default();
    format!(" relocated={}{window}", landing.relocated)
}

/// A measured window's `key=value` fields of a concise line, space-separated, as
/// `launch`, `spawn-agent` and `rebalance` report it.
pub(crate) fn concise_window_fields(window: &WindowReport) -> String {
    format!(
        "window_id={} min_pane_cols={} min_pane_rows={} below_floor={}",
        window.window_id, window.min_pane_cols, window.min_pane_rows, window.below_floor
    )
}

/// Warn on stderr, once, when the pane was gone before its window was measured. A host
/// without `tile` measures no window, so it never warns.
pub(crate) fn warn_if_unmeasured(landing: &Landing) {
    if landing.window.is_none() && !host::current().creates_registered() {
        eprintln!(
            "warning: pane {} no longer exists; window geometry not measured",
            landing.pane_id
        );
    }
}

pub fn run(args: &LaunchArgs) -> Result<()> {
    if let Some(name) = &args.name {
        names::validate_name(name)?;
    }
    require_placement_options(&args.common, args.split, args.size.is_some())?;
    let cmd_for_tmux = keep_alive(&args.cmd, args.bare);
    // tmux starts the pane in the caller's directory; on Orca the pane command `cd`s
    // there. The free-form `--cmd` runs through `eval` after the `cd`, so a top-level
    // `&` in it cannot move the `cd` into a background job: every part of it, and the
    // login shell that stays, starts in the caller's directory on any POSIX shell.
    let cmd_for_tmux = match caller_dir_prefix() {
        Some(prefix) => format!("{prefix} eval {}", shell_quote(&cmd_for_tmux)),
        None => cmd_for_tmux,
    };
    let launched_at = rfc3339_utc_now()?;
    let cwd = invoking_cwd();
    let parent = crate::cmd::self_::calling_pane_name()?;
    // Loaded before the pane exists: the verdict needs it, and its warnings belong to
    // this invocation whether or not placement succeeds.
    let registry = load_registry_for_floors();

    let landing = layout::place(
        &cmd_for_tmux,
        &destination(&args.common, args.split, args.size.map(u32::from)),
        &Registration {
            name: args.name.as_deref(),
            // Derive from the user's command, never from the keep-alive wrap.
            name_source: names::first_command_word(&args.cmd),
            launched_at: &launched_at,
            cwd: cwd.as_deref(),
            agent: None,
            parent: parent.as_deref(),
            team: None,
        },
        &registry,
    )?;

    render_output(args, &landing, &launched_at)
}

/// The optional placement options of the spawning verbs: `--split tile` needs `tile`,
/// `--size` needs `size`, and `--session` and `--window` need a host with sessions and
/// windows. On a host without one, exit 3 before any other step, so a refused option
/// never reads or reconciles the Pane registry.
pub(crate) fn require_placement_options(
    common: &CommonArgs,
    split: Option<Split>,
    size: bool,
) -> Result<()> {
    let capabilities = host::current().capabilities();
    if split == Some(Split::Tile) {
        host::require(capabilities.tile, "--split tile")?;
    }
    if size {
        host::require(capabilities.size, "--size")?;
    }
    target::require_no_scope(common.session.as_deref(), common.window.as_deref())
}

/// The placement destination the spawning verbs' shared flags ask for.
pub(crate) fn destination(
    common: &CommonArgs,
    split: Option<Split>,
    size: Option<u32>,
) -> Destination<'_> {
    Destination {
        split,
        size,
        target: common.target.as_ref().map(|target| target.as_str()),
        session: common.session.as_deref(),
        window: common.window.as_deref(),
    }
}

/// The invoking process's cwd for `@tt-cwd`, `None` when it is unreadable.
pub(crate) fn invoking_cwd() -> Option<String> {
    std::env::current_dir()
        .ok()
        .map(|cwd| cwd.to_string_lossy().into_owned())
}

/// The caller's directory as tmux starts a client's new pane in it: the logical `$PWD`
/// when it is absolute and names the same directory as the physical cwd, else the
/// physical cwd. A shell `cd` then resolves `..` against the logical path, as on tmux.
pub(crate) fn caller_dir() -> Result<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let physical = std::env::current_dir()
        .map_err(|error| anyhow!("--cwd: cannot read the current directory: {error}"))?;
    let logical = std::env::var_os("PWD").map(PathBuf::from).filter(|pwd| {
        pwd.is_absolute()
            && match (std::fs::metadata(pwd), std::fs::metadata(&physical)) {
                (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
                _ => false,
            }
    });
    Ok(logical.unwrap_or(physical))
}

/// The pane command prefix that starts the command in `dir`. `cd --` makes the next
/// argument a positional path even if it starts with `-`.
pub(crate) fn cd_prefix(dir: &str) -> String {
    format!("cd -- {} &&", shell_quote(dir))
}

/// The prefix of a pane command spawned without a directory. tmux starts a client's
/// new pane in the caller's directory, so a tmux pane command has none. An Orca pane's
/// shell starts in the worktree root, so on Orca the command `cd`s to the caller's
/// directory. When that directory is unreadable or not UTF-8, there is no prefix and
/// the pane starts where Orca starts it.
pub(crate) fn caller_dir_prefix() -> Option<String> {
    if host::current().pane_starts_in_caller_dir() {
        return None;
    }
    let dir = caller_dir().ok()?;
    Some(cd_prefix(dir.to_str()?))
}

/// The Keep-alive wrap of `cmd` on the current host, or `cmd` bare. On Orca the login
/// shell that runs `--command` stays after the command exits, which is the wrap;
/// `--bare` runs `exec <cmd>` so the pane closes with it (P9.9). On tmux and Herdr the
/// wrap keeps a shell after the command (PRD-261109-2223-01 P7.5).
pub(crate) fn keep_alive(cmd: &str, bare: bool) -> String {
    match (host::current().shell_stays_after_command(), bare) {
        (true, true) => format!("exec {cmd}"),
        (true, false) => cmd.to_owned(),
        (false, true) => cmd.to_owned(),
        (false, false) => wrap_keep_open(cmd),
    }
}

/// The `--format json` object of a spawning verb for the new pane `pane`. On a host
/// that measures no window the keys it has no source for are `null`, so every host
/// gives the same keys (P9.13); on Herdr `window_id` is the pane's `herdr.tab` label
/// or `null` (PRD-261109-2223-01 P7.3).
pub(crate) fn spawn_json<T: Serialize>(output: &T, pane: &str) -> Result<String> {
    let host = host::current();
    if !host.creates_registered() {
        return Ok(serde_json::to_string(&hosted(output))?);
    }
    // On Rex `window_id` is the block's Rex window id (PRD-261112-2108-01 P7.3).
    let window_id = if matches!(host.host(), host::Host::Herdr | host::Host::Rex) {
        host.describe_pane(Some(pane))?
            .summary
            .ok()
            .map(|summary| summary.window_name)
            .filter(|tab| !tab.is_empty())
    } else {
        None
    };
    let mut value = serde_json::to_value(hosted(output))?;
    {
        if let Some(object) = value.as_object_mut() {
            for key in [
                "relocated",
                "window_id",
                "min_pane_cols",
                "min_pane_rows",
                "below_floor",
            ] {
                object.insert(key.to_owned(), serde_json::Value::Null);
            }
            if let Some(tab) = window_id {
                object.insert("window_id".to_owned(), serde_json::Value::String(tab));
            }
        }
    }
    Ok(serde_json::to_string(&value)?)
}

/// Wrap a command so the pane survives its exit by `exec`-ing into a fallback
/// shell. Without this, `tmux split-window <cmd>` reaps the pane the instant
/// `<cmd>` exits — taking error output with it.
///
/// The user's command runs in a `(...)` subshell so an embedded `exit` only
/// terminates that subshell, not the wrapping shell that performs the `exec`.
/// The fallback shell is taken from `$SHELL`, falling back to `/bin/sh`. We
/// resolve it at tmux-tools launch time and embed the literal path so the
/// wrapper string only relies on POSIX `(...)`, `;`, and `exec`, which every
/// shell tmux might dispatch via `default-shell -c` understands.
pub(crate) fn wrap_keep_open(cmd: &str) -> String {
    let shell = std::env::var("SHELL")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/bin/sh".to_owned());
    format!("({cmd}); exec {shell}")
}

/// Print the launch result; the name is the one placement chose (`--name`, else the
/// derived name), which is the registered `@tt-name` whenever registration completed.
fn render_output(args: &LaunchArgs, landing: &Landing, launched_at: &str) -> Result<()> {
    warn_if_unmeasured(landing);
    match args.common.format {
        Format::Concise => println!(
            "name={} pane={}{}",
            landing.name,
            landing.pane_id,
            concise_landing_fields(landing)
        ),
        Format::Raw => println!("{}", landing.pane_id),
        Format::Json => {
            let output = LaunchJson {
                name: &landing.name,
                pane_id: &landing.pane_id,
                launched_at,
                relocated: landing.relocated,
                window: WindowJson::of(landing),
            };
            println!("{}", spawn_json(&output, &landing.pane_id)?);
        }
    }

    Ok(())
}
