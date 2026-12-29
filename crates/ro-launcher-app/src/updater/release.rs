//! The signed release channel: reads `latest.json`, downloads the AppImage and only hands over
//! bytes signed by our key for exactly the version that was announced.
//!
//! `latest.json` itself is not signed. Everything it says is a claim until the minisign signature,
//! whose trusted comment names the version, confirms it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use base64::{engine::general_purpose::STANDARD, Engine};
use minisign_verify::{PublicKey, Signature};
use reqwest::header::ACCEPT;
use semver::Version;
use serde::Deserialize;

use super::{activate_appimage, BackendError, CheckOutcome, UpdateBackend, UpdateCandidate};
use crate::host::AppHost;
use crate::models::update::{truncate_release_notes, ReleaseSummary};

const ENDPOINT: &str =
    "https://github.com/Nandem1/nndsk-ro-launcher/releases/latest/download/latest.json";
/// Public half of the release key, in the base64 envelope the signer uses.
const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDJFODc3OTI5NTEzN0NBMzQKUldRMHlqZFJLWG1ITGdzcGpoNXhLM2FsbU1WcWgrTllVRHJZMEJzS2dJcDBJL2U1ZUQ0aDJudTMK";
const MANIFEST_LIMIT: usize = 1024 * 1024;
const APPIMAGE_LIMIT: usize = 512 * 1024 * 1024;
const STALLED: Duration = Duration::from_secs(30);

#[derive(Deserialize)]
struct Manifest {
    version: String,
    notes: Option<String>,
    pub_date: Option<String>,
    platforms: HashMap<String, Artifact>,
}

#[derive(Clone, Deserialize)]
struct Artifact {
    url: String,
    signature: String,
}

#[derive(Clone)]
struct Pending {
    release: ReleaseSummary,
    artifact: Artifact,
}

type Slot = Arc<Mutex<Option<Pending>>>;

/// Where releases come from and whose signature counts.
#[derive(Clone)]
struct Channel {
    endpoint: String,
    public_key: String,
    current: String,
    client: reqwest::Client,
}

pub struct ReleaseChannel {
    channel: Channel,
    host: AppHost,
    slot: Slot,
}

impl ReleaseChannel {
    pub fn new(host: AppHost, current: impl Into<String>) -> Result<Self, String> {
        let client = client().build().map_err(|error| error.to_string())?;
        Ok(Self::with(
            host,
            Channel {
                endpoint: ENDPOINT.into(),
                public_key: PUBLIC_KEY.into(),
                current: current.into(),
                client,
            },
        ))
    }

    fn with(host: AppHost, channel: Channel) -> Self {
        Self {
            channel,
            host,
            slot: Slot::default(),
        }
    }
}

fn client() -> reqwest::ClientBuilder {
    // `https_only` also covers redirects, which GitHub uses for every asset.
    reqwest::Client::builder()
        .https_only(true)
        .connect_timeout(STALLED)
        .read_timeout(STALLED)
        .user_agent("ro-launcher-updater")
}

fn put(slot: &Slot, pending: Option<Pending>) {
    *slot.lock().unwrap_or_else(PoisonError::into_inner) = pending;
}

#[async_trait]
impl UpdateBackend for ReleaseChannel {
    async fn check(&self) -> Result<CheckOutcome, BackendError> {
        let pending = self.channel.newer_release().await?;
        let release = pending.as_ref().map(|pending| pending.release.clone());
        put(&self.slot, pending);
        Ok(match release {
            Some(release) => CheckOutcome::Available { release },
            None => CheckOutcome::Current,
        })
    }

    fn take_pending(&self) -> Result<Box<dyn UpdateCandidate>, BackendError> {
        let pending = self
            .slot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .ok_or_else(|| BackendError::Other("No hay un artefacto pendiente".into()))?;
        Ok(Box::new(Candidate {
            pending,
            channel: self.channel.clone(),
            host: self.host.clone(),
            slot: self.slot.clone(),
        }))
    }

    fn clear_pending(&self) {
        put(&self.slot, None);
    }
}

impl Channel {
    async fn newer_release(&self) -> Result<Option<Pending>, BackendError> {
        let bytes = self
            .fetch(
                &self.endpoint,
                "application/json",
                MANIFEST_LIMIT,
                &mut |_, _| {},
            )
            .await?;
        let mut manifest: Manifest = serde_json::from_slice(&bytes)
            .map_err(|error| unreachable(format!("latest.json no es válido: {error}")))?;
        if version(&manifest.version)? <= version(&self.current)? {
            return Ok(None);
        }
        let platform = format!("linux-{}", std::env::consts::ARCH);
        let artifact = [format!("{platform}-appimage"), platform]
            .iter()
            .find_map(|key| manifest.platforms.remove(key))
            .ok_or_else(|| unreachable("La versión nueva no tiene AppImage para este equipo"))?;
        Ok(Some(Pending {
            release: ReleaseSummary {
                version: manifest.version,
                published_at: manifest.pub_date,
                notes: truncate_release_notes(manifest.notes.as_deref()),
            },
            artifact,
        }))
    }

    async fn fetch(
        &self,
        url: &str,
        accept: &'static str,
        limit: usize,
        on_chunk: &mut (dyn FnMut(u64, Option<u64>) + Send),
    ) -> Result<Vec<u8>, BackendError> {
        let mut response = self
            .client
            .get(url)
            .header(ACCEPT, accept)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(unreachable)?;
        let total = response.content_length();
        let too_big = || unreachable("La descarga supera el tamaño permitido");
        if total.is_some_and(|total| total > limit as u64) {
            return Err(too_big());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(unreachable)? {
            if bytes.len() + chunk.len() > limit {
                return Err(too_big());
            }
            bytes.extend_from_slice(&chunk);
            on_chunk(bytes.len() as u64, total);
        }
        Ok(bytes)
    }
}

struct Candidate {
    pending: Pending,
    channel: Channel,
    host: AppHost,
    slot: Slot,
}

#[async_trait]
impl UpdateCandidate for Candidate {
    fn release(&self) -> ReleaseSummary {
        self.pending.release.clone()
    }

    fn return_to_slot(self: Box<Self>) -> Result<(), BackendError> {
        let mut slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        if slot.is_some() {
            return Err(BackendError::Other(
                "Ya hay otro artefacto pendiente".into(),
            ));
        }
        *slot = Some(self.pending.clone());
        Ok(())
    }

    async fn download(
        &self,
        on_chunk: &mut (dyn FnMut(u64, Option<u64>) + Send),
    ) -> Result<Vec<u8>, BackendError> {
        let Artifact { url, signature } = &self.pending.artifact;
        // The asset API answers with a description unless asked for the bytes.
        let bytes = self
            .channel
            .fetch(url, "application/octet-stream", APPIMAGE_LIMIT, on_chunk)
            .await?;
        authenticate(
            &bytes,
            signature,
            &self.channel.public_key,
            &self.pending.release.version,
        )?;
        Ok(bytes)
    }

    fn install(self: Box<Self>, bytes: &[u8]) -> Result<(), BackendError> {
        // The destination comes from this process, never from the manifest.
        let target = self.host.packaged_appimage().map_err(|_| {
            BackendError::Install(
                "El launcher instalado cambió mientras estaba abierto. Vuelve a abrirlo".into(),
            )
        })?;
        activate_appimage(&target, bytes)
    }
}

/// Our key signed exactly these bytes, as exactly this version.
fn authenticate(
    bytes: &[u8],
    signature: &str,
    public_key: &str,
    announced: &str,
) -> Result<(), BackendError> {
    let public_key = PublicKey::decode(&unwrap_base64(public_key)?).map_err(unauthentic)?;
    let signature = Signature::decode(&unwrap_base64(signature)?).map_err(unauthentic)?;
    public_key
        .verify(bytes, &signature, false)
        .map_err(unauthentic)?;
    // Only now: `verify` is also what authenticates the trusted comment.
    let signed = signature
        .trusted_comment()
        .split('\t')
        .find_map(|field| field.strip_prefix("version:"))
        .ok_or_else(|| unauthentic("La firma no indica para qué versión es"))?;
    if version(signed)? != version(announced)? {
        return Err(unauthentic(format!(
            "La firma es de la versión {signed}, no de la {announced} anunciada"
        )));
    }
    Ok(())
}

fn unwrap_base64(text: &str) -> Result<String, BackendError> {
    let bytes = STANDARD.decode(text.trim()).map_err(unauthentic)?;
    String::from_utf8(bytes).map_err(unauthentic)
}

fn version(text: &str) -> Result<Version, BackendError> {
    Version::parse(text.trim_start_matches('v'))
        .map_err(|error| unauthentic(format!("Versión no válida {text:?}: {error}")))
}

fn unauthentic(error: impl ToString) -> BackendError {
    BackendError::Unauthentic(error.to_string())
}

fn unreachable(error: impl ToString) -> BackendError {
    BackendError::Unreachable(error.to_string())
}

#[cfg(test)]
#[path = "release_tests.rs"]
mod tests;
