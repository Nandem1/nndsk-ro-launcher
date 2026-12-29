//! Explicit, ignored qualification of a real runner (F-10). One harness, two legs: Wine 7.16
//! old-WoW64 and the managed UMU/Proton runtime. A console PE32 runs through the production
//! invocation and `ro-sessiond` after creating, reusing, recovering and rebuilding a prefix.
//!
//! No game, graphics or component provisioning claim: the committed manifests list no components.
use std::io::BufRead;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use ro_tools_linux::{find_prefix_processes, verify_process_identity};

use super::*;
use crate::tools::prefix_store::fault;
use crate::tools::runners::ResolvedRunner;
use crate::tools::runtime::{resolve_prefix_binding, PrefixIdentityStatus};
use crate::utils::pe::{pe_architecture, PeArchitecture};

const CHILD_TEST: &str = "tools::prefix::setup::qualification::real_runner_child";
const PE: &str = "RO_RUNTIME_TEST_PE32";
const EVIDENCE: &str = "RO_RUNTIME_EVIDENCE";
const COMMIT: &str = "RO_RUNTIME_COMMIT";
const SESSIOND: &str = "RO_RUNTIME_SESSIOND";
const WINE: &str = "RO_RUNTIME_WINE";
const PROTON_ARCHIVE: &str = "RO_RUNTIME_PROTON_ARCHIVE";
const UMU_ARCHIVE: &str = "RO_RUNTIME_UMU_ARCHIVE";
const INTERRUPT_RESET: &str = "RO_RUNTIME_INTERRUPT_RESET";
/// Replacement initialized and quiesced, rollback authority not yet revoked.
const INTERRUPTION: &str = "commit:authority-revoking";
const SENTINEL: &str = "qualification-sentinel.txt";
/// The first UMU start downloads the Steam Runtime (several hundred MB).
const COMMAND_TIMEOUT: Duration = Duration::from_secs(900);

fn required(name: &str) -> PathBuf {
    let path = PathBuf::from(std::env::var_os(name).unwrap_or_else(|| panic!("set {name}")));
    assert!(path.is_absolute(), "{name} must be absolute");
    path
}

pub(crate) async fn qualify_wine716(installed: &Path) {
    let wine = installed.join("bin/wine");
    qualify("wine716", &[(WINE, wine.as_path())]).await;
}

#[tokio::test]
#[ignore = "requires the pinned Proton and UMU archives, network for the Steam Runtime and user namespaces"]
async fn managed_proton_real_runtime() {
    let (proton, umu) = (required(PROTON_ARCHIVE), required(UMU_ARCHIVE));
    qualify("proton", &[(PROTON_ARCHIVE, &proton), (UMU_ARCHIVE, &umu)]).await;
}

/// Run the whole qualification in a child with a disposable HOME, never in this process.
async fn qualify(leg: &str, inputs: &[(&str, &Path)]) {
    let root = std::env::temp_dir().join(format!("ro-runtime-{leg}-{}", uuid::Uuid::new_v4()));
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let evidence = root.join("evidence.json");
    let log = std::fs::File::create(root.join("runtime.log")).unwrap();
    let workspace = &crate::utils::workspace_root();
    let commit = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(workspace)
        .output()
        .unwrap();
    assert!(commit.status.success());
    let sessiond = crate::tools::runner_sessions::workspace_debug_sessiond()
        .expect("build ro-sessiond first (cargo build -p ro-sessiond)");
    let appdir = root.join("appimage");
    let mut command = tokio::process::Command::new(std::env::current_exe().unwrap());
    command
        .env_clear()
        .args(["--exact", CHILD_TEST, "--ignored", "--nocapture"])
        .env("HOME", &home)
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env(
            "PATH",
            format!(
                "{}:/usr/local/bin:/usr/bin:/bin",
                appdir.join("usr/bin").display()
            ),
        )
        // What the launcher inherits inside an AppImage. nonce.c fails if any of it survives.
        .env("APPDIR", &appdir)
        .env("PYTHONHOME", appdir.join("usr"))
        .env("PYTHONPATH", appdir.join("usr/python"))
        .env("LD_LIBRARY_PATH", appdir.join("usr/lib"))
        // Suppress the optional Mono/Gecko installers: this gate provisions no components.
        .env("WINEDLLOVERRIDES", "mscoree,mshtml=")
        .env(PE, required(PE))
        .env(EVIDENCE, &evidence)
        .env(COMMIT, String::from_utf8(commit.stdout).unwrap().trim())
        .env(SESSIOND, sessiond)
        .envs(inputs.iter().copied())
        .stdout(log.try_clone().unwrap())
        .stderr(log)
        .kill_on_drop(true);
    for key in [
        "DISPLAY",
        "XAUTHORITY",
        "XDG_RUNTIME_DIR",
        "DBUS_SESSION_BUS_ADDRESS",
    ] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    println!("{leg} HOME, log and evidence: {}", root.display());
    let status = tokio::time::timeout(2 * COMMAND_TIMEOUT, command.status())
        .await
        .expect("runtime qualification timed out")
        .unwrap();
    if !status.success() {
        let log = std::fs::read(root.join("runtime.log")).unwrap();
        println!("{}", String::from_utf8_lossy(&log));
    }
    assert!(status.success(), "see {}/runtime.log", root.display());
    let record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&evidence).unwrap()).unwrap();
    assert_eq!(record["cleanup"], "PASS");
    if std::env::var_os(EVIDENCE).is_some() {
        std::fs::copy(&evidence, required(EVIDENCE)).unwrap();
    }
    println!("{}", serde_json::to_string_pretty(&record).unwrap());
}

/// Install (first call) and resolve the leg's runner the way the launcher does.
async fn resolve_leg() -> (ResolvedRunner, &'static str) {
    use crate::tools::artifacts;
    if std::env::var_os(WINE).is_some() {
        assert!(
            crate::tools::environment::host::i386_loader_check(
                "7.16",
                Path::new("/lib/ld-linux.so.2").is_file()
            )
            .is_none(),
            "host-elf32: missing multilib loader"
        );
        let resolved = resolve_runner(required(WINE).to_str().unwrap()).unwrap();
        assert!(resolved.is_wine_7_16());
        assert_eq!(resolved.wine_sync_mode(), WineSyncMode::Fsync);
        return (resolved, artifacts::MANAGED_WINE716_ID);
    }
    use crate::tools::runners::{managed_proton_path, managed_runtime_ready_for_id};
    if !managed_runtime_ready_for_id(artifacts::MANAGED_RUNNER_ID) {
        artifacts::import_umu_archive_for_test(&required(UMU_ARCHIVE)).unwrap();
        let proton = artifacts::import_managed_runtime_archive(&required(PROTON_ARCHIVE))
            .await
            .unwrap();
        assert_eq!(proton, managed_proton_path());
    }
    assert!(managed_runtime_ready_for_id(artifacts::MANAGED_RUNNER_ID));
    let resolved = resolve_runner(managed_proton_path().to_str().unwrap()).unwrap();
    assert!(resolved.is_proton());
    (resolved, artifacts::MANAGED_RUNNER_ID)
}

/// A fresh production binding, as every launcher operation computes it.
fn resolve_context(resolved: &ResolvedRunner) -> WineContext {
    let server = serde_json::from_value(serde_json::json!({
        "id": "runtime-gate", "name": "Runtime qualification",
        "executablePath": "/unused/game.exe", "prefixMode": "isolated"
    }))
    .unwrap();
    let probe = crate::tools::runtime::probe_runner(resolved);
    let identity =
        resolve_prefix_binding(Some(&server), resolved, &probe, resolved.is_wine_7_16()).unwrap();
    WineContext {
        prefix: identity.location.path.clone(),
        location: identity.location.clone(),
        identity,
        resolved: resolved.clone(),
        probe,
    }
}

struct Sessions {
    registry: RunnerSessionRegistry,
    game: GameProcessHandle,
}

impl Sessions {
    fn new() -> Self {
        Self {
            registry: RunnerSessionRegistry::with_sidecar_for_test(required(SESSIOND)),
            game: GameProcessHandle::new(),
        }
    }

    async fn begin(&self, ctx: &WineContext) -> Result<RunnerOperation, String> {
        let plan = resolve_operational_plan(OperationalRuntimeInput {
            server_runner: None,
            default_runner: None,
            context: ctx,
            dgvoodoo: DgVoodooState::verified(false),
            webview2_required: false,
        })
        .map_err(|error| error.code().to_string())?;
        let anchor = operational_session_anchor(ctx, Some(&plan));
        RunnerOperation::begin(None, &self.registry, &self.game, ctx, &anchor).await
    }
}

/// Real initialization with an ownership-only manifest.
struct RealWork<'a> {
    ctx: &'a WineContext,
    op: Option<RunnerOperation>,
    cleanup: Option<RunnerCleanup>,
}

impl ProvisioningWork for RealWork<'_> {
    async fn provision(&mut self) -> Result<(), String> {
        tokio::time::timeout(
            COMMAND_TIMEOUT,
            initialize_prefix(self.op.as_ref().unwrap()),
        )
        .await
        .unwrap_or_else(|_| Err("prefix initialization timed out".into()))
    }

    async fn quiesce(&mut self) -> Result<(), String> {
        if let Some(op) = self.op.take() {
            self.cleanup = Some(op.into_cleanup());
        }
        self.cleanup.as_ref().unwrap().quiesce().await
    }

    fn commit(&mut self) -> Result<(), ManifestCommitError> {
        let ctx = self.ctx;
        write_prefix_manifest_v3(
            &ctx.prefix,
            &PrefixManifestV3 {
                schema_version: PREFIX_SCHEMA_V3,
                scope: ctx.location.scope,
                server_id: ctx.location.server_id.clone(),
                runner_kind: ctx.resolved.kind_label().into(),
                runner_path: ctx.resolved.runner_path().to_string_lossy().into_owned(),
                components: vec![],
                prefix_fingerprint: PrefixFingerprintEnvelope {
                    schema_version: 1,
                    algorithm: "sha256".into(),
                    digest: ctx.identity.desired_fingerprint.digest.hex_digest(),
                },
            },
        )
    }

    fn annotate_failure(&self, primary: String) -> String {
        match &self.cleanup {
            Some(cleanup) => cleanup.annotate_failure(primary),
            None => primary,
        }
    }
}

async fn transact(sessions: &Sessions, ctx: &WineContext, kind: TransactionKind) {
    let op = sessions.begin(ctx).await.unwrap();
    let supervisor = op.lease().supervisor_identity();
    let _guard = OperationGuard::acquire("prefix", Path::new(&ctx.prefix)).unwrap();
    let desired = crate::tools::runtime::desired_identity(ctx);
    let mut work = RealWork {
        ctx,
        op: Some(op),
        cleanup: None,
    };
    let committed = run_managed_transaction(
        &ManagedPrefix::new(&ctx.location, Some(&desired)).unwrap(),
        kind,
        &desired,
        &mut work,
    )
    .await
    .unwrap();
    committed.cleanup.unwrap();
    assert!(!verify_process_identity(&supervisor));
    assert!(find_prefix_processes(&ctx.prefix).is_empty());
}

/// Resolve again, require the committed v3 prefix, run the PE32 in it and return the evidence.
async fn run_nonce(
    sessions: &Sessions,
    resolved: &ResolvedRunner,
    location: &str,
    pe_bytes: &[u8],
    stage: &str,
) -> serde_json::Value {
    println!("{stage}: begin");
    let ctx = resolve_context(resolved);
    assert_eq!(ctx.identity.status, PrefixIdentityStatus::V3Verified);
    assert_eq!(ctx.prefix, location, "{stage} moved to another prefix");
    let op = sessions.begin(&ctx).await.unwrap();
    let supervisor = op.lease().supervisor_identity();
    let guard = OperationGuard::acquire("prefix", Path::new(&ctx.prefix)).unwrap();
    let nonce = uuid::Uuid::new_v4().to_string();
    // Inside drive_c, so both runners have a DOS mapping for it.
    let cwd = Path::new(&ctx.prefix).join(format!("drive_c/ro-qualification-{nonce}"));
    std::fs::create_dir(&cwd).unwrap();
    let pe = cwd.join("nonce.exe");
    // The bytes whose digest goes into the evidence, not whatever the source path holds now.
    std::fs::write(&pe, pe_bytes).unwrap();
    let result = async {
        let invocation = ctx.resolved.game_invocation(
            &ctx.prefix,
            pe.to_str().unwrap(),
            [&nonce],
            cwd.to_str().unwrap(),
        )?;
        tokio::time::timeout(COMMAND_TIMEOUT, op.run(invocation, "PE32 nonce"))
            .await
            .unwrap_or_else(|_| Err("the PE32 timed out".into()))
    }
    .await;
    let cleanup = op.into_cleanup();
    let quiesced = cleanup.quiesce().await;
    let code = result
        .map_err(|error| cleanup.annotate_failure(error))
        .unwrap();
    quiesced.unwrap();
    assert!(!verify_process_identity(&supervisor));
    assert!(find_prefix_processes(&ctx.prefix).is_empty());
    assert_eq!(code, 42, "{stage}: controller exit code");
    assert_eq!(
        std::fs::read_to_string(cwd.join("nonce.txt")).unwrap(),
        nonce
    );
    let registry = std::fs::read_to_string(Path::new(&ctx.prefix).join("system.reg")).unwrap();
    // Production keeps the default win64 prefix; the PE32 runs through its WoW64 side.
    assert!(registry.lines().any(|line| line == "#arch=win64"));
    let manifest: serde_json::Value = serde_json::from_slice(
        &std::fs::read(Path::new(&ctx.prefix).join(".ro-launcher-prefix.json")).unwrap(),
    )
    .unwrap();
    drop(guard);
    println!("{stage}: exit={code}, quiesced");
    serde_json::json!({
        "stage": stage,
        "exitCode": code,
        "nonce": nonce,
        "prefixArchitecture": "win64",
        "prefixManifest": manifest,
        // Checked by the PE itself, from inside the runner.
        "absentInsideProcess": ["APPDIR", "PYTHONHOME", "PYTHONPATH", "LD_LIBRARY_PATH"],
        "sessiond": {"pid": supervisor.pid, "startTime": supervisor.start_time},
        "cleanup": "PASS",
    })
}

/// SIGKILL a second launcher process in the middle of a real reset.
fn interrupt_reset() {
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", CHILD_TEST, "--ignored", "--nocapture"])
        .env(INTERRUPT_RESET, "1")
        .env(fault::CHECKPOINT_ENV, INTERRUPTION)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let expected = format!("{} {INTERRUPTION}", fault::REACHED);
    let reached = std::io::BufReader::new(child.stdout.take().unwrap())
        .lines()
        .map_while(Result::ok)
        .inspect(|line| println!("  [interrupted reset] {line}"))
        .any(|line| line.contains(&expected));
    // SAFETY: the child has not been waited for, so its pid cannot have been reused.
    unsafe { libc::kill(child.id() as i32, libc::SIGKILL) };
    let status = child.wait().unwrap();
    assert!(reached, "the reset ended before {INTERRUPTION}: {status}");
    assert_eq!(status.signal(), Some(libc::SIGKILL));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "child of the real runtime qualifications; requires their disposable HOME"]
async fn real_runner_child() {
    use sha2::{Digest, Sha256};

    let sessions = Sessions::new();
    if std::env::var_os(INTERRUPT_RESET).is_some() {
        let (resolved, _) = resolve_leg().await;
        transact(
            &sessions,
            &resolve_context(&resolved),
            TransactionKind::Reset,
        )
        .await;
        unreachable!("the parent kills this process before the commit");
    }

    let pe = std::fs::read(required(PE)).unwrap();
    assert_eq!(pe_architecture(&pe), Some(PeArchitecture::I386));
    assert!(!crate::utils::app_data_dir().exists());
    let (resolved, artifact) = resolve_leg().await;
    let descriptor = crate::tools::artifacts::catalog_descriptor(artifact).unwrap();

    let fresh = resolve_context(&resolved);
    let location = fresh.prefix.clone();
    let sentinel = Path::new(&location).join(SENTINEL);
    transact(&sessions, &fresh, TransactionKind::InitialSetup).await;
    let mut stages = vec![run_nonce(&sessions, &resolved, &location, &pe, "create").await];
    stages.push(run_nonce(&sessions, &resolved, &location, &pe, "reuse").await);

    std::fs::write(&sentinel, "original prefix").unwrap();
    interrupt_reset();
    assert!(
        !sentinel.exists(),
        "the interrupted replacement is in place"
    );
    assert!(find_prefix_processes(&location).is_empty());
    // The next launcher stays on the interrupted location, restores it and asks to start over.
    let pending = resolve_context(&resolved);
    assert_eq!(pending.prefix, location);
    assert_eq!(
        sessions.begin(&pending).await.err().as_deref(),
        Some(crate::tools::prefix_store::RECOVERED_RETRY_MSG)
    );
    assert_eq!(
        std::fs::read_to_string(&sentinel).unwrap(),
        "original prefix"
    );
    stages.push(run_nonce(&sessions, &resolved, &location, &pe, "recovered").await);

    transact(
        &sessions,
        &resolve_context(&resolved),
        TransactionKind::Reset,
    )
    .await;
    assert!(!sentinel.exists(), "a completed reset replaces the prefix");
    stages.push(run_nonce(&sessions, &resolved, &location, &pe, "reset").await);

    assert!(sessions.registry.shutdown_all().await.is_empty());
    let record = serde_json::json!({
        "commit": std::env::var(COMMIT).unwrap(),
        "runner": artifact,
        "runnerDigest": crate::tools::artifacts::expected_digest_hex(descriptor.digest),
        "runnerVersion": resolved.reported_version(),
        "peDigest": format!("{:x}", Sha256::digest(&pe)),
        "testDllOverrides": "mscoree,mshtml=",
        "interruption": INTERRUPTION,
        "stages": stages,
        "cleanup": "PASS",
    });
    std::fs::write(
        required(EVIDENCE),
        serde_json::to_vec_pretty(&record).unwrap(),
    )
    .unwrap();
}
