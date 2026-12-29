# nndsk-ro-launcher Final Hardening Plan

> **Record, not a task list.** Written on 2026-10-13 against `v0.3.3` and kept as the reason for the
> `F-xx` identifiers used in code and docs. PRs 1–9 shipped in the 0.4.0 tree. PRs 10–15 are the
> `runtime.yml` and `updater-e2e.yml` qualifications, the removal of the runtime toggles and the
> release qualification record. The two audits it cites stay on the branch
> `backup/paused-project-2026-11-29`. Still open, because code cannot close them: the GitHub
> settings in §12, now in [`UPDATER.md`](features/UPDATER.md#protecciones-de-github), and the
> per-draft evidence in §14, now in the
> [release skill](../.cursor/skills/release-ro-launcher/SKILL.md#qualification-record).

> Tauri, React and Node were removed in 0.5.0: `src-tauri/` is now `crates/ro-launcher-app/`, and the current
> commands are in [`AGENTS.md`](../AGENTS.md).

Status: final planning pass. No product code, tests, or other audit documents were modified.
Source of truth: repository code at the SHA below. Codex/consolidated IDs are cited in brackets
for traceability only; this plan uses its own Final IDs (`F-xx`).

## 1. Baseline

| Item | Value |
| --- | --- |
| Branch | `main` |
| HEAD | `b8c1bbdc84f92311ac28b02179036d887cb21ef3` (tag `v0.3.3`) |
| Codex audited SHA | `b8c1bbdc84f92311ac28b02179036d887cb21ef3` (CODEX_AUDIT_VALIDATION.md §1) — **identical** |
| Working tree | Only untracked `NNDSK_RO_LAUNCHER_CROSS_MODEL_AUDIT_PLAN.md`, `CODEX_AUDIT_VALIDATION.md`, and this file. No tracked modifications. |
| GitHub settings (read-only `gh api`, 2026-10-13) | `main.protected=false`; rulesets `0`; `release` environment `protection_rules=[]`, `deployment_branch_policy=null`. Same as Codex. |

Both audits and this plan refer to the same product code. Dependency source inspected for this pass:
`tauri 2.11.2` (`AppHandle::restart`, `process::restart`) and `tauri-plugin-updater 2.12.0`
(`Update::download`, `install_appimage`) from the local Cargo registry, matching `Cargo.lock`.

## 2. Final executive decision

- **No P0.** Four real P1 blockers stand before a "hardened" stable. They are the updater operation race
  (F-01), irreversible and redundant service shutdown during update install (F-02), non-atomic AppImage
  replacement (F-03), and unrecoverable prefix-reset crash states (F-05).
- **Biggest engineering risk:** the prefix reset recovery (F-05). It touches user data. It must be
  built as an enumerated state machine with a closed set of reachable states, not as a journal.
- **Biggest operational risk:** release governance (F-08). `main`, tags and the signing environment
  are unprotected server-side. Code changes cannot fix this. It is a manual admin task.
- **Several findings shrink or vanish by deletion.** Delete the supervisor-disabled path and the
  pre-release migration toggles. No published release ever ran them by default: every published tag,
  from `v0.1.0` (2026-09-30) on, postdates the commits that made them non-default (2026-09-14 to 09-18).
  Delete the pre-install service shutdown, which Tauri's restart path already performs.
  Add one single-instance lock instead of per-prefix supervisor ownership locks.
- **Feature work:** freeze features that touch updater, prefix/runtime lifecycle, or sessions until
  PRs 1–7 land. UI-only or tool-only features may continue in parallel.

## 3. Findings accepted for implementation

| Final ID | Priority | Finding | Root cause | Evidence | Impl. risk | Depends on | PR boundary |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F-01 [P1-02] | P1 | Concurrent/overlapping updater ops corrupt candidate ownership; check allowed after install | Admission is three separate lock acquisitions; no operation exclusion; phase admission omits `Checking` for install and `ReadyToRestart` for check | `tools/updater/session.rs` `check` (phase read, set Checking, bump generation = 3 locks), `install` (rejects only Downloading/ReadyToRestart); `backend.rs::check` overwrites slot unconditionally | MED | — | PR 2 |
| F-02 [NEW-P1-01] | P1 | Install permanently closes sessions/installations; failure leaves app half-dead; shutdown errors discarded | `install` calls `shutdown_launcher_services` before replacing the file; registry/installations `closing` is terminal | `tools/updater/mod.rs:10-29`; `registry.rs:610,623`; `installations/repository.rs:198`; `lib.rs:168` already runs the same shutdown on `RunEvent::Exit`; `tauri-2.11.2/src/app.rs:588-605` `restart()` from a worker thread = `request_exit` → `RunEvent::Exit` | MED | F-01 | PR 3 |
| F-03 [NEW-P1-02] | P1 | AppImage replaced by rename-away + in-place write; kill leaves missing/partial target | Plugin `install_appimage` design | `tauri-plugin-updater-2.12.0/src/updater.rs:1053-1110`; `backend.rs:114` calls it; `Update::download` (`:680-745`) already verifies signature | MED | F-01 | PR 4 |
| F-04 [NEW-P2-01, widened] | P1 | Two launcher instances can own the same prefix (and the same AppImage/updater, stores, settings) | No process-level exclusivity; prefix guard is released after bootstrap, and idle supervisors hold no guard at all | `bootstrap.rs:127-133` (guard dropped on return); `launcher/session.rs:192` shared guard only while launching/running; no single-instance in `Cargo.toml`/`lib.rs` | LOW | — | PR 5 |
| F-05 [P1-01 prefix] | P1 | Prefix reset/initial setup has unrecoverable crash states | Timestamped backup names, no ownership proof for partial roots, no recovery pass, no fsync of parent/payload | `tools/prefix/setup.rs:137-260` (reset), `:64-130` (initial), `:348-363` (`reset_backup_path` PID+ms); `utils/prefix.rs:566-595` refuses manifest-less roots forever | HIGH | F-04, F-07 | PR 7 |
| F-06 [P1-01 artifacts] | P2 | Supporting-artifact install (UMU, DXVK) has crash/cancellation gaps; first-install activation precedes receipt | Two activation implementations; receipt written after activation; extraction future-owned | `artifacts/install.rs:25-95,99-131`; `artifacts/mod.rs:115-200` (`spawn_blocking` + future-owned `StagingCleanup`); callers `runners/managed.rs:211,257` | MED | F-04 | PR 8 |
| F-07 [P1-03] | P2 | Supervisor-disabled path does not own lifecycle | Legacy rollback branch | `runner_sessions/exec.rs:95-106,156,259`; `launcher/session.rs:480`; history: default-on since `7744a64` (2026-09-14), before every published tag | LOW (deletion) | — | PR 6 |
| F-08 [P1-06] | P1 (manual) | Release governance absent server-side | External configuration | §1 API readback | MED | — | Admin task, no PR |
| F-09 [P2-05] | P2 | `CompatibilityAssessmentIpc` serializes `evidence_id`; UI reads `evidenceId` | `rename_all` on a tagged enum renames variants, not fields | `models/dependency.rs:21-27`; `src/shared/types.ts:326-330`; `settings/advanced.logic.ts:74` | LOW | — | PR 1 |
| F-10 [P1-04] | P2 | No automated real-runtime launch evidence | Missing gate | `ci.yml` runs no Wine; real tests are `#[ignore]` | MED | F-12 helps | PR 10, 11 |
| F-11 [P1-05] | P2 | No N-1→N update proof | Missing gate | Updater tests use `MockBackend` | MED | F-01..F-04 | PR 12 |
| F-12 [P2-01] | P2 | Floating Rust/Node toolchains | No pin files | No `rust-toolchain.toml`, `.nvmrc`, `engines` | LOW | — | PR 9a |
| F-13 [P2-02] | P2 | Dependency policy not run on PRs | Workflow triggers | `dependency-audit.yml` schedule/dispatch only | LOW | — | PR 9b |
| F-14 [P2-03] | P2 | Pre-release migration toggles keep dead branches alive | Rollback scaffolding never retired | `docs/RO_RUNTIME_ARCHITECTURE_PLAN.md:252-264`; flags introduced 2026-09-14..18, before `v0.1.0` | MED | F-07 first (same pattern) | PR 13, 14 |
| F-15 [P1-07] | P2 | Promotion evidence undefined | Process gap | `release.yml` ends at draft | LOW | F-08, F-10, F-11 | PR 15 |

## 4. Findings modified from Codex

**F-01 Updater ownership [P1-02]**
- Codex: atomic admission, generation-aware commits in lease *and* backend, install reservation, optionally an actor.
- Challenge: generation-aware commits keep the generation counter and add compare-and-commit logic in
  two places. That is more state, and it still needs a separate install exclusion. The race only
  exists because overlapping operations are admitted at all. The UI cannot legitimately request two
  concurrent operations: the store already has `busy`.
- Final: one host operation gate (`tokio::sync::Mutex<()>`, `try_lock`). Reject or coalesce
  overlapping `check`/`install` by returning the current snapshot. **Delete the generation** from
  `UpdateLease`, `HostPending` and the `UpdateBackend` trait. The backend slot becomes
  `Option<Update>`, taken by `install`. Run each admitted operation in a host-spawned task that owns
  the gate, so dropping the IPC future cannot strand `Checking`/`Downloading`.
- Why: fewer states, and one mechanism covers check/check, check/install, install/install and NoPending publication.

**F-02 Update maintenance [NEW-P1-01]**
- Codex: shared maintenance reservation across launch/preparation/installation admission, reversible quiescence, error propagation.
- Challenge: why does install shut services down at all? Replacing the AppImage file does not affect
  the running process. The mount holds the old inode. Sidecars run from `$APPDIR`. Tauri's restart
  from a command thread goes through `request_exit` and fires `RunEvent::Exit`. `lib.rs:168` already
  runs `shutdown_launcher_services` there. ADR-007 only requires idle attestation, not shutdown.
- Final: **delete the shutdown from install** and remove the `ShutdownForUpdate` trait. Keep both
  install-time census checks as ADR-007 policy. Move the only real race to `relaunch`: atomically close game-launch admission if idle (same
  lock as the census), then close installation admission if idle, reopening game admission if the
  second check fails, then `app.restart()`.
- Why: deletes the irreversible state instead of making it reversible. The app stays fully usable in `ReadyToRestart`.

**F-03 AppImage replacement [NEW-P1-02]**
- Codex: harness first, prefer upstream/narrow dependency fix.
- Challenge: waiting on upstream blocks a P1. Forking the plugin adds maintenance. `Update::download`
  already returns signature-verified bytes, so authenticity does not depend on `Update::install`.
- Final: host-owned activation. Write the verified bytes to a fixed sibling `.<name>.update-tmp`
  (create, `fsync`, chmod to the original mode). `rename(2)` it over the target, then `fsync` the
  parent directory. Reject gzip/tar payloads; this project ships raw AppImages
  (`createUpdaterArtifacts: true`). Keep the plugin as the only verifier and transport.
- Why: one atomic syscall replaces a three-step non-atomic sequence. No recovery state is needed: every crash leaves old or new at the path.

**F-04 Cross-instance ownership [NEW-P2-01]**
- Codex: per-prefix supervisor-lifetime `OperationGuard`, with lock ordering against the existing shared/exclusive guard.
- Challenge: the gap is wider than bootstrap. An *idle* supervisor holds no guard, so a second
  instance's bootstrap sees its wineserver as "leftover" and shuts it down. A second instance also
  shares the updater target file, observation stores, settings and diagnostics rotation. A per-prefix
  owner lock fixes only one of these and adds a second lock per prefix with ordering rules.
- Final: one process-lifetime `OperationGuard("instance", <app data root>)`, acquired at startup with
  a bounded wait so the updater relaunch can start. Tauri's `process::restart` spawns the successor
  before the old process exits. A second instance shows a clear error and exits. Keep all
  per-resource guards: the CLI importer and other processes still rely on them.
- Why: one lock, one invariant, closes the whole class. This is a product decision: dev
  `tauri:dev` and the installed AppImage can no longer run concurrently against the same data root.
  That is correct because they share prefixes. If the owner rejects single-instance, fall back to
  Codex's per-prefix owner lock, held from before bootstrap until supervisor reap.

**F-05 Prefix crash consistency [P1-01]**
- Codex: per-target durable intent marker plus conservative legacy recovery. Fixed basenames were
  mentioned only as an alternative for artifacts.
- Challenge: an intent marker outside the prefix duplicates what names and the manifest already
  prove. Applied to prefixes, the fixed-basename alternative is sufficient: the commit point
  already exists (the manifest is written last). The only missing fact is "this partial root was
  created by us", and one in-root file supplies it.
- Final: fixed backup basename + in-root provisioning marker + manifest as commit record +
  enumerated recovery (§6 F-05). No journal, no out-of-tree intent file.
- Why: the reachable state set is closed (5 root states × 2 backup states). Every state has one deterministic, idempotent rule.

**F-06 Artifacts [P1-01 artifacts]**
- Codex: artifact-specific activation and recovery, plus fixing extractor cancellation.
- Challenge: replacement only happens when the existing tree is *not Ready* (`ensure_catalog_artifact`
  returns early on Ready). Restoring a non-Ready, hash-pinned, re-downloadable tree preserves nothing
  of value. Two parallel activation implementations exist.
- Final: route UMU/DXVK through the owned-task importer pipeline (`download_managed_runtime` /
  `import_archive_locked` pattern) with one explicit policy parameter. Runners keep "refuse an
  existing non-Ready target". Supporting artifacts get "replace a non-Ready target via
  `renameat2(RENAME_EXCHANGE)`". Write and validate the receipt inside staging *before* activation.
  Delete `install_extracted`'s backup/restore logic and `StagingCleanup`. Sweep residue under the
  exclusive runtime guard: `.{id}.staging-*`, `.{id}.import-*`, `.{id}.previous-*` and
  `.{archive}.download-*`.
- Why: one activation step, no restore path, cancellation fixed by reuse instead of new code.

**F-07 Supervisor-disabled path [P1-03]**
- Codex: delete only after real-runtime qualification (P1-04) and Sakura/Honey checks.
- Challenge: qualification proves the supervised path. That path is already the *only* path every
  published release has run by default (§2). Deleting the opt-out changes no default behavior. The
  documented "one-release rollback" window expired eleven releases ago. The real emergency rollback
  is reinstalling a previous AppImage, and all of those use the supervisor. Guided installation
  already refuses the opt-out.
- Final: delete now (PR 6). There is no qualification prerequisite beyond the normal gates and a `tauri:dev` smoke.
- Why: deletion beats building lifecycle parity for a branch nobody ships.

**F-09 IPC contracts [P2-05]**
- Codex: fix plus representative bidirectional fixtures; codegen later.
- Challenge: the evidence supports narrowing this. A grep of all tagged enums in `models/` shows that
  only `CompatibilityAssessmentIpc` has multi-word struct-variant fields under `rename_all`.
  `EnvironmentAction::HostGuide` and `ComparabilityIpc::Incomparable` have single-word fields.
  `update.rs` already uses `rename_all_fields`.
- Final: add `rename_all_fields = "camelCase"`. Add one Rust-produced golden corpus for tagged-enum
  DTOs, compared byte-for-byte by Rust and imported by a TS test. Reject codegen (§5).

**F-14 Flags [P2-03]**
- Codex: extend the inventory with owners/dates; selective retirement after qualification.
- Challenge: documenting temporary state keeps it. Every rollback toggle predates `v0.1.0`, so none
  rolls back anything a user received.
- Final: delete `RUNTIME_SHADOW` + `RUNTIME_GRAPHICS` together (shadow only compares against the legacy builder). Delete `RUNTIME_COMPAT` and `PREFIX_V3` toggles (keep v2/v3 readers). Keep `RUNTIME_OBSERVE` (permanent privacy/storage opt-out) and `RUNTIME_BENCHMARK` (research gate per ADR-006). No new flags.

## 5. Findings rejected or deferred

| Item | Decision | Why it should not consume hardening effort now |
| --- | --- | --- |
| Transaction journal / reusable transaction framework [P1-01 consolidated] | Rejected | §6 F-05 recovers every reachable state with existing names plus one marker. A journal adds a second source of truth that must itself be crash-consistent. |
| Generation-aware compare-and-commit [P1-02 Codex primary] | Rejected | Superseded by operation exclusion (F-01). |
| Reversible service quiescence for update [NEW-P1-01 Codex] | Rejected | The shutdown is deleted (F-02). |
| Lifecycle parity tests for direct mode [P1-03 keep-branch] | Rejected | The branch is deleted (F-07). |
| Specta/ts-rs codegen [P2-05] | Rejected for now | About 15 model files and 54 `rename_all` sites. One real defect, in one enum shape. Codegen adds a build dependency, a generated-file freshness gate, and serde-attribute modeling risk (tags, `rename_all_fields`, newtypes, `Option` vs absent). It does not validate runtime values. Revisit only if the golden corpus catches drift twice more. |
| Generated schema only | Rejected | Same cost as codegen, weaker consumer check than the golden corpus. |
| Hotspot splitting [P2-06] | Deferred indefinitely | None of `runner.rs`, `registry.rs`, `launcher/session.rs`, `prefix/setup.rs`, `uinput_worker.rs` or `runtime/*` has a demonstrated defect caused by size. Tests begin at roughly 50–55% of each file, so production code is smaller than the line counts suggest. The only new modules are those F-05/F-06 create (`prefix/recovery.rs`), each with named invariants. |
| Research/measurement module move [P2-04] | Deferred | D7VK is `#[cfg(test)]`. Observation and benchmark code does not affect selection. F-14 removes shadow, which is the main navigation noise. |
| Global typed-error migration [P2-07] | Rejected | Only the substring classification at `launcher/session.rs:406-407` drives a decision. That is P3-04. |
| Blanket `let _ =` / `dead_code` cleanup [P2-08] | Rejected | Counts are not defects. Touched paths get classified inside their own PRs (P3-05). |
| CSP `unsafe-inline` styles [P3-07] | Deferred | Dynamic geometry depends on it. No exploit path; scripts are not inline-allowed. |
| SBOM/provenance [P3-03] | Deferred | Enhancement after the release pipeline stabilizes. |
| Power-loss qualification (dm-flakey/VM) | Deferred | F-03/F-05 implement fsync ordering, but only SIGKILL safety is claimed and tested. The power-loss claim stays explicitly "implemented, unqualified". |
| RC tags / beta channel / fixed soak timer [P1-07] | Rejected | The draft is the RC. `releases/latest/download/latest.json` never resolves drafts. RC tags would break the five-file version invariant. Elapsed time is not evidence. |
| Public CI with Ragnarok/Gepard | Rejected | Proprietary binaries; Sakura/Honey stay manual qualification anchors. |

## 6. Final P1 tasks

### P1-F01 — Serialize updater operations and delete the generation

**Problem.** `check` and `install` admit overlapping operations through separate lock acquisitions.
Schedules that corrupt state:
1. **Check/check.** A and B both read `Idle` before either sets `Checking`. A gets generation 1, B
   gets 2. B commits `Available(B)`. A then commits `Available(A)` with pending generation 1 and
   overwrites the backend slot to generation 1, so installing A passes `take_matching`.
2. **Check/install.** Install is admitted during `Checking` and clones the old pending candidate.
3. **Install/install.** Both clone pending before either sets `Downloading`.
4. **Recheck after install.** `check` is admitted in `ReadyToRestart`, which is reachable without
   concurrency. The backend permits it, though the UI hides it. Re-checking returns version N as
   `Available` again because the process is still N-1, so the user can install twice.

**Invariant.** At most one updater operation is admitted at a time. Only it may mutate the phase or
the candidate. `ReadyToRestart` is terminal until restart. No stuck phase follows cancellation.

**Current evidence.** `tools/updater/session.rs` `check` and `install`; `backend.rs` `check`,
`take_matching` and the slot. The tests are sequential and use `MockBackend`.

**Implementation strategy.**
1. Add `op: tokio::sync::Mutex<()>` to `UpdateLease`. `check`/`install` call `try_lock_owned`. If it
   is busy, return the current snapshot without mutation. That is idempotent, matching today's
   Checking/Downloading early returns.
2. Under the gate, read and transition the phase in **one** state-lock section.
   - `check`: refuse `ReadyToRestart` by returning the snapshot. Clear the backend slot, then set
     `Checking`.
   - `install`: admit only `Available` or `Failed(ClientsActive)`. Run the first client census
     before taking the backend slot's `Update` (move, not clone). `ClientsActive` does not
     consume or invalidate the checked candidate. If clients become active after download,
     consume the task's candidate owner by returning it to the empty slot under the operation
     gate before publishing `Failed(ClientsActive)`. A direct Retry can then install that same
     checked candidate. Other `Failed` classes require a new check and return `NoPending`.
3. Delete `generation` from `LeaseInner`, `HostPending` and the `UpdateBackend` trait methods. Delete
   `take_matching`. The slot becomes `Mutex<Option<Update>>`. Delete `HostPending` entirely;
   derive the release summary from the candidate when installation continues after refusal.
4. Execute the body in `tauri::async_runtime::spawn`, moving the owned gate guard into the task. The
   command awaits the `JoinHandle`. A dropped waiter no longer cancels the operation.
5. Progress emission stays as it is (the owner alone writes).

**Explicit non-goals.** No change to the plugin verifier, endpoint, pubkey, `requireSignedVersion`,
capabilities, IPC command names or `UpdateSnapshot` shape. No frontend change is required. The
store's `busy` flag stays as UX, not correctness.

**Regression tests required** (multithreaded `#[tokio::test(flavor = "multi_thread")]`, using a
barrier backend whose `check`/`download` block on a `tokio::sync::Notify`):
- check/check: the second returns the busy snapshot. The backend check count is 1.
- install during a paused check: busy. The download count is 0.
- install/install: one download and one install call.
- check in `ReadyToRestart`: the phase is unchanged and the backend check count is unchanged.
- dropped command future during a paused download: the operation completes; the phase is
  terminal (not `Downloading`); the gate is released.
- ClientsActive before/after download retains/returns the sole candidate; direct Retry succeeds
  exactly once without a new check. A new check after refusal clears that candidate before I/O.
- Every non-ClientsActive failure refuses installation with NoPending and no download/install work.
- All existing lease tests pass, adapted to the trait without generation.

**Acceptance criteria.** All tests above fail on the current HEAD (verify by running them first
against the unmodified lease where expressible) and pass after the change. Grep shows no
`generation` in `tools/updater`.

**Dependencies.** None.

**Files expected to change.** `src-tauri/src/tools/updater/{session.rs,backend.rs}`, and
`commands/updater.rs` only if the spawn sits there.

**Files that should NOT change.** `policy.rs` classification, `models/update.rs`, `tauri.conf.json`,
capabilities, frontend updater files.

**Rollback/recovery.** Pure in-memory state, so a process restart resets it. Revert the PR to roll back.

### P1-F02 — Remove pre-install service shutdown; make relaunch admission atomic

**Problem.** `install` runs `shutdown_launcher_services` before `backend.install`.
- It permanently sets `closing` in the session registry and in installations, so any later failure
  leaves a launcher that refuses all launches until restart.
- Tool and session errors are discarded, and `ShutdownForUpdate for GameState` always returns `Ok`.
- A launch admitted between the final census and registry closure is killed.

The shutdown is redundant. The restart path fires `RunEvent::Exit`, and that handler already calls
`shutdown_launcher_services` (`lib.rs:168-174`; `tauri-2.11.2/src/app.rs:593-605`).

**Invariant.** Installing an update never degrades the running app. Restart never terminates a game
or installation admitted before the restart decision. If restart is refused, the app keeps working.

**Current evidence.** `tools/updater/mod.rs:10-29`; `session.rs` install, after the second census;
`registry.rs:610,623`; `installations/repository.rs:198`.

**Implementation strategy.**
1. Delete the `shutdown.shutdown_for_update()` call, the `ShutdownForUpdate` trait, its `GameState`
   impl and the `RecordingShutdown` test double. Keep `shutdown_launcher_services` for `RunEvent::Exit` only.
2. Keep both census attestations in install (ADR-007 rule 4 policy).
3. In `GameProcessState`, add `close_admission_if_idle() -> Result<AdmissionClosed, usize>`. It checks
   `clients.is_empty()` and sets an `admission_closed` bool under the same mutex `begin_launch` uses.
   `begin_launch` refuses when the bool is set. Add `reopen_admission()`.
4. In the installations repository, add the same pair. Do not reuse the terminal `request_shutdown`.
5. `relaunch`: close game admission, then close installation admission. If the second fails, reopen
   the first and return the existing "close clients" error. Then call `app.restart()`.
   - Prefix setup/reset/server-tool operations admitted after this point are killed by the exit
     handler's `shutdown_all`. This residual window is acceptable *only after* F-05/F-06. Document it
     in `docs/features/UPDATER.md`.
6. Exit-path errors from `shutdown_launcher_services` go to `utils::diagnostics::report` instead of
   `let _`. Nothing can act on them during exit; they must still be observable.

**Explicit non-goals.** No automatic stopping of games. No change to session leases, `shutdown_all`
semantics or `RunEvent::Exit` ordering.

**Regression tests required.**
- Install with a mock backend whose `install` fails: afterwards, a real `RunnerSessionRegistry`
  still admits an operation, and `GameProcessState::begin_launch` succeeds.
- `close_admission_if_idle` racing `begin_launch` on two threads, 1,000 iterations: either the launch
  is refused or the close returns `Err`. Never both succeed.
- Installation close fails → game admission is reopened.

**Acceptance criteria.** No call to `shutdown_launcher_services` outside `RunEvent::Exit`. The app is
usable after any install failure. Manual check: in an installed AppImage, the relaunch exit handler
runs. Verify with diagnostics/log evidence in PR 12.

**Dependencies.** F-01 (same files; avoid conflicting diffs).

**Files expected to change.** `tools/updater/{mod.rs,session.rs}`, `commands/updater.rs`,
`state/game_process.rs`, `tools/installations/repository.rs`, `lib.rs` (diagnostics only),
`docs/features/UPDATER.md`, `docs/adr/ADR-007-official-tauri-updater.md` (rule 4 wording).

**Files that should NOT change.** `runner_sessions/*`, `ro-sessiond`, launcher lifecycle.

**Rollback/recovery.** Revert the PR. No persisted state.

### P1-F03 — Host-owned atomic AppImage activation

**Problem.** The plugin renames the running AppImage into a temporary directory, then
`std::fs::write`s new bytes at the original path. A kill between those steps leaves the installed
path missing or partial. The old image sits in a tempdir that is later deleted.

**Invariant.** At every instant the installed path holds either the complete old AppImage or the
complete new verified AppImage.

**Current evidence.** `tauri-plugin-updater-2.12.0/src/updater.rs:1053-1110`. `Update::download`
verifies the signature (`:740`), so the bytes are authenticated before `install`.

**Implementation strategy.**
1. Write a new `tools/updater/activate.rs::activate_appimage(target: &Path, bytes: &[u8]) -> Result<(), BackendError>`:
   - Resolve the target from `packaged_appimage(app)` (same source as the plugin's `APPIMAGE`). Refuse a symlink or non-regular target.
   - Refuse gzip/tar payloads. Require an ELF header plus the AppImage type-2 magic at offset 8.
   - `tmp = parent/.<file_name>.update-tmp`. Remove any stale `tmp` (fixed name, launcher-owned, under F-04 exclusivity and F-01 serialization). Then open it with `O_CREAT|O_EXCL|O_WRONLY|O_CLOEXEC`, mode = the original mode.
   - `write_all`, then `sync_all`, then `rename(tmp, target)`, then `fsync(parent)`.
   - On any error before `rename`, remove `tmp` and return `Install`. The original is untouched.
2. Replace `backend.install` with `activate_appimage`. Delete the `update.install()` call; the
   `Update` object is used only for `download`.
3. The running process keeps its mounted inode. No change to restart.

**Explicit non-goals.** No second signature verifier, no transport change, no zip/tar support, no
user-facing recovery command.

**Regression tests required.**
- tmpdir target holding a fake AppImage: success replaces the bytes and preserves the mode.
- Read-only parent: error, original intact, no `tmp` left behind.
- Subprocess harness: the child pauses after `write_all` and before `rename`, and the parent SIGKILLs
  it. The target equals the old bytes. The next activation succeeds and removes the stale `tmp`.
- Pause after `rename`: the target equals the new bytes.
- Target is a symlink → refused.

**Acceptance criteria.** Each test passes. The PR description states the durability boundary:
SIGKILL-safe is tested; power-loss ordering is implemented but unqualified.

**Dependencies.** F-01 (trait shape).

**Files expected to change.** `tools/updater/{backend.rs,activate.rs(new),mod.rs}`.

**Files that should NOT change.** `tauri.conf.json` updater block, capabilities, release scripts.

**Rollback/recovery.** Revert restores plugin install. Crash residue is only the fixed `tmp` file, removed on the next attempt.

### P1-F04 — Single launcher instance per data root

**Problem.** Two launcher processes can each own a supervisor for the same prefix. Each sees the
other's wineserver as "leftover" (`bootstrap.rs`) and shuts it down. They can also race the updater
on the same AppImage, and they share stores and settings.

**Invariant.** At most one launcher process owns a given app data root. Per-resource guards still
coordinate non-launcher processes such as the CLI importer.

**Current evidence.** `bootstrap.rs:127-133` drops the exclusive guard on return. Idle sessions hold
no guard. There is no single-instance mechanism.

**Implementation strategy.**
1. In `lib.rs` setup, before managing `GameState`, call
   `OperationGuard::acquire("instance", app_data_root)` and store the guard in managed state for the
   process lifetime. This reuses the POSIX record-lock primitive.
2. Bounded acquisition: retry every 100 ms for up to 10 s. This covers `process::restart`, which
   spawns the successor before the old process exits.
3. On timeout, show a native dialog: "RO-Launcher ya está abierto". Exit with a non-zero code before
   creating windows or sidecars.
4. Document the dev/installed exclusivity in `AGENTS.md` under Working Method §4 (one line).

**Explicit non-goals.** No focusing of the existing window. No DBus/single-instance plugin. No
change to prefix/runtime/dgvoodoo guards.

**Regression tests required.**
- Two real subprocesses on the same temp data root: the second fails after the bounded wait. Once the
  first exits, a third succeeds.
- Successor started while the holder exits 2 s later: the successor acquires the lock.
- A fork child of the holder does not hold the lock after the parent dies (POSIX semantics, already covered by `operation_lock` tests; reference them).

**Acceptance criteria.** The tests pass. A manual double-click of the installed AppImage shows the
dialog. Updater relaunch works (verified in PR 12).

**Dependencies.** None. Land before F-05 so recovery can assume one launcher mutator.

**Files expected to change.** `src-tauri/src/lib.rs`, a small `utils/instance.rs` (or inline),
`AGENTS.md` (one line).

**Files that should NOT change.** `utils/operation_lock.rs` primitive, `runner_sessions/*`.

**Rollback/recovery.** Revert. The lock file is inert.

### P1-F05 — Prefix reset and initial-setup crash recovery

**Problem.** A SIGKILL, OOM or power loss during reset or initial setup leaves states the launcher
cannot recover:
- target missing with a timestamped backup;
- a partial target that `ensure_managed_reset_allowed` refuses forever;
- multiple ambiguous backups.

**Invariant.** After any interruption, the next operation on that prefix observes either the old
valid managed prefix or the fully committed new one. Recovery never deletes data it cannot prove
was created by the launcher for this binding. Recovery is idempotent and never runs while processes
use the prefix.

**Current evidence.** `tools/prefix/setup.rs:64-130,137-260,348-363`; `utils/prefix.rs:410-470`
(manifest writers sync the file, not the parent) and `:566-595`.

**Protocol (names).**
- `R` = the prefix root.
- `B` = `R.parent/.{name}.reset-backup`, a **fixed** name.
- `M` = `R/.ro-launcher-provisioning`, holding `{binding fingerprint, created_at}`.
- The commit record is the existing v3 manifest in `R`. It is written last; that is unchanged.

**Reset transitions** (all under exclusive `OperationGuard("prefix", R)` after F-04):

| Step | Action | Crash after this step leaves |
| --- | --- | --- |
| 0 | `recover(R)` (below); quiesce old processes | S0: R committed/legacy-valid, no B |
| 1 | `rename(R, B)`; `fsync(parent)` | S1: R absent, B present |
| 2 | `mkdir R`; write `M` (`fsync` M, `fsync` R, `fsync` parent) | S1' (R empty; crash mid-step) or S2: R provisioning, B present |
| 3 | provision + quiesce (existing code) | S2 |
| 4 | `syncfs(R)` | S2 |
| 5 | write manifest (tmp, fsync, rename, **fsync R**) — **commit** | S3: R committed + M, B present |
| 6 | unlink `M`; `fsync R` | S3': R committed, B present |
| 7 | `remove_dir_all(B)`; `fsync(parent)` | S4: R committed, B partial/absent |

Initial setup is the same with steps 1 and 7 omitted, so it never has a B.

**Recovery `recover(R)`.** Runs under the exclusive guard. Precondition: `find_prefix_processes(R)`
is empty. Otherwise run the existing bounded leftover shutdown. If the prefix is still busy, fail
closed with an actionable message.

Classify R as:
- **Absent** — missing or an empty dir; remove an empty dir.
- **Committed** — a valid manifest matching the stored binding (`manifest_matches_stored_location`).
- **Provisioning** — `M` present, binding matches, no valid manifest.
- **LegacyValid** — legacy marker plus `structure_ok`, no M.
- **Foreign** — anything else, including symlinks.

Classify B as Absent or Present: a real directory, not a symlink, on the same filesystem.

| R \ B | B absent | B present |
| --- | --- | --- |
| Absent | nothing | `rename(B, R)`; fsync parent |
| Committed | unlink stale `M` if any | `remove_dir_all(B)` (cleanup completion) |
| Provisioning | `remove_dir_all(R)` (ours: M proves it) | `remove_dir_all(R)`; `rename(B, R)` |
| LegacyValid | nothing | preserve both; report ambiguity (unreachable under protocol) |
| Foreign | nothing (existing refusal applies) | preserve both; report ambiguity |

Before `rename(B, R)`, B must itself classify as Committed or LegacyValid for this binding.
Otherwise preserve it and report.

**Legacy residue** (`.{name}.reset-backup-<pid>-<ms>`, from old builds):
- Never delete it automatically.
- If R is Absent and exactly one legacy backup validates for the binding, restore it.
- In every other case, preserve all of them and emit one `diagnostics::report` that lists the paths.

**Where recovery runs.** Recovery is lazy, so no startup scan is needed. It runs:
- inside `bootstrap_prefix_for_supervisor`, after leftover-process handling and before returning,
  which covers every launch and operation;
- at the top of `setup_runtime_prefix` and `reset_runtime_prefix`, after acquiring their exclusive
  guard.

**Implementation strategy.**
1. New `tools/prefix/recovery.rs` with `classify` and `recover` as functions over paths.
   Filesystem effects go through small helpers so tests can use temp dirs.
2. `reset_backup_path` returns the fixed name.
3. Add M write/unlink to reset and initial setup. `inspect_prefix` reports "provisioning" when M
   is present without a manifest, so the UI shows "preparación interrumpida".
4. Add parent `fsync` to the `write_prefix_manifest*` writers.
5. In the existing in-process error path, replace the restore code with `recover(R)` after quiesce.
   This leaves one restore implementation.

**Explicit non-goals.**
- No journal and no marker outside R.
- No provisioning at an alternate path (Wine paths are location-bound).
- No change to manifest schema/identity, custom-prefix refusal, installed-game rebuild protection, runner choice, WoW64 or graphics recipes.
- No startup scan of all prefixes.

**Regression tests required.**
- **State-table test.** Construct each of the 10 (R, B) states plus S1' (empty R) in a tempdir.
  Assert the action, the final state, and that a second `recover` is a no-op (idempotence).
- **Ambiguity tests.** Two legacy backups; a foreign B; a symlink R; a symlink B; B with a
  mismatched manifest binding. Each leaves everything preserved and reports.
- **Live-process test.** A child process with `WINEPREFIX=R` makes recovery refuse.
- **Reachability test.** A subprocess runs reset with an injected provisioning closure
  (test seam; no Wine) and pauses at each step 1–7. The parent SIGKILLs it, then classifies.
  The observed state must be in the table, and recovery must reach Committed-new or Committed-old.
- **Concurrent recovery.** Two subprocesses attempt recovery; the guard serializes them, and the result equals a single run.
- **Real runner.** Extend the ignored `real_runner_clean_home_initialization_and_retry` with
  "kill during provisioning → recover → setup succeeds". It runs in the F-10 gate.

**Acceptance criteria.** All of the above pass. Manual `tauri:dev` reset is exercised on a scratch
server for both Proton and Wine 7.16, and the result is recorded. The Sakura/Honey anchor prefixes
are untouched by tests.

**Dependencies.** F-04 (single mutator), F-07 (only one lifecycle to hook).

**Files expected to change.** `tools/prefix/{setup.rs,recovery.rs(new),mod.rs}`,
`tools/runner_sessions/bootstrap.rs` (one call), `utils/prefix.rs` (fsync, provisioning health),
`docs/PTRACE_SESSION_SUPERVISOR_PLAN.md` (recovery paragraph).

**Files that should NOT change.** `runtime/fingerprint.rs`, manifest structs, `operation_lock.rs`, `ro-sessiond`.

**Rollback/recovery.** Reverting leaves at most one fixed-name `B`, which old code ignores. That is
no worse than today's residue. The `M` file is harmless to old code: a manifest-less root with M is
already refused today.

### P1-F08 — Release governance (manual, no PR)

Covered by §12. Code cannot satisfy it. Track it as a blocking checklist item before the next stable is promoted.

## 7. Final P2 tasks

### P2-F06 — Unify artifact activation; receipt before activation; owned cancellation
- **Problem.** UMU/DXVK use `install_extracted`: backup, activate, write receipt, validate, restore.
  The extraction runs in `spawn_blocking`, but its cleanup guard lives in the dropped future. First
  install of managed runners activates before the receipt exists.
- **Invariant.** The artifact target is either absent, the prior non-Ready tree, or a complete
  receipt-bearing Ready tree. Cancellation never frees the runtime guard while extraction owns paths.
- **Strategy.**
  - Move UMU/DXVK onto the owned-task pipeline used by `download_managed_runtime`, adding
    `ExistingTargetPolicy::{Refuse, ReplaceNotReady}`.
  - Write the receipt into the staging root and validate with `artifact_cache_state_at(staging_root)`.
  - Activate with `renameat2` `RENAME_NOREPLACE` when the target is absent, or `RENAME_EXCHANGE`
    for `ReplaceNotReady`. Then delete the exchanged-out tree.
  - Sweep residue patterns under the exclusive runtime guard at acquisition.
  - Delete `install_extracted`, `StagingCleanup` and the restore branch.
  - Route residue-cleanup failures to `diagnostics::report`.
- **Non-goals.** No replacement of existing non-Ready *runner* directories. No catalog, hash or extraction-defense change.
- **Tests.**
  - Kill-pause before and after the exchange: the target is Ready-old-invalid or Ready-new, never absent.
  - Cancel the waiter during a paused extraction: the guard stays held until the task ends, and staging is cleaned.
  - Sweep removes only exact patterns, never `{id}` itself or foreign names.
  - Existing extraction-defense tests stay unchanged.
- **Acceptance.** One activation function. `rg install_extracted` is empty.
- **Dependencies.** F-04.
- **Files.** `tools/artifacts/{mod.rs,install.rs,import.rs}`, `tools/runners/managed.rs`.
- **Do not change.** `extract.rs` defenses, `descriptor.rs` pins, `receipt.rs` schema.

### P2-F07 — Delete the supervisor-disabled path
- **Problem.** `RO_LAUNCHER_SESSION_SUPERVISOR=0` spawns unowned direct children, with no host-exit
  cleanup and no Yama ancestry.
- **Invariant.** Every runner spawn is owned by `ro-sessiond`.
- **Strategy.**
  - Delete `session_supervisor_enabled*`, the `exec.rs` direct branches and `SpawnedRunner::Direct`.
  - Delete production `SessionOwnership::Direct`. Keep a test-only constructor only if tests need one.
  - Delete the installation gate at `installations/session.rs:32`.
  - In `observation_store.rs:266` and `commands/benchmarks.rs:93`, write the constant `true`. The
    persisted field stays, so readers and old records are unchanged.
  - If the variable is set, emit one `diagnostics::report` saying it is ignored.
  - Delete `SessionState::Starting` and its match arms (P3-05) in the same PR, since it touches the same lifecycle enum.
  - Update `AGENTS.md` line 45-48, `CLAUDE.md` reminder, `PTRACE_SESSION_SUPERVISOR_PLAN.md:10,217`, `RO_RUNTIME_ARCHITECTURE_PLAN.md:51,264`. The emergency path is now "reinstall the previous AppImage".
- **Non-goals.** No change to the "Direct" vs "Patcher" *launch strategy* (unrelated name), sessiond or leases.
- **Tests.** The full Rust suite, `orphan_reparent`, `yama_orphan`, and a `tauri:dev` smoke of Proton and Wine 7.16 launch/stop/multi-client.
- **Acceptance.** `rg RO_LAUNCHER_SESSION_SUPERVISOR` only matches the ignore-diagnostic and docs history.
- **Rollback.** Revert the PR. The user-level emergency path is the prior AppImage.

### P2-F09 — Fix compatibility IPC field names; golden corpus
- **Strategy.**
  - Add `rename_all_fields = "camelCase"` to `CompatibilityAssessmentIpc`.
  - Add a Rust test that serializes every variant of every tagged-enum DTO in `models/`
    (`CompatibilityAssessmentIpc`, `EnvironmentAction`, `ComparabilityIpc`, `UpdatePhase`) plus
    `CompatibilityStatus` with null/absent cases into `contract-fixtures/ipc-tagged-enums.json`.
    It asserts byte equality. An env var regenerates the file, mirroring existing fixture tests.
  - A TS test imports the fixture, type-checks it against `types.ts` without `as`, and asserts that
    `compatibilityLine` shows the evidence ID.
- **Acceptance.** Reverting the attribute fails both tests.
- **Do not change.** Any other DTO shape.

### P2-F10 — Real runtime gate (Wine 7.16 first, then UMU/Proton)
- **Problem.** No CI job executes a Windows program through the production invocation.
- **Invariant.** The selected runner initializes and reuses the isolated prefix. It runs a known
  PE32 through sessiond with production env sanitation and leaves no owned processes.
- **Strategy.**
  - `tests/fixtures/pe/nonce.c` (about 15 lines) is built in CI with `i686-w64-mingw32-gcc`. RO
    clients are 32-bit, so this exercises the WoW64 path. It writes the nonce from argv to a file and
    exits with code 42. Commit the source, not the binary.
  - Promote `real_runner_clean_home_initialization_and_retry` to a feature-gated test
    (`--features real-runtime`). It runs: create → PE → quiesce → reuse → PE → reset (after F-05) → PE.
    Check the manifest identity, `#arch=` in `system.reg`, the exit code, the nonce, and an empty
    process census.
  - New workflow `runtime.yml`: `workflow_dispatch` plus weekly schedule; required for release
    drafts per F-15. Cache the pinned Wine artifact by hash. Missing artifacts or network fail the
    job, never skip it.
  - UMU/Proton leg: same test, second matrix entry. Its prerequisites are unprivileged user
    namespaces for pressure-vessel and the Steam Runtime download. If hosted runners cannot provide
    these, the leg runs via `scripts/smoke-first-run.mjs` on the maintainer host. Its evidence record
    is attached to the draft. Do not claim CI coverage that does not exist.
  - Each job emits an evidence JSON: commit, runner digest, PE digest, prefix manifest, sanitized env
    keys, sessiond identity, cleanup result.
- **Non-goals.** No D3D/Vulkan claim from a console PE. No RO/Gepard in CI. No Yama change on hosts.
- **Dependencies.** F-12 (pinned toolchain). The reset leg needs F-05.
- **Split.** PR 10 = Wine leg + PE fixture. PR 11 = UMU/Proton leg + reset leg.

### P2-F11 — N-1→N updater qualification
- **Problem.** The trust chain is tested only in pieces.
- **Strategy (two levels, no new runtime flags).**
  - **L1, PR-level, Rust.** A test against a local HTTPS server (rustls with a self-signed root
    injected only in the test process) and a disposable minisign key serves `latest.json`, a
    signature and an artifact. It drives the real `Update::download` plus F-03 `activate_appimage`
    on a temp "installed" file.
    - Negatives: tampered bytes, wrong key, signed-version replay, unwritable dir.
    - First verify that `tauri::test` mock runtime can host the updater plugin. If it cannot, L1
      runs inside L2's fixture binary instead. Record the outcome in the PR.
  - **L2, RC-level.** Build two fixture AppImages with `tauri build --config updater-fixture.json`.
    That overlay sets version `X.Y.Z-fixture.1`/`.2`, a localhost endpoint, the test pubkey, and a
    compile-time cargo feature `updater-e2e` that auto-runs check, install, relaunch and writes a
    status file.
    - `check-release-invariants.mjs` must fail if the release build enables that feature or carries
      a non-production endpoint/pubkey.
    - Run N-1, observe ReadyToRestart and new bytes. Relaunch, and observe N's version and that the
      sentinel settings are preserved. This also exercises the F-04 successor lock and the F-02 exit
      handler.
  - The exact published bytes are qualified once per stable on an isolated host via the real
    channel (F-15 checklist). The fixture rebuild is labeled as such.
- **Dependencies.** F-01, F-02, F-03, F-04.

### P2-F12 — Toolchain pin (PR 9a)
- Add `rust-toolchain.toml` with `channel = "1.98.1"` (the tested version) and `.nvmrc` with `22`,
  matching CI's major. Add `"engines": {"node": ">=22"}`.
- Workflows read the toolchain file: drop `toolchain: stable`, or set it from the file.
- `check-release-invariants.mjs` asserts that workflows and the pin agree. Do not declare an MSRV
  (unqualified). Updating the pin is a deliberate PR.

### P2-F13 — PR dependency policy (PR 9b)
- Add `pull_request` (paths: `package-lock.json`, `Cargo.lock`, `**/Cargo.toml`, `package.json`) to
  `dependency-audit.yml`, reusing `dependency-audit-policy.mjs`.
- Give it a stable job name for the ruleset. Extend the invariant test so the PR trigger exists and has no `continue-on-error`.

### P2-F14 — Retire pre-release migration toggles
- **PR 13 (graphics + shadow).**
  - Delete `RO_LAUNCHER_RUNTIME_GRAPHICS` and `RO_LAUNCHER_RUNTIME_SHADOW`, the legacy graphics
    builder (the `#[deprecated]` helpers in `utils/wine.rs`), `runtime/shadow.rs` and its call sites.
  - Keep `contract-fixtures/runtime-graphics-env-v1.json` goldens byte-identical for game,
    OpenSetup and patcher on both runners.
  - Observation records keep the fields with constant values.
- **PR 14 (compat + prefix v3).**
  - Delete the `RO_LAUNCHER_RUNTIME_COMPAT` toggle and the legacy Gepard check branch. Keep the
    exact-hash catalog, unknown-hash warnings and saved runner choice.
  - Delete the `RO_LAUNCHER_PREFIX_V3` toggle. Keep the v2 reader and v2 reuse, and keep saved paths.
  - Golden tests: binding resolution for existing v2, v3 and custom fixtures is unchanged.
- **Keep.** `RUNTIME_OBSERVE` (permanent storage opt-out) and `RUNTIME_BENCHMARK` (ADR-006 research gate).
  Update the flag table to list only those two plus test/harness variables, each with a one-word class.
- **Gates.** Full suites, `tauri:dev` smoke on Proton and Wine 7.16, and the Sakura/Honey anchors
  before the release that contains these PRs (the normal F-15 gate).

### P2-F15 — Evidence-backed draft promotion (PR 15, docs + invariant only)
- Add a "Qualification record" section to `.cursor/skills/release-ro-launcher/SKILL.md`. That skill
  is the procedure authority; `UPDATER.md` and `AGENTS.md` link to it instead of repeating it.
- The record contains:
  - the draft AppImage SHA-256;
  - runtime-gate run URLs for both legs;
  - the L2 update run;
  - Sakura/Honey manual results against that same digest;
  - known untested boundaries.
- A rebuild invalidates the record. No RC tags and no time-based soak. Publishing remains user-only.

## 8. Final P3 / cleanup backlog

Do these only when touching the area, or after all P1/P2 items. None blocks a stable.

- **P3-01 [P2-09]** Re-verify identity after `process_vm_readv` in `proc_memory.rs::read_bytes_at` and
  `try_vm_read`. Discard the result on mismatch. Document the residual window (post-read check
  rejects, it does not prevent).
- **P3-02 [P3-06]** Replace `ro-sessiond/src/process.rs` `read_ppid`/`is_descendant_of` with the
  `ro-tools-linux` helpers. Add an equivalence test first. Leave the two `resolve_context` functions
  and both fingerprint domains alone.
- **P3-03 [P3-04]** Add `// SAFETY:` comments at fork/`prctl`/pidfd/`process_vm_readv`/`fcntl` sites,
  stating obligations. Documentation-only.
- **P3-04 [P2-07]** Replace the Spanish-substring classification at `launcher/session.rs:406-407` with
  a typed wait-outcome from the producer.
- **P3-05 [P2-08]** In each PR above, classify every touched `let _ =`: best-effort, diagnostics
  (`diagnostics::report`), or propagate. No repository-wide sweep.
- **P3-06 [P3-02]** Signing-key loss/compromise runbook in `UPDATER.md` (custody, revocation, channel
  freeze, bridge release, reinstall path). Fix the `-p ''` example.
- **P3-07 [P3-01]** Deduplicate release prose, folded into PR 15.
- **Deferred.** SBOM/provenance; CSP tightening; hotspot extraction; codegen.

## 9. Dependency graph

```text
F-09 (IPC fix)                         independent
F-12 (toolchain) ── F-13 (PR audit)    independent
F-08 (governance, manual)              independent ──────────────┐
                                                                  │
F-01 (updater serialization)                                      │
 ├── F-02 (no pre-install shutdown; atomic relaunch admission)    │
 └── F-03 (atomic AppImage activation)                            │
                                                                  │
F-04 (single instance)                                            │
 ├── F-05 (prefix recovery) ◄── F-07 (delete direct path)         │
 └── F-06 (artifact activation)                                   │
                                                                  │
F-12 ── F-10a (Wine PE gate) ── F-10b (UMU + reset leg) ◄── F-05  │
F-01+F-02+F-03+F-04 ── F-11 (N-1→N)                               │
F-07 ── F-14 (toggle retirement)                                  │
F-10 + F-11 + F-08 ─────────────────────────────── F-15 (promotion)
```

Ordering constraints and interactions found:
- **F-02 ⇄ F-05/F-06.** Relaunch can still kill a prefix/artifact operation admitted in the restart
  window. That is acceptable only once recovery exists. F-02 may land first, but no stable may ship
  F-02 without F-05/F-06.
- **F-04 ⇄ F-11.** The successor relaunch must win the instance lock (bounded wait). L2 is the proof.
- **F-04 ⇄ F-05/F-06.** Recovery and sweeps assume no second launcher mutator. Per-resource guards still exclude the CLI importer.
- **F-07 ⇄ F-05.** Recovery hooks into `bootstrap_prefix_for_supervisor`. With the direct path gone, every launch reaches it.
- **F-07 ⇄ memory/Yama.** Deletion removes the only path where memory ancestry differed. No Yama change.
- **F-03 ⇄ F-01.** Both edit the backend trait. Land F-01 first.
- **F-09 ⇄ fixtures.** The new corpus sits beside the existing `contract-fixtures/`. `UpdatePhase` is
  included after F-01, and its shape is unchanged by F-01.
- **F-10 ⇄ artifact caching.** CI caches the pinned archive keyed by catalog hash. It must exercise
  the real importer (F-06 for UMU) rather than pre-extracted trees.
- **F-10 ⇄ release smoke.** Keep separate. `smoke-release-artifact.sh` proves packaging, F-10 proves runtime. Both feed F-15.
- **F-14 ⇄ rollback.** After F-07 and F-14 no env rollback exists. The emergency path is the previous
  AppImage, stated in docs in the same PRs.
- **F-15 ⇄ latest.json.** Drafts are never served by `releases/latest`. Promotion = publish of the qualified draft only.

## 10. Proposed PR sequence

| PR | Content | Reviewable result |
| --- | --- | --- |
| PR 1 | F-09 IPC field fix + tagged-enum golden corpus | Evidence ID visible; corpus test |
| PR 2 | F-01 updater operation gate, generation deletion, owned task | Concurrency tests |
| PR 3 | F-02 delete pre-install shutdown; atomic relaunch admission | Install-failure usability + admission race tests |
| PR 4 | F-03 host atomic AppImage activation | Kill-pause activation tests |
| PR 5 | F-04 single-instance lock | Two-process + successor tests |
| PR 6 | F-07 delete supervisor-disabled path + `SessionState::Starting` | Smaller lifecycle; full suite + dev smoke |
| PR 7 | F-05 prefix recovery state machine | State-table, reachability, ambiguity tests |
| PR 8 | F-06 artifact activation unification | Exchange/cancellation/sweep tests |
| PR 9a | F-12 toolchain pin | CI green on pinned versions |
| PR 9b | F-13 PR dependency audit | Invariant test |
| PR 10 | F-10a Wine 7.16 PE gate | First real-runtime evidence JSON |
| PR 11 | F-10b UMU/Proton leg + reset/recovery leg | Second runtime + recovery on real runner |
| PR 12 | F-11 L1 + L2 updater qualification | N-1→N relaunch evidence |
| PR 13 | F-14 graphics + shadow toggle deletion | Goldens unchanged |
| PR 14 | F-14 compat + prefix-v3 toggle deletion | Binding goldens unchanged |
| PR 15 | F-15 qualification record + release doc dedupe + key runbook | Docs + invariant |
| PR 16+ | P3 items, one per PR | — |

PRs 1, 5, 9a and 9b may be developed in parallel. F-08 is done by the admin in parallel with PR 1.

## 11. Test and evidence matrix

| Invariant | Current evidence | New test | CI / manual | Release gate |
| --- | --- | --- | --- | --- |
| One updater op at a time; ReadyToRestart terminal | Sequential mock tests | Barrier multithread tests (F-01) | CI | Yes (suite) |
| Install never degrades running app | None (RecordingShutdown) | Install-failure + real registry admission (F-02) | CI | Yes |
| Restart never kills admitted work | None | Admission close/launch race (F-02) | CI | Yes |
| Installed AppImage always complete | None | Kill-pause activation (F-03) | CI | Yes |
| One launcher per data root | None | Two-process + successor (F-04) | CI + manual double-click | Yes |
| Prefix: old-or-committed after crash | Controlled-error tests only | State table + kill reachability + real-runner kill (F-05) | CI + runtime.yml | Yes |
| Artifact: never absent-after-replace; cancellation-owned | Restore-on-error tests | Exchange kill-pause + cancel-during-extract (F-06) | CI | Yes |
| Every spawn supervisor-owned | Supervised suite | Deletion + full suite (F-07) | CI + dev smoke | Yes |
| Rust↔TS tagged-enum parity | Handwritten TS snapshots | Golden corpus both sides (F-09) | CI | Yes |
| Real runner runs PE32 via production path | Ignored tests, manual script | runtime.yml Wine leg (F-10a) | Scheduled/dispatch | Required per draft |
| Same for UMU/Proton | `smoke-first-run.mjs` manual | Matrix leg or host evidence record (F-10b) | Hosted or manual | Required per draft |
| N-1→N trust chain + relaunch | Mock + signature script tests | L1 Rust + L2 fixture AppImages (F-11) | L1 CI; L2 dispatch | L2 required per draft |
| Exact published bytes update | None | Real-channel check on isolated host | Manual | Per stable |
| Gepard compatibility (Sakura/Honey) | ADR evidence, manual | Unchanged (manual anchors) | Manual | Per stable |
| Toolchain reproducible | None | Pin + invariant (F-12) | CI | Yes |
| Dependency policy pre-merge | Scheduled only | PR trigger (F-13) | CI | Yes |
| Default runtime behavior unchanged by toggle deletion | Env goldens | Goldens byte-identical (F-14) | CI | Yes |
| Branch/tag/environment protection | API readback: none | Manual readback (§12) | Manual | Blocking |

## 12. Manual external verification checklist

An authorized administrator performs these. Code cannot prove them. Read back with `gh api` and store
a redacted snapshot in the PR 15 description.

- [ ] Ruleset on `main`: require PR, require the CI `quality` check and the F-13 job by stable name,
      block force-push and deletion. List the bypass actors explicitly.
- [ ] Tag ruleset `v*.*.*`: restrict creation to maintainers, block update and deletion. Verify a
      legitimate tag push still triggers `release.yml`. Do not test against published tags.
- [ ] `release` environment: required reviewer(s); deployment restricted to `v*.*.*` tags. Confirm
      `TAURI_SIGNING_PRIVATE_KEY*` exist **only** as environment secrets, not repository secrets.
      Check names only, never values.
- [ ] Actions settings: workflow `GITHUB_TOKEN` default read-only. Fork PR workflows need approval.
- [ ] Signing key: an offline backup exists with known custody, and the passphrase is stored
      separately from the key. Owner attestation only.
- [ ] After the changes, run one full draft release dry-run on a throwaway patch version only if the
      owner authorizes it. Otherwise verify on the next real release.

## 13. Explicit DO NOT CHANGE list

- `ro-sessiond` as subreaper/owner; `PR_SET_PDEATHSIG`; the session protocol crate.
- `ProcessIdentity(pid, start_time)`; pidfd signaling and its documented fallback.
- `RunnerSessionRegistry` leases, client/operation counts, acquisition and shutdown ordering. The
  only planned deletion here is `Starting`.
- `OperationGuard` POSIX record-lock primitive and canonical keys. F-04 adds a *use*, not a change.
- Artifact URL/size/hash pins, archive extraction defenses, receipt schema, `RENAME_NOREPLACE` first install.
- `RuntimePlan`, prefix and execution fingerprint domains, prefix manifest schema v2/v3 readers,
  saved legacy runner paths, per-server runner precedence.
- Exact-hash compatibility catalog; Sakura Wine 7.16 + DXVK 2.6.2 profile; Honey nndsk-ro-proton profile.
- Graphics recipes, Wine 7.16 sync gating, WebView2 Win7 workaround.
- Custom-prefix non-deletion, installed-game rebuild protection, no adoption of unknown directories.
- Updater: plugin as the sole verifier, production endpoint/pubkey, `requireSignedVersion`,
  `updater:deny-*` capabilities, explicit user restart, host-owned state.
- `release.yml` build → exact-artifact smoke → isolated signing → draft; five-file version
  invariant; SHA-pinned actions; no publishing by agents.
- Yama policy (`ptrace_scope=1` acceptance); no sudo; no anti-cheat or game-binary interaction.
- `RO_LAUNCHER_RUNTIME_OBSERVE`, `RO_LAUNCHER_RUNTIME_BENCHMARK`, `RO_LAUNCHER_DISCORD_APPLICATION_ID`, test/harness variables.

## 14. Definition of Done

- [ ] PRs 1–15 merged, each with focused tests that fail on the pre-change code where expressible.
- [ ] `rg 'generation' src-tauri/src/tools/updater` is empty, and no `shutdown_launcher_services` call exists outside `RunEvent::Exit`.
- [ ] `rg 'install_extracted|session_supervisor_enabled|SessionState::Starting|RUNTIME_SHADOW|RUNTIME_GRAPHICS|RUNTIME_COMPAT|PREFIX_V3' src-tauri/src` returns nothing, outside a diagnostics notice and the historical docs.
- [ ] The prefix recovery state table is fully covered, and a real-runner kill/recover passes in `runtime.yml`.
- [ ] `runtime.yml` Wine leg green. The UMU/Proton leg is green, or a host evidence record is attached to the draft.
- [ ] L2 N-1→N run green, with relaunch version observed.
- [ ] Full gates green on the pinned toolchain: lint, format, `npm test`, build, fmt, clippy `-D warnings`, `cargo test --workspace --all-features`.
- [ ] AppImage built, `smoke-release-artifact.sh` passed, installed via `npm run install:nndsk`, installed process tree inspected.
- [ ] Sakura (Wine 7.16) and Honey (nndsk-ro-proton) launch, stop, multi-client and launcher-exit checks recorded against the draft digest.
- [ ] §12 checklist read back and recorded.
- [ ] Docs updated: AGENTS.md, CLAUDE.md reminders, PTRACE plan, runtime architecture flag table, UPDATER.md, ADR-007 rule 4, release skill.
- [ ] Every acceptance condition that was not exercised (e.g. power loss) is stated as unqualified in the release record.

## 15. Final implementation order

1. Admin applies the §12 governance settings (F-08), in parallel with step 2.
2. PR 1: fix `CompatibilityAssessmentIpc` field names and add the tagged-enum golden corpus (F-09).
3. PR 2: serialize updater operations, delete the generation, add the owned task (F-01).
4. PR 3: delete pre-install service shutdown; make relaunch admission atomic (F-02).
5. PR 4: host-owned atomic AppImage activation (F-03).
6. PR 5: single-instance lock with bounded successor wait (F-04).
7. PR 6: delete the supervisor-disabled path and `SessionState::Starting` (F-07).
8. PR 7: prefix crash-recovery state machine (F-05).
9. PR 8: artifact activation unification with receipt-before-activate and owned cancellation (F-06).
10. PR 9a and PR 9b: toolchain pin and PR dependency audit (F-12, F-13).
11. PR 10: Wine 7.16 PE32 runtime gate (F-10a).
12. PR 11: UMU/Proton leg plus real-runner reset/recovery leg (F-10b).
13. PR 12: L1 and L2 N-1→N updater qualification (F-11).
14. PR 13: delete graphics and shadow toggles with the legacy builder (F-14).
15. PR 14: delete compat and prefix-v3 toggles, keeping readers (F-14).
16. PR 15: qualification record, release doc dedupe, key runbook (F-15, P3-06, P3-07).
17. Qualify the draft per §14 and hand promotion to the owner.
18. P3 backlog items, one small PR each, only as capacity allows.
