//! N-1 to N update through the production code: check, download and signature verification over
//! loopback HTTPS, then the activation of an "installed" AppImage. Only the endpoint, the public
//! key and the trusted root differ from production.
//!
//! Not covered here: a real AppImage runtime, the relaunch into N, and the GitHub channel.

use std::fs;
use std::io::Cursor;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_rustls::rustls;

use super::*;
use crate::api;
use crate::application::Application;
use crate::host::{AppEvent, HostAdapter};
use crate::models::update::{UpdateFailureClass, UpdatePhase, UpdateUnavailableReason};

const INSTALLED: &str = "0.3.3";
const NEXT: &str = "0.4.0";

/// Header of the ELF64 little-endian type-2 AppImages the project ships, plus filler.
fn appimage(fill: u8) -> Vec<u8> {
    let mut bytes = vec![fill; 300 * 1024];
    bytes[..64].fill(0);
    bytes[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    bytes[8..11].copy_from_slice(b"AI\x02");
    bytes[16] = 3;
    bytes[18..20].copy_from_slice(&crate::updater::activate::MACHINE);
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
    root: reqwest::Certificate,
    routes: Arc<std::sync::Mutex<Routes>>,
}

impl Server {
    async fn start() -> Self {
        let certified = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
        let root = reqwest::Certificate::from_pem(certified.cert.pem().as_bytes()).unwrap();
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
        Self {
            origin,
            root,
            routes,
        }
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

struct Window(PathBuf);

impl HostAdapter for Window {
    fn emit(&self, _: AppEvent) {}

    fn resource_dirs(&self) -> Vec<PathBuf> {
        Vec::new()
    }

    fn packaged_appimage(&self) -> Result<PathBuf, UpdateUnavailableReason> {
        Ok(self.0.clone())
    }
}

/// An installed AppImage in its own directory.
struct Installation {
    directory: PathBuf,
    target: PathBuf,
    old: Vec<u8>,
}

impl Installation {
    fn new() -> Self {
        let directory = std::env::temp_dir().join(format!("ro-updater-{}", uuid::Uuid::new_v4()));
        let target = directory.join("RO Launcher.AppImage");
        let old = appimage(0x31);
        fs::create_dir_all(&directory).unwrap();
        fs::write(&target, &old).unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
        Self {
            directory,
            target,
            old,
        }
    }

    /// One full check + install from the same state a user starts in.
    async fn update(
        &self,
        server: &Server,
        root: &reqwest::Certificate,
        public_key: String,
    ) -> UpdatePhase {
        let host = AppHost::new(
            Window(self.target.clone()),
            tokio::runtime::Handle::current(),
        );
        let backend = Arc::new(ReleaseChannel::with(
            host.clone(),
            Channel {
                endpoint: format!("{}/latest.json", server.origin),
                public_key,
                current: INSTALLED.into(),
                client: client()
                    .add_root_certificate(root.clone())
                    .no_proxy()
                    .build()
                    .unwrap(),
            },
        ));
        let state = Application::new(INSTALLED);
        let checked = api::check_for_update(host.clone(), &state, backend.clone())
            .await
            .phase;
        if !matches!(checked, UpdatePhase::Available { .. }) {
            return checked;
        }
        api::install_checked_update(host, &state, backend)
            .await
            .phase
    }

    fn assert_untouched(&self) {
        assert_eq!(fs::read(&self.target).unwrap(), self.old);
        assert_eq!(fs::read_dir(&self.directory).unwrap().count(), 1);
    }
}

impl Drop for Installation {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.directory, fs::Permissions::from_mode(0o755));
        let _ = fs::remove_dir_all(&self.directory);
    }
}

fn failure(phase: UpdatePhase) -> UpdateFailureClass {
    match phase {
        UpdatePhase::Failed { class, .. } => class,
        other => panic!("expected a failure, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_unauthentic_is_installed() {
    let (installation, server, signer) =
        (Installation::new(), Server::start().await, Signer::new());
    let next = appimage(0x72);
    let older = appimage(0x20);
    let mut tampered = next.clone();
    *tampered.last_mut().unwrap() ^= 1;
    let cases = [
        ("altered bytes", signer.sign(&next, Some(NEXT)), &tampered),
        ("another key", Signer::new().sign(&next, Some(NEXT)), &next),
        (
            "older release replayed",
            signer.sign(&older, Some("0.2.0")),
            &older,
        ),
        (
            "no version in the signature",
            signer.sign(&next, None),
            &next,
        ),
        ("no signature", String::new(), &next),
    ];
    for (name, signature, artifact) in cases {
        server.publish(NEXT, &signature, artifact);
        let phase = installation
            .update(&server, &server.root, signer.pubkey())
            .await;
        assert_eq!(failure(phase), UpdateFailureClass::Unauthentic, "{name}");
        installation.assert_untouched();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_newer_version_is_an_update() {
    let (installation, server, signer) =
        (Installation::new(), Server::start().await, Signer::new());
    let artifact = appimage(0x20);
    for version in [INSTALLED, "0.2.0"] {
        server.publish(version, &signer.sign(&artifact, Some(version)), &artifact);
        let phase = installation
            .update(&server, &server.root, signer.pubkey())
            .await;
        assert_eq!(phase, UpdatePhase::Current, "{version}");
        installation.assert_untouched();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_nobody_vouches_for_is_unreachable() {
    let (installation, server, signer) =
        (Installation::new(), Server::start().await, Signer::new());
    let next = appimage(0x72);
    server.publish(NEXT, &signer.sign(&next, Some(NEXT)), &next);
    let other = Server::start().await;
    let phase = installation
        .update(&server, &other.root, signer.pubkey())
        .await;
    assert_eq!(failure(phase), UpdateFailureClass::Unreachable);
    installation.assert_untouched();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_signed_update_replaces_the_installed_appimage() {
    // SAFETY: geteuid has no arguments or preconditions.
    assert_ne!(
        unsafe { libc::geteuid() },
        0,
        "root ignores directory modes, so the read-only case would prove nothing"
    );
    let (installation, server, signer) =
        (Installation::new(), Server::start().await, Signer::new());
    let next = appimage(0x72);
    server.publish(NEXT, &signer.sign(&next, Some(NEXT)), &next);

    // The user's directory does not allow it.
    let mode = |mode| {
        fs::set_permissions(&installation.directory, fs::Permissions::from_mode(mode)).unwrap()
    };
    mode(0o555);
    let phase = installation
        .update(&server, &server.root, signer.pubkey())
        .await;
    mode(0o755);
    assert_eq!(failure(phase), UpdateFailureClass::Install);
    installation.assert_untouched();

    let phase = installation
        .update(&server, &server.root, signer.pubkey())
        .await;
    let ready = UpdatePhase::ReadyToRestart {
        installed_version: NEXT.into(),
    };
    assert_eq!(phase, ready);
    assert_eq!(fs::read(&installation.target).unwrap(), next);
    let mode = fs::metadata(&installation.target)
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o755);
    assert_eq!(fs::read_dir(&installation.directory).unwrap().count(), 1);
}

#[test]
fn the_embedded_key_is_usable() {
    PublicKey::decode(&unwrap_base64(PUBLIC_KEY).unwrap()).unwrap();
}
