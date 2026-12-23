---
id: ISSUE-261222-0718-01
kind: issue
category: enhancement
status: done
claimed_by: implement-issue@agentmac
claimed_at: 2026-12-23T05:09:50Z
brief_contract: agent-brief.v3
context: tmux-tools
terms: [Agent profile, Surface, busy_regex, Floor, Validated version]
summary: the built-in agy surface declares resume, a busy pattern, a measured floor and a Validated version, and the docs describe agy plan mode correctly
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
      clause: p3-state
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
      record: PRD-260801-0656-01
---
## Agent Brief

**Outcome and scope:** The built-in `agy` `default` surface declares its resume syntax, a `busy_regex`, its paste and interrupt behavior, a Floor, and a Validated version, all measured on the installed `agy` CLI. README.md and SKILL.md describe its access modes as they are.

**Required sources:** PRD-260918-0323-01 P2 (surface fields), P3 (Pane state), P5 (interrupt), P6 (resume), P8 (measurement and stamp); PRD-260801-0656-01 § Floor: per surface, in the registry.

**Current observable:** `spawn-agent agy --resume <id>` has no resume syntax to use. `agy` ships only a `ready_regex` and takes the default 58×16 floor. The docs say that `agy` has no interactive read-only mode, but `agy --mode plan` exists.

**Required change:**
- The surface maps `--resume <id>` to `agy --conversation <id>` and accepts only a canonical UUID.
- The surface declares a `busy_regex` that matches the footer line starting with `esc to cancel`, and not the same words elsewhere on the screen. The footer of an approval prompt starts with the same words and also shows `⚑`; the pattern does not match it, so an approval prompt stays `unknown` and Idle detection still ends `wait-idle`.
- The surface declares bracketed paste as enabled, `Escape` as the interrupt key, and no idle quit hazard. `C-c` is not used: after one `C-c` at idle, a second one quits `agy`.
- The surface declares `min_cols = 16` and `min_rows = 9`, as PRD-260801-0656-01 § Floor lists them.
- `tt-vendor-smoke` checks `agy.default` under P8, and `validated_version` records the version that passed.
- README.md, SKILL.md, and the `agy` comments in the built-in registry state these facts:
  - `agy` without a mode argument starts in the user's saved agent mode, which is Auto by default. Auto edits files and runs commands that it judges safe without asking, so the `default` and `workspace-write` profiles are not approval-gated.
  - `--mode plan` asks for approval before it acts and does not block writes, so `agy` still has no `read-only` access profile.
  - `agy -p` can write files. The "guaranteed no-write run" text is removed.
- README.md states the `agy` floor, busy pattern, interrupt key, resume syntax, Validated version, and smoke coverage. It also states that an unknown conversation UUID starts a new conversation with a warning.

**Acceptance:**
- [ ] Given a canonical UUID, when `spawn-agent agy --resume <uuid>` runs against a stub `agy`, then the stub receives `--conversation <uuid>`, observable in the stub's recorded arguments.
- [ ] Given `--resume not-a-uuid`, when `spawn-agent agy` runs, then it exits non-zero and `tmux-tools list` shows no new pane.
- [ ] Given a tmux pane on the `agy` surface that shows an unchanged screen with the `esc to cancel` footer, when `wait-idle --idle-seconds 1 --timeout 4 --format json` runs, then it reports `completion_source: timeout`.
- [ ] Given the same pane with the `? for shortcuts` footer and a conversation line above it that starts with `esc to cancel`, when `wait-idle --format json` runs, then it reports `reason: ready_matched`.
- [ ] Given a tmux pane on the `agy` surface that shows an unchanged approval prompt whose footer starts with `esc to cancel` and shows `⚑ 1 needs you`, when `wait-idle --idle-seconds 1 --timeout 10 --format json` runs, then it ends with `completion_source: screen_idle` before the timeout.
- [ ] Given an `agy` pane one column or one row below the declared floor, when `status --format json` runs on tmux, then `below_floor` is `true`; at the floor it is `false`.
- [ ] Given the installed `agy`, when `tt-vendor-smoke agy.default` runs, then it prints `RESULT: PASS` and the version equals the surface's `validated_version`; it fails when a declared pattern, paste capability, or idle quit hazard differs from the live CLI.
- [ ] Given a live `agy` pane that is generating, when `tmux-tools interrupt --format json` runs, then it reports `key: "Escape"`, the turn stops, `agy` keeps running, and `wait-idle --format json` reports `reason: ready_matched`.
- [ ] Given README.md and SKILL.md, when their `agy` text is read, then it states the access facts and surface values in Required change, and no text calls an `agy` profile approval-gated, calls `agy -p` a no-write run, or calls the `agy` surface unvalidated.

**Verification and release:** The default suite passes. On the signed-in `agy` CLI, in a folder that `agy` trusts, the implementer runs the `agy.default` smoke and the live interrupt check, shows that `ready_regex` matches at 15 columns and fails at 14 and matches at 8 rows, and shows that `spawn-agent agy --resume <uuid>` opens that existing conversation. If the width result differs on the installed version, stop and return the issue to triage. The results gate closure and go in the closing report. Release as the next minor version and install it.

**Out of scope:** a `read-only` access profile for `agy`; the separate `gemini` CLI; a skill that drives `agy`; the `cursor` profile; the user's `~/.config/tmux-tools/agents.toml`.

## Context Pack — canonical at claim (2026-12-23T05:09:50Z)

**Contract approval:** `claim-20261223T050950Z` · canonical · revision check complete

**Issue binding:** `tmux-tools:ISSUE-261222-0718-01` · revision `11185e49efd5d3045911cc5ce112b2a1e4423f62` · sha256 `083f337596048113586b48034e125f9ddba74951443c22e1ee43463cbf10175c`

**Required source objects:**
- `tmux-tools:PRD-260801-0656-01` · revision `c55c91ff5948dd6b16c9628f3f4e79b613be37d1` · sha256 `ce483246abd56abd73950940065fb83c2412154bfde9d7388eac1655f3d45fb8` · `objects/ce483246abd56abd73950940065fb83c2412154bfde9d7388eac1655f3d45fb8.md`
- `tmux-tools:PRD-260918-0323-01#p2-surface` · revision `c55c91ff5948dd6b16c9628f3f4e79b613be37d1` · sha256 `89e022e32cffd813184bc0c6e201a2e28a09fa2312ddf3c7d27c2898edd794d0` · `objects/89e022e32cffd813184bc0c6e201a2e28a09fa2312ddf3c7d27c2898edd794d0.md`
- `tmux-tools:PRD-260918-0323-01#p3-state` · revision `c55c91ff5948dd6b16c9628f3f4e79b613be37d1` · sha256 `5a416456cdbf417d93cf1cf17af464fbffe97c0511e3dcac6f472eb9ac9d0435` · `objects/5a416456cdbf417d93cf1cf17af464fbffe97c0511e3dcac6f472eb9ac9d0435.md`
- `tmux-tools:PRD-260918-0323-01#p5-interrupt` · revision `c55c91ff5948dd6b16c9628f3f4e79b613be37d1` · sha256 `93a3ad0c6dbb6f2d5d789705ce3553cc2e325ea347ea6a1a55d50b4a9766297c` · `objects/93a3ad0c6dbb6f2d5d789705ce3553cc2e325ea347ea6a1a55d50b4a9766297c.md`
- `tmux-tools:PRD-260918-0323-01#p6-resume` · revision `c55c91ff5948dd6b16c9628f3f4e79b613be37d1` · sha256 `e90bf434162cb4c6fec5dadce8855712f30be73c4c16fe34c0ee1dd90ad102e9` · `objects/e90bf434162cb4c6fec5dadce8855712f30be73c4c16fe34c0ee1dd90ad102e9.md`
- `tmux-tools:PRD-260918-0323-01#p8-smoke` · revision `c55c91ff5948dd6b16c9628f3f4e79b613be37d1` · sha256 `e073a2a24ce3b5d9f9a1da38858e4f693c2f3ed2ce9a45c7698f024c39ca8bb2` · `objects/e073a2a24ce3b5d9f9a1da38858e4f693c2f3ed2ce9a45c7698f024c39ca8bb2.md`

**Bundle manifest:** `.planning-contracts/bundles/ISSUE-261222-0718-01/manifest.json`

**Test seam:** the CLI: recorded arguments of a stub `agy`, stdout and exit code of `spawn-agent`, `list`, `wait-idle`, `status` and `interrupt` on tmux, and the `tt-vendor-smoke agy.default` result

## Code Review

Review: `issue-261222-0718-01-code-review-20261223-054422.md` — Outcome: ACCEPTED

Scope proposal, not fixed:
- CODEX-1 — CHANGE: make `tt-vendor-smoke` press the declared interrupt key repeatedly at idle, so that a surface whose key quits on the second press (as `C-c` does on `agy`) cannot declare `quit_when_idle = false`. OWNER: maintainer.

## Resolution

- Commit: `feat: the built-in agy surface declares resume, a busy pattern, a measured floor and a Validated version (ISSUE-261222-0718-01)`
- ROUTE: claude — deepseek-suspended (code-primary registry and smoke change with supporting docs); TDD: red-green at the CLI seam.
- Review: Claude and Codex reviewers; one correction batch, all findings verified fixed. Outcome ACCEPTED. One scope proposal for the maintainer (CODEX-1, `## Code Review`).
- Mutation check: every added or changed test fails without the value it protects and passes with it.
- Suite: `cargo test --workspace --features test-fixtures` run in parallel parts, plus the `tt-vendor-smoke` unit tests — PASS, 656 passed, 0 failed.
- Live checks on agy 1.6.3 (agy updated itself from 1.6.2 during the first runs; all measurements were repeated):
  - `tt-vendor-smoke agy.default`: RESULT: PASS; it fails for a wrong ready pattern, busy pattern, paste capability, or idle quit hazard.
  - `interrupt` while generating: `key: "Escape"`, the turn stops, agy keeps running, then `ready_matched`.
  - `ready_regex` matches at 15 columns, fails at 14, and matches at 8 rows; `below_floor` is false at 16×9 and true at 15×9 and 16×8.
  - `spawn-agent agy --resume <uuid>` opens the existing conversation; an unknown UUID gives a warning and a new conversation.
  - Not measured on 1.6.3: the approval prompt footer. Triage captured it on 1.6.2: `⚑` stays visible at each width from 100 to 10 columns.
- Release: 0.13.0, installed with `cargo install --path .`; no tag and no push.
- Environment context: /tmp/env-context-0718-01.md sha256=37021a154a63faeba9377bd0e173cdb4006b9385c8f594b29d0b533eaba5c1d2; no ENVIRONMENT_CONFLICT
- Date: 2026-12-23
