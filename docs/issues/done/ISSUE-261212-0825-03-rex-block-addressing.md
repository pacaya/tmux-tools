---
id: ISSUE-261212-0825-03
kind: issue
category: bug
status: done
claimed_by: implement-issue@agentmac
claimed_at: 2026-12-14T09:12:28Z
brief_contract: agent-brief.v3
context: tmux-tools
summary: Rex calls address every block with -s <block id>, one-block lookups use block inspect, and a new block falls back to the calling block's session
terms: [Rex block, Target]
contract:
  schema: planning-contracts.record.v1
  clauses:
    - id: acceptance
      heading: Agent Brief
  references:
    - relation: requires
      repository: tmux-tools
      record: PRD-261212-0226-01
      clause: p3-addressing
    - relation: requires
      repository: tmux-tools
      record: PRD-261212-0226-01
      clause: contracts
    - relation: requires
      repository: tmux-tools
      record: PRD-261112-2108-01
      clause: p2-selection
    - relation: requires
      repository: tmux-tools
      record: PRD-261112-2108-01
      clause: p3-placement
    - relation: requires
      repository: tmux-tools
      record: PRD-261112-2108-01
      clause: p4-registration
    - relation: requires
      repository: tmux-tools
      record: PRD-261112-2108-01
      clause: p6-state
    - relation: requires
      repository: tmux-tools
      record: PRD-261112-2108-01
      clause: p7-other-verbs
    - relation: requires
      repository: tmux-tools
      record: PRD-261107-0825-01
      clause: p4-registration
    - relation: requires
      repository: tmux-tools
      record: PRD-261108-0447-01
      clause: p2-launcher
    - relation: implementation_after
      repository: tmux-tools
      record: ISSUE-261212-0825-01
---
## Agent Brief

**Outcome and scope:** On Rex, tmux-tools reaches a block in any session, finds one block in one call, and places a new block in the calling block's session when no other source gives one. Owns PRD-261212-0226-01 P3 and the revised PRD-261112-2108-01 P2.3, P3.1, and P6.5 (`api_revision` floor 37 for every verb).

**Required sources:** PRD-261212-0226-01 P3 and Contracts (Rex calls used); PRD-261112-2108-01 P2.3 (flags), P3.1 (session source), P4.3–P4.4 (listings that stay), P6.5 (revision floor), P7 (`status` `window`); PRD-261107-0825-01 P4.5 (dead and incomplete outcomes); PRD-261108-0447-01 P2.7 (Launcher fail-open).

**Current observable:** From a Rex terminal, `capture`, `status`, `prompt`, or `kill` on a registered block in another Rex session fails or reports it absent, because `rex … -b <block>` resolves only in the caller's session. A no-split `spawn-agent` or `launch` with only `REX_BLOCK` set exits 1 naming `REX_SESSION`. Each one-block lookup runs `rex ls` plus `rex block ls` for every session.

**Required change:**
- Every `rex` call that names a block passes `-s <block id>`.
- One-block lookups, including the check of one registered name's Pane record, use `rex block inspect -s <block> <block> --json`; `not found` means absent and makes the record `dead`; any other failure is an incomplete listing for that name.
- `rex ls`/`rex block ls` remain only for the `list` listing (P4.3) and P4.4 recovery.
- The session fallback and its stderr text per PRD-261112-2108-01 P3.1.
- `status` takes `window` (Rex P7.3) from the inspect answer's `block.window_id`.
- `tests/contract/fake_rex.py` resolves every block id it is given without `-s` (the `-b` value and positional ids such as `block close <id>`) only in the caller's session, else fails `not found`, and serves `block inspect -s <b> <b> --json` with `session_id` and `block.window_id`.
- The PRD-261112-2108-01 P6.5 floor: below `api_revision` 37 every verb exits 1, with no `rex` call other than `rex server status`, and stderr `rex api revision <n> is older than 37`; no listing fallback; `claude-teams` fails open per PRD-261108-0447-01 P2.7 with that text as `<reason>`. README's floor line follows.

**Acceptance:**
- [ ] Given a registered block in a session other than the caller's, when `capture`, `status --format json`, `prompt`, and `kill` target it by name, then each succeeds on that block and `kill` closes it and deletes its record, observable at the CLI and `list`.
- [ ] Given a block id that no session has, when `status --target <id>` runs in each output format, then it exits 1 with stderr that names the block id as not found, observable at the CLI.
- [ ] Given a fake server with `api_revision` 36, when `list`, `capture`, or `prompt` runs, then it exits 1 with stderr `rex api revision 36 is older than 37` and the fake `rex` log shows no `rex` call other than `server status`; with 37 the verbs proceed, observable at the CLI and the fake call log.
- [ ] Given `status --target <name>` on a live block, when it runs, then the fake `rex` log shows `block inspect` and no `rex ls` or `rex block ls`, observable at the fake call log.
- [ ] Given a registered name whose block inspect answers `not found`, when `capture --target <name>` runs, then it exits 1 with `no pane registered with name "<name>"` and the record is deleted; given an inspect that fails any other way, it exits 1 with `pane list incomplete: <name>` and the record stays, observable at the CLI and the registry directory.
- [ ] Given only `REX_BLOCK` set (no `REX_SESSION`, no `TMUX_TOOLS_REX_SESSION`), when `launch --name x --cmd true` runs with no split, then the block is created in the calling block's session; with none of the three set, it exits 1 naming `REX_SESSION`, `TMUX_TOOLS_REX_SESSION`, and `REX_BLOCK`, observable at the CLI.
- [ ] Given an ambiguous create, when P4.4 recovery runs, then it still lists the target session's blocks, observable at the existing P4.4 contract cases.

**Verification and release:** Default suite passes. The implementer runs `TMUX_TOOLS_LIVE_REX=1`, which captures and kills a pane in another Rex session; it gates closure and its result goes in the closing report. Released by ISSUE-261212-0825-05.

**Out of scope:** `idempotency_key`; `resume_command`; wait rules.

## Context Pack — canonical at claim (2026-12-14T09:12:28Z)

**Contract approval:** `dispatch-20261213T232754Z` · canonical · revision check complete

**Issue binding:** `tmux-tools:ISSUE-261212-0825-03` · revision `0d22dbd5247b253a97fbcd9d0bf18902f97e0613` · sha256 `2bebb7d7ac62be73dcd1ce397a6df999db877b32c238a347f666b642d4b1923c`

**Required source objects:**
- `tmux-tools:PRD-261107-0825-01#p4-registration` · revision `fd1e8a784d127631d0dbb5015a9b361647151efa` · sha256 `4f3186b44eac6fb0216ee87b1f469f422617cadb577ee7033ab286156b50986c` · `objects/4f3186b44eac6fb0216ee87b1f469f422617cadb577ee7033ab286156b50986c.md`
- `tmux-tools:PRD-261108-0447-01#p2-launcher` · revision `fd1e8a784d127631d0dbb5015a9b361647151efa` · sha256 `6b2eb1fbd83eaa40af4b96d98442b69f4cdcc43c00acbde2a864611d425c035c` · `objects/6b2eb1fbd83eaa40af4b96d98442b69f4cdcc43c00acbde2a864611d425c035c.md`
- `tmux-tools:PRD-261112-2108-01#p2-selection` · revision `fd1e8a784d127631d0dbb5015a9b361647151efa` · sha256 `8e55b9e1fbf82f8d97489019e397315a79ec9161d3cd5140d7f5b6262a168cce` · `objects/8e55b9e1fbf82f8d97489019e397315a79ec9161d3cd5140d7f5b6262a168cce.md`
- `tmux-tools:PRD-261112-2108-01#p3-placement` · revision `fd1e8a784d127631d0dbb5015a9b361647151efa` · sha256 `4d112d39cd548f9bd66e9d149a6531b0d10ab61ea93091506dd26ca8320fcdb0` · `objects/4d112d39cd548f9bd66e9d149a6531b0d10ab61ea93091506dd26ca8320fcdb0.md`
- `tmux-tools:PRD-261112-2108-01#p4-registration` · revision `fd1e8a784d127631d0dbb5015a9b361647151efa` · sha256 `f59ba84f31b4143198dd99006c67bfefdcb7a599a2f792dfd9fbe0bb985fe164` · `objects/f59ba84f31b4143198dd99006c67bfefdcb7a599a2f792dfd9fbe0bb985fe164.md`
- `tmux-tools:PRD-261112-2108-01#p6-state` · revision `fd1e8a784d127631d0dbb5015a9b361647151efa` · sha256 `4d5b12b07f1a9c096134dbde3227de3dcf28d356d8c10c39c6b1b8611f565447` · `objects/4d5b12b07f1a9c096134dbde3227de3dcf28d356d8c10c39c6b1b8611f565447.md`
- `tmux-tools:PRD-261112-2108-01#p7-other-verbs` · revision `fd1e8a784d127631d0dbb5015a9b361647151efa` · sha256 `21db28486cf4c2be88534fdc34f41395d01caa008bcf4b706c84e640c0481031` · `objects/21db28486cf4c2be88534fdc34f41395d01caa008bcf4b706c84e640c0481031.md`
- `tmux-tools:PRD-261212-0226-01#contracts` · revision `fd1e8a784d127631d0dbb5015a9b361647151efa` · sha256 `70a4f41841d4e42d5dac0a2857b1e8a7ca51d3b1ea5c18c54778e8645d3c4ef3` · `objects/70a4f41841d4e42d5dac0a2857b1e8a7ca51d3b1ea5c18c54778e8645d3c4ef3.md`
- `tmux-tools:PRD-261212-0226-01#p3-addressing` · revision `fd1e8a784d127631d0dbb5015a9b361647151efa` · sha256 `907ff49128d58d47a322fae2aa82df6ca9f34d74cd252578ce8db0619cbaa051` · `objects/907ff49128d58d47a322fae2aa82df6ca9f34d74cd252578ce8db0619cbaa051.md`

**Bundle manifest:** `.planning-contracts/bundles/ISSUE-261212-0825-03/manifest.json`

**Test seam:** tmux-tools CLI (`capture`, `status`, `prompt`, `kill`, `list`, `launch`, `spawn-agent`, `claude-teams`) against `tests/contract/fake_rex.py` and its call log; registry directory

## Code Review

Review: `issue-261212-0825-03-code-review-20261214-095500.md` — Outcome: ACCEPTED

## Triage Notes

- 2026-12-13: `needs-info`; 2026-12-13: maintainer answered inspect-revision (floor 37, no fallback) and the absent-block report (exit 1, stderr names the block id); back to `needs-triage`, then `ready-for-agent`.

## Resolution

- Commit: `fix: Rex calls address every block with -s <block id>, one-block lookups use block inspect, and a new block falls back to the calling block's session (ISSUE-261212-0825-03)`
- Route: `claude — deepseek-suspended` (Rust code-primary bug fix; Opus, effort medium). TDD: red-green at the tmux-tools CLI against `tests/contract/fake_rex.py` and its call log, plus the registry directory.
- Review: dual review (Claude + Codex) — Outcome: ACCEPTED after 1 correction batch (1 finding retained and verified fixed, 1 dismissed); see `docs/issues/code-reviews/issue-261212-0825-03-code-review-20261214-095500.md`.
- Suite: PASS — `cargo test --workspace --features test-fixtures` 612 passed, 0 failed; `cargo fmt --check` and `cargo clippy --all-targets` clean.
- Live Rex (closure gate): `TMUX_TOOLS_LIVE_REX=1 cargo test --features test-fixtures --test integration rex_contract::rex_live_contract_suite` on the final tree (TMUX unset), Rex 1.0.2-preview.2, api_revision 37 — pass; "PRD-261212-0226-01 P3 capture and kill of block … in session:01a27274-… : ok"; "P8.6 teardown: no block of the run is left: ok".
- Pre-existing, outside this diff: `TT_TEST_REX=1 rex_private_server_contract_suite` fails at `tests/contract/rex.rs` ~3489 because it calls `rex --timeout 500us run` directly and expects no exit 4; Rex 1.0.2-preview.2 exits 4 on that connect timeout. tmux-tools is not in that call.
- Environment context: /tmp/claude-cli-env-rex-follow-ups.md sha256=ef2b744601ecc407242f2d01ba89d3293a0c20ea53021fee0b87a46b6d6cb107
- Date: 2026-12-14 (UTC)
