---
id: ISSUE-261227-2126-01
kind: issue
category: bug
status: ready-for-agent
brief_contract: agent-brief.v3
context: tmux-tools
terms: [Surface, Validated version]
summary: tmux-tools interrupt sends Escape to claude, so that two fast calls cannot close an idle session, and the vendor smoke tests an immediate second press of the interrupt key on an idle agent
contract:
  schema: planning-contracts.record.v1
  clauses:
    - id: acceptance
      heading: Agent Brief
  references:
    - relation: requires
      repository: tmux-tools
      record: PRD-260918-0323-01
      clause: p2-surface
    - relation: requires
      repository: tmux-tools
      record: PRD-260918-0323-01
      clause: p5-interrupt
    - relation: requires
      repository: tmux-tools
      record: PRD-260918-0323-01
      clause: p6-resume
    - relation: requires
      repository: tmux-tools
      record: PRD-260918-0323-01
      clause: p8-smoke
    - relation: requires
      repository: tmux-tools
      record: PRD-260918-0323-01
      clause: verification
    - relation: requires
      repository: tmux-tools
      record: ADR-260919-0146-01
      clause: claude-rich-launch
---
## Agent Brief

**Outcome and scope:** Two fast `tmux-tools interrupt` calls do not close an idle `claude` session on the `rich` or `flat` surface, and `tt-vendor-smoke` fails for a surface that declares no quit hazard when an immediate second press of its interrupt key quits the idle agent.

**Required sources:** PRD-260918-0323-01 P2 (interrupt key and quit hazard are surface fields), P5 (interrupt never quits a pane it meant to interrupt), P6 (resume syntax), P8 (smoke checks and stamp), Verification and release (re-stamp when an agent's version changes, release); ADR-260919-0146-01 § Claude rich surface launch (what the smoke measures on `rich`).

**Current observable:**
- Both `claude` surfaces send `C-c` and declare `quit_when_idle = false`. Two `C-c` presses without a pause close an idle Claude session.
- `tt-vendor-smoke` presses the key one time, so it passes both surfaces.

**Required change:**
- The built-in `claude` `rich` and `flat` surfaces declare `Escape` as the interrupt key and keep `quit_when_idle = false`.
- The smoke's quit check sends the declared key two times to an idle agent, the second time immediately after the first. The agent counts as quitting when it exits after either press. The check compares that result with `quit_when_idle`. On every surface, the checks after the quit check start from the agent's normal input box, with no menu open from the second press.
- The `validated_version` of both `claude` surfaces names the installed version after the smoke passes. Before the `flat` stamp moves, confirm its resume syntax on that version; the smoke confirms it only for `rich`.
- README.md and SKILL.md state that `interrupt` sends `Escape` to `claude`, that two fast presses on an idle session open the Rewind menu, that a prompt sent while this menu is open can be lost, and that one more `Escape` closes it. README.md describes the second press in the smoke.

**Acceptance:**
- [ ] Given an idle session with one finished turn on each `claude` surface, when `tmux-tools interrupt` runs two times without a pause, then the session stays open, and after one more `Escape` it answers a new prompt, observable in the pane.
- [ ] Given a `claude` pane on each surface that is generating, when `tmux-tools interrupt` runs one time, then the turn stops and the session stays open, observable in the pane.
- [ ] Given an idle agent that quits only on an immediate second press and a surface that declares `quit_when_idle = false`, when the smoke's quit check runs, then it reports a failure, observable in the `tt-vendor-smoke` tests.
- [ ] Given the installed `claude`, when `tt-vendor-smoke claude.rich claude.flat` runs, then it prints `RESULT: PASS` and the version equals both `validated_version` stamps, observable at the smoke output.
- [ ] Given the installed `codex` and `agy`, when `tt-vendor-smoke codex.default agy.default` runs, then the quit check passes for both surfaces and the large-paste check passes for `agy.default`, observable at the smoke output.
- [ ] Given an existing `claude` session, when `spawn-agent claude --surface flat --resume <id>` runs with its identifier, then that session opens, observable in the pane.

**Verification and release:** `cargo test --workspace --features test-fixtures` and `cargo test --features vendor-smoke --bin tt-vendor-smoke` pass. The implementer runs the smokes and the live checks on the signed-in CLIs, in a folder that they trust, and puts the results in the closing report; they gate closure. The implementer dismisses the Codex update question without an update. If `Escape` does not stop a turn or two presses close the session on the installed `claude`, stop and return the issue to triage. Release as the next version and install it.

**Out of scope:** the `dsh` surfaces and the `codex` stamp (ISSUE-261223-0918-01); the `agy` stamp; the `cursor` surface; the refusal rules of `interrupt`; the key for panes without a surface; the user's `~/.config/tmux-tools/agents.toml`.
