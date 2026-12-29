//! N-1 to N update through the production code: the real plugin check, download and signature
//! verification, then the host-owned activation of an "installed" AppImage.
//!
//! Only the endpoint and public key differ from `tauri.conf.json`. The loopback HTTPS root is
//! trusted through `SSL_CERT_FILE`, which only the child process of this test receives, and the
//! signing keys live in memory for one run. No dangerous updater option is involved.
//!
//! Not covered here: a real AppImage runtime, the relaunch into N, and the GitHub channel.

use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::{engine::general_purpose::STANDARD, Engine};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_rustls::rustls;

use super::OfficialUpdaterBackend;
use ro_launcher_app::models::update::{UpdateFailureClass, UpdatePhase};
use ro_launcher_app::{api, Application};

const CHILD: &str = "RO_LAUNCHER_TEST_UPDATER_CHILD";
const TEST: &str = "updater::qualification_tests::signed_update_replaces_the_installed_appimage";
const INSTALLED: &str = "0.3.3";
const NEXT: &str = "0.4.0";

/// Header of the ELF64 little-endian type-2 AppImages the project ships, plus filler.
fn appimage(fill: u8) -> Vec<u8> {
    let mut bytes = vec![fill; 300 * 1024];
    bytes[..64].fill(0);
    bytes[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    bytes[8..11].copy_from_slice(b"AI\x02");
    bytes[16] = 3;
    bytes[18] = if cfg!(target_arch = "aarch64") {
        183
    } else {
        62
    };
    bytes[20] = 1;
    bytes[52] = 64;
    bytes
}

struct Signer(minisign::KeyPair);

impl Signer {
    fn new() -> Self {
        Self(minisign::KeyPair::generate_unencrypted_keypair().unwrap())
    }

    fn pubkey(&self) -> String {
        STANDARD.encode(self.0.pk.to_box().unwrap().to_string())
    }

    /// Same trusted comment layout as `tauri signer`: tab separated `key:value` fields.
    fn sign(&self, bytes: &[u8], version: Option<&str>) -> String {
        let mut comment = "timestamp:1790000000\tfile:RO Launcher.AppImage".to_string();
        if let Some(version) = version {
            comment.push_str(&format!("\tversion:{version}"));
        }
        let signature = minisign::sign(
            Some(&self.0.pk),
            &self.0.sk,
            Cursor::new(bytes),
            Some(&comment),
            Some("signature from tauri secret key"),
        )
        .unwrap();
        STANDARD.encode(signature.to_string())
    }
}

type Routes = HashMap<String, Vec<u8>>;

/// Minimal HTTP/1.1 over TLS on loopback, one response per connection.
struct Server {
    origin: String,
    routes: Arc<std::sync::Mutex<Routes>>,
}

impl Server {
    async fn start(root_file: &Path) -> Self {
        let certified = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
        fs::write(root_file, certified.cert.pem()).unwrap();
        let key =
            rustls::pki_types::PrivateKeyDer::Pkcs8(certified.signing_key.serialize_der().into());
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![certified.cert.der().clone()], key)
            .unwrap();
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let origin = format!(
            "https://localhost:{}",
            listener.local_addr().unwrap().port()
        );
        let routes = Arc::new(std::sync::Mutex::new(Routes::new()));
        let served = routes.clone();
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let (acceptor, routes) = (acceptor.clone(), served.clone());
                tokio::spawn(async move {
                    // A client that rejects the certificate ends the handshake with an error.
                    let Ok(mut stream) = acceptor.accept(socket).await else {
                        return;
                    };
                    let mut request = Vec::new();
                    let mut chunk = [0_u8; 1024];
                    while !request.windows(4).any(|window| window == b"\r\n\r\n") {
                        match stream.read(&mut chunk).await {
                            Ok(read) if read > 0 => request.extend_from_slice(&chunk[..read]),
                            _ => return,
                        }
                    }
                    let request = String::from_utf8_lossy(&request).into_owned();
                    let path = request.split(' ').nth(1).unwrap_or_default();
                    let body = routes.lock().unwrap().get(path).cloned();
                    let status = if body.is_some() {
                        "200 OK"
                    } else {
                        "404 Not Found"
                    };
                    let body = body.unwrap_or_default();
                    let head = format!(
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(head.as_bytes()).await;
                    let _ = stream.write_all(&body).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        Self { origin, routes }
    }

    fn publish(&self, announced: &str, signature: &str, artifact: &[u8]) {
        let entry = serde_json::json!({
            "signature": signature,
            "url": format!("{}/RO-Launcher.AppImage", self.origin),
        });
        let manifest = serde_json::json!({
            "version": announced,
            "notes": "",
            "pub_date": "2026-12-28T00:00:00Z",
            "platforms": { format!("linux-{}", std::env::consts::ARCH): entry },
        });
        let mut routes = self.routes.lock().unwrap();
        routes.insert("/latest.json".into(), manifest.to_string().into_bytes());
        routes.insert("/RO-Launcher.AppImage".into(), artifact.to_vec());
    }
}

/// The production updater configuration with only the endpoint and public key replaced.
fn host(server: &Server, pubkey: String) -> tauri::App<tauri::test::MockRuntime> {
    let production: serde_json::Value =
        serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
    let mut updater = production["plugins"]["updater"].clone();
    assert_eq!(updater["requireSignedVersion"], true);
    assert!(
        updater
            .as_object()
            .unwrap()
            .keys()
            .all(|key| !key.starts_with("dangerous")),
        "the qualification must not run with relaxed transport"
    );
    updater["endpoints"] = serde_json::json!([format!("{}/latest.json", server.origin)]);
    updater["pubkey"] = pubkey.into();
    let mut context = tauri::test::mock_context(tauri::test::noop_assets());
    context.package_info_mut().version = INSTALLED.parse().unwrap();
    context
        .config_mut()
        .plugins
        .0
        .insert("updater".into(), updater);
    tauri::test::mock_builder()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .build(context)
        .unwrap()
}

/// One full check + install from the same state a user starts in.
async fn update(server: &Server, pubkey: String) -> UpdatePhase {
    let app = host(server, pubkey);
    let backend = Arc::new(OfficialUpdaterBackend::new(app.handle().clone()));
    let state = Application::new(INSTALLED);
    let events = || crate::host::host(app.handle().clone());
    let checked = api::check_for_update(events(), &state, backend.clone())
        .await
        .phase;
    if !matches!(checked, UpdatePhase::Available { .. }) {
        return checked;
    }
    api::install_checked_update(events(), &state, backend)
        .await
        .phase
}

fn failure(phase: UpdatePhase) -> UpdateFailureClass {
    match phase {
        UpdatePhase::Failed { class, .. } => class,
        other => panic!("expected a failure, got {other:?}"),
    }
}

async fn qualify(root: &Path) {
    // Only ever write inside the empty fixture this run's parent created.
    let install_dir = root.join("installed");
    let target = install_dir.join("RO Launcher.AppImage");
    let root_file = root.join("root.pem");
    let inherited = |key: &str| PathBuf::from(std::env::var_os(key).unwrap());
    assert!(root.starts_with(std::env::temp_dir()));
    assert_eq!(inherited("APPIMAGE"), target);
    assert_eq!(inherited("SSL_CERT_FILE"), root_file);
    assert_eq!(fs::read_dir(&install_dir).unwrap().count(), 0);
    assert!(!root_file.exists());
    let old = appimage(0x31);
    let next = appimage(0x72);
    let signer = Signer::new();
    let server = Server::start(&root_file).await;
    fs::write(&target, &old).unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
    let untouched = || {
        assert_eq!(fs::read(&target).unwrap(), old);
        assert_eq!(fs::read_dir(&install_dir).unwrap().count(), 1);
    };

    // Bytes that do not match the signature.
    let signature = signer.sign(&next, Some(NEXT));
    let mut tampered = next.clone();
    *tampered.last_mut().unwrap() ^= 1;
    server.publish(NEXT, &signature, &tampered);
    let phase = update(&server, signer.pubkey()).await;
    assert_eq!(failure(phase), UpdateFailureClass::Unauthentic);
    untouched();

    // A valid signature from a key that is not the configured one.
    server.publish(NEXT, &Signer::new().sign(&next, Some(NEXT)), &next);
    let phase = update(&server, signer.pubkey()).await;
    assert_eq!(failure(phase), UpdateFailureClass::Unauthentic);
    untouched();

    // A genuine older release replayed under a newer announced version, and a signature that
    // binds no version at all.
    let older = appimage(0x20);
    for bound in [Some("0.2.0"), None] {
        server.publish(NEXT, &signer.sign(&older, bound), &older);
        let phase = update(&server, signer.pubkey()).await;
        assert_eq!(failure(phase), UpdateFailureClass::Unauthentic, "{bound:?}");
        untouched();
    }

    // The installed version, or an older one, is not an update.
    for version in [INSTALLED, "0.2.0"] {
        server.publish(version, &signer.sign(&older, Some(version)), &older);
        let phase = update(&server, signer.pubkey()).await;
        assert_eq!(phase, UpdatePhase::Current, "{version}");
        untouched();
    }

    // An authentic update that the user's directory does not allow to install.
    server.publish(NEXT, &signature, &next);
    fs::set_permissions(&install_dir, fs::Permissions::from_mode(0o555)).unwrap();
    let phase = update(&server, signer.pubkey()).await;
    fs::set_permissions(&install_dir, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(failure(phase), UpdateFailureClass::Install);
    untouched();

    // The same release, now installable: exact bytes, same mode, nothing left behind.
    let phase = update(&server, signer.pubkey()).await;
    assert_eq!(
        phase,
        UpdatePhase::ReadyToRestart {
            installed_version: NEXT.into()
        }
    );
    assert_eq!(fs::read(&target).unwrap(), next);
    let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o755);
    assert_eq!(fs::read_dir(&install_dir).unwrap().count(), 1);

    // Trust comes from the root store: the same server is rejected once its root is replaced.
    let _other_root = Server::start(&root_file).await;
    let phase = update(&server, signer.pubkey()).await;
    assert_eq!(failure(phase), UpdateFailureClass::Unreachable);
    assert_eq!(fs::read(&target).unwrap(), next);

    fs::write(root.join("completed"), "").unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn signed_update_replaces_the_installed_appimage() {
    if let Some(root) = std::env::var_os(CHILD) {
        return qualify(Path::new(&root)).await;
    }
    // SAFETY: geteuid has no arguments or preconditions.
    assert_ne!(
        unsafe { libc::geteuid() },
        0,
        "root ignores directory modes, so the read-only case would prove nothing"
    );
    let root = std::env::temp_dir().join(format!("ro-updater-l1-{}", uuid::Uuid::new_v4()));
    let install_dir = root.join("installed");
    fs::create_dir_all(&install_dir).unwrap();
    let output = tokio::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", TEST, "--nocapture"])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", &root)
        .env(CHILD, &root)
        .env("APPIMAGE", install_dir.join("RO Launcher.AppImage"))
        .env("SSL_CERT_FILE", root.join("root.pem"))
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(std::time::Duration::from_secs(60), output)
        .await
        .expect("the qualification child did not finish")
        .unwrap();
    assert!(
        output.status.success() && root.join("completed").exists(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    fs::remove_dir_all(root).unwrap();
}
