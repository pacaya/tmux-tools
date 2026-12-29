---
id: ISSUE-261227-2126-01
kind: issue
category: bug
status: done
claimed_by: implement-issue@agentmac
claimed_at: 2026-12-29T09:15:58Z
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

## Context Pack — canonical at claim (2026-12-29T09:15:58Z)

**Contract approval:** `claim-20261229T091558Z` · canonical · revision check complete

**Issue binding:** `tmux-tools:ISSUE-261227-2126-01` · revision `ce832740567e88ef537cc89c1db8c8bfec322d74` · sha256 `34297400efa053cd9865a7bffd72d34865306ede3ce1023afaba4ffebebab139`

**Required source objects:**
- `tmux-tools:ADR-260919-0146-01#claude-rich-launch` · revision `f4bbcae2e38db7448562a4f8b1f35ba76d871a5f` · sha256 `cff22f618ced30fbd3b0c05b7973df97382a5168dbc0fac4243ee4b912485c7f` · `objects/cff22f618ced30fbd3b0c05b7973df97382a5168dbc0fac4243ee4b912485c7f.md`
- `tmux-tools:PRD-260918-0323-01#p2-surface` · revision `f4bbcae2e38db7448562a4f8b1f35ba76d871a5f` · sha256 `89e022e32cffd813184bc0c6e201a2e28a09fa2312ddf3c7d27c2898edd794d0` · `objects/89e022e32cffd813184bc0c6e201a2e28a09fa2312ddf3c7d27c2898edd794d0.md`
- `tmux-tools:PRD-260918-0323-01#p5-interrupt` · revision `f4bbcae2e38db7448562a4f8b1f35ba76d871a5f` · sha256 `93a3ad0c6dbb6f2d5d789705ce3553cc2e325ea347ea6a1a55d50b4a9766297c` · `objects/93a3ad0c6dbb6f2d5d789705ce3553cc2e325ea347ea6a1a55d50b4a9766297c.md`
- `tmux-tools:PRD-260918-0323-01#p6-resume` · revision `f4bbcae2e38db7448562a4f8b1f35ba76d871a5f` · sha256 `e90bf434162cb4c6fec5dadce8855712f30be73c4c16fe34c0ee1dd90ad102e9` · `objects/e90bf434162cb4c6fec5dadce8855712f30be73c4c16fe34c0ee1dd90ad102e9.md`
- `tmux-tools:PRD-260918-0323-01#p8-smoke` · revision `f4bbcae2e38db7448562a4f8b1f35ba76d871a5f` · sha256 `e073a2a24ce3b5d9f9a1da38858e4f693c2f3ed2ce9a45c7698f024c39ca8bb2` · `objects/e073a2a24ce3b5d9f9a1da38858e4f693c2f3ed2ce9a45c7698f024c39ca8bb2.md`
- `tmux-tools:PRD-260918-0323-01#verification` · revision `f4bbcae2e38db7448562a4f8b1f35ba76d871a5f` · sha256 `2e89db6a98088efbeef85354abd3e2f9cb702f71d0c69e5935d22c531a5b0715` · `objects/2e89db6a98088efbeef85354abd3e2f9cb702f71d0c69e5935d22c531a5b0715.md`

**Bundle manifest:** `.planning-contracts/bundles/ISSUE-261227-2126-01/manifest.json`

**Test seam:** the quit check in the `tt-vendor-smoke` tests; the pane of a live `claude` session driven by the `tmux-tools` CLI; the `tt-vendor-smoke` output

## Code Review

Outcome: ACCEPTED — no findings

## Provenance

| Role | Harness | Model | Effort | Session | Findings (reported / kept / only this reviewer) |
|---|---|---|---|---|---|
| implementer | Claude Code 2.1.358 | claude-opus-5-6 | medium | 0c38ea9e-4f4a-4b8f-a9ac-4ccbddbeaa00 / agent a3d3fb3f71401bcac | – |
| reviewer | Claude Code 2.1.358 | claude-opus-5-6 | high | 922afb2b-f80a-45f9-8597-a07f4ce2f614 | 0 / 0 / 0 |
| reviewer | Codex 0.180.0 | gpt-6.2-sol | high | 01a2c123-7032-7933-b6d4-a1dc8ad0d2b5 | 0 / 0 / 0 |
| adjudicator | Claude Code 2.1.358 | claude-opus-5-6 | medium | 0c38ea9e-4f4a-4b8f-a9ac-4ccbddbeaa00 | – |

## Resolution

- Commit: `fix: tmux-tools interrupt sends Escape to claude, and the vendor smoke presses the interrupt key twice; released as 0.13.1 (ISSUE-261227-2126-01)`
- ROUTE: claude — deepseek-suspended (code-primary registry and smoke change with supporting docs); TDD: red-green at the smoke quit check.
- Review: Claude and Codex reviewers, no findings; no correction batch. Outcome ACCEPTED.
- Mutation check: the three new quit-check tests and the changed declarations test fail without the change and pass with it.
- Suite: `cargo test --workspace --features test-fixtures` run in parallel parts (650), plus the `tt-vendor-smoke` unit tests (9) — PASS, 659 passed, 0 failed.
- Live checks on claude 2.1.358, `rich` and `flat` (logs in `/Users/Shared/Data/agent-tmp/run-2126-01/`):
  - Two fast `interrupt` calls on an idle session: the session stays open; after one more `Escape` it answers a new prompt.
  - One `interrupt` while generating: the turn stops and the session stays open.
  - `spawn-agent claude --surface flat --resume <id>` opens the session; confirmed before the `flat` stamp moved.
  - `tt-vendor-smoke claude.rich claude.flat`: RESULT: PASS, both stamps match. With the old `C-c` key it fails on both surfaces.
- `tt-vendor-smoke codex.default agy.default`: the quit check passes on both and the large paste passes on agy. The totals in the last runs are FAIL on out-of-scope stamps only: codex 0.180.0 against 0.168.0, and agy 1.6.5 against 1.6.3 (agy updated itself during the run).
- Seen one time, cause unknown: in the first codex smoke the generating turn never settled; it did not repeat in the second run.
- Release: 0.13.1, installed with `cargo install --path .`; no tag and no push.
- Environment context: /Users/Shared/Data/agent-tmp/env-context-2126-01.md sha256=bbb367ee4109c3c7b8ce93b010bb3b8834ff8fc4464d944656d99a9374514238; no ENVIRONMENT_CONFLICT
- Date: 2026-12-29
