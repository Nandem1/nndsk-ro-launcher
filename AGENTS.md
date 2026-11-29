# Repository Operating Guide

This file is the working contract for any agent changing RO-Launcher. Read it before editing. The
goal is not merely to make a test pass: preserve the validated Wine/Gepard behavior, user data, and
the ability to explain every runtime decision from evidence.

## Product Direction and Non-Negotiable Invariants

RO-Launcher is a Linux-first Tauri v2 launcher for Ragnarok Online. It manages runners, isolated
Wine prefixes, graphics compatibility, patchers, input automation, memory readers, and Discord
Rich Presence. A fix is acceptable only if it keeps these contracts:

- nndsk-ro-proton through managed UMU is the primary runtime. Preserve its pinned Proton-CachyOS 11
  base and patchset: the original three Wine API changes, the dev.3 scoped P256-import (`ncrypt`)
  patch and the C-volume alias helper. Wine 7.16 remains the per-server backward-compatibility
  fallback. Do not silently migrate existing runner selections or prefixes.
- Offer only nndsk-ro-proton and the pinned Wine 7.16 Staging/TkG amd64 artifact for new
  selections/downloads. Preserve saved out-of-catalog paths as legacy selections; do not advertise
  arbitrary system/Steam runners, adopt their directories, or rewrite their prefixes.
- Runner selection is per server. A non-empty `server.runner` overrides the global default and the
  UI must show the effective runner rather than implying the global one is active.
- SakuraRO's validated Gepard `26.9.3.1` hash uses portable Wine 7.16 legacy/old-WoW64 plus managed
  DXVK 2.6.2. This is a hash-specific compatibility profile, not a universal Gepard rule.
- HoneyRO's curated Gepard `26.8.26.1` evidence covers Proton-CachyOS 11 and nndsk-ro-proton
  `0.1.0-dev.1`. The current default `0.1.0-dev.3` has packaging/installer evidence but no new game
  validation; neither record is proof for every client, update or runtime version.
  Unknown hashes may warn, but must not silently force a runner.
- Never modify, hook, disable, spoof, or bypass Gepard/GameGuard, the game executable, packets, or
  server validation. Compatibility comes from selecting and configuring a legitimate runner.
- A server+runner pairing owns its own prefix. Never migrate one prefix between runners, adopt an
  unknown non-empty directory, or delete a custom prefix. Managed rebuilds are transactional: keep
  the old prefix until the replacement succeeds and restore it on failure.
- Prefix manifests are the authority for runner identity and installed components. A directory
  name, dropdown label, or process name is not proof of the effective runner.
- Direct3D 8/9/11 uses DXVK/Vulkan. DirectDraw may use dgVoodoo, which emits D3D11 and then DXVK.
  Game, OpenSetup, and patcher must receive consistent graphics overrides.
- Wine 7.16 enables FSYNC/ESYNC only when the portable artifact declares the corresponding TkG
  patches. Vanilla Wine stays on wineserver. Never force NTSync onto Wine 7.16.
- Accelerated Wine 7.16 installs WebView2 under temporary Windows 7 so Evergreen selects the
  compatible 109 runtime, then restores Windows 10 even on failure. Do not generalize this
  workaround to other runners.
- Process identity is `(pid, start_time)`, never PID alone. Revalidate it before memory access or a
  signal so PID reuse cannot target an unrelated process.
- Multi-client lifecycle is real: one client stopping must not tear down another client, shared
  input, or a prefix still in use. AutoPot, AutoBuff and Spammer are global, so they stop whenever
  another client is launched and when the last client ends, never while one of several exits.
- AppImage variables must be sanitized before starting external Wine, Proton, UMU, or sidecars.
- The `ro-sessiond` supervisor is mandatory. It restores memory access under
  `kernel.yama.ptrace_scope=1` without sudo or sysctl. If it cannot start, the operation fails; there
  is no direct-spawn fallback, and release recovery means reinstalling the previous AppImage. Never
  weaken host policy or leave a half-started supervisor. The detailed contract lives in
  [`docs/contracts/PTRACE_SESSION_SUPERVISOR_PLAN.md`](docs/contracts/PTRACE_SESSION_SUPERVISOR_PLAN.md).

## Repository Map and Ownership

- `src/app/`: React shell and top-level wiring.
- `src/features/<domain>/`: domain UI, stores, hooks, and colocated `*.test.ts` tests.
- `src/shared/`: reusable frontend APIs, types, stores, hooks, and UI primitives.
- `src-tauri/src/commands/`: thin Tauri IPC boundary. Validate payloads and delegate behavior.
- `src-tauri/src/models/`: serialized command/configuration models and validation.
- `src-tauri/src/state/`: application registries and lifecycle state.
- `src-tauri/src/tools/`: launcher, prefix, runner, graphics, memory-tool, and sidecar orchestration.
- `src-tauri/src/utils/`: reusable storage, runner, Wine, process, and Linux WebView infrastructure.
- `crates/ro-tools-core`: platform-neutral scanning/tool contracts.
- `crates/ro-tools-linux`: `/proc`, process identity, memory reading, and Linux implementations.
- `crates/ro-inputd`: unprivileged evdev trigger-listener sidecar spawned by the Spammer.
- `crates/ro-session-protocol`: NDJSON types, limits and validation shared by launcher and
  `ro-sessiond`.
- `crates/ro-sessiond`: per-prefix subreaper sidecar that owns every Wine/Proton process.
- `src-tauri/resources/`: bundled runtime resources; dgVoodoo assets stay under `dgvoodoo/`.
- `scripts/install-nndsk.mjs`: local AppImage installation workflow (`npm run build:nndsk` builds and
  installs in one step).
- `target/release/bundle/`: generated production artifacts; never commit them.
- `.cursor/skills/release-ro-launcher/SKILL.md`: how to bump, tag, and inspect a draft GitHub Release.
- `.cursor/skills/verify-ro-launcher/SKILL.md`: drive an isolated `tauri dev` window to prove UI
  behavior; never drive the installed AppImage.
- `docs/`: `00-home.md` is the architecture map; `docs/contracts/` and `docs/guides/` are current
  and maintained with the code; `docs/legacy/` is historical only and carries no maintenance duty.

## Release and updater

App version is one X.Y.Z written to five files. Do not edit those files by hand. Follow
[`.cursor/skills/release-ro-launcher/SKILL.md`](.cursor/skills/release-ro-launcher/SKILL.md)
and [`docs/guides/UPDATER.md`](docs/guides/UPDATER.md).
When a release is authorized without an explicit version, the model chooses and justifies
major/minor/patch from the full delta since the latest published launcher tag, following the skill.
Planning a version alone never authorizes a bump, tag, push or publication.

```bash
npm run version:show
npm run version:bump -- patch
node scripts/check-release-invariants.mjs --tag vX.Y.Z
```

Published releases already exist; check `gh release list` for the latest published tag and any
pending draft before choosing a version. A cut bumps, commits only the five version files, waits for
quality CI on `main`, tags `vX.Y.Z`, and watches `.github/workflows/release.yml`. That workflow
creates a draft. Publishing the draft is the step that makes
`https://github.com/Nandem1/nndsk-ro-launcher/releases/latest/download/latest.json` visible to
installed AppImages. Do not publish the draft. Do not run `npm version`. Do not bump sidecar crate
versions. Do not move a published tag.

Quality CI (`.github/workflows/ci.yml`) runs on `main` and pull requests. It must not run on
`v*.*.*` tags. `release.yml` does not repeat the unit and frontend suites: it refuses to run
unless `ci.yml` has a green push run on `main` for the tagged commit, then keeps the static checks
(lint, format, fmt, clippy), the dependency audit policy and the smoke test of the exact AppImage
it publishes. Its Rust cache is warmed by the `release-cache` job of `ci.yml` on `main`, because a
tag cannot restore a cache saved by another tag. Linux build
packages come from `.github/actions/linux-build-deps`.

The guest webview must not receive `updater:default` or `updater:allow-*`.
`release.yml` builds and smoke-tests an unsigned AppImage without secrets
(`scripts/smoke-release-artifact.sh` runs the extracted sidecars, including `orphan_reparent`
against the bundled `ro-sessiond` under Yama=1), signs those exact bytes in a separate job that is
the only one receiving `TAURI_SIGNING_PRIVATE_KEY`, and publishes the draft and `latest.json` from
a job without the key after `scripts/updater-release.mjs` verifies the signature and `version:`.
`scripts/check-release-invariants.mjs` is the gate for version drift (including both lockfiles),
the updater endpoint, the pubkey shape, sidecar build order, signing isolation, SHA-pinned actions,
no `continue-on-error`/`|| true`/Yama opt-out in workflows, quality CI triggers, and the undecorated
Linux window. `scripts/dependency-audit-policy.mjs` blocks runtime npm advisories (moderate+), any
critical and every RustSec vulnerability, and reports the rest.

Keep feature logic in its domain. Move code to `shared` or `utils` only when at least two domains
truly share the abstraction. Do not put business logic in React components or Tauri command
wrappers. Prefer small pure functions with focused tests over effects embedded in orchestration.

## Living Architecture

The repository's `docs/` architecture map is the external mental model; the implementation, prefix
manifests, serialized contracts, tests and verified runtime behavior are operational truth. When they
disagree, the code wins and the doc is drift to fix, not a spec to implement.

Before non-trivial work, identify the affected architecture areas and read only the relevant notes.
Start from [`docs/00-home.md`](docs/00-home.md) if the area is unclear. Apply the
`living-architecture` skill in MAINTAIN mode when a change affects module boundaries, IPC or
serialized data contracts, process identity and memory access, external integrations (runner
artifacts, UMU, Discord, updater), runtime and lifecycle flows, compatibility/business rules, or
packaging and release.

When those changes materially affect the documented model, update only the relevant Markdown/Mermaid
files in `docs/00-*.md`–`docs/07-*.md`, `docs/contracts/` or `docs/guides/` **in the same change**.
Never update `docs/legacy/`; it is historical. Cosmetic edits and internal refactors without
behavioral impact do not need doc updates. Doc changes follow the documentation-only validation in
"Test in proportion to the change", including link checks and Mermaid syntax.

For non-trivial changes, finish with a short Architecture Impact report (boundaries, data model,
API/RPC, auth/authorization, integrations/jobs, application runtime, business rules,
infrastructure/routing, docs updated, ADR required, validation). For complex or high-risk changes,
such as the process, prefix, sidecar, updater or release areas above, request an independent
`living-architecture` REVIEW before merge, ideally from a session that did not write the change. Never
claim that tests, packaging or production deployment succeeded without verifying them.

Suggested human prompt after implementing:

```text
Using living-architecture REVIEW, compare this diff against the actual code and docs. Do not modify
files. Separate new drift from pre-existing drift and report PASS/PARTIAL/FAIL.
```

Keep one copy of the docs per project, not one per model or agent. The skill is installed globally
in personal environments (for Claude Code, `~/.claude/skills/living-architecture`); install it at the
project level only for remote agents or team use, and never keep a global and a project copy with the
same name, because skill selection becomes ambiguous.

## Working Method

### Completion protocol: implement, then try to disprove it

For any change that crosses process, protocol, persistence, packaging, or lifecycle boundaries,
work in two explicit passes even when one agent performs both roles:

1. **Implementation pass:** derive acceptance criteria from the request and repository invariants,
   trace the caller and callee, and implement the smallest coherent change with focused tests.
2. **Adversarial review pass:** return to the acceptance criteria and inspect the complete diff as
   if it came from another author. Try to falsify completion; do not merely confirm the happy path
   or repeat the implementation rationale.

The adversarial pass must inspect every boundary touched by the change, as applicable:

- serialized producer/consumer field names, framing, buffering, batching, size limits, and EOF;
- inherited environment versus explicit overrides, including AppImage source, bundle, and installed
  runtime behavior;
- process identity from capture through every memory read and signal, including exit and PID reuse;
- leases, counters, locks, cancellation, timeouts, shutdown ordering, and concurrent clients;
- filesystem mutation and rollback while subprocesses or sidecars may still own the target;
- source binary versus bundled sidecar versus installed artifact;
- disabled features, fallback paths, error cleanup, and repeated cycles without leaks or zombies.

For each relevant seam, add or run a test that can fail for the suspected defect: multiple protocol
messages in one write, partial input, stale identity, inherited conflicting environment, cleanup
failure, cancellation, concurrent shutdown, or repeated launch/stop cycles. A green unit suite does
not replace a runtime or packaging check when the contract exists only in the assembled artifact.
If an acceptance condition cannot be exercised in the current environment, report it explicitly;
do not silently convert inference into validation.

### 1. Establish the baseline before editing

Run from the repository root:

```bash
pwd
git status --short --branch
git log --oneline --decorate -8
git diff --check
git diff --stat
rg --files -g 'AGENTS.md' -g '!target' -g '!node_modules'
```

Treat every pre-existing modification as user-owned. Read its full diff and integrate around it;
never discard, reset, or rewrite it merely to obtain a clean tree. Check for more specific
`AGENTS.md` files before touching a subtree.

Inspect with targeted commands instead of dumping the whole repository:

```bash
rg -n "symbol_or_error" src src-tauri crates
sed -n 'START,ENDp' path/to/file
git diff -- path/to/file
git log -p -- path/to/file
```

Read the caller, callee, state model, and existing tests before changing an interface. Search all
call sites before renaming or changing behavior.

### 2. Diagnose from evidence, not from the loudest log line

Classify the failing layer first: frontend/Tauri IPC, launcher orchestration, runner, prefix,
patcher, client, graphics, audio, input, memory/Yama, or anti-cheat compatibility. Reproduce the
smallest failing path and change one variable at a time.

Evidence priority:

1. Exact executable, runner path/version/hash, prefix manifest, and environment used by the process.
2. First causal error and exit status from the smallest reproduction.
3. Process tree, stable identity, `/proc` state, coredump, and kernel journal.
4. A/B test with one controlled variable and separate prefixes when the runner changes.
5. Upstream primary documentation or issue reports matching the exact build and architecture.

Wine emits many harmless `err:` lines. Do not call them the cause unless they correlate with the
exit. Conversely, never hide a non-zero installer status because the desired files happened to
appear. Check coredumps and OOM evidence before describing a normal error exit as a crash.

Useful read-only diagnostics:

```bash
# Capture a development run. Review/redact before sharing because launch args can contain secrets.
npm run tauri:dev 2>&1 | tee /tmp/ro-launcher-dev.log

# Process ancestry without command-line credentials.
pgrep -f 'ragexe|wineserver|umu|wine'
ps -o pid,ppid,pgid,sid,stat,lstart,comm -p <pid>
rg '^(Name|State|Pid|PPid|TracerPid|Uid|Gid|NSpid|Seccomp):' /proc/<pid>/status

# Print environment keys first; reveal selected values only when needed and safe.
tr '\0' '\n' < /proc/<pid>/environ | cut -d= -f1 | sort
tr '\0' '\n' < /proc/<pid>/environ | rg \
  '^(WINEPREFIX|WINE|WINESERVER|PROTONPATH|WINEESYNC|WINEFSYNC|WINEDLLOVERRIDES|DXVK_LOG_PATH)='

# Binary and prefix identity.
file /absolute/path/to/game.exe /absolute/path/to/gepard.dll
objdump -f /absolute/path/to/game.exe
sha256sum /absolute/path/to/runner /absolute/path/to/game.exe /absolute/path/to/gepard.dll
rg -m1 '^#arch=' /absolute/path/to/prefix/system.reg
rg -n 'runner_kind|runner_path|components|schema_version' \
  /absolute/path/to/prefix/.ro-launcher-prefix.json
/absolute/path/to/wine --version

# Failures with no caller to return them to (rollbacks, background persistence, shutdown kills).
# Bounded, rotated once to diagnostics.log.1; also mirrored to stderr and the UI log panel.
tail -n 50 ~/.local/share/ro-launcher/diagnostics.log

# Kernel/crash/graphics evidence.
sysctl kernel.yama.ptrace_scope
coredumpctl --no-pager list --since today
coredumpctl --no-pager info <pid-or-exe>
journalctl --user -b --no-pager -n 200
vulkaninfo --summary
nvidia-smi
```

Do not paste unredacted command lines, credentials, tokens, memory contents, or complete process
environments into logs, issues, commits, or chat. Avoid global Wine `+relay` unless a targeted A/B
already proved it necessary; it changes timing and produces unusable logs.

### 3. Make the smallest coherent change

Fix the layer that owns the bug. Avoid unrelated refactors while behavior is under diagnosis. Add a
regression test for the decision logic, failure cleanup, or state transition whenever practical.
For runner/prefix changes, preserve these boundaries:

```text
resolve runner -> derive isolated prefix -> validate manifest/requirements
-> provision transactionally -> launch with one coherent environment -> observe stable process
```

Do not copy random native DLLs, combine multiple sync/graphics tweaks in one experiment, or infer
old/new WoW64 from a folder name. Verify runner layout, PE architecture, and actual process env.

Use the agent's targeted edit tool (`apply_patch` or equivalent) for deliberate source edits, not
shell rewrites. Use project formatters only after reviewing the diff;
do not run broad mechanical rewrites over unrelated user changes. Never use destructive Git or
filesystem commands (`git reset --hard`, checkout-overwrite, recursive deletion) to clean up.

### 4. Test in proportion to the change

Use the repository-pinned Rust/Node toolchains (`rust-toolchain.toml`, `.nvmrc`) and Node's
bundled npm. `node scripts/check-toolchain-invariants.mjs` checks workflow alignment; the
release invariant gate includes it. Keep `engines.node >=22` as the compatibility contract.

Fast focused checks come first, then the full gate. Frontend code uses TypeScript, React function
components, named exports, two spaces, single quotes, and no semicolons. Rust follows `rustfmt` and
keeps serialized payloads in `models`.

```bash
# Frontend focused/full
npm test -- path/to/file.test.ts
npm run lint
npm run format:check
npm test
npm run build

# Rust focused/full
cargo test -p <crate> test_name
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
```

Before committing any source or runtime behavior change, run the complete frontend and Rust gates
above. A documentation-only change needs at minimum `git diff --check` plus validation that commands,
paths, links, and cross-references match the repository. Never claim a check that was not run.

Changes to runner selection, prefix setup, process lifecycle, graphics, WebView2, or sidecar
packaging also require a real `npm run tauri:dev` smoke test. Validate both the general Proton path
and any server-specific Wine path touched. Do not treat frontend-only `npm run dev` as a desktop
integration test.

Desktop `tauri:dev` and an installed AppImage must conflict on the same data root; use a disposable absolute `HOME` for concurrent development (`XDG_DATA_HOME` alone does not change the launcher's root).

For packaging/release-sensitive work:

```bash
npm run tauri:build
npm run tauri:build:appimage
RO_LAUNCHER_DISCORD_APPLICATION_ID=<id> npm run tauri:build:appimage
npm run install:nndsk
```

Artifacts must land under `target/release/bundle/`. Verify the installed AppImage separately from
development whenever environment sanitation, resources, sidecars, or paths changed.

### 5. Validate runtime changes as a matrix

Record the runner path/version/hash, prefix path/architecture, executable hashes, relevant env,
graphics backend, and exact outcome. Keep game files constant and use separate prefixes when
comparing runners. For process changes, test direct launch, patcher handoff, stop during launch,
multiple clients, multiple prefixes, launcher exit, and repeated cycles without zombies. For
memory work, the acceptance environment is `ptrace_scope=1`; `ptrace_scope=0` is diagnostic only.

SakuraRO with the validated Wine 7.16 profile and HoneyRO with nndsk-ro-proton are mandatory
regression anchors for runner/prefix architecture; record the exact nndsk-ro-proton version used.
A result from one Gepard build does not prove a rule for another build.

### 6. Deliver a reviewable, clean tree

Before a requested commit:

```bash
git status --short --branch
git diff --check
git diff --stat
git diff
git status --ignored --short
```

Confirm that no local config, game executable, prefix, runner archive, generated artifact, secret,
or unrelated user change is staged. Use a short imperative commit subject scoped to one coherent
change. Commit or push only when the user explicitly requests it. Work normally lands through a
topic branch and pull request into `main` (for example `hardening/<topic>`); push directly to
`main` only when the user explicitly asks for it:

```bash
git add <explicit-paths>
git diff --cached --check
git diff --cached --stat
git commit -m "concise imperative summary"
git push -u origin <branch>      # or: git push origin main, only on explicit request
git status --short --branch
```

Do not report success until the push returns successfully and the local branch matches its remote.
Summarize user-visible behavior, files changed, validation performed, and any remaining manual
runtime test. A clean tree is an outcome, never a reason to erase work.

## Debugging and Design Philosophy

- Prefer a falsifiable hypothesis over a broad workaround. Name the variable an experiment changes.
- Distinguish confirmed facts, strong inference, and unknowns. Preserve exact error codes and hashes.
- Make invalid states difficult to represent: typed runner strategies, stable process identities,
  explicit lifecycle states, RAII guards/leases, and closed status enums.
- Preserve rollback paths and original data until the replacement is proven healthy.
- Keep locks short, define acquisition order, never hold synchronous locks across `.await`, and test
  cancellation/error paths—not only the happy path.
- Every background task needs ownership, termination, and cleanup. Every PID needs reuse protection.
- Defaults should serve most servers; exceptional compatibility belongs to evidence-backed profiles.
- Improve observability at decision boundaries, but redact secrets and avoid flooding the UI with
  routine Wine noise.
- If external research is needed, prefer primary sources and record how the source maps to the exact
  runner/build. Research is evidence for an experiment, not permission to cargo-cult a tweak.
- Stop and ask before an action would expand scope, weaken security, destroy data, or alter external
  systems. Otherwise proceed autonomously through safe inspection, implementation, and verification.

## Security and Local Data

Never commit anything from `~/.local/share/ro-launcher/`, local game directories, Wine prefixes,
downloaded runners, generated bundles, crash cores, or server-specific executables. Do not request
`sudo` for normal launcher operation. If a system-level diagnostic genuinely needs privileges, give
the user one exact read-only command and explain what evidence it obtains; the user executes it.

The launcher may automate input and read the user's own game process, but it does not write game
memory or evade anti-cheat. Keep `docs/contracts/PTRACE_SESSION_SUPERVISOR_PLAN.md` aligned with that boundary.
