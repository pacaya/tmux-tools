---
id: ISSUE-261229-0945-01
kind: issue
category: enhancement
status: done
claimed_by: implement-issue@agentmac
claimed_at: 2026-12-29T09:53:34Z
brief_contract: agent-brief.v3
context: tmux-tools
terms: [Surface, Validated version]
summary: tt-vendor-smoke reports a difference between a surface's validated_version and the installed agent version as information, and only a failed check fails the smoke
contract:
  schema: planning-contracts.record.v1
  clauses:
    - id: acceptance
      heading: Agent Brief
  references:
    - relation: requires
      repository: tmux-tools
      record: PRD-260918-0323-01
      clause: p8-smoke
    - relation: requires
      repository: tmux-tools
      record: PRD-260918-0323-01
      clause: verification
---
## Agent Brief

**Outcome and scope:** `tt-vendor-smoke` passes on an agent version that differs from the surface's `validated_version` when all other checks pass, and its output names both versions.

**Required sources:** PRD-260918-0323-01 P8 (what the smoke checks, the stamp, and when the smoke runs), Verification and release (test seams, release).

**Current observable:** When the installed version differs from the stamp, `tt-vendor-smoke` prints `RESULT: FAIL` although every behaviour check passes.

**Required change:**
- A version difference is an `INFO` line that names the stamp and the installed version. It does not count as a failure.
- A surface without a stamp, and an agent whose `--version` cannot run or fails, still fail the smoke.
- README.md and the smoke's own description state that a version difference is reported and does not fail the smoke.
- The comments in the built-in registry that tell the reader to run the smoke and stamp again when an agent changes agree with P8.

**Acceptance:**
- [ ] Given a surface whose stamp differs from the installed version, when the smoke's version check runs, then it reports no failure, observable in the `tt-vendor-smoke` tests.
- [ ] Given a surface without a stamp, or an agent whose `--version` fails, when the smoke's version check runs, then it reports a failure, observable in the `tt-vendor-smoke` tests.
- [ ] Given an installed `agy` whose version differs from its stamp, when `tt-vendor-smoke agy.default` runs and every other check passes, then it prints an `INFO` line with both versions and `RESULT: PASS`, observable at the smoke output.
- [ ] Given README.md, when its text on the smoke is read, then it states that a version difference is reported and does not fail the smoke, observable in the file.

**Verification and release:** `cargo test --workspace --features test-fixtures` and `cargo test --features vendor-smoke --bin tt-vendor-smoke` pass. The implementer runs the `agy` smoke on the signed-in CLI, in a folder that it trusts, and puts the result in the closing report; it gates closure. No separate release; the smoke is not part of the installed tool.

**Out of scope:** every surface value and stamp; the other smoke checks; the rule that a flat surface needs a stamp before it becomes the default.

## Context Pack — canonical at claim (2026-12-29T09:53:34Z)

**Contract approval:** `claim-20261229T095334Z` · canonical · revision check complete

**Issue binding:** `tmux-tools:ISSUE-261229-0945-01` · revision `7557a0c119d9c42f241ec63c200a690b34896fca` · sha256 `f5b6ae0eccf4afee6b9754950bc474d84721da708b10a2c27d3401a42b57f910`

**Required source objects:**
- `tmux-tools:PRD-260918-0323-01#p8-smoke` · revision `64aa2ea7e493d1e929a5e14e947d848712695a16` · sha256 `dc6d07660aa74b83c42c9f41dc4cea5e3a9cc798934128cb5c46ddea4353ce22` · `objects/dc6d07660aa74b83c42c9f41dc4cea5e3a9cc798934128cb5c46ddea4353ce22.md`
- `tmux-tools:PRD-260918-0323-01#verification` · revision `64aa2ea7e493d1e929a5e14e947d848712695a16` · sha256 `095d78b3194a7b9cd5302f8caed381956a06aa69e14ff6271c5dd38499565566` · `objects/095d78b3194a7b9cd5302f8caed381956a06aa69e14ff6271c5dd38499565566.md`

**Bundle manifest:** `.planning-contracts/bundles/ISSUE-261229-0945-01/manifest.json`

**Test seam:** the version check in the `tt-vendor-smoke` tests; the `tt-vendor-smoke agy.default` output; the README.md text

## Code Review

Outcome: ACCEPTED — no findings

## Provenance

| Role | Harness | Model | Effort | Session | Findings (reported / kept / only this reviewer) |
|---|---|---|---|---|---|
| implementer | Claude Code 2.1.358 | claude-opus-5-6 | medium | a56b80ba-1e93-40a9-99c5-9614c38ee946 / agent ab48d36add9082ac1 | – |
| reviewer | Claude Code 2.1.358 | claude-opus-5-6 | high | c94f65e3-67d9-47df-983f-dcb3eb6a4c2a | 0 / 0 / 0 |
| reviewer | Codex 0.180.0 | gpt-6.2-sol | high | 01a2c13c-7c29-76c3-b143-688cd5d6a243 | 0 / 0 / 0 |
| adjudicator | Claude Code 2.1.358 | claude-opus-5-6 | medium | a56b80ba-1e93-40a9-99c5-9614c38ee946 | – |

## Resolution

- Commit: `feat: tt-vendor-smoke reports a version difference as information, and only a failed check fails the smoke (ISSUE-261229-0945-01)`
- ROUTE: claude — deepseek-suspended (code-primary smoke change with supporting docs and comments); TDD: red-green at the smoke version check.
- Review: Claude and Codex reviewers, no findings; no correction batch. Outcome ACCEPTED.
- Mutation check: the five new version-check tests fail with the related production line reverted or mutated, and pass with the change.
- A `--version` that prints no version number, or a stamp without one, still fails the smoke, as before: there are no two versions to compare.
- Suite: `cargo test --workspace --features test-fixtures` run in parallel parts (650), plus the `tt-vendor-smoke` unit tests (14) — PASS, 664 passed, 0 failed. `live_claude_spawns_a_teammate_with_no_refusal_outside_the_fixture` returns early without `TMUX_TOOLS_LIVE_CLAUDE=1`, so it checked nothing in this run.
- Live check: `tt-vendor-smoke agy.default` on agy 1.6.5, stamp `agy 1.6.3`, exit code 0 (log: `/Users/Shared/Data/agent-tmp/run-0945-01/agy-default-smoke.log`):
  - `INFO validated_version "agy 1.6.3" differs from live "1.6.5" (reported, not failed)`
  - the six other checks PASS; `RESULT: PASS`
- Release: none; no push.
- Environment context: /Users/Shared/Data/agent-tmp/env-context-0945-01.md sha256=1b4a898e7c1c32985f9cb84a92ea7db748e4bc5bc400c9c9bad1312122fd7df1; no ENVIRONMENT_CONFLICT
- Date: 2026-12-29
