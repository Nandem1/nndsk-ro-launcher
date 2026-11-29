# Codex Repository-Native Audit Validation

## 1. Baseline

Verification date: 2026-10-13. Implementation remained frozen. Findings below refer to this HEAD, not to an assumed future remediation.

Required baseline commands and their actual outputs:

```text
$ git rev-parse HEAD
b8c1bbdc84f92311ac28b02179036d887cb21ef3
$ git branch --show-current
main
$ git status --short
?? NNDSK_RO_LAUNCHER_CROSS_MODEL_AUDIT_PLAN.md
```

Repository: `/home/nndsk/Projects/nndsk-ro-launcher`. HEAD was also tagged `v0.3.3`; local `origin/main` pointed to it. There were no tracked modifications, staged changes, or more-specific `AGENTS.md` files. The existing untracked audit document was user-owned and was not changed. Its SHA-256 is `f73a8afab866be1019cfdd584135dd390eabc83a131ea6d5f0a6efae46b1b59a`.

Environment actually used:

| Item | Observed value |
| --- | --- |
| OS/kernel | Linux `7.2.8-1-cachyos`, x86_64 GNU/Linux |
| Rust | `rustc 1.98.1 (48a229cea 2026-09-01)`, Arch package `1:1.98.1-1.1` |
| Cargo | `1.98.1 (797e8a9bc 2026-08-05)` |
| Node/npm | `v26.8.1` / `11.19.0` |
| Frontend test runner | Vitest `4.1.11` |
| Yama | `/proc/sys/kernel/yama/ptrace_scope = 1`; policy was not changed |
| Dependency installation | Existing `node_modules`; every direct dependency's installed version was compared to `package-lock.json`, with zero mismatches. No install/update was performed. |

Commands actually executed, in addition to targeted `rg`, `sed`, `nl`, `cat`, `wc`, and read-only Git inspection of the evidence paths cited below:

| Command/check | Actual result |
| --- | --- |
| `pwd`; `git status --short --branch`; `git log --oneline --decorate -8`; `git diff --check`; `git diff --stat`; `rg --files -g AGENTS.md -g '!target' -g '!node_modules'` | Baseline established; tracked diff empty; only root operating guide found. |
| `npm test` | PASS: 44 files, 250 tests. Includes audit-policy, release-invariant, updater-release and frontend updater tests. |
| `cargo test --workspace --all-features --locked` | PASS: 594 standard-harness tests, 7 ignored; also executed the two `harness = false` process/Yama integration binaries. No failing tests. |
| `cargo fmt --all -- --check` | PASS. |
| `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` | PASS. |
| `npm run lint`; `npm run format:check`; `npm run build` | PASS. Build emitted a non-fatal plugin-timing advisory. |
| `node scripts/check-release-invariants.mjs --tag v0.3.3` | PASS. |
| `node scripts/dependency-audit-policy.mjs npm` | PASS: no advisories. |
| `node scripts/dependency-audit-policy.mjs cargo` | PASS under repository policy: 8 non-blocking entries: six unmaintained packages, `glib` unsoundness advisory RUSTSEC-2024-0429, and yanked `chacha20 0.10.1`. “Pass” does not mean advisory-free. |
| `cargo build -p ro-inputd -p ro-sessiond --locked` | PASS; ensured the subsequent explicit process checks used current source-built sidecars. |
| `cargo test -p ro-sessiond --all-features --test orphan_reparent --locked` | PASS, explicitly reported the workspace `target/debug/ro-sessiond`. |
| `cargo test -p ro-tools-linux --test yama_orphan --locked` | PASS at Yama=1. |
| Isolated `rustc --edition=2021` serialization probe | Compiled the actual `models/dependency.rs` and `models/environment.rs` through absolute `#[path]` imports, using existing serde rlibs; executable was placed in a `mktemp` directory outside the repository. `CompatibilityAssessmentIpc::Validated` produced `{"kind":"validated","evidence_id":"audit-fixture"}`. No repository source/test was edited. |
| Read-only GitHub API queries via `gh api` | Results recorded under P1-06. No settings, secrets, tags, releases, or comments were changed. |
| Final HEAD/branch/status/diff checks and audit-document hash check | Baseline retained; only this report added to the pre-existing untracked audit Markdown. |

Test/build command output was captured under `/tmp/ro-audit-*.log`, outside the repository. Builds generated ordinary ignored build outputs, not deliverable source artifacts. The only new repository document is this report.

Not executed: real Wine/Proton games, ignored runtime/archive tests, the ignored fixture-writing test, `tauri:dev`, AppImage build/install/smoke, N-1→N update, crash/power-loss injection, or a live compatibility qualification. No current user prefix, game, runner installation, desktop configuration, or host security setting was changed. Coverage claims below distinguish inspected tests from executed behavior.

## 2. Executive verdict

The plan identifies real correctness and proof gaps, but overstates the need for broad architectural work. Prioritize recoverable filesystem transactions, updater operation ownership, updater shutdown/replacement safety, and release protection. Retain the supervisor and existing runtime identity/locking architecture.

All 23 P1/P2/P3 findings and eight previously closed findings were checked. The most concrete additional evidence is an actual IPC field-name mismatch and three high-impact omissions in §6. No P0 was established. Passing suites do not establish real Wine/Proton compatibility or an end-to-end AppImage update.

Use a small durable transaction marker where ownership cannot be reconstructed; do not start with a general journal. Prefer targeted serialized contract fixtures over introducing code generation now. Retire the direct launch fallback only after its replacement has real-runtime qualification. Do not split modules simply to reduce size.

## 3. Validation matrix

Severity is reassessed independently: P1 = material correctness/trust issue to resolve before a hardened stable; P2 = bounded correctness issue or important missing release proof; P3 = incremental maintenance/hardening. “CONFIRMED” can confirm a proof gap without alleging a reproduced product failure. Risks concern implementing the recommendation, not exploiting the issue. Evidence references use immutable-baseline paths and symbols; full rationale follows.

| ID | Original priority | Codex status | Evidence | Actual severity | Implementation risk | Dependency | Recommended action |
| --- | --- | --- | --- | --- | --- | --- | --- |
| P1-01 | P1 | PARTIALLY_CONFIRMED | `tools/prefix/setup.rs:137`; `tools/artifacts/install.rs:25,99`; `utils/prefix.rs:410` | P1 prefix recovery; P2 artifact recovery | HIGH | Coordinate NEW-P2-01; runtime qualification | Durable ownership marker + conservative recovery; distinguish first install from replacement. |
| P1-02 | P1 | CONFIRMED | `tools/updater/session.rs:62,166`; `backend.rs:70` | P1 | MEDIUM | NEW-P1-01 follows same operation model | Atomic admission; matching-generation commits in both lease and backend; serialize installation. |
| P1-03 | P1 | CONFIRMED | `runner_sessions/exec.rs:95,156,259`; `updater/mod.rs:10`; `lib.rs:168` | P2, opt-out path | HIGH | P1-04 before retirement | Prefer retirement after qualification; otherwise implement complete ownership, not only child kill-on-drop. |
| P1-04 | P1 | CONFIRMED | `ci.yml`; `smoke-release-artifact.sh`; ignored prefix smoke | P2, release-proof gap | MEDIUM | P2-01 useful; expand after transaction fixes | Separate real Wine and UMU/Proton gate with own PE. |
| P1-05 | P1 | CONFIRMED | updater mock tests; release script tests; ADR-007 | P2 proof gap; NEW-P1-02 exposes concrete risk | MEDIUM | P1-02, NEW-P1-01, NEW-P1-02 | Isolated signed fixture AppImages; discovery through relaunch. |
| P1-06 | P1 | CONFIRMED | GitHub branch/ruleset/environment API, 2026-10-13; `release.yml` | P1 governance | MEDIUM | Independent administrative task | Protect main/tags and release environment; do not redesign signing jobs. |
| P1-07 | P1 | PARTIALLY_CONFIRMED | Draft already required; no runtime/soak evidence gate in workflow/docs | P2 process/proof | LOW | P1-04/05/06 provide evidence | Promote the already-tested draft after recorded qualification; fixed 12–24h alone is not a gate. |
| P2-01 | P2 | CONFIRMED | No toolchain files/MSRV/Node engines; CI uses `stable` and Node `22` | P2 | LOW | Independent | Declare tested Rust + Node versions; distinguish MSRV from build pin. |
| P2-02 | P2 | CONFIRMED | `dependency-audit.yml` schedule/manual; no policy invocation in PR quality | P2 | LOW | Independent | Reuse existing policy in PR checks, without installing dependencies just to audit npm. |
| P2-03 | P2 | PARTIALLY_CONFIRMED | Existing flag table in architecture docs; seven active rollback/diagnostic toggles | P3; specific defects retain their own severity | MEDIUM | P1-03/04; P2-04 follows decisions | Add ownership/retirement/coverage to existing inventory; selective retirement. |
| P2-04 | P2 | PARTIALLY_CONFIRMED | Runtime observations/benchmarks live; D7VK explicitly `cfg(test)` | P3 architectural debt | MEDIUM | P2-03 | Small module boundary only if useful; no new crate/feature by default. |
| P2-05 | P2 | CONFIRMED | `models/dependency.rs:23` vs `types.ts:326`; executed serialization probe | P2 | LOW for drift/fixtures; MEDIUM for codegen | Independent narrow fix; updater fixtures after P1-02 | Fix actual wire mismatch with cross-language serialization fixtures first. |
| P2-06 | P2 | PARTIALLY_CONFIRMED | Named hotspots exist; registry ~half tests; existing helper boundaries | P3, not a standalone correctness blocker | MEDIUM | Relevant bug fixes first | Extract only demonstrated responsibility seams in small follow-ups. |
| P2-07 | P2 | PARTIALLY_CONFIRMED | String results remain; session/backend/runtime errors already typed | P3, localized diagnostics debt | MEDIUM | P1-01/02 can add local errors | Type only decisions that currently parse strings; avoid global migration. |
| P2-08 | P2 | PARTIALLY_CONFIRMED | 190 `let _ =`, 25 `allow(dead_code)`; diagnostics already landed | P3; updater shutdown error loss in NEW-P1-01 | LOW | P1-03, P3-05, NEW-P1-01 | Classify production failures/RAII/test helpers; no mechanical replacement. |
| P2-09 | P2/P3 | PARTIALLY_CONFIRMED | `proc_memory.rs:483,532`; identity checks and pinned proc-mem fd | P3 residual TOCTOU, not demonstrated wrong-process read | MEDIUM | None | Document/check post-read identity if justified; preserve Yama and identity. |
| P3-01 | P3 | PARTIALLY_CONFIRMED | AGENTS, release skill, UPDATER repeat procedure; historical tag text | P3 | LOW | P1-07 determines final procedure | Pick an existing canonical procedure; creating `docs/RELEASE.md` is optional. |
| P3-02 | P3 | PARTIALLY_CONFIRMED | Empty-passphrase example; rotation bridge already documented | P3; actual secret protection CANNOT_VERIFY | LOW | P1-06 | Add loss/compromise runbook; never inspect/export private secret values. |
| P3-03 | P3 | CONFIRMED | No workflow SBOM/attestation; signatures/hashes already present | P3 enhancement | LOW | Stable release pipeline first | Optional exact-artifact provenance/SBOM, not a runtime substitute. |
| P3-04 | P3 | CONFIRMED | Unsafe syscall/fd/fork sites lack consistent local safety explanation | P3 documentation | LOW | None | Explain obligations at meaningful unsafe boundaries. |
| P3-05 | P3 | CONFIRMED | `registry.rs:238` Starting declared/matched, never constructed | P3 | LOW | Optional after lifecycle work | Delete dead variant/matches; do not invent a transition. |
| P3-06 | P3 | PARTIALLY_CONFIRMED | Duplicated ancestry helpers; resolve-context validation differs; fingerprints differ | P3 | LOW | Lifecycle fixes first | Reuse identical ancestry implementation; retain distinct validation/fingerprint semantics. |
| P3-07 | P3 | PARTIALLY_CONFIRMED | `tauri.conf.json:27`; dynamic React inline styles | P3/informational | MEDIUM if removing | No urgent dependency | Keep for now; removing policy needs actual webview/layout validation. |
| CERRADO-01 | Closed | ALREADY_FIXED | audit policy parser + frontend policy tests executed | None for stated bug | LOW | None | Keep fail-closed checks. |
| CERRADO-02 | Closed | ALREADY_FIXED | Yama integration fixtures + release opt-out rejection | None for stated bug | LOW | None | Preserve explicit failure at wrong Yama policy. |
| CERRADO-03 | Closed | ALREADY_FIXED | smoke executes AppRun and extracted sidecars | None for stated bug | LOW | None | Preserve exact artifact smoke; do not overclaim Wine proof. |
| CERRADO-04 | Closed | ALREADY_FIXED | all remote Actions pinned; invariant gate passed | None | LOW | None | Preserve SHA pins. |
| CERRADO-05 | Closed | ALREADY_FIXED | `wine_process.rs:36`; pidfd reuse test | None on primary pidfd path | LOW | None | Preserve pidfd + identity and documented older-kernel fallback. |
| CERRADO-06 | Closed | ALREADY_FIXED | physical link sweep + chain test | None for stated escape | LOW | None | Preserve extraction defenses. |
| CERRADO-07 | Closed | ALREADY_FIXED | `operation_lock.rs`; external-process/fork tests | None for stated flock bug | LOW | NEW-P2-01 is ownership lifetime, not lock primitive | Preserve POSIX record locks. |
| CERRADO-08 | Closed | ALREADY_FIXED | workspace lockfile; version invariant passed | None | LOW | None | Preserve five-file version gate. |
| NEW-P1-01 | New | CONFIRMED | census→terminal shutdown; closing flags never reopened; errors discarded | P1 lifecycle | HIGH | P1-02 | Reversible updater maintenance admission and meaningful shutdown failure. |
| NEW-P1-02 | New | CONFIRMED | locked updater 2.12.0 `install_appimage`, rename old then write final | P1 recovery | HIGH | P1-05 harness | Establish interruption-safe replacement; preserve official authenticity checks. |
| NEW-P2-01 | New | CONFIRMED | bootstrap releases exclusive prefix guard before supervisor/use guard | P2 cross-instance race | MEDIUM | Coordinate P1-01; qualify P1-04 | Preserve exclusive ownership across supervisor lifetime between launcher instances. |

`tools/...`, `models/...`, and `utils/...` abbreviate paths under `src-tauri/src/` only in the matrix.

## 4. Detailed validated findings

### P1-01 — Prefix and artifact transactions lack abrupt-death recovery

Status: PARTIALLY_CONFIRMED. Severity: P1 for managed prefix recovery; P2 for replaceable runtime artifacts. Implementation risk: HIGH. Proposed remediation: NEEDS_DESIGN_WORK; a general journal is TOO_COMPLEX for the demonstrated need.

Evidence:

- `src-tauri/src/commands/prefix.rs:138`, `reset_prefix` / `reset_prefix_owned`, delegates through `tools/prefix/mod.rs::run_prefix_operation`. This owns a spawned task: cancelling the IPC waiter does **not** cancel the reset. The audit omitted this mitigation.
- `tools/prefix/setup.rs:137`, `reset_runtime_prefix`: begin runner operation → exclusive prefix `OperationGuard` → validate managed ownership and installation protection → stop old processes → rename target to `.NAME.reset-backup-PID-MILLISECONDS` → provision **at the original target path**, not a separate staging prefix → quiesce → write manifest → remove backup. On returned errors it quiesces before deleting the new target and restoring the backup. Failed quiescence preserves both states.
- `utils/prefix.rs:566`, `ensure_managed_reset_allowed`, rejects custom prefixes, symlink targets/markers, unknown ownership, future manifests, and mismatched server locations. Guided installed games have additional rebuild prohibitions. Do not weaken those protections to make recovery succeed.
- `utils/prefix.rs:410,444`, manifest writers sync the temporary JSON file, then rename it, but do not sync its containing directory. `utils/json.rs::replace_json` **does** sync its immediate parent directory. Neither fact establishes durability of the entire provisioned prefix or a rename in the prefix's parent.
- `tools/artifacts/mod.rs:115` / `install.rs:25`, `ensure_catalog_artifact` / `install_extracted`: extract into a unique staging directory, move previous target to `.ID.previous-NANOSECONDS`, activate extracted root, write receipt, validate, delete backup; errors attempt restore. Reachable for UMU, DXVK and legacy catalog artifacts.
- The new managed Proton/Wine pipeline instead uses `import.rs::import_archive_locked` → `install_new_extracted`. It refuses existing invalid/unknown targets and activates with `renameat2(RENAME_NOREPLACE)`. Its blocking importer owns the operation guard and cleanup even if the waiter is cancelled. Thus “current managed runners are overwritten by the replacement path” is false. First-install activation still precedes receipt creation, leaving an invalid occupied target if killed at that boundary.
- No consumer of either backup-name pattern or transaction-recovery startup pass exists. ADR-002/003 and `PTRACE_SESSION_SUPERVISOR_PLAN.md` describe ownership and controlled rollback, not durable restart recovery.

Invariant: after interruption, retain the old valid managed state or a completely committed new state, and make recovery deterministic without adopting unrelated files. An acknowledged successful commit must have a stated durability boundary.

Reproduction / failing interleaving (source-derived; SIGKILL/power failure not executed):

| Boundary | Present behavior after abrupt death |
| --- | --- |
| Prefix old target renamed, before new target exists | Target missing; old data exists under hidden backup; ordinary next setup can build anew without recovering it. |
| Prefix replacement partly populated, before manifest | Invalid occupied target plus backup; safety checks reject the partial target; no automatic recovery. |
| New manifest visible, before backup removal | Two plausible states; no persisted proof of commit/cleanup ownership. |
| Artifact old target moved, before activation | Missing target plus backup/staging; retry downloads instead of recovering. |
| First managed-runner activation, before receipt | Occupied invalid target; retries conservatively refuse it. |
| Backup deletion begins before new state is durably flushed | Process-kill may be survivable, but power-loss safety is not established by rename atomicity. |

SIGKILL and launcher OOM bypass Rust cleanup; OOM may also select the supervisor. A power loss additionally loses unflushed file/directory state. These are different acceptance tests. A dropped IPC waiter is already mitigated for prefix operations. The older supporting-artifact extractor still has a separate cancellation seam: its `spawn_blocking` closure owns paths, while `StagingCleanup` and the caller's runtime guard remain in the awaiting future (`artifacts/mod.rs:162–196`). Include cancellation here rather than assuming the importer fix covers all artifacts.

Existing coverage: real temporary-filesystem controlled-error tests `install_restore_on_activate_failure_keeps_previous_payload`, `install_restore_error_is_not_swallowed`, import marker failure/collision tests, real lock/fork tests, and `cancelled_caller_does_not_abandon_transaction_or_its_progress_scope`. These directly prove selected rollback/ownership behavior. Prefix `plan_reset_shutdown` tests are decision tests. None kills the transaction owner at each commit boundary or simulates power loss.

Minimum regression test: a subprocess operating on a temporary owned prefix/artifact tree pauses at each mutation boundary; parent kills it, starts recovery twice, and checks old/new content and manifest identity. Include absent target, partial target, complete target, failed cleanup, two stale backups, symlink candidates/parents, foreign/future manifests, concurrent recovery, and a still-live owning child. For extraction cancellation, abort the waiter while a blocking extractor is paused and verify its lock and staging remain owned until completion. Do not use user Wine prefixes.

Recommended remediation:

1. Define a small **per-target durable intent marker**, recording operation kind, target identity, backup/staging basenames, nonce and expected new identity; publish it before moving old state. Derive most phases from observed files. A full append-only journal and reusable transaction framework are unnecessary initially.
2. For legacy remnants with no marker: restore an absent target only from one unambiguous validated backup belonging to the original binding, under the same lock and after quiescence. Preserve ambiguous/foreign candidates and provide recovery diagnostics. Never pick “newest timestamp” as authority.
3. For newly marked work: validate both filesystem state and marker, retain/quarantine an incomplete replacement until restore succeeds, commit before deleting the old backup, and make recovery idempotent. Validate backup manifests against their **original target binding**, not the temporary directory name.
4. Activate first-install artifacts with their receipt already written/validated in staging where practical. Preserve `RENAME_NOREPLACE` and no-adoption behavior. Provisioning a Wine prefix elsewhere and renaming it later is not an automatically safe substitute: Wine/config paths can be tied to the original location.
5. Specify which files and directories must be synced before commit, including parent directories of renames and durable marker removal. Syncing just the marker or just one directory is insufficient for new payload data. Test sync/rename errors. Power-loss claims require a filesystem/VM fault harness or must remain explicitly unqualified.
6. Recover lazily before access or through a bounded startup scan of owned managed targets; do not start a runner against a missing/partial target before recovery. `OperationGuard` excludes competing launchers while held but is released on owner death; it is neither a journal nor proof that all child processes have exited.

Alternative simpler remediation: deterministic fixed transaction basenames plus a no-overlap protocol can replace a marker for a newly designed artifact path. Existing timestamped backups alone cannot safely identify ownership of a partial prefix or choose among multiple leftovers; fail-closed recovery is the safe limited fallback.

Dependencies: coordinate the cross-instance session lifetime in NEW-P2-01; use P1-04 for real prefix qualification. No dependency on a broad runtime refactor.

Do not change: manifest identity, custom-prefix protection, installed-game rebuild protection, runner choices, prefix paths, old/new WoW64 behavior, graphics recipes, supervisor quiescence or POSIX locking.

Acceptance criteria: repeated recovery yields one selected valid old/new state; ambiguous data is preserved with actionable diagnostics; cancellation keeps ownership; active processes prevent destructive recovery; no silent migration/adoption; explicit distinction between SIGKILL proof and power-loss durability.

### P1-02 — Updater generation is an identifier, not sufficient authority

Status: CONFIRMED. Severity: P1. Implementation risk: MEDIUM. Proposed remediation: APPROPRIATE but TOO_WEAK if confined to the lease's result assignment.

Evidence: `tools/updater/session.rs::UpdateLease::{check,install,relaunch}`, `LeaseInner`, `HostPending`; `backend.rs::OfficialUpdaterBackend::{check,take_matching,clear_pending}`; IPC in `commands/updater.rs`; frontend `updater.store.ts`. ADR-007 requires host ownership. `check` tests phase under one lock, sets Checking under another, increments generation under a third, and commits the outcome unconditionally. It does not clear old pending state on admission. Backend check unconditionally overwrites its slot after network completion. `take_matching` matches against the requested generation, not the lease's current generation.

Invariant: one admitted update operation owns all related state and candidate bytes; stale success, failure, progress, or cleanup cannot overwrite or clear a newer operation. At most one installation can replace the AppImage.

Reproduction / failing interleavings (source-derived, not dynamically scheduled during this pass):

- **Check A/check B:** on separate runtime workers both pass the initial phase read. A obtains generation 1 and waits on network; B obtains 2 and finishes Available(B). A finishes Available(A), rewrites backend slot and host pending to generation 1, while `inner.generation` remains 2. Installing A then passes the backend's matching check. A stale Current/error instead clears B's candidate. Tokio's uncontended locks may complete without yielding on one worker, but preemption/contention on multiple workers permits this schedule.
- **Pending/check/install:** after generation 1 is Available, generation 2 enters Checking and waits. Pending generation 1 remains. `install` rejects only Downloading/ReadyToRestart, so it clones generation 1 and can download/install while check 2 is in flight. Check 2 can replace/clear its slot during download; progress/result commits are unguarded too.
- **Install/install:** both pass the initial phase read and clone pending before either stores Downloading. Both can download. If both reach `backend.install` before either clears pending, both can replace the same path; otherwise one fails late. Synchronous `install` is not a cross-worker exclusion mechanism.
- **NoPending vs check result:** the NoPending branch releases its lock before writing Failed, allowing it to overwrite a newly published Available result.
- **After success:** `check` is admitted from ReadyToRestart and can discard that state even without concurrency. The process still reports N-1 until restart although disk contains N.
- **Cancellation/restart:** dropping a check/download future can leave Checking/Downloading indefinitely in this host; no cancellation owner/guard resets it. Full process restart creates a fresh idle lease and empty slot, but provides no recovery of a partly replaced AppImage (NEW-P1-02).

Mitigations: the normal frontend store's synchronous `busy` flag reduces same-window duplicate requests. Official signature and signed-version verification still protect authenticity. Neither is an IPC host mutual-exclusion contract; no unsigned-install exploit is claimed.

Existing coverage: seven lease tests use immediate `MockBackend`; `second_check_invalidates_previous_generation` is sequential. Tests cover no pending, authenticity rejection, pre/post-download census, sequential idempotent install and unpackaged helper behavior. They do not force the above schedules; mock failures also clear their slot differently from some production early errors. The unpackaged test calls a helper, not a real packaged backend.

Minimum regression test: barrier-controlled backend and multithreaded Tokio tests for A/B reversed completions, stale error/current after success, Checking with previous pending, simultaneous installs, NoPending publication, progress after supersession, cancellation and ReadyToRestart recheck. Assert backend candidate ownership and install call count, not just the displayed phase.

Recommended remediation: one atomic admission transition; explicit operation ownership; clear/invalidate pending atomically for a new check; generation-aware backend slot commits and clears (or return owned candidates to one serialized host owner); hold an install reservation through shutdown and replacement. Reject/coalesce overlaps consistently. Make terminal restart state and cancellation behavior explicit. Event publication must not regress frontend state after a newer commit.

Alternative simpler remediation: serialize check/install through one operation mutex or actor, with cancellation-safe ownership, rather than supporting arbitrary superseding checks. Keep snapshot access separate and short. A generation comparison alone does not serialize filesystem installation or repair the backend slot.

Dependencies: NEW-P1-01 extends this ownership through launcher maintenance; P1-05 validates the assembled path. Do not change: Rust-host trust boundary, production endpoint/pubkey, signed-version verification, guest deny capabilities, or explicit user restart.

Acceptance criteria: all interleavings fail before the fix and pass after it; only the current owner mutates state/slot; at most one install; no stuck phase after supported cancellation; ReadyToRestart remains truthful until restart or an explicit supported transition.

### P1-03 — Direct rollback mode does not own the full lifecycle

Status: CONFIRMED. Severity: P2 because only explicit `RO_LAUNCHER_SESSION_SUPERVISOR=0` enables it. Implementation risk: HIGH. Proposed remediation: DELETE_INSTEAD after qualification; otherwise NEEDS_DESIGN_WORK for KEEP AND FIX.

Evidence: `runner_sessions/mod.rs::session_supervisor_enabled_from` disables only exact `0`. `exec.rs::RunnerOperation::begin` creates no lease in that branch; `run` owns a local Tokio child, `spawn` returns `SpawnedRunner::Direct(Child)`. `utils/runner.rs::RunnerInvocation::into_command` does not set kill-on-drop. The direct child moves into `launcher/session.rs::spawn_exit_task` after registration; before registration it belongs to the launch future. Neither `SpawnedRunner` nor `SessionOwnership::Direct` provides descendant cleanup on drop. `lib.rs:168` invokes `shutdown_launcher_services`; that function shuts registries/tools, not `launcher::stop_all_games`. Direct children are absent from the session registry.

Invariant: supported launch paths must retain ownership through caller cancellation and host exit, clean descendants, and avoid stopping another client or prefix.

Reproduction / failing interleaving: opt out, launch, then close the host. Registry shutdown has no direct session to stop. On runtime/future destruction Tokio's default child drop leaves the process running. The controller may already have exited while wineserver/game descendants remain. `PendingGameProcess` cleans a detected-but-not-promoted game, and explicit stop commands signal registered controller/game identities, but those protections neither cover pre-detection cancellation nor provide complete descendant ownership. Direct `terminate` kills/reaps only the child. Prefix `quiesce` has wineserver shutdown plus census during explicit setup cleanup; it is not invoked globally on host exit.

Existing coverage: exact flag parser; normal supervisor process tests; scoped stop tests; `PendingLaunchGuard` registry cleanup. No host-exit/cancellation tree test with the flag disabled. “Direct” launch strategy under the supervisor is different from disabled supervision.

Minimum regression test if kept: subprocess launcher owner with a fake controller that forks, exits, clears WINEPREFIX in a descendant and ignores TERM; test normal exit, owner SIGKILL, dropped launch/run futures, two clients in one prefix and another prefix. Assert stable identities disappear and children are reaped. Then qualify actual Wine/Proton.

Recommended remediation: delete the operational direct fallback after P1-04 and authorized Sakura/Honey checks qualify supervision, updating its documented rollback contract in the same PR. It is documented solely as a one-release emergency rollback; guided installation already refuses it (`tools/installations/session.rs:33`), and it loses the Yama=1 supervisor ancestry benefit. No distinct supported product feature requires it. The repository cannot prove that no deployed user currently needs emergency rollback, so immediate unconditional removal is not evidence-backed.

Alternative simpler remediation: keeping it requires an explicit process-tree owner and shutdown admission/cleanup equivalent to the supervisor. Adding `kill_on_drop(true)` or calling `stop_all_games` alone is TOO_WEAK for daemonized descendants and abrupt host death; this would duplicate the supervisor's job.

Dependencies: P1-04 qualification before deletion; P2-03 records retirement. Do not change: `ro-sessiond`, Yama policy, per-client stopping, prefix leases, direct-versus-patcher user launch strategies, or saved runner paths.

Acceptance criteria: no supported unowned spawn branch remains, or both lifecycle branches pass equivalent real-process and runtime tests; old override does not silently create a half-supervised state; documentation states the final behavior.

### P1-04 — CI proves process integration, not a real runtime launch

Status: CONFIRMED as missing proof. Severity: P2, release qualification requirement. Implementation risk: MEDIUM. Proposed remediation: APPROPRIATE.

Evidence / existing coverage:

| Layer | What current code/workflows prove | What they do not prove |
| --- | --- | --- |
| Process/lifecycle | PR/main CI runs Rust suite; registry tests use `/bin/sleep`, `/bin/cat`, shells and fake Wine scripts. `orphan_reparent` exercises real fork/subreaper/Yama, batched protocol, grace and 100 cycles. Release smoke runs the extracted sidecar. | Windows runtime behavior, real wineserver ownership, UMU container behavior. |
| Real Wine | Ignored `import::tests::wine716_real_archive_is_reusable_and_keeps_legacy_sync_and_layout` imports a real artifact and executes only `--version`; ignored `prefix::setup::tests::real_runner_clean_home_initialization_and_retry` can initialize a real runner twice. | Normal CI does not run either; the latter does not provision all components, reset or execute an application PE. |
| Real Proton/UMU | Same ignored initialization test; `scripts/smoke-first-run.mjs` launches managed UMU/Proton through sessiond in isolated HOME, including optional partial Steam Runtime cache. | Script is explicitly outside normal CI, receives existing paths, and checks wineboot/prefix structure rather than a complete game launch/reset. |
| Ragnarok/Gepard | Exact-hash catalog, ADR evidence and manual qualification docs. | No public automated anti-cheat qualification; unit matches to catalog records are not a new live validation. |

Invariant: the actual selected runner must initialize/reuse the intended prefix, execute a known Windows program through production invocation/ownership, and clean up without harming other clients.

Reproduction: inspect CI triggers and ignored tests; a green workflow can occur without starting Wine. This is a confirmed coverage gap, not proof that current runners fail.

Minimum regression gate: dedicated dispatched/scheduled workflow, subsequently required for release candidates, with Wine 7.16 and nndsk-ro-proton+managed UMU matrix. Use isolated HOME/XDG and verified pinned artifacts, the current sidecar and production runner invocation/identity path, plus a tiny repository-owned x86 Windows PE that writes a nonce and exits with a known code. Exercise create → PE → quiesce → reuse → PE; add production reset → PE and two clients/handoff after the transaction/ownership fixes. Check prefix manifests, architecture, selected runner identity, observed exit, retained user sentinel and absence of owned processes. A shell-script replacement runner is not acceptable in this gate.

Recommended remediation: reuse the existing isolated initialization scaffolding; add PE execution and lifecycle assertions rather than building a second runner resolver. Record commit, runner archive digest/version, PE digest, prefix identity, sanitized relevant environment, supervisor identity and cleanup result. Run a source-built leg and an extracted-AppImage leg for environment/resources. Use a suitable isolated Linux worker with multilib, Yama=1 and UMU container prerequisites; network/artifact unavailability must yield an explicit incomplete/failing gate. A headless console PE proves execution, not Vulkan rendering; add a small D3D fixture only for a separate graphics claim.

Alternative simpler remediation: first promote the existing initialization test to an explicit real-runtime job and add the nonce PE before expanding reset/handoff coverage. This gives useful narrow evidence sooner.

Dependencies: P2-01 stabilizes tooling; P1-01 and NEW-P2-01 supply later fault/concurrency cases. Do not change: artifacts, runner catalog, production sync/graphics recipes, anti-cheat, or host Yama to make CI pass.

Acceptance criteria: both real runners run the same PE through the intended architecture and isolated prefix; reports clearly separate process, runtime, graphics and game compatibility. Sakura's validated hash/Wine profile and Honey's nndsk profile remain separate authorized manual anchors.

### P1-05 — No assembled AppImage N-1→N update test

Status: CONFIRMED as missing proof. Severity: P2; see concrete replacement risk NEW-P1-02. Implementation risk: MEDIUM. Proposed remediation: APPROPRIATE, with trust-fixture constraints.

Evidence: `tools/updater/backend.rs` delegates download/authentication/install to the official plugin; lease tests mock it. `src/shared/updater-release.test.ts` verifies release metadata/signatures; `check-release-invariants` checks packaging configuration. Release smoke validates startup and sidecars, never an installed older AppImage updating and relaunching. ADR-007 establishes AppImage-only operation, fixed host-owned transport and explicit restart.

Invariant: old app discovers a newer signed artifact, verifies its signed version, replaces only its own writable installed path, and explicitly relaunches a working N without losing user data.

Reproduction: no workflow/test currently connects all stages; not a demonstrated failed update. Existing mock and signature tests are partial proof, not N-1 execution.

Minimum regression test: two isolated fixture AppImages built from predecessor/current source with test-only packaging configuration, a disposable signing key, and an isolated endpoint. Start N-1, invoke the real host updater, download N, assert ReadyToRestart and replacement bytes, explicitly restart, then observe N's version and preserved sentinel configuration. Include tampered bytes, wrong signature, signed-version replay, unwritable parent/path, download interruption, interrupted replacement and relaunch failure. Never overwrite the user's installed AppImage.

Recommended remediation: reuse the actual Rust backend/plugin and production capability restrictions. Fixture endpoint and public key are **build-time test configuration**, not new runtime flags, IPC arguments or guest privileges. Prefer isolated HTTPS with a fixture trust root; any insecure local transport must be confined to a clearly non-distributable test build. Keep signing keys out of production build jobs and never use the production private key in this harness. The old released binary has a fixed endpoint/pubkey, so a local fixture cannot transparently test those exact published bytes. Label rebuilt predecessor-source evidence honestly; qualify exact distributed artifacts separately through the real release channel on an isolated host.

Alternative simpler remediation: a two-AppImage host-backend harness plus one manual desktop restart qualification before full GUI automation. A plugin-only byte replacement test does not by itself satisfy N-1→N.

Dependencies: P1-02, NEW-P1-01 and NEW-P1-02. Do not change: signature verifier, signed-version requirement, production endpoint, deny capabilities, or explicit user restart. Acceptance criteria: complete chain observed, negative cases fail without destroying the old runnable installation, and fixture builds cannot be published as stable.

### P1-06 — Release protections are absent in current GitHub configuration

Status: CONFIRMED externally at verification time, not inferred from repository files. Severity: P1 governance. Implementation risk: MEDIUM. Proposed remediation: APPROPRIATE.

Evidence: these authenticated **read-only** API queries returned successfully on 2026-10-13:

```text
gh api repos/Nandem1/nndsk-ro-launcher/branches/main \
  --jq '{name, protected, sha: .commit.sha}'
{"name":"main","protected":false,"sha":"b8c1bbdc84f92311ac28b02179036d887cb21ef3"}

gh api repos/Nandem1/nndsk-ro-launcher/rulesets \
  --jq '[.[] | {id,name,enforcement,target}]'
[]

gh api repos/Nandem1/nndsk-ro-launcher/environments/release \
  --jq '{name,protection_rules,deployment_branch_policy}'
{"deployment_branch_policy":null,"name":"release","protection_rules":[]}
```

Primary endpoints: [main branch](https://api.github.com/repos/Nandem1/nndsk-ro-launcher/branches/main), [rulesets](https://api.github.com/repos/Nandem1/nndsk-ro-launcher/rulesets), [release environment](https://api.github.com/repos/Nandem1/nndsk-ro-launcher/environments/release). This is a timestamped observation, not a guarantee that settings will remain unchanged. Legacy tag protection, collaborator permissions and private secret scope were not independently enumerated; no claim of key compromise is made.

Invariant: modification of releasable code/tags and use of signing credentials must require the intended review/CI authority.

Reproduction: the API above. Contrary to an overbroad interpretation of the audit, `.github/workflows/release.yml` already uses `environment: release` for config and signing, checks green push CI for the exact SHA, scopes permissions, checks exact artifact hashes and publishes only a draft. It lacks effective external reviewer/branch restrictions because the configured environment has none.

Existing coverage: repository invariant tests prove workflow structure, not server-side protection. No unit test can prove current GitHub rules.

Minimum regression verification: after an authorized administrator changes settings, export a redacted policy snapshot and read back required review/CI, main force-push/deletion restrictions, tag creation/update/deletion policy and release environment restrictions/review. Verify bypass actors explicitly; do not perform destructive tag tests on published releases.

Recommended remediation: smallest ruleset/environment changes that enforce the desired release authority, with a documented emergency path. Signed tags are optional additional identity evidence, not a substitute for required reviews or signing-job isolation.

Alternative simpler remediation: protect main and release credentials first, then add tag rules after confirming the existing release workflow still functions. Dependencies: independent of source remediation; P1-07 consumes its approval gate. Do not change: exact-byte build→smoke→sign→draft separation or published tags. Acceptance criteria: API readback proves enforced controls and a legitimate draft workflow still succeeds. No external mutation was authorized or performed in this pass.

### P1-07 — Qualification before stable is underspecified, not absent promotion control

Status: PARTIALLY_CONFIRMED. Severity: P2 process/proof. Implementation risk: LOW. Proposed remediation: TOO_COMPLEX if it creates another channel/workflow before using existing drafts.

Evidence: `release.yml` ends with `gh release create --draft`; AGENTS, the release skill and `docs/features/UPDATER.md` reserve publication for the user. `scripts/updater-release.mjs` produces `latest.json`; it becomes visible through latest only on publication. No required real-runtime/compatibility evidence or soak exit criteria are encoded. Historical rapid tags do not prove that no manual qualification occurred.

Invariant: stable discovery exposes the exact candidate that completed appropriate qualification.

Reproduction / existing coverage: inspect draft creation and release instructions. Workflow tests prove staging into a draft, not manual soak. No timing-based product defect is established.

Minimum regression verification: candidate checklist ties exact AppImage digest to both runtime legs, authorized game-hash matrix, update evidence, repeated launch/stop and any unresolved failures. Promotion references that digest; rebuilding after qualification invalidates evidence.

Recommended remediation: use the existing draft as the candidate and record concrete workload/results before publication. A 12–24-hour soak may help stateful regressions, but elapsed time alone is not evidence. Alternative simpler remediation: a concise required qualification record in the existing release procedure, before any beta/stable channel infrastructure.

Dependencies: P1-04/05/06. Do not change: version/tag rules, agent prohibition on publishing, or latest endpoint. Acceptance criteria: every stable promotion has reviewable exact-artifact evidence and explicit untested compatibility boundaries.

### P2-01 — Toolchain selection is not reproducible

Status: CONFIRMED. Severity: P2. Implementation risk: LOW. Proposed remediation: APPROPRIATE with narrower claims.

Evidence: root/workspace and crate manifests have no `rust-version`; no `rust-toolchain.toml`, `.node-version`, `.nvmrc`, `.tool-versions` or `mise.toml` was found. `package.json` has no engines. CI/release/audit use floating `toolchain: stable`, and Node major `22`. Actions themselves are SHA-pinned; Rust compiler and Node patch release are not. This machine used Rust 1.98.1 and Node 26.8.1.

Invariant: local and CI builds use an intentional compatible toolchain; MSRV and chosen build version are not conflated.

Reproduction / existing coverage: repository search confirms absence. Current compilation passed; the consolidated document's specific older-Rust failure was not reproduced, so no precise MSRV is asserted.

Minimum regression test: clean locked build/test/static checks on the selected exact toolchain; test the declared MSRV separately if claiming support for it. Recommended remediation: select tested Rust and Node versions, declare engine range for supported Node, and make workflow references consistent. Alternative: pin only the supported build version first, document MSRV as unqualified until tested. Dependencies: independent; helps P1-04. Do not change: lockfile dependencies or runner artifacts just to match a preferred compiler. Acceptance criteria: one documented toolchain source and passing locked builds with matching CI/release configuration.

### P2-02 — Dependency policy is not evaluated on pull requests

Status: CONFIRMED. Severity: P2. Implementation risk: LOW. Proposed remediation: APPROPRIATE.

Evidence: `.github/workflows/dependency-audit.yml` triggers on weekly schedule and workflow dispatch; release invokes the same policy. PR `ci.yml::quality` runs policy unit tests through `npm test` but never invokes live npm/RustSec audits. `release-cache` installs cargo-audit on main without running its policy. No overlooked PR dependency-policy job exists.

Invariant: a PR changing the shipped dependency graph receives the same policy decision before merge that release will require.

Reproduction / existing coverage: workflow inspection; existing policy tests validate classification/malformed-report handling. Both live policy commands passed during this pass; this does not provide automatic future PR enforcement.

Minimum regression test: workflow invariant checks require PR invocation of the shared policy and prohibit swallowed failures; fixture policy tests continue rejecting malformed reports and blocking defined severities. Recommended remediation: reuse `dependency-audit-policy.mjs` in PR CI (or add PR trigger to the existing audit workflow) and make required-check names stable. No `npm ci` is needed for npm lockfile audit. Alternative: separate PR audit jobs to avoid slowing test jobs. Dependencies: none. Do not change: severity policy, explicit warning visibility, SHA pins or signing isolation. Acceptance criteria: PRs get npm and Rust policy status, and release still enforces it on exact release inputs.

### P2-03 — Flags need selective retirement, but an inventory already exists

Status: PARTIALLY_CONFIRMED. Severity: P3 architectural/coverage debt; concrete defects are separately prioritized. Implementation risk: MEDIUM. Proposed remediation: APPROPRIATE for ownership/coverage policy; blanket deletion is TOO_WEAK as a compatibility policy.

Evidence: `docs/RO_RUNTIME_ARCHITECTURE_PLAN.md:252` already lists all seven runtime/rollback flags and defaults; ADR-006 documents benchmark behavior. Each boolean parser defaults on and only exact string `0` disables it (`false`, empty and `1` remain on). Both branches are reachable in production. `utils/wine.rs` already marks legacy graphics helpers deprecated with intended retirement `2026-12-18`; that is a target, not proof of readiness.

Invariant: every retained branch has a known operational purpose and test envelope; retirement cannot invalidate persisted prefix identity or change selected runners.

Full relevant inventory at this HEAD:

| Variable | Default and call sites | Coverage / reachable alternate behavior | Disposition |
| --- | --- | --- | --- |
| `RO_LAUNCHER_SESSION_SUPERVISOR` | On. `runner_sessions/mod.rs`, `exec.rs::begin`; installation session gate; observations/benchmark facts. | Parser on/off test; supervised process suite. Off spawns direct children; lifecycle equivalence not tested. | Explicit one-release rollback. P1-03 retirement after real proof. |
| `RO_LAUNCHER_RUNTIME_GRAPHICS` | On. `runtime/apply.rs`; launcher `session.rs`; server tools session; prefix command requirements; dependency checks; observation/benchmark metadata. | Parser tests and structured/legacy environment matrix for game/maintenance. Off executes legacy graphics builder; no assembled off-mode runtime gate. | Temporary migration switch. Retire after runtime parity; keep graphics/manifest semantics. |
| `RO_LAUNCHER_PREFIX_V3` | On. `runtime/identity.rs::resolve_prefix_binding_for_location`; prefix setup manifest writer; observation metadata. | Parser, v3 collision/foreign-server identity tests; no complete both-env process matrix. Already-verified v3 is still selected and written even with `0`. Valid v2 is reused. | Temporary new-write policy. Deleting toggle must retain v2/v3 readers and saved paths. |
| `RO_LAUNCHER_RUNTIME_COMPAT` | On. `runtime/compatibility.rs`; `deps/check.rs`; `server_tools/pe.rs`; observation facts. | Parser, exact-hash catalog and legacy recommendation tests. Off uses legacy checks, not forced runner migration. | Migration switch; retire only preserving warnings/hash specificity. |
| `RO_LAUNCHER_RUNTIME_SHADOW` | On. `runtime/shadow.rs`; launcher, prefix commands, dependencies, server tools; observation metadata. | Parser on/off, comparator drift/redaction and five-target parity tests. Off skips diagnostic comparison; no assembled off-mode gate. | Diagnostic migration aid; strong early retirement candidate after graphics parity evidence. |
| `RO_LAUNCHER_RUNTIME_OBSERVE` | On. `runtime/observation.rs`, `observation_store.rs` enqueue/write paths; launcher chooses IDs/plan; benchmark linkage. | Parser and record/redaction/outcome/store tests; no full disabled launch matrix. Off stops new recording, preserves existing files. | Useful user-controlled diagnostics/storage opt-out; reasonable permanent setting, not automatically dead legacy. |
| `RO_LAUNCHER_RUNTIME_BENCHMARK` | On. `runtime/benchmark.rs`, `benchmark_store.rs`, `commands/benchmarks.rs`; launcher plan resolution. | Parser, CSV/metric/comparability/store tests. Off refuses attachment/capture/import/visual mutations; reading/export remains available. | Supported research tooling per ADR-006; decide product scope before removal. |
| `RO_LAUNCHER_DISCORD_APPLICATION_ID` | No hard-coded default; runtime env → generic `DISCORD_APPLICATION_ID` → compile-time equivalents. `presence/transport.rs:49`; release workflow/require-release-env. | Transport tests and release config validation; no live Discord qualification here. | Permanent public configuration, not a kill-switch. |
| `RO_LAUNCHER_TEST_RUNTIME_ARCHIVE` | Unset. Ignored `artifacts/import.rs` artifact test. | Explicit real archive verification without executing Wine. | Test input only; not production surface. |
| `RO_LAUNCHER_TEST_WINE716_ARCHIVE` | Unset. Ignored import test. | Real import and `--version`, not PE integration. | Test input only. |
| `RO_LAUNCHER_CATALOG_ENV_TEST_CHILD` | Unset. `artifacts/source.rs` test subprocess marker. | Tests that ambient env cannot redirect the catalog. | Test control only. |
| `RO_FIRST_RUN_RUNNER`, `RO_FIRST_RUN_UMU`, `RO_FIRST_RUN_SESSIOND`, `RO_FIRST_RUN_APPDIR`, `RO_FIRST_RUN_REAL_CHILD`, `RO_FIRST_RUN_TEST_CHILD` | Unset. Ignored prefix runtime test / isolated registry test. | Select explicit fixture binaries or child roles; no production rollout branches. | Keep as harness controls; do not promote into production overrides. |
| `RO_SESSIOND_TEST_BINARY` | Cargo-built sidecar by default. `orphan_reparent.rs`; release smoke sets extracted path. | Both source and bundled sidecar workflows. | Essential exact-artifact test control. |
| `RO_YAMA_ALLOW_UNVALIDATED` | Unset. Exact `1` allows explicit Yama assertion opt-out on unsuitable hosts. | Fixtures expose the gap; release smoke rejects any set value; workflows forbid it. | Keep diagnostic-only; never use to obtain release green. |
| `RO_YAMA_ROLE` | Unset. Test worker/intermediate process roles only. | Yama/subreaper subprocess tests. | No production flag. |

Existing coverage is substantially better than “flags untested,” but parser tests do not prove combinations of production branches. Environment values are read dynamically; no supported UI changes them mid-operation.

Minimum regression test for retirement: golden invocation/prefix-binding equivalence on saved v2/v3/custom states, plus real runner qualification for lifecycle/graphics switches. For retained branches, one subprocess test with env cleared/set avoids unsafe parallel global env mutation.

Recommended remediation: extend the existing table with owner, support status, specific removal evidence and review date. Remove shadow/graphics migration paths in separate small changes only after qualification. Preserve observation opt-out if still useful. Alternative simpler remediation: document retained switches now and defer code deletion until its prerequisites pass.

Dependencies: P1-03/04; decisions simplify P2-04/06/08. Do not change: persisted schemas, fingerprints, legacy saved paths or game configuration. Acceptance criteria: no undocumented production toggle; each deletion has evidence and migration-independent behavior.

### P2-04 — Research is reachable, but D7VK is already isolated

Status: PARTIALLY_CONFIRMED. Severity: P3. Implementation risk: MEDIUM. Proposed remediation: WRONG_ABSTRACTION if it moves all listed files to a new crate/feature without tracing consumers.

Evidence: `runtime/mod.rs` compiles model/resolver/apply/identity/fingerprints, observation/benchmark stores and shadow in the host. Launcher session enqueues observations around real launch/exit. `lib.rs` registers observation/benchmark IPC; `commands/benchmarks.rs::start_runtime_benchmark_run` attaches to an existing Running identity and does not spawn another game. ADR-006 requires imported CSV and no injected overlays/autotuning. Observation writes use blocking tasks, retention limits (200 records/90 days) and redaction; failure is diagnostic. They do not promote catalog evidence or change runner selection. Shadow compares environments and reports discrepancies, without applying its comparison result.

`d7vk_spike` is behind `#[cfg(test)]` in `runtime/mod.rs:24`, excluded from the production binary. ADR-005 explicitly declares no-go, with no production profile/download and a test ensuring it remains outside the catalog. The live spike script is an explicit scratch research tool, not called by workflows or launcher.

Invariant: runtime selection/application remains authoritative and independent of measurement; research cannot inject DLLs or mutate compatibility conclusions.

Reproduction / existing coverage: the production call graph confirms observations and benchmark commands are reachable, but does not substantiate “D7VK affects production.” Comparator, record privacy, outcome classification, benchmark comparability and catalog exclusion tests cover these boundaries.

Minimum regression test for a module move: preserve existing outputs/fingerprints and demonstrate record I/O failure/disabled measurement does not alter invocation, launch result or shutdown. Recommended remediation: if navigation remains difficult after flag retirement, group observation/benchmark consumers under a small internal measurement module, leaving runtime data types/authority where needed. Alternative simpler remediation: document one-way dependencies and trim re-exports; leave test-only D7VK in place. No new Cargo feature/state-space is justified.

Dependencies: P2-03 first. Do not change: runtime plans/fingerprints, exact-hash catalog, benchmark protocol, stored observation compatibility or no-go D7VK decision. Acceptance criteria: behavior unchanged and a clearer real responsibility boundary, not merely fewer lines per directory.

### P2-05 — Manual IPC contracts have an actual uncovered field mismatch

Status: CONFIRMED. Severity: P2. Implementation risk: LOW for the targeted correction/fixtures, MEDIUM for codegen. Proposed remediation: APPROPRIATE for targeted fixtures; codegen presently NEEDS_DESIGN_WORK.

Evidence: `models/dependency.rs:21–27` uses enum-level `rename_all = "camelCase"`, which renames variants but not their fields. The executed probe of the actual type produced `evidence_id`; `src/shared/types.ts:326` declares `evidenceId`; `features/settings/advanced.logic.ts:74` reads it and falls back to literal `evidence`. Existing frontend tests hand-author the desired camelCase JSON. `models/update.rs`, by contrast, explicitly uses `rename_all_fields = "camelCase"` and has a serialization test.

Invariant: producer serialization and consumer expectations agree on tags, field names, null/absent behavior, numeric ranges and allowed variants. `invoke<T>` and `as T` are compile-time assertions, not runtime validation.

Exact manually duplicated boundary inventory (Rust names unless mapped explicitly):

| Rust source | TypeScript counterpart in `src/shared/types.ts` / `api.ts` |
| --- | --- |
| `models/progress.rs`; `utils/events.rs` | `ProgressEvent`→`ProgressPayload`, `LogEvent`→`LogEventPayload`, `ExitEvent`→`ExitEventPayload`. |
| `models/game_client.rs`, `models/memory.rs` | `GameClientStatus`, `GameClientSnapshot`, `MemoryAccess`, `ProfileMemory`. |
| `models/settings.rs`, `models/storage.rs`, `models/runner.rs` | `AppSettings`, `StorageNotice` (source/kind enum literals inlined), `RunnerInfo`. |
| `models/server.rs`, `models/launch.rs` | `PrefixMode`, `ServerConfig`, `LaunchStrategy`, `LaunchConfig`, `LaunchValues` (TS record / Rust validated newtype). |
| `models/installation.rs` | `InstallationBinding`, `InstallationStatus`, `InstallationDraft`, `CreateInstallation`. |
| `ro-tools-core` autopot/autobuff/spammer config modules; corresponding host status models | `AutopotConfig`, `AutobuffRule`, `AutobuffConfig`, `GearSwitchRule`, `GearSwitchConfig`, `ShiftModeConfig`, `SpammerConfig`, `AutopotStatusEvent`, `AutobuffStatusEvent`, `SpammerStatusEvent`. |
| `ro-tools-core/src/domain.rs`; host scanner definitions in `tools/autopot/scanner.rs` | `ClientProfile`, `DetectedMemoryLayout`, `MemoryScanProgress`, `DetectedNameAddress`, `DetectedLevelAddress`, `LevelScanProgress`, `DetectedMapAddress`, `MapScanProgress`. `MemoryScanResult` is frontend aggregation, not a separate matching Rust DTO. |
| `models/dependency.rs` | `DependencyStatus`, `RuntimeCheck`, `RuntimeCheckSeverity`, `CompatibilityAssessmentIpc`, `CompatibilityRecommendationIpc`, `CompatibilityStatus`, `RuntimePlanSummary`; assessment TS permits optional fields more broadly than Rust variants. |
| `models/environment.rs` | `EnvironmentDomain`, `EnvironmentIntent`, `EnvironmentIssue`, `EnvironmentAction`, `EnvironmentAssessment`; `LaunchReadiness`, `ToolProvider`, `HostFamily` are inlined TS unions. |
| `models/server_tools.rs`, `models/tool_kind.rs` | `ToolInfo`, `DgVoodooStatus`, `ClientDiagnostics`, `ServerToolsStatus`, install/uninstall result types, `ToolKind`. |
| `models/observation.rs` | `RuntimeObservationSummaryIpc`→`RuntimeObservationSummary`; export result is inline `{ exportedCount: number }` in API. |
| `models/benchmark.rs` | Summary/comparison/arm/frametime/delta/gate `*Ipc` types→TS `Benchmark*`; comparability union; request DTOs `StartRuntimeBenchmarkRunIpc`, `BenchmarkResolutionIpc`, `CompareRuntimeBenchmarksIpc` and export result are duplicated inline in API signatures. |
| `models/update.rs` | `UpdateSnapshot`, `UpdatePhase`, `ReleaseSummary`, `UpdateFailureClass`, `UpdateUnavailableReason`. |

Existing coverage: `contract-fixtures/server-configs.json` is the **only fixture imported by frontend contract tests**. Rust also reads it, covering valid/invalid server boundaries, tool defaults and legacy gear migration. Other `contract-fixtures/runtime-*`, dgVoodoo and D7VK files are substantial Rust/domain/disk-format goldens, not automatic TS parity proof. Updater serialization tests directly check selected Rust output; frontend updater tests independently use handwritten snapshots. Installation/environment/server-tool/status/scanner responses lack shared end-to-end serialization fixtures.

Reproduction: the serialization probe above plus the advanced-settings consumer proves lost evidence display; no fabricated generated DTO failure is assumed. Nullability drift is also possible where Rust emits `Option` null and TS marks a field merely optional; evaluate actual input/output direction before changing types.

Minimum regression test: serialize every `CompatibilityAssessmentIpc` variant from Rust into a checked fixture; consume it without unsafe casts in TS and assert the displayed evidence ID. Include unknown/optional recommendation. Extend next to all updater phases, client status/memory and installation responses with null/absent cases. Rust must compare its actual serializer output to the fixture, not just deserialize permissively.

Recommended remediation: fix the demonstrated enum-field contract and add representative bidirectional fixtures for high-risk IPC first. Keep behavior/default validation in both required boundaries. Codegen can later remove declaration duplication if an evaluated tool correctly models serde tags/renames/defaults/newtypes/options and detects stale generated output. It would not replace semantic validation and would add a build dependency/workflow now.

Alternative simpler remediation: a compact Rust-produced JSON corpus checked by TS tests, with coverage accounting per public DTO family. Dependencies: independent targeted fix; updater corpus follows final P1-02 state model. Do not change: public schemas accidentally, signed update trust inputs, internal runtime fingerprint encodings or tolerant legacy config reads. Acceptance criteria: actual producer/consumer parity fails on a field rename, wrong variant or unexpected null; the UI shows the intended evidence ID.

### P2-06 — Hotspots exist; blanket splitting is not a correctness task

Status: PARTIALLY_CONFIRMED. Severity: P3. Implementation risk: MEDIUM. Proposed remediation: NEEDS_DESIGN_WORK for a concrete seam; a mandatory large refactor is WRONG_ABSTRACTION.

Evidence: named files exist. `runner_sessions/registry.rs` is 1,986 lines with its main test module starting at 970; most remaining production code is cohesive session admission/leases/shutdown. `runner.rs` is 1,740 lines, tests principally from 1,129; `launcher/session.rs` 1,161 (tests from 1,025); prefix setup 1,068 (tests from 783); uinput worker 1,647 (tests from 936); spammer loop 1,086 (tests from 951). Existing submodules already isolate protocol, bootstrap, diagnostics, memory and artifacts.

Invariant: responsibility boundaries should make ownership understandable without changing the acquisition/cleanup story.

Reproduction / existing coverage: complexity is observable, not a specific failing behavior. Registry, input and spammer tests cover substantive transitions; LOC does not establish inadequacy. Minimum regression test: reuse the affected lifecycle/behavior suite for a proposed extraction; add a test only for an uncovered boundary the extraction reveals.

Recommended remediation: keep each correctness fix local, then optionally extract a transaction owner or updater operation mechanism that now has its own invariant. Preserve registry orchestration rather than dividing it into many pass-through files. Alternative simpler remediation: leave files intact and document ownership near the relevant types. Dependencies: relevant fixes and flag decisions. Do not change: locking order, leases, protocol or timing in a structural PR. Acceptance criteria: a reviewer can name the extracted invariant; behavior and existing tests remain unchanged. No standalone “split all hotspots” PR is warranted.

### P2-07 — Typed errors should follow decisions, not replace all strings

Status: PARTIALLY_CONFIRMED. Severity: P3. Implementation risk: MEDIUM. Proposed remediation: APPROPRIATE only locally.

Evidence: artifact/prefix/runner APIs return strings. `launcher/session.rs:406–407` classifies cancellation/timeout from Spanish substrings to construct an observation outcome. But `runner_sessions/registry.rs::SessionError` already has kind/message, updater `BackendError` and `UpdateFailureClass` are typed, and runtime resolution/environment conflicts use enums. The suggested `SessionError`/`UpdaterError` migration is partly already solved.

Invariant: a caller's control-flow/outcome decision must survive wording/localization changes. Reproduction: changing the cancellation/timeout text would silently change observation classification; no localization change was performed. Existing coverage exercises wait failures and outcome classification separately, not text-independent linkage.

Minimum regression test: typed launch-wait outcomes for user cancellation, timeout, controller error and backend failure map correctly while display text varies. For transaction fixes, distinguish primary failure from cleanup/restore failure with real filesystem tests.

Recommended remediation: return a small typed launch-wait error where classification occurs; add transaction error context with P1-01 if useful. Retain display conversion at IPC. Alternative: move classification into the producer before formatting, avoiding a new global error hierarchy. Dependencies: local correctness tasks. Do not change: IPC messages without intent, retry semantics or existing typed session/backend contracts. Acceptance criteria: no decision depends on localized text in the changed path; no repository-wide Result rewrite.

### P2-08 — Discarded results and dead-code annotations require classification

Status: PARTIALLY_CONFIRMED. Severity: P3 except the concrete updater boundary in NEW-P1-01. Implementation risk: LOW. Proposed remediation: APPROPRIATE when selective.

Evidence: exact current search in `src-tauri/src` finds 190 `let _ =` and 25 item annotations matching `#[allow(dead_code)]`, not the reported 28. Commit `b7f1b2a` already introduced `utils/diagnostics.rs::report`, bounded rotation and UI/stderr mirroring, used by runtime observation persistence and failed kills. Ignored Tauri event sends, oneshot notification sends, test directory removal and best-effort waits are not all defects. `state/game_process.rs::ProcessState::Running.runtime` and registry guards deliberately own RAII leases even without field reads; deleting them would be harmful. `runner.rs` also has test-only helper methods.

Invariant: consequential background/rollback failures remain observable and ownership fields remain alive; expected receiver disappearance need not become fatal.

Reproduction / existing coverage: inspect concrete call sites. Artifact backup/staging cleanup still discards errors; global updater shutdown discards tool/session errors. Diagnostics tests cover no-app writes, redaction/rotation. Counts alone do not prove a failure; most ignored operations were not individually fault-injected.

Minimum regression test: denied backup cleanup preserves the successful target and produces one bounded diagnostic; failed updater shutdown must prevent installation (NEW-P1-01). Recommended remediation: classify only production effects first, delete truly unused scaffold such as Starting, document RAII fields, propagate errors only where the caller can act. Alternative: no changes to benign event-send/test-cleanup ignores. Dependencies: NEW-P1-01, P1-01, P1-03 and P3-05 cover the concrete work. Do not change: timing/cleanup by introducing blocking log I/O everywhere or dropping guards. Acceptance criteria: each touched ignore has a stated policy; no swallowed consequential error in that path.

### P2-09 — Residual PID read window is real but not a demonstrated high-impact failure

Status: PARTIALLY_CONFIRMED. Severity: P3 theoretical TOCTOU. Implementation risk: MEDIUM. Proposed remediation: APPROPRIATE to document/evaluate, not to redesign process identity.

Evidence: `crates/ro-tools-linux/src/proc_memory.rs::open_for_identity` verifies before and after opening `/proc/PID/mem`; that file descriptor is retained. `read_bytes_at:483` verifies before `process_vm_readv`, returns immediately on successful read, and verifies again before proc-mem fallback. `try_vm_read:144` also checks only before the syscall. `memory_sessions/session.rs` retains the stable identity/ancestor; scans use the same reader per chunk. Signals use separate pidfd protection.

Invariant: data consumed by tools belongs to the captured process instance. Potential schedule: verify A → A exits and is reaped → PID recycled for accessible B → vm-read resolves B. No PID reuse/read of B was reproduced. Kernel permissions/Yama, rapid timing requirements, address coincidence and the pinned proc-mem fallback reduce practical exposure; the retained fd does not pin the separate vm-read syscall's PID lookup.

Existing coverage: `stale_identity_rejects_every_reader_backend_even_when_pid_exists` directly rejects intentionally stale identity on a live PID; Yama tests prove access boundaries with synthetic processes. They do not force reuse between check and syscall.

Minimum regression test if changing behavior: injected identity verifier transitions between pre/post read; result is discarded and not fed to tools. A real child-exit/proc-mem test should prove a retained fd never switches to a successor process; avoid claiming deterministic PID-reuse proof from an incremented timestamp fixture.

Recommended remediation: document the kernel boundary and evaluate post-read validation/discard before consuming vm-read data; assess whether preferring a successfully opened proc-mem fd is practical under the supported kernels. Post-read verification rejects stale results, but is not proof that no transient read of another process occurred. Alternative: retain current implementation with explicit residual-risk documentation until real impact justifies a backend change. Dependencies: none. Do not change: pid+start_time, pidfd signaling, read-only memory, Yama=1 or anti-cheat boundaries. Acceptance criteria: precise safety claim and tests matching it, with no performance/permission regression disguised as stronger identity.

### P3-01 — Release procedure duplication, with limited actual staleness

Status: PARTIALLY_CONFIRMED. Severity: P3. Implementation risk: LOW. Proposed remediation: APPROPRIATE to deduplicate; a new canonical filename is optional.

Evidence: AGENTS, `.cursor/skills/release-ro-launcher/SKILL.md` and `docs/features/UPDATER.md` repeat bump/main-CI/tag/draft instructions and mention already-published v0.1.0. That historical statement remains true; it does not explicitly assert v0.1.0 is latest. The skill correctly requires inspecting the latest published release when choosing a version. UPDATER's failed-draft cleanup instruction lacks the skill's explicit approval qualifier; avoid expanding cleanup authority through duplicated prose.

Invariant: one authoritative release procedure preserves five-file versioning and user-only publication. Existing coverage: release-invariant tests validate scripts/configuration, not prose consistency. Minimum regression verification: links/commands resolve and all entry docs refer to the same authority. Recommended remediation: keep the existing release skill as procedure authority, UPDATER as trust/key reference, and shorten duplicated instructions. Alternative: introduce `docs/RELEASE.md` only if it actually reduces copies. Dependencies: P1-07 qualification additions. Do not change: version files, tags, releases or historical ADR evidence. Acceptance criteria: no conflicting process instructions or stale “current release” assertions.

### P3-02 — Key incident runbook is incomplete; rotation is already described

Status: PARTIALLY_CONFIRMED. Severity: P3. Implementation risk: LOW. Proposed remediation: APPROPRIATE for incident handling; blanket “add passphrase” is TOO_WEAK for CI credential compromise.

Evidence: `docs/features/UPDATER.md:10` shows generation with `-p ''`; workflow passes `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. The docs' rotation section and ADR-007 already explain that old clients require an old-key-signed bridge embedding the new public key, or reinstall. Actual private key encryption, backup and access policies are CANNOT_VERIFY and were not inspected; GitHub cannot return secret contents.

Invariant: maintain an authenticated update path and a recovery plan for lost/compromised signing authority. Existing coverage: release signature/version tests, no incident drill. Minimum regression verification: disposable-key exercise showing old→bridge→new trust and rejection of a wrong key, plus a documented out-of-band reinstall path for loss/compromise where a bridge is unavailable or unsafe.

Recommended remediation: document offline backup/custody, access revocation, release-channel freeze, compromise notification and client recovery; explain that storing key/password under identical job access does not separate authority. Alternative: keep automated signing unchanged and improve the runbook first. Dependencies: P1-06. Do not change: production key/pubkey as part of documentation cleanup or request secret disclosure. Acceptance criteria: loss and compromise both have executable owner procedures, and rotation guidance preserves existing clients where possible.

### P3-03 — Provenance/SBOM is an optional maturity increment

Status: CONFIRMED as absent enhancement. Severity: P3. Implementation risk: LOW. Proposed remediation: APPROPRIATE after correctness/proof.

Evidence: workflow publishes AppImage, signature, SHA-256, smoke evidence and latest metadata; no SBOM/attestation job or command is present. Runtime receipts already record pinned source/artifact identity; they are not a complete app SBOM. Invariant: any provenance statement describes the actual shipped bytes and materials. Existing tests prove workflow/signature invariants, not SBOM completeness.

Minimum regression verification: validate generated schema, include the locked frontend/Rust graph and bundled sidecars/assets, and bind its subject digest to the tested AppImage. Recommended remediation: generate metadata without signing-secret access and attach it to the same draft. Alternative: begin with a dependency inventory and exact-artifact digest before more elaborate attestation infrastructure. Dependencies: stable build→smoke→sign pipeline. Do not change: authenticity gate, artifact bytes after signing, or runtime test priority. Acceptance criteria: truthful exact-artifact metadata, no new credential exposure. No current compromise is inferred from absence.

### P3-04 — Unsafe boundary explanations are inconsistent

Status: CONFIRMED. Severity: P3 documentation debt. Implementation risk: LOW. Proposed remediation: APPROPRIATE.

Evidence: `utils/operation_lock.rs` zero-initialized `libc::flock`, `fcntl`, fork and raw descriptor test helpers; `ro-tools-linux/src/wine_process.rs` pidfd syscalls/OwnedFd construction; `proc_memory.rs::read_via_vm` raw iovecs; `ro-sessiond/src/main.rs` prctl/fcntl. Some comments explain intent, but local safety obligations are uneven and do not consistently use SAFETY. No undefined behavior was proved by missing comments alone.

Invariant: each unsafe operation satisfies pointer lifetime/length, descriptor ownership, syscall ABI and post-fork restrictions. Existing tests validate behavior; they do not prove memory safety. Minimum verification: focused human review of arguments, lifetimes and ownership, followed by fmt/clippy and existing syscall/process tests. Recommended remediation: add meaningful local explanations while reviewing actual obligations, especially async-signal-safe child code. Alternative: do not add vacuous comments to safe scalar syscalls just to meet a count. Dependencies: none. Do not change: syscall/locking/fork behavior in a documentation-only patch. Acceptance criteria: explanations identify why unsafe is valid rather than restating the call.

### P3-05 — SessionState::Starting is never constructed

Status: CONFIRMED. Severity: P3. Implementation risk: LOW. Proposed remediation: DELETE_INSTEAD.

Evidence: `runner_sessions/registry.rs:238` declares Starting under `allow(dead_code)`; begin-operation and shutdown match it, but the only new `RunnerSessionInner` is constructed after handshake as Ready (`:488–504`). A per-prefix startup mutex represents in-progress startup externally. Searches found no Starting assignment/construction.

Invariant: states represent reachable lifecycle facts. Existing coverage: handshake failure, startup-lock/shutdown concurrency and plan-change tests; none requires Starting. Minimum regression verification: remove variant/unreachable branches, compile exhaustively and run those existing tests. Recommended remediation: delete it; no new runtime transition is needed. Alternative: leave it temporarily until adjacent lifecycle work lands, without pretending it is active state. Dependencies: optional after lifecycle changes. Do not change: startup lock, admission closure or ready handshake. Acceptance criteria: same observable lifecycle with fewer unreachable branches.

### P3-06 — Some helpers duplicate; fingerprints and validation contexts are distinct

Status: PARTIALLY_CONFIRMED. Severity: P3. Implementation risk: LOW. Proposed remediation: APPROPRIATE only for proven equivalent helpers.

Evidence: `tools/deps/check.rs::resolve_context` selects server/global context; `commands/prefix.rs::resolve_context` additionally calls `server.validate()`. They are not interchangeable without preserving validation. `ro-sessiond/src/process.rs::read_ppid/is_descendant_of` duplicate parsing/64-hop ancestry logic already in `ro-tools-linux::wine_process`, which sessiond already depends on. Return types differ (`Option` vs `Result`). Test-harness local parsers are not automatically product duplication debt. `runtime/fingerprint.rs` computes prefix identity; `runtime/runtime_fingerprint.rs` computes broader execution identity; `session_anchor.rs` uses the latter digest. ADR-002 explicitly separates them.

Invariant: reuse cannot erase validation, ancestry semantics, or persisted fingerprint domains. Existing coverage: real self/child ancestry and stat-parser tests, sidecar reap tests, prefix/runtime golden fingerprints. Minimum regression test: ancestry equivalence for self, child, exited/unreadable process and unusual comm parsing; keep goldens byte-identical.

Recommended remediation: use the shared Linux ancestry helpers from sessiond if convenient in a small behavior-preserving patch. Alternative: leave the short context selectors local; explain their validation difference. Dependencies: after lifecycle fixes. Do not change: fingerprint material/domain separation or validation placement. Acceptance criteria: no semantic/schema change and no new generic utility merely for similarly named functions.

### P3-07 — Inline styles are an explicit current rendering requirement

Status: PARTIALLY_CONFIRMED. Severity: P3/informational. Implementation risk: MEDIUM if removal is attempted. Proposed remediation: NEEDS_DESIGN_WORK; immediate removal is TOO_WEAK.

Evidence: `src-tauri/tauri.conf.json:27` allows `style-src 'self' 'unsafe-inline'`, not arbitrary inline scripts. Current React styles compute grid columns (`App.tsx`), range styling (`shared/ui/Input.tsx`), popup geometry (`DarkSelect.tsx`) and progress widths (`LaunchButton.tsx`, `AutopotPanel.tsx`). Thus Tailwind's presence does not mean inline styles are unused.

Invariant: untrusted content must not gain execution privileges; CSP changes must preserve the actual webview UI. No style-injection exploit or script execution was demonstrated. Existing React/build tests do not execute WebKit CSP enforcement.

Minimum regression verification if pursued: real Tauri webview under the stricter CSP, exercising dropdown placement, slider styling, progress and responsive rail layout, with no CSP violations or lost presentation. Recommended remediation: defer until there is a justified rendering strategy for dynamic values. Alternative: retain current style policy and current script/connect restrictions. Dependencies: none. Do not change: updater capabilities or broaden script/connect policy to compensate. Acceptance criteria: demonstrated security benefit with visual/interaction parity; do not create a high-priority task from the literal policy string alone.

## 5. Rejected / already-fixed findings

The eight closed findings remain closed for the defects described in the consolidated document:

| ID | Why it should not consume remediation effort |
| --- | --- |
| CERRADO-01 | `scripts/dependency-audit-policy.mjs` parses and validates reports, rejects missing/malformed/error output and applies explicit policy. Its regression tests ran. Current non-blocking Rust warnings are deliberate policy output, not falsely green vulnerabilities. |
| CERRADO-02 | Both Yama fixtures fail when scope is not 1 unless explicit diagnostic opt-out is set. Release smoke rejects that variable and workflow policy forbids it. Explicit process tests passed at scope 1. |
| CERRADO-03 | `smoke-release-artifact.sh` extracts the AppImage, executes its AppRun argument-validation path, checks input sidecar protocol and runs orphan tests against extracted sessiond. It does not merely run unrelated Cargo binaries. The smoke was inspected, not executed locally in this pass. |
| CERRADO-04 | Workflows and composite build action use full remote action SHAs; the executed release invariant passed. This does not pin the Rust toolchain, hence P2-01 remains separate. |
| CERRADO-05 | Primary `signal_process_identity` opens a pidfd, revalidates start time and signals the fd. `pidfd_signal_cannot_reach_a_reaped_process_or_its_pid_successor` ran. Older-kernel/unsupported-operation fallback still verifies then uses kill; do not claim an absolute pidfd guarantee on unsupported systems. No new primary-path regression established. |
| CERRADO-06 | `artifacts/extract.rs::reject_links_resolving_outside` physically canonicalizes links after extraction; the chain escape regression ran. Archive path/type and `unpack_in` defenses remain. This is not merely lexical validation. |
| CERRADO-07 | `operation_lock.rs` uses F_SETLK and process-wide descriptor reuse, with real foreign-process/fork tests. NEW-P2-01 concerns how long ownership is retained, not an argument to replace record locks. |
| CERRADO-08 | Only root Cargo.lock is authoritative; stale src-tauri lockfile is absent. The five-file version invariant with tag v0.3.3 passed. Do not regenerate/bump versions during audit remediation. |

Rejected interpretations/remediations, even where the encompassing finding is partially confirmed:

- No proof that the pinned new Wine/Proton importer overwrites unknown installed directories; it explicitly refuses them.
- No production D7VK deployment; the module is test-only and ADR-005 is no-go.
- No proof that every `let _ =`, RAII-only field or large module is defective.
- No need to merge prefix and execution fingerprints, replace sessiond, or redesign pidfd/record locks.
- No evidence of a compromised/unencrypted production signing key; an example command cannot establish that.
- No evidence that all runtime toggles lack documentation or that no release promotion boundary exists.
- No established high-severity CSP vulnerability, wrong-process memory read, command injection or archive escape from the reviewed paths. Absence of a finding is not a universal security proof.

## 6. Newly discovered blockers

Only plausible P1/P2 omissions are added here. The wire-name defect is folded into P2-05 rather than double-counted.

### NEW-P1-01 — Update maintenance races launch admission and is irreversible on install failure

Status: CONFIRMED from current call graph/interleaving. Severity: P1. Implementation risk: HIGH. Recommended remediation classification: NEEDS_DESIGN_WORK for the small shared admission boundary, not a replacement session architecture.

Evidence:

- `UpdateLease::install` (`tools/updater/session.rs:321–368`) does a second `active_count` check, awaits `shutdown_for_update`, then calls install. `IdleClients` is a one-time count attestation, not an admission lease.
- `commands/launcher.rs::launch_game` and `state/game_process.rs::begin_launch` do not acquire any updater maintenance reservation. The tool lifecycle mutex is released before the asynchronous launch and is not held by update install.
- `tools/updater/mod.rs::shutdown_launcher_services` calls `installations.request_shutdown`, stops presence/tools, calls `sessions.shutdown_all`, waits installations and shuts input. Tool/session errors are discarded. `ShutdownForUpdate for GameState` always returns Ok.
- `runner_sessions/registry.rs:610,623` permanently sets `closing=true`; only a new registry initializes it false. `installations/repository.rs::request_shutdown` similarly closes admission. No restore path exists when `backend.install` fails. Updater tests use `RecordingShutdown`, which cannot reveal this state damage.

Invariant: installation/restart must not terminate newly admitted game work or proceed after unconfirmed cleanup. A failed update must leave the running application usable or in an explicit recoverable restart-required state, not silently half-closed.

Concrete schedules:

1. Installer's final census returns zero. A launch reserves/starts before session shutdown closes admission (shutdown first awaits combat-tool stops). The forced registry shutdown can terminate that newly launched client despite the documented “close clients first” behavior. Registry startup/shutdown locks prevent a leak, but do not implement the updater's no-active-client promise.
2. No clients exist. Update download verifies. Global shutdown permanently closes services. Disk replacement fails, e.g. unwritable installation directory. UI receives Failed and can offer retry/use, but all future supervised launch operations return “El launcher se está cerrando”; installation admission is also closed until process restart.
3. Tool/session shutdown returns errors. Host still reports successful shutdown to the updater and attempts replacement. Diagnostics are not a substitute for returning failure to this caller.

Existing coverage: pre/post-download counts are mocked; registry tests prove terminal closure, which actually confirms why reuse after update failure cannot work. No full GameState failure/recovery or concurrent game admission test exists. These schedules were not run against user games.

Minimum regression test: barriers after final census and before shutdown; concurrent game/preparation/installation admission must either block or cause update refusal without terminating accepted work. Inject install and shutdown failures with a real session registry/fake process and assert the chosen resume/restart behavior. Test cancellation during maintenance and retry.

Recommended remediation: an explicit host maintenance reservation shared with launch/preparation/installation admission; recheck census under that reservation. Separate reversible quiescence for update from terminal application exit, propagate consequential errors, and define rollback/restart-required semantics on install failure. Simpler alternative: defer terminal service shutdown to the explicit restart stage if replacement can safely occur while tools/services are idle, still holding maintenance ownership and confirming it with tests.

Dependencies: P1-02 operation serialization first; P1-05 E2E consumes this behavior. Do not change: multi-client protection, session leases, no automatic game stopping for update, or explicit user restart. Acceptance: no accepted game is killed by a raced update; no installation follows failed cleanup; failure/cancellation leaves a documented recoverable application state.

### NEW-P1-02 — Locked updater dependency replaces AppImage non-atomically

Status: CONFIRMED from pinned dependency implementation; interruption not executed. Severity: P1 availability/recovery. Implementation risk: HIGH. Remediation classification: NEEDS_DESIGN_WORK / narrow dependency fix.

Evidence: `Cargo.lock` pins `tauri-plugin-updater 2.12.0`, checksum `7a5cad8ed5948d988e1018ecd31e27cacedbf72ce3fb972940c3e4bf51639e4b`. The installed source at `/home/nndsk/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/tauri-plugin-updater-2.12.0/src/updater.rs:1053` implements Linux `install_appimage` as: choose temporary directory on same device → rename current AppImage to its `current_app.AppImage` backup → `std::fs::write` new bytes directly to original installed path → restore permissions → drop temporary directory. Returned write errors restore the backup, but there is no transaction recovery or durable atomic new-file activation. `tools/updater/backend.rs:114` directly invokes this method after verified download.

Invariant: killing the updater during replacement must not leave the installed desktop target missing or partially written with no automatic recovery path.

Concrete schedule: rename old AppImage succeeds; host is killed before write starts, or during write/permission restoration. Installed path is absent/partial/non-executable; old image survives in a randomly named temporary directory without a repository recovery mechanism and may later be cleaned. A normal install success also does not establish fsync/power-loss durability. Official signature verification authenticates the downloaded bytes; it does not make the write transaction atomic. This is an availability defect, not evidence that unsigned bytes can pass authentication.

Existing coverage: signature/release tests and mocked install cannot observe plugin filesystem behavior. Minimum regression test: disposable installed AppImage path on a temporary filesystem, barriers/fault injection after old rename and during new write, subprocess kill and recovery/relaunch. Also test same-device fallback, unwritable directories and sync failures. Never operate on the real launcher executable.

Recommended remediation: first pin a regression harness to the current plugin behavior; prefer an upstream or narrowly reviewed dependency fix that writes verified bytes into a sibling, preserves executable permissions, syncs and atomically activates with an explicit recoverable/durable old-state policy. If host coordination is necessary, preserve the official plugin as authenticity authority and bind any installed bytes to its verified candidate; do not introduce another signature verifier or broad installer rewrite. A host-only marker is not sufficient if the executable needed to recover is no longer runnable.

Alternative simpler remediation: retain a recoverable runnable backup plus a documented recovery command as an interim mitigation, while explicitly withholding a crash-safe update claim. This does not fully satisfy the invariant. Dependencies: P1-05 harness; aligns with, but should not be hidden inside, P1-01 prefix work. Do not change: production trust roots, signed-version binding or guest denial. Acceptance: each interrupted replacement leaves a runnable old/new installation or a tested independent recovery path; successful commit durability is stated and verified in proportion to the claim.

### NEW-P2-01 — Two launcher instances can pass prefix bootstrap before either owns usage

Status: CONFIRMED ownership gap; concrete Wine cross-session damage is a strong inference requiring runtime test. Severity: P2. Implementation risk: MEDIUM. Remediation classification: APPROPRIATE to extend ownership lifetime; do not change the lock primitive.

Evidence: `runner_sessions/bootstrap.rs::bootstrap_prefix_for_supervisor` acquires exclusive `OperationGuard("prefix", path)` and releases it on return. `registry.rs::begin_operation_opt:475–528` subsequently spawns/handshakes a supervisor and returns an operation lease; startup locks are per registry/process. `launcher/session.rs:191–195` acquires the shared prefix guard only after that begin returns. `client.rs::spawn_supervisor` removes WINEPREFIX; idle supervisors do not appear as prefix-program ownership in the process scan. No lifetime cross-process supervisor-owner lock or app single-instance enforcement was found in the host builder.

Invariant: one prefix's wineserver shutdown authority must have one coordinated supervisor owner across launcher instances, while allowing multiple clients within that owner.

Schedule: A bootstraps an empty prefix and releases exclusive guard; before A takes shared usage, B bootstraps the same still-empty prefix and also releases it. A/B create independent Ready supervisors, then both acquire shared prefix use and launch. Per-process client/operation counts cannot see the other's lease. Idle or global shutdown from one can run a prefix-wide wineserver shutdown while the other's client remains. The existing guard correctly blocks B when A has already acquired shared usage; that mitigation does not close the earlier window.

Existing coverage: `shared_prefix_lock_blocks_bootstrap_exclusive`, real cross-process lock tests, same-registry two-prefix and multi-client tests. None pauses two independent registries after bootstrap and before shared usage. No destructive reproduction was attempted on real Wine prefixes.

Minimum regression test: two actual launcher-owner subprocesses sharing a temporary prefix path, synchronized at bootstrap/handshake; second ownership must be refused or coordinated for the first owner's entire lifetime. Use real subprocesses because the static in-process OperationGuard map can otherwise mask the issue. Add a real-runtime two-owner test after the bounded process proof; preserve two clients in one authorized owner and independent prefixes.

Recommended remediation: hold a separate canonical-prefix supervisor ownership `OperationGuard` for the session lifetime, acquired before bootstrap and released only after full reap, without conflicting with the existing shared-use/exclusive-mutation guard. Define lock ordering and owner-death recovery explicitly. Alternative: enforce one launcher instance per app-data root if that is an intentional product decision, but retain the per-resource guards for import CLI and other processes.

Dependencies: coordinate recovery P1-01 and P1-04 real-runtime evidence. Do not change: POSIX F_SETLK semantics, canonical keys, shared multi-client usage or manifest authority. Acceptance: deterministic competing-owner refusal/coordination, no cross-owner shutdown, correct crash release/recovery and unchanged same-owner multi-client behavior.

## 7. Dependency graph

Hard ordering and important coordination:

```text
P1-02 updater admission/candidate ownership
  -> NEW-P1-01 reversible host maintenance
  -> P1-05 assembled N-1→N gate

NEW-P1-02 replacement interruption harness + safe install
  -> P1-05 fault/relaunch completion

P1-01 transaction recovery <-> NEW-P2-01 prefix owner lifetime (coordinate)
  -> P1-04 reset/concurrency runtime legs

P2-01 toolchain declaration -> stable repeatable P1-04 environment
P1-04 core real-runner qualification + authorized Sakura/Honey matrix
  -> P1-03 direct-path retirement
  -> P2-03 graphics/shadow migration-flag retirement decisions

P1-04 + P1-05 + P1-06 external governance
  -> P1-07 evidence-backed draft promotion

P2-03 decisions -> optional P2-04/P2-06 simplification
P1-01/02 and NEW-P1-01 -> localized P2-07/P2-08 cleanup
P1-03 deletion -> no need to build a second full direct-child owner
P3-05 deletion -> removes one P2-08 annotation/unreachable state
```

Independent work: P1-06 administrative controls, P2-02 PR audit invocation, the concrete P2-05 wire correction/fixture, P3-01/02 runbook improvements. P3-03/04/06/07 and broader DTO/codegen/module work do not block the correctness fixes. P2-09 is not a prerequisite for keeping the current process identity architecture.

## 8. Proposed PR/task boundaries

Each boundary includes its own adversarial review; none authorizes implementation in this pass.

| Task | Scope and reviewable result | Explicit exclusions |
| --- | --- | --- |
| T1 — Updater operation ownership | P1-02 host/backend atomic admission, stale-result/slot/cancellation tests. | No filesystem installer rewrite or broad frontend refactor. |
| T2 — Updater maintenance lifecycle | NEW-P1-01 shared admission, reversible cleanup/error semantics, real-process failure tests. | No replacement of sessiond or game auto-stop policy. |
| T3 — AppImage replacement safety | NEW-P1-02 focused dependency/harness change, interruption proof and recovery contract. | No new verifier/production transport override. |
| T4 — Prefix transaction recovery | P1-01 prefix marker/recovery/durability, kill-boundary and ambiguity tests. | No runner recipe, identity or prefix-path migration. |
| T5 — Artifact transaction recovery | P1-01 artifact-specific activation/recovery and supporting-extractor cancellation ownership. | No replacing unknown runner directories; no general transaction framework unless T4/T5 actually share it. |
| T6 — Cross-process supervisor ownership | NEW-P2-01 lifetime lock and two-owner subprocess regression. | No changes to POSIX record-lock implementation or same-owner multi-client leases. |
| T7 — Toolchain and PR audits | Prefer two small independent PRs: P2-01 declarations; P2-02 policy wiring. | No opportunistic dependency updates. |
| T8 — IPC field parity | P2-05 compatibility field correction, producer fixture and consumer test; grow DTO coverage separately. | No mandatory codegen rollout. |
| T9 — Real runtime gate | P1-04 Wine/UMU PE smoke, evidence schema, source/bundle distinction. Add reset/handoff legs after their fixes. | No public RO/Gepard automation or graphics claim from a console PE. |
| T10 — Update E2E gate | P1-05 isolated predecessor/current fixture AppImages, signed download/install/relaunch and negatives. | No production secrets or endpoint flags. |
| T11 — Governance / promotion | P1-06 separate authorized settings task; P1-07 + P3-01/02 concise qualification/key runbooks. | No publication, tag mutation or key rotation during the task without its own authorization. |
| T12 — Qualified retirement | P1-03 direct fallback deletion; separate graphics/shadow switch changes under P2-03. | Do not remove legacy persisted-state readers or observation opt-out indiscriminately. |
| T13 — Optional small cleanup | P3-05 dead state; P3-06 ancestry reuse; P3-04 safety explanations; demonstrated P2-07/08 cases. | No “fix all warnings,” LOC gate or broad runtime split. |

## 9. Final implementation order

1. Confirm and apply release governance through a separately authorized administrator task (P1-06); independently fix the small IPC mismatch and wire the PR audit/toolchain checks (P2-05, P2-02, P2-01).
2. Fix updater admission/candidate authority with deterministic concurrency tests (P1-02).
3. Make updater host maintenance reversible and coordinated with game/preparation admission (NEW-P1-01).
4. Establish and fix interrupted AppImage replacement behavior in a disposable harness (NEW-P1-02).
5. Implement prefix recovery with a narrowly defined durable transaction protocol; coordinate the cross-instance supervisor ownership fix (P1-01 prefix, NEW-P2-01).
6. Implement artifact-specific recovery and supporting-extractor cancellation ownership without expanding overwrite authority (P1-01 artifacts).
7. Land the minimal real Wine 7.16 and nndsk-ro-proton/UMU gate, then add reset, handoff and multi-client cases (P1-04).
8. Complete assembled N-1→N update qualification including interruption and failure recovery (P1-05).
9. Qualify authorized Sakura/Honey anchors and remove the direct emergency path if the evidence supports retirement; resolve graphics/shadow flag retirement separately (P1-03, P2-03).
10. Make stable promotion depend on recorded exact-artifact runtime/update/compatibility evidence using the existing draft boundary (P1-07); consolidate release/incident docs (P3-01/02).
11. Address remaining contract coverage and small justified cleanup. Defer general codegen, new crates/features, broad hotspot splitting, CSP replacement and SBOM/provenance until they have concrete value (remaining P2/P3 items).

## 10. What must remain unchanged

- `ro-sessiond` stays a separate subreaper/owner; no sudo/sysctl workaround and no weakening Yama. Extend ownership where missing, not the host's privileges.
- Process identity remains `(pid, start_time)` through discovery, memory access, registration, handoff and signaling; retain pidfd signaling and explicit fallback limits.
- Preserve `RunnerSessionRegistry` operation/client leases, acquisition/shutdown ordering, per-client cleanup, and canonical `OperationGuard` POSIX cross-process locking. Close demonstrated lifetime gaps without replacing those invariants.
- Preserve nndsk-ro-proton through managed UMU as primary, pinned Wine 7.16 as per-server fallback, saved legacy paths, per-server override precedence, and per-server/per-runner prefix identity.
- Never adopt/delete unknown or custom prefixes, migrate an existing prefix to another runner, or rebuild an installed game's protected prefix. Keep old state until its replacement is proven and durably committed under the stated contract.
- Preserve artifact URL/size/hash pinning, defensive archive extraction, no-replace first installation, receipts, manifests, runtime plans and distinct prefix/execution fingerprint domains.
- Preserve Sakura's exact validated Gepard hash/profile and Honey's separately qualified nndsk profile. Unknown hashes may warn; they do not authorize forced runner changes. Preserve legitimate DXVK/dgVoodoo, Wine sync-capability and Wine-7.16-only WebView2 behavior.
- No executable/anti-cheat/packet/server-validation modification, game memory writes, prohibited overlays or D7VK production promotion.
- Keep updater authority and trusted configuration in Rust; retain official signature and signed-version verification, guest deny capabilities, explicit restart, and build→exact-artifact smoke→isolated signing→draft publication separation.
- Do not move published tags, hand-edit versions, expose secrets, or commit user runtime/game/config/build data. This verification pass makes no fixes, commits, pushes, releases, branch changes or external mutations.
