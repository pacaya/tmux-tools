---
id: ISSUE-261212-0825-03
kind: issue
category: bug
status: needs-info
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
    - relation: implementation_after
      repository: tmux-tools
      record: ISSUE-261212-0825-01
---
## Agent Brief

**Outcome and scope:** On Rex, tmux-tools reaches a block in any session, finds one block in one call, and places a new block in the calling block's session when no other source gives one. Owns PRD-261212-0226-01 P3 and the revised PRD-261112-2108-01 P2.3 and P3.1.

**Required sources:** PRD-261212-0226-01 P3 and Contracts (Rex calls used); PRD-261112-2108-01 P2.3 (flags), P3.1 (session source), P4.3–P4.4 (listings that stay), P7 (`status` `window`); PRD-261107-0825-01 P4.5 (dead and incomplete outcomes).

**Current observable:** From a Rex terminal, `capture`, `status`, `prompt`, or `kill` on a registered block in another Rex session fails or reports it absent, because `rex … -b <block>` resolves only in the caller's session. A no-split `spawn-agent` or `launch` with only `REX_BLOCK` set exits 1 naming `REX_SESSION`. Each one-block lookup runs `rex ls` plus `rex block ls` for every session.

**Required change:**
- Every `rex` call that names a block passes `-s <block id>`.
- One-block lookups, including the check of one registered name's Pane record, use `rex block inspect -s <block> <block> --json`; `not found` means absent and makes the record `dead`; any other failure is an incomplete listing for that name.
- `rex ls`/`rex block ls` remain only for the `list` listing (P4.3) and P4.4 recovery.
- The session fallback and its stderr text per PRD-261112-2108-01 P3.1.
- `status` takes `window` (Rex P7.3) from the inspect answer's `block.window_id`.
- `tests/contract/fake_rex.py` resolves every block id it is given without `-s` (the `-b` value and positional ids such as `block close <id>`) only in the caller's session, else fails `not found`, and serves `block inspect -s <b> <b> --json` with `session_id` and `block.window_id`.
- Resolve `[OPEN: inspect-revision]` at triage.

**Acceptance:**
- [ ] Given a registered block in a session other than the caller's, when `capture`, `status --format json`, `prompt`, and `kill` target it by name, then each succeeds on that block and `kill` closes it and deletes its record, observable at the CLI and `list`.
- [ ] Given a block id that no session has, when `status --target <id>` runs, then it reports the pane absent, observable at the CLI.
- [ ] Given `status --target <name>` on a live block, when it runs, then the fake `rex` log shows `block inspect` and no `rex ls` or `rex block ls`, observable at the fake call log.
- [ ] Given a registered name whose block inspect answers `not found`, when `capture --target <name>` runs, then it exits 1 with `no pane registered with name "<name>"` and the record is deleted; given an inspect that fails any other way, it exits 1 with `pane list incomplete: <name>` and the record stays, observable at the CLI and the registry directory.
- [ ] Given only `REX_BLOCK` set (no `REX_SESSION`, no `TMUX_TOOLS_REX_SESSION`), when `launch --name x --cmd true` runs with no split, then the block is created in the calling block's session; with none of the three set, it exits 1 naming `REX_SESSION`, `TMUX_TOOLS_REX_SESSION`, and `REX_BLOCK`, observable at the CLI.
- [ ] Given an ambiguous create, when P4.4 recovery runs, then it still lists the target session's blocks, observable at the existing P4.4 contract cases.

**Verification and release:** Default suite passes. The implementer runs `TMUX_TOOLS_LIVE_REX=1`, which captures and kills a pane in another Rex session; it gates closure and its result goes in the closing report. Released by ISSUE-261212-0825-05.

**Out of scope:** `idempotency_key`; `resume_command`; wait rules.

## Triage Notes

**What we've established so far:**

- 2026-12-13: dispatch readiness found two unresolved maintainer choices; status `needs-info`.
- Live Rex 1.0.2-preview.2 (`api_revision` 37): `rex block inspect -s <b> <b> --json` returns `session_id` and `block.window_id`; a missing block exits 3 with `not found`. The Rex docs do not name the first revision that serves it.

**What we still need from you (@maintainer):**

- `[OPEN: inspect-revision]` (PRD-261212-0226-01 P3.4): below which `api_revision` does a one-block lookup fall back to the listing, or does the PRD-261112-2108-01 P6.5 floor rise for lookups?
- What does `status --target <block id>` report, in each output format, when no session has that block (exit code and stderr)?
