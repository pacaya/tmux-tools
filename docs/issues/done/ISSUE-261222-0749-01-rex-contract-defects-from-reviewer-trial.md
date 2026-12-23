---
id: ISSUE-261222-0749-01
kind: issue
category: bug
status: done
claimed_by: implement-issue@agentmac
claimed_at: 2026-12-23T04:18:25Z
brief_contract: agent-brief.v3
context: tmux-tools
terms: [Host, Host state, Pane registration, Target]
summary: four Rex verbs match their contract - refused placement has no side effect, long pane names register, status reports one Host state record, and capture --lines keeps blank lines
contract:
  schema: planning-contracts.record.v1
  clauses:
    - id: acceptance
      heading: Agent Brief
  references:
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
      clause: p5-io
    - relation: requires
      repository: tmux-tools
      record: PRD-261112-2108-01
      clause: p6-state
    - relation: requires
      repository: tmux-tools
      record: PRD-261107-0825-01
      clause: p4-registration
    - relation: requires
      repository: tmux-tools
      record: PRD-261107-0825-01
      clause: p5-verb-classes
    - relation: requires
      repository: tmux-tools
      record: PRD-261107-0825-01
      clause: p9-orca
    - relation: requires
      repository: tmux-tools
      record: PRD-260918-0323-01
      clause: p4-capture
---
## Agent Brief

**Outcome and scope:** On host `rex`, four verbs do what PRD-261112-2108-01 already requires: a refused placement option changes nothing, a long pane name registers, `status` describes one Host state record, and `capture --lines n` returns the last n lines. The placement refusal also applies on host `orca`.

**Required sources:** PRD-261112-2108-01 P3 (placement refusal, pane name length), P4 (Pane registration), P5 (capture), P6 (Host state and `host_word`); PRD-261107-0825-01 P4 (atomic record write), P5 (`unsupported` message), P9 (Orca refusal of `--session` and `--window`); PRD-260918-0323-01 P4 (JSON `lines` count).

**Current observable:**
- `launch` and `spawn-agent` with `--session` or `--window` exit 3, but can first delete a dead Pane record and a stale server directory.
- A pane name of 245 characters fails with `File name too long`, and the new block is closed.
- `status --format json` can report `host_state: "working"` with `host_word: "done"` when the record changes during the command.
- For a capture that ends in two empty lines, `capture --lines 2` returns nothing in raw and JSON output.

**Required change:**
- On Rex and Orca, `launch` and `spawn-agent` refuse `--session` and `--window` before they read or reconcile the registry.
- A pane name registers whenever `<name>.json` fits the file system's name limit.
- `status` derives `host_state` and `host_word` from one `program_status` answer.
- Raw and JSON `capture --lines n` with n > 0 return the last n lines of the Rex capture, including blank lines and repeated idle-prompt lines. JSON still strips ANSI sequences and whitespace at line ends. The `concise` format still trims trailing blank lines and collapses repeated idle-prompt lines, as SKILL.md states.

**Acceptance:**
- [ ] Given a dead Pane record and a stale server directory, when `launch` and `spawn-agent` each run with `--session x` and with `--window x`, then every run exits 3 with the P5.3 `unsupported` message on stderr, and both the record and the directory still exist, observable in the state directory.
- [ ] Given a dead Orca Pane record and a stale Orca server directory, when `launch` and `spawn-agent` each run with `--session x` and with `--window x`, then every run exits 3 with the `unsupported` message on stderr, and both the record and the directory still exist, observable in the state directory.
- [ ] Given a 250-character ASCII pane name on a file system with a 255-byte name limit, when `launch --name <name>` runs, then it exits 0 and `list --format json` shows the pane, observable at the CLI.
- [ ] Given a `program_status` answer that changes from `working` to `done` after its first read, when `status --format json` runs, then the pair is `working`/`working` or `done`/`done`, never mixed, observable at the `status` JSON.
- [ ] Given a capture of `a`, `b`, `c`, and two empty lines, when `capture --lines 3 --format raw` runs, then stdout is `c` and two empty lines, and the `output` of `--format json` holds the same three lines with `lines` equal to 3, observable at the CLI.
- [ ] Given a capture of `a` and three `$` prompt lines, when `capture --lines 3 --format json` runs, then `output` holds the three prompt lines and `lines` equals 3, observable at the CLI.
- [ ] Given a Herdr terminal and an Orca terminal whose tail read is `c` and two empty lines, when `capture --lines 3` runs in raw and JSON format, then the output is `c` with no blank lines and JSON `lines` equals 1, as before the change, observable at the CLI in the default test run.
- [ ] Given the change, when the existing `capture --lines N` checks on tmux and Herdr run, then they pass with no edits, observable at `cargo test --workspace --features test-fixtures`.

**Verification and release:** `cargo test --workspace --features test-fixtures` passes. No separate release; the change ships with the next tmux-tools release.

**Out of scope:** `capture --lines 0` on tmux (ISSUE-261114-0816-01); `capture --lines 0` and `capture --all` on Rex; `capture` results on tmux, Herdr, and Orca; `--split tile`, `--size`, and `rebalance`; pane names whose `<name>.json` does not fit the file system limit.

## Context Pack — canonical at claim (2026-12-23T04:18:25Z)

**Contract approval:** `claim-20261223T041825Z` · canonical · revision check complete

**Issue binding:** `tmux-tools:ISSUE-261222-0749-01` · revision `aa30cd5ed6715f4706f25402ef5019e2a3c5d5de` · sha256 `d822cd1c36e165471757c22ca971632b4b86063f619f073b0894ad5a0e90d104`

**Required source objects:**
- `tmux-tools:PRD-260918-0323-01#p4-capture` · revision `50243d6bdb317cd1f4718f12415c617a4615a30a` · sha256 `40c395669c2ab6b627bacde2e0124382d55ab505d66bfe28a458a326f74c1648` · `objects/40c395669c2ab6b627bacde2e0124382d55ab505d66bfe28a458a326f74c1648.md`
- `tmux-tools:PRD-261107-0825-01#p4-registration` · revision `50243d6bdb317cd1f4718f12415c617a4615a30a` · sha256 `4f3186b44eac6fb0216ee87b1f469f422617cadb577ee7033ab286156b50986c` · `objects/4f3186b44eac6fb0216ee87b1f469f422617cadb577ee7033ab286156b50986c.md`
- `tmux-tools:PRD-261107-0825-01#p5-verb-classes` · revision `50243d6bdb317cd1f4718f12415c617a4615a30a` · sha256 `126f8593490e6c1e977cd250f022086d9b8e12236740621981f2238d89d8acbe` · `objects/126f8593490e6c1e977cd250f022086d9b8e12236740621981f2238d89d8acbe.md`
- `tmux-tools:PRD-261107-0825-01#p9-orca` · revision `50243d6bdb317cd1f4718f12415c617a4615a30a` · sha256 `e85d135b0b41accb5b23af3e89b1056d83639ef8690d2c8cb6a1359eaecfb635` · `objects/e85d135b0b41accb5b23af3e89b1056d83639ef8690d2c8cb6a1359eaecfb635.md`
- `tmux-tools:PRD-261112-2108-01#p3-placement` · revision `50243d6bdb317cd1f4718f12415c617a4615a30a` · sha256 `229087f85c6ecb7a6783090566b7937a7c6ad48711d350c15380843241e05f17` · `objects/229087f85c6ecb7a6783090566b7937a7c6ad48711d350c15380843241e05f17.md`
- `tmux-tools:PRD-261112-2108-01#p4-registration` · revision `50243d6bdb317cd1f4718f12415c617a4615a30a` · sha256 `f59ba84f31b4143198dd99006c67bfefdcb7a599a2f792dfd9fbe0bb985fe164` · `objects/f59ba84f31b4143198dd99006c67bfefdcb7a599a2f792dfd9fbe0bb985fe164.md`
- `tmux-tools:PRD-261112-2108-01#p5-io` · revision `50243d6bdb317cd1f4718f12415c617a4615a30a` · sha256 `2b189784c6126af38379e9469ac9f448d2bbceb04d32645f0ca4c5c0243b3b1a` · `objects/2b189784c6126af38379e9469ac9f448d2bbceb04d32645f0ca4c5c0243b3b1a.md`
- `tmux-tools:PRD-261112-2108-01#p6-state` · revision `50243d6bdb317cd1f4718f12415c617a4615a30a` · sha256 `0143c197d7f33c6c83996dcc3a5818d876daba5a4da1db0fc138858673accc61` · `objects/0143c197d7f33c6c83996dcc3a5818d876daba5a4da1db0fc138858673accc61.md`

**Bundle manifest:** `.planning-contracts/bundles/ISSUE-261222-0749-01/manifest.json`

**Test seam:** exit code, stdout, and stderr of `launch`, `spawn-agent`, `status --format json`, `list --format json`, and `capture` at the CLI; Pane records and server directories in the state directory

## Code Review

Outcome: ACCEPTED — no findings

## Resolution

- Commit: `fix: four Rex verbs match their contract - refused placement has no side effect, long pane names register, status reports one Host state record, and capture --lines keeps blank lines (ISSUE-261222-0749-01)`
- ROUTE: claude — deepseek-suspended (code-primary bug fix); TDD: red-green at the CLI seam.
- Review: Claude and Codex reviewers, no findings; no correction batch. Outcome ACCEPTED.
- Mutation check: the six new behavior tests fail without the fix and pass with it; the Herdr and Orca `capture --lines 3` guards pass both ways by design.
- Suite: `cargo test --workspace --features test-fixtures`, run as parallel parts that cover every listed test — PASS, 640 passed, 0 failed.
- Environment context: none
- Date: 2026-12-23
