---
name: tmux-tools
description: "Use this skill when launching shell commands or AI sub-agents in a managed tmux session, monitoring their output, or composing send + wait + capture flows. Trigger on tmux-tools, tmux pane control, long-running shell commands, AI subagents, wait-idle, prompt, capture, execute, or spawn-agent workflows."
---

# tmux-tools

`tmux-tools` is a Rust CLI for driving tmux panes from agents: launch shells, spawn AI agents, send input, wait for quiet output, capture results, and coordinate panes by stable names.

## When to Use

- You need to drive an AI subagent such as Codex, Claude, Cursor, Antigravity (`agy`), or a configured custom agent.
- You need to run a long shell command in tmux and capture its output later.
- You need a one-shot command wrapper that returns command output and exit status.
- You need to coordinate multiple panes by name instead of raw tmux pane ids.
- You need to compose `send` + `wait-idle` + `capture`, or use `prompt` for that common flow.
- You need programmatic tmux output in `json`, or raw pane output for debugging.

## Verbs Cheatsheet

Most pane verbs accept `--target <name|id>`, `--format concise|json|raw`, `--session NAME`, and `--window NAME`. `--format concise` is the default. Targets can be registered names, pane ids like `%3`, or window ids like `@7`.

`launch --cmd <SHELL> [--name NAME] [--split tile|h|v|window] [--size N] [--bare]`: launch a shell command in a new tmux pane/window and register its name as `@tt-name`: the `--name` value, or, when `--name` is absent, a name derived from the command's first word plus a random suffix (`--cmd 'npm run dev'` → `npm-a3f2`; stem `pane` when that word has no letter or digit). Every launched pane is therefore addressable by `--target <name>`; read the derived name from the `name=` field (concise) or `name` (json). Inside tmux the default placement is now `tile` (see "Placement and Floors"; the old default was a 70% horizontal split). By default the command is wrapped as `<cmd>; exec $SHELL` so the pane outlives a fast-failing command and its output stays visible; pass `--bare` for raw `tmux split-window <cmd>` semantics where the pane closes the moment the command exits. A session it creates gets `history-limit` 50000 (see `prompt`). Example: `tmux-tools launch --cmd "bash" --name shell --split v --size 40`.

`send <TEXT> [--enter] [--literal] [--verify]`: send text to a target pane; `--enter` appends a single Enter, `--literal` uses tmux literal key sending, and `--verify` enables capture-and-retry of Enter (up to 3 attempts) when the bottom line is unchanged. Leave `--verify` off for non-echoing programs (passwords, full-screen TUIs) where retries can double-submit. Example: `tmux-tools send --target shell "cargo test" --enter`.

`capture [--lines N | --all]`: capture the target pane. With no line flag it captures the visible pane; `--lines N` captures the tail range, and `--lines 0` gives the visible screen; `--all` requests full scrollback history. A pane on the alternate screen has no tmux scrollback, so `--all` there returns only the visible screen: raw and concise say so on stderr, and JSON reports `scrollback_available: false`. Example: `tmux-tools capture --target build --lines 50`.

`execute <CMD> [--timeout SEC] [--no-wait]`: send a wrapped command to the target pane, wait for unique end markers, and report output, duration, timeout state, and exit code when available. Example: `tmux-tools execute --target shell "cargo test" --format json --timeout 300`.

`wait-idle [--idle-seconds F] [--ready-stable-seconds F] [--timeout SEC] [--until REGEX] [--hint-lines N]`: wait until the resolved surface's `ready_regex` matches stably, `--until` matches, the visible capture is unchanged for `F` seconds, or timeout is reached. Quiet output completes the wait unless the surface's `busy_regex` classifies the pane as busy, in which case only a ready match, `--until`, or the timeout ends it. Defaults are `--idle-seconds 2.0`, `--ready-stable-seconds 2.0`, `--timeout 120.0`, and `--hint-lines 10`. `--ready-stable-seconds` is how long the agent's `ready_regex` must match continuously before completing (debounces a stale indicator that lingers for one poll); `0` fires on first match. On a concise timeout, the reason line includes `idle_for=<seconds>` and is followed by a delimited bottom-N non-blank-lines hint; `--hint-lines 0` disables the tail. Example: `tmux-tools wait-idle --target codex-helper --idle-seconds 3 --until "Done"`.

`prompt <TEXT> [--idle-seconds F] [--ready-stable-seconds F] [--timeout SEC] [--until REGEX]`: send text plus Enter, wait for completion, and return output from the pre-submission history mark (the agent's echo is included). It settles on the resolved surface's `ready_regex`, or by idle detection when the surface supplies no patterns or, without `--for` and `--until`, no `ready_regex`; it never settles by idle detection while `busy_regex` matches, and with a `ready_regex` present an unknown capture never settles as idle. It reports turn observation (whether `busy_regex` was seen between submission and settle) and completeness (no scrollback, or an evicting history) on stderr for raw/concise and as `turn_observed`/`complete` in JSON — both always stated, even for an empty result. Sessions `launch`/`spawn-agent` create get `history-limit` 50000 so a scrolled-off turn survives; for other sessions set it in `~/.tmux.conf` and expect truncation to be reported through completeness. Defaults are `--idle-seconds 2.0`, `--ready-stable-seconds 2.0`, and `--timeout 120.0`. Example: `tmux-tools prompt --target codex-helper "explain this file" --idle-seconds 3`.

`spawn-agent <AGENT> [--surface NAME] [--access PROFILE] [--resume ID] [--name NAME] [--cwd PATH] [--split tile|h|v|window] [--size N] [--bare] [-- EXTRA_ARGS...]`: look up an agent in the registry, launch the selected named surface with the chosen access profile, resume identifier, and extra args, then register pane metadata, including `@tt-name`: the `--name` value, or, when `--name` is absent, a name derived from the agent binary's basename plus a random suffix (`codex-91bd`), reported in the `name=`/`name` output field. `--surface` picks a rendering; omitted, the agent's default surface is recorded as `@tt-surface`. `--resume ID` validates the identifier against the resolved surface's declared shape before creating any pane, then appends that surface's resume arguments; a malformed identifier, or a surface with no resume syntax, fails with a message and creates no pane, and the surface-supplied resume argument does not mark the pane surface-unvalidated. Trailing caller arguments mark the pane `@tt-surface-unvalidated`. Same tiled default and sizing opt-outs as `launch` (see "Placement and Floors"). Same keep-open wrap as `launch` — if the agent crashes the pane survives as a plain shell so the failure output is preserved. Pass `--bare` to opt out. A session it creates gets `history-limit` 50000. Note: `@tt-agent` is set at launch and not cleared, so `list`'s `agent=` column reflects the original launch even after the agent has exited. Example: `tmux-tools spawn-agent codex --access read-only --name codex-helper --cwd .`.

`kill`: kill the target pane and report the pane/name that was closed. By default refuses to kill the calling pane (`$TMUX_PANE`) — pass `--force` to override — and refuses to kill panes that tmux-tools did not create (no `@tt-name` or `@tt-agent`) or whose recorded `@tt-cwd` differs from the current cwd — pass `--any` to override. Example: `tmux-tools kill --target codex-helper`.

`interrupt`: send the target pane's resolved surface `interrupt_key` (`C-c` when the pane has no surface). On a surface whose `quit_when_idle` is true, refuses unless the pane is positively busy, and refuses a surface-unvalidated pane outright; a surface declaring no quit hazard always sends its key. Same `--force` (self-pane) and `--any` (non-owned or cross-cwd) safety guards as `kill`. Example: `tmux-tools interrupt --target build`.

`escape`: send `Escape` to the target pane. Same `--force` (self-pane) and `--any` (non-owned or cross-cwd) safety guards as `kill`. Example: `tmux-tools escape --target claude-plan`.

`send-enter`: send a standalone `Enter` to the target pane. Same `--force` (self-pane) and `--any` (non-owned or cross-cwd) safety guards as `kill`. Use when an agent didn't act on the Enter that `send --enter` or `prompt` already submitted; this nudges only Enter, never re-types the prompt. Example: `tmux-tools send-enter --target codex-helper`.

`list [--session NAME] [--all]`: list panes with registered name, agent, session, pane label, access, launch time, and status. By default it lists the managed `tmux-tools` session plus the current session when inside tmux. Example: `tmux-tools list --format json`.

`status [--target name|id]`: show current or target pane status. With no target outside tmux, it reports `not in tmux`. `concise` and `json` add the pane's window geometry (`min_pane_cols`, `min_pane_rows`) and `below_floor`; `raw` is unchanged. Example: `tmux-tools status --target shell --format json`.

`rebalance [--target name|id]`: retile the target pane's window with tmux's `tiled` layout and report it: `concise` and `json` carry `window_id`, `min_pane_cols`, `min_pane_rows` and `below_floor`; `raw` prints the window id. Use it, not a raw `tmux select-layout tiled`, when a window is left ragged (for example by a raw `tmux split-window`). Inside tmux with no selector it acts on the calling pane's window; outside tmux it needs `--target`, `--session` or `--window` and otherwise fails, so it never creates the managed session. It refuses with a non-zero exit, leaving the window untouched, unless the window carries `@tt-tiled` and holds a pane tmux-tools owns (`@tt-name` or `@tt-agent`, from the same cwd); the error names the failed guard (layout intent `@tt-tiled`, or ownership), and there is no override. It moves no pane, so it cannot repair an over-full window: exit 0 with `below_floor` true means the window is still below its floor. Example: `tmux-tools rebalance --target codex-helper --format json`.

## Placement and Floors

**The default placement changed.** Inside tmux, a `launch` or `spawn-agent` without layout flags no longer makes a horizontal split giving the new pane 70%; it uses `tile`. A tile placement splits, then retiles the window with tmux's `tiled` layout and marks the window with the `@tt-tiled` window option, when the window already held a pane tmux-tools owns (`@tt-name` or `@tt-agent`, from the same cwd) before the split.

- **First-pane rule.** The first pane put into a window that tmux-tools does not yet own (for example, your own shell's window) is still the horizontal split giving it 70%, with no retile. Tiling engages from the second pane.
- **Sizing opt-outs.** `--split h`, `--split v` (tmux's native 50/50 unless `--size N` is given), `--size N` alone (a horizontal split at N%), and `--split window` (a new window) are placed as before, with no retile. `--split h|v` and `--size` also clear `@tt-tiled` on the window they target.
- **Rejected.** `--split tile --size N` fails before any pane is created: a tiled layout has no percentage.
- **New windows.** Outside tmux, and with `--session`/`--window` but no `--target`, a flagless placement still creates a new window. An explicit `--split tile|h|v` with `--session`/`--window` splits the scoped window.
- **Floors.** `launch`, `spawn-agent`, `status` and `rebalance` report `below_floor` for the window (with its measured `min_pane_cols`/`min_pane_rows`, in `concise` and `json`): `true` when a pane in the window is narrower or shorter than the window's effective floor. Floors are set per surface with `min_cols`/`min_rows` in `agents.toml`; an axis the pane's surface does not declare takes the 58×16 default. The floor is reported, not enforced. If the new pane is already gone before its window is measured (e.g. a `--bare` command that exited at once), `launch`/`spawn-agent` still exit 0 but leave out `window_id`, `min_pane_cols`, `min_pane_rows` and `below_floor`, and warn `pane <id> no longer exists; window geometry not measured` on stderr.

## Common Patterns

Spawn a sub-agent and prompt it:

```sh
tmux-tools spawn-agent codex --access read-only --name codex-helper
tmux-tools prompt --target codex-helper "explain this file" --idle-seconds 3
```

Run a one-shot command with structured output:

```sh
tmux-tools execute --target shell "cargo test" --format json --timeout 300
```

Watch a long-running pane periodically:

```sh
tmux-tools capture --target build --lines 50
```

`capture` defaults to the visible pane; add `--all` when full scrollback history is required. A pane on the alternate screen has no tmux scrollback, so there `--all` returns only the visible screen: raw and concise announce the limit on stderr, and JSON reports `scrollback_available: false`.

## Completion-Heuristics Gotchas

- `--idle-seconds` is the fallback completion signal, not the dominant one: for `wait-idle`, a quiet pane means done only when the classifier returns unknown (no surface, no patterns, or an ambiguous capture); for `prompt`, idle detection applies when the pane resolves to no surface, the surface supplies no patterns, or — without `--for` and `--until` — the surface supplies no `ready_regex` (as `claude` `rich`); with a `ready_regex` present an unknown capture never settles as idle. It never overrides a `busy_regex` classification — a busy pane ends only at a ready match, `--until`, or the timeout. If the pane prints heartbeat lines, increase `--idle-seconds`.
- `--until <regex>` ends the wait when an explicit terminator string appears anywhere in the stripped visible capture. Like `ready_regex`, it is debounced by `--ready-stable-seconds` (default 2.0), so the match must hold continuously before firing — a status line that briefly reads the previous turn's state right after a prompt is submitted won't false-complete. Pass `--ready-stable-seconds 0` for a one-shot marker that may scroll off-screen.
- Built-in registry `ready_regex` values live on each agent's single/default surface: `cursor = "→ (Add a follow-up|Plan, search, build anything)\\s*$"` (scanned against the bottom 4 non-blank lines via `ready_lines = 4`) and `agy = "\\? for shortcuts"`. `agy` also ships a `busy_regex` that matches its generating footer (last line starting with `esc to cancel`), so a quiet `agy` turn does not end `wait-idle`; an approval prompt (footer with `⚑`) is unknown and ends it by idle detection, so read the screen when `wait-idle` reports `screen_idle`. `claude`'s `rich` and `flat` surfaces and `codex`'s `default` surface ship **no** `ready_regex` (their native chrome can't discriminate idle from busy) and fall back to idle/`--until`; key codex readiness off its status line (`· Ready · Context` vs `· Working ·`) via a user `agents.toml` or an explicit `--until '· Ready · Context'`.
- `--ready-stable-seconds` (default 2.0) debounces `ready_regex` and `--until`: a match must hold continuously for that long before completing, so a stale indicator visible for one poll can't false-complete. `0` fires on first match. A custom Claude status line can key `ready_regex` off state indicators (`✓ done` / `⏸ waiting`) — see README "Detecting readiness from a custom Claude status line".
- `--timeout` is a hard ceiling. `TMUX_TOOLS_TIMEOUT` overrides the default timeout for `execute`, `prompt`, and `wait-idle` only when `--timeout` is omitted; an explicit `--timeout` wins.
- A concise timeout starts with `reason=timed_out duration=<seconds> idle_for=<seconds>` and then the delimited bottom `--hint-lines` non-blank lines. Read that cheap hint between wait windows; capture the full settled result once at the terminator. JSON exposes numeric `idle_for` and leaves `final_capture` unchanged.
- `capture --lines 0` gives the visible screen, the same as `capture` with no `--lines` and no `--all`.
- Idle polling samples the visible pane every 250 ms after stripping ANSI escape sequences.

## Agent Permission Notes

- Codex profiles: `read-only` maps to `--sandbox read-only` and is the safety profile to choose; `workspace-write` maps to `--sandbox workspace-write`; `full-access` maps to `--sandbox danger-full-access --ask-for-approval never` and must never be used without explicit user permission.
- Claude profiles mirror the Codex vocabulary: `read-only` maps to `--permission-mode plan` and is the safety profile to choose (also the `default`); `workspace-write` maps to `--permission-mode acceptEdits`; `full-access` maps to `--dangerously-skip-permissions` (≡ `bypassPermissions`) and must never be used without explicit user permission because it bypasses all permission prompts.
- Cursor mirrors the Codex/Claude triad (`read-only` → `--mode ask`, `workspace-write` → `--sandbox enabled`, `full-access` → `--force --sandbox disabled`) plus a `plan` tier (`--mode plan`); its `default` is `--mode ask`.
- Antigravity (`agy`) has only `workspace-write` (the same as its `default`: no extra args) and `full-access` (`--dangerously-skip-permissions`). With no mode argument it starts in the user's saved agent mode, Auto by default: Auto edits files and runs commands that it judges safe without asking, so do not expect an approval prompt. It has no `read-only` profile: `--mode plan` asks for approval before it acts but does not block writes, and `agy -p` can write files.
- `interrupt` sends `Escape` to `claude` on both surfaces: one press stops a running turn, and no press quits an idle session. Two fast presses on an idle session open Claude's Rewind menu; a prompt sent while this menu is open can be lost, and one more `Escape` (`tmux-tools escape`) closes it.
- `agy` surface values (validated on agy 1.6.3): bracketed paste is enabled; `interrupt` sends `Escape`, which does not quit an idle `agy`; `--resume <uuid>` runs `agy --conversation <uuid>`, and an unknown UUID starts a new conversation with a warning instead of failing; the floor is 16×9.
- Be explicit with `--access`. The registry chooses an agent's `default` profile when present, otherwise the first configured profile by name; the built-in Codex and Claude profiles do not define a `default`.
- Agent profiles are deep-merged from `~/.config/tmux-tools/agents.toml`, so users can override built-ins or add their own agents.

## Format Flags

Use `--format concise|json|raw`. `concise` is the default and strips ANSI, trims trailing blank lines, and collapses repeated idle-prompt/duplicate lines for agent-readable output. `json` is the intended path for programmatic consumption and includes structured fields for targets, names, output, durations, and exit status where relevant. `raw` prints the underlying tmux capture/output with minimal processing and is best for debugging.

## Targeting

`--target <name|id>` accepts a registered name, a pane id like `%3`, or a window id like `@7` whose active pane will be used. Registered metadata lives directly on tmux pane user options: `@tt-name`, `@tt-agent`, `@tt-access`, `@tt-launched-at`, and `@tt-cwd` (the cwd at launch time, used by destructive verbs to scope to caller-created panes). With no target, the smart default is the current pane when inside tmux; outside tmux it creates or uses the managed `tmux-tools` session and chooses its most recently active pane. `--session` and `--window` scope that smart default for pane verbs that resolve existing targets. `launch` creates a new pane/window according to its launch rules; do not use `--target` to choose a launch destination.
