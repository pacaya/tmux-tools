---
id: ISSUE-261212-0825-04
kind: issue
category: enhancement
status: done
claimed_by: implement-issue@agentmac
claimed_at: 2026-12-14T10:05:04Z
brief_contract: agent-brief.v3
context: tmux-tools
summary: status and kill JSON report resume_command from Rex program_resume_records, read by kill before it closes the block
terms: [Resume command]
contract:
  schema: planning-contracts.record.v1
  clauses:
    - id: acceptance
      heading: Agent Brief
  references:
    - relation: requires
      repository: tmux-tools
      record: PRD-261212-0226-01
      clause: p1-definitions
    - relation: requires
      repository: tmux-tools
      record: PRD-261212-0226-01
      clause: p4-resume
    - relation: requires
      repository: tmux-tools
      record: PRD-261212-0226-01
      clause: contracts
    - relation: implementation_after
      repository: tmux-tools
      record: ISSUE-261212-0825-03
---
## Agent Brief

**Outcome and scope:** `status --format json` and `kill --format json` report `resume_command` per PRD-261212-0226-01 P4. Owns P4 only.

**Required sources:** PRD-261212-0226-01 P1 (Resume command), P4, Contracts (JSON results, Rex calls used).

**Current observable:** Neither result has a `resume_command` key; callers read the resume handle from the screen.

**Required change:**
- On Rex, read `rex block call -s <block> -b <block> program_resume_records`. Report the `command` array of the `chosen: true` record, trusted or not; `null` otherwise or on a failed read.
- `kill` reads it before it closes the block, and a failed read never stops the kill or fails `status`.
- tmux, Orca, and Herdr report `null`. Concise output is unchanged.

**Acceptance:**
- [ ] Given a Rex block whose chosen record has `untrusted_reason: wrapped` and `command: ["claude","--resume","<uuid>"]`, when `status --format json` and then `kill --format json` run, then both report that array, observable at the CLI.
- [ ] Given a failing `program_resume_records` call, when `kill --format json` runs, then the block is closed, the record deleted, and the result carries the key `resume_command` with value `null`; `status --format json` also carries the key with value `null` and exits 0, observable at the CLI and `list`.
- [ ] Given no chosen record, or a tmux, Orca, or Herdr pane, when `status --format json` runs, then the result carries the key `resume_command` with value `null`, observable at the CLI.

**Verification and release:** Default suite passes. The implementer runs `TMUX_TOOLS_LIVE_REX=1`, which kills a Claude pane whose `resume_command` holds `--resume <uuid>`; it gates closure and its result goes in the closing report. Released by ISSUE-261212-0825-05.

**Out of scope:** changing skills to consume `resume_command`; resume rules in the Rex config.

## Context Pack — canonical at claim (2026-12-14T10:05:04Z)

**Contract approval:** `dispatch-20261213T230852Z` · canonical · revision check complete

**Issue binding:** `tmux-tools:ISSUE-261212-0825-04` · revision `7173553739c94170f84ffddbcabd5e052f6ccf98` · sha256 `fdf79fdeab7c473a758de570dab95792be2916b28ec601b8b40e660409fc3550`

**Required source objects:**
- `tmux-tools:PRD-261212-0226-01#contracts` · revision `21435b3d74becb75d80446ffeee3f7d8b41804f4` · sha256 `70a4f41841d4e42d5dac0a2857b1e8a7ca51d3b1ea5c18c54778e8645d3c4ef3` · `objects/70a4f41841d4e42d5dac0a2857b1e8a7ca51d3b1ea5c18c54778e8645d3c4ef3.md`
- `tmux-tools:PRD-261212-0226-01#p1-definitions` · revision `21435b3d74becb75d80446ffeee3f7d8b41804f4` · sha256 `be75b42e0d4536ddd90718a2e837ad23940eda634f8118c8f0eb03b33426c6c1` · `objects/be75b42e0d4536ddd90718a2e837ad23940eda634f8118c8f0eb03b33426c6c1.md`
- `tmux-tools:PRD-261212-0226-01#p4-resume` · revision `21435b3d74becb75d80446ffeee3f7d8b41804f4` · sha256 `35f9fbd4bf57210021b9f7f12aa9d503b2bccfc71fe8a17cad38578754cf492f` · `objects/35f9fbd4bf57210021b9f7f12aa9d503b2bccfc71fe8a17cad38578754cf492f.md`

**Bundle manifest:** `.planning-contracts/bundles/ISSUE-261212-0825-04/manifest.json`

**Test seam:** tmux-tools CLI (`status --format json`, `kill --format json`, `list`) against `tests/contract/fake_rex.py` and its call log, plus the tmux, Orca, and Herdr fakes; live gate `TMUX_TOOLS_LIVE_REX=1`

## Code Review

Outcome: ACCEPTED — no findings

## Resolution

- Commit: `feat: status and kill JSON report resume_command from Rex program_resume_records, read by kill before it closes the block (ISSUE-261212-0825-04)`
- ROUTE: claude — deepseek-suspended (code-primary CLI behavior change; Opus, effort medium)
- TDD: red-green at the tmux-tools CLI (`status`/`kill --format json`, `list`) against `tests/contract/fake_rex.py` and the tmux/Orca/Herdr fakes
- Review: Outcome ACCEPTED — no findings (Claude and Codex reviewers); no correction batch
- Suite: PASS — `cargo test --workspace --features test-fixtures` 616 passed, 0 failed; clippy and `cargo fmt --check` clean
- Live gate: `TMUX_TOOLS_LIVE_REX=1 cargo test --workspace --features test-fixtures --test integration -- rex_live_contract_suite` PASS on run f0ad6 (Rex 1.0.2-preview.2); `kill --format json` of the Claude pane reported `resume_command` `["claude","--resume","e7f6aed4-40b3-4e7c-b232-8d4bbd7ea793"]`, no block left. An earlier run (f0724) failed before the P4 step, in the P2 `wait-idle --for turn` background-subagent step owned by ISSUE-261212-0825-01 (the wait ended on a short Main-record `done` while the subagent worked); this issue did not change it.
- Environment context: /tmp/claude-cli-env-rex-follow-ups.md sha256=ef2b744601ecc407242f2d01ba89d3293a0c20ea53021fee0b87a46b6d6cb107 (no ENVIRONMENT_CONFLICT)
- Date: 2026-12-14
