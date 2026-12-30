use ro_session_protocol::{
    EnvironmentChange, ProcessSpec, SessionEvent, SessionRequest, MAX_MESSAGE_BYTES,
    PROTOCOL_VERSION,
};
use serde_json;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, ChildStdout};
use tokio::sync::{oneshot, Mutex, Notify};

use super::SessionError;
use crate::tools::runners::RunnerInvocation;
use ro_tools_linux::ProcessIdentity;

pub fn invocation_to_spec(
    invocation: &RunnerInvocation,
    owned_prefix: &Path,
) -> Result<ProcessSpec, SessionError> {
    let program = utf8_path(&invocation.program, "program")?;
    if !Path::new(&program).is_absolute() {
        return Err(SessionError::validation("program must be an absolute path"));
    }
    let cwd = utf8_path(&invocation.cwd, "cwd")?;
    if !Path::new(&cwd).is_absolute() {
        return Err(SessionError::validation("cwd must be an absolute path"));
    }

    let mut env_map: HashMap<String, Option<String>> = HashMap::new();
    for (key, value) in &invocation.env {
        let key = utf8_os(key, "env key")?;
        if env_map.contains_key(&key) {
            return Err(SessionError::validation("duplicate env keys in invocation"));
        }
        let val = match value {
            Some(v) => Some(utf8_os(v, "env value")?),
            None => None,
        };
        env_map.insert(key, val);
    }

    let prefix_str = owned_prefix.to_string_lossy().to_string();
    match env_map.get("WINEPREFIX") {
        None => {
            env_map.insert("WINEPREFIX".into(), Some(prefix_str));
        }
        Some(Some(existing)) => {
            let canon = canonicalize_prefix_path(Path::new(existing))
                .ok_or_else(|| SessionError::validation("WINEPREFIX could not be canonicalized"))?;
            if canon != owned_prefix {
                return Err(SessionError::validation(
                    "WINEPREFIX does not match owned prefix",
                ));
            }
        }
        Some(None) => {
            return Err(SessionError::validation(
                "WINEPREFIX must be set, not unset",
            ));
        }
    }

    if let Some(Some(steam)) = env_map.get("STEAM_COMPAT_DATA_PATH") {
        let canon = canonicalize_prefix_path(Path::new(steam)).ok_or_else(|| {
            SessionError::validation("STEAM_COMPAT_DATA_PATH could not be canonicalized")
        })?;
        if canon != owned_prefix {
            return Err(SessionError::validation(
                "STEAM_COMPAT_DATA_PATH does not match owned prefix",
            ));
        }
    }

    let env: Vec<EnvironmentChange> = env_map
        .into_iter()
        .map(|(key, value)| EnvironmentChange { key, value })
        .collect();

    let args: Vec<String> = invocation
        .args
        .iter()
        .map(|a| utf8_os(a, "arg"))
        .collect::<Result<Vec<_>, SessionError>>()?;

    Ok(ProcessSpec {
        program,
        args,
        cwd,
        env,
    })
}

pub fn canonicalize_prefix_path(path: &Path) -> Option<PathBuf> {
    ro_session_protocol::canonicalize_prefix_path(path)
}

fn utf8_path(path: &Path, field: &str) -> Result<String, SessionError> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| SessionError::validation(format!("{field} is not valid UTF-8")))
}

fn utf8_os(value: &OsStr, field: &str) -> Result<String, SessionError> {
    value
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| SessionError::validation(format!("{field} is not valid UTF-8")))
}

#[derive(Debug, Clone)]
pub struct ReadyInfo {
    pub protocol_version: u16,
    pub supervisor_pid: u32,
    pub prefix: String,
    pub subreaper: bool,
}

#[allow(clippy::type_complexity)]
pub struct SessionProtocol {
    stdin: Arc<Mutex<ChildStdin>>,
    launch_waiters:
        Arc<StdMutex<HashMap<String, oneshot::Sender<Result<ProcessIdentity, SessionError>>>>>,
    exit_waiters:
        Arc<StdMutex<HashMap<String, oneshot::Sender<Result<ControllerExit, SessionError>>>>>,
    completed_exits: Arc<StdMutex<HashMap<String, ControllerExit>>>,
    on_controller_exited: Arc<StdMutex<Option<Arc<dyn Fn(&str) + Send + Sync>>>>,
    on_launch_accepted: Arc<StdMutex<Option<Arc<dyn Fn() + Send + Sync>>>>,
    on_lost: Arc<StdMutex<Option<Arc<dyn Fn() + Send + Sync>>>>,
    shutdown_waiters: Arc<StdMutex<HashMap<String, oneshot::Sender<Result<(), SessionError>>>>>,
    ready_waiter: Arc<StdMutex<Option<oneshot::Sender<Result<ReadyInfo, SessionError>>>>>,
    stopped_flag: Arc<AtomicBool>,
    stopped_notify: Arc<Notify>,
    fatal: Arc<StdMutex<Option<SessionError>>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControllerExit {
    pub exit_code: Option<i32>,
    pub signal: Option<i32>,
}

impl SessionProtocol {
    pub fn spawn_reader(stdout: ChildStdout, protocol: Arc<SessionProtocol>) {
        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout);
            loop {
                match read_bounded_line(&mut reader).await {
                    Ok(Some(line)) => {
                        if line.is_empty() {
                            continue;
                        }
                        let event: SessionEvent = match serde_json::from_str(&line) {
                            Ok(event) => event,
                            Err(e) => {
                                protocol.set_fatal(SessionError::protocol(format!(
                                    "invalid event JSON: {e}"
                                )));
                                break;
                            }
                        };
                        protocol.dispatch(event);
                    }
                    Ok(None) => break,
                    Err(e) => {
                        protocol.set_fatal(e);
                        break;
                    }
                }
            }
            if !protocol.stopped_flag.load(Ordering::SeqCst) {
                protocol.set_fatal(SessionError::protocol("supervisor stdout closed"));
            } else {
                protocol.fail_pending_waiters(SessionError::protocol("supervisor stdout closed"));
                protocol.mark_stopped();
            }
        });
    }

    fn mark_stopped(&self) {
        self.stopped_flag.store(true, Ordering::SeqCst);
        self.stopped_notify.notify_waiters();
    }

    #[cfg(test)]
    pub(crate) fn mark_stopped_for_test(self: &Arc<Self>) {
        self.mark_stopped();
    }

    fn fail_pending_waiters(&self, err: SessionError) {
        if let Ok(mut map) = self.launch_waiters.lock() {
            for (_, tx) in map.drain() {
                let _ = tx.send(Err(err.clone()));
            }
        }
        if let Ok(mut map) = self.shutdown_waiters.lock() {
            for (_, tx) in map.drain() {
                let _ = tx.send(Err(err.clone()));
            }
        }
        if let Ok(mut map) = self.exit_waiters.lock() {
            for (_, tx) in map.drain() {
                let _ = tx.send(Err(err.clone()));
            }
        }
        if let Ok(mut slot) = self.ready_waiter.lock() {
            if let Some(tx) = slot.take() {
                let _ = tx.send(Err(err.clone()));
            }
        }
    }

    fn set_fatal(&self, err: SessionError) {
        if let Ok(mut slot) = self.fatal.lock() {
            if slot.is_none() {
                *slot = Some(err.clone());
            }
        }
        self.fail_pending_waiters(err);
        self.mark_stopped();
        let lost = self.on_lost.lock().ok().and_then(|slot| slot.clone());
        if let Some(lost) = lost {
            lost();
        }
    }

    #[cfg(test)]
    pub(crate) fn set_fatal_for_test(self: &Arc<Self>, err: SessionError) {
        self.set_fatal(err);
    }

    fn take_completed_exit(&self, request_id: &str) -> Option<ControllerExit> {
        self.completed_exits
            .lock()
            .ok()
            .and_then(|mut map| map.remove(request_id))
    }

    pub fn try_fatal(&self) -> Option<SessionError> {
        self.fatal.lock().ok().and_then(|slot| slot.clone())
    }

    fn dispatch(&self, event: SessionEvent) {
        match event {
            SessionEvent::LaunchAccepted {
                request_id,
                controller_pid,
                controller_start_time,
            } => {
                // Ownership must be visible before a waiter can drop its operation lease.
                if let Ok(cb) = self.on_launch_accepted.lock() {
                    if let Some(cb) = cb.as_ref() {
                        cb();
                    }
                }
                if let Some(tx) = self
                    .launch_waiters
                    .lock()
                    .ok()
                    .and_then(|mut m| m.remove(&request_id))
                {
                    let _ = tx.send(Ok(ProcessIdentity {
                        pid: controller_pid,
                        start_time: controller_start_time,
                    }));
                }
            }
            SessionEvent::ControllerExited {
                request_id,
                exit_code,
                signal,
                ..
            } => {
                // A completed wait must also mean the request no longer owns the prefix.
                if let Ok(cb) = self.on_controller_exited.lock() {
                    if let Some(cb) = cb.as_ref() {
                        cb(&request_id);
                    }
                }
                let exit = ControllerExit { exit_code, signal };
                if let Ok(mut completed) = self.completed_exits.lock() {
                    completed.insert(request_id.clone(), exit.clone());
                }
                if let Some(tx) = self
                    .exit_waiters
                    .lock()
                    .ok()
                    .and_then(|mut m| m.remove(&request_id))
                {
                    // Keep the result until the receiver consumes it. A timeout/cancellation
                    // may have dropped that receiver just before this dispatch.
                    let _ = tx.send(Ok(exit));
                }
            }
            SessionEvent::ShutdownAccepted { request_id } => {
                if let Some(tx) = self
                    .shutdown_waiters
                    .lock()
                    .ok()
                    .and_then(|mut m| m.remove(&request_id))
                {
                    let _ = tx.send(Ok(()));
                }
            }
            SessionEvent::Error {
                request_id,
                message,
                ..
            } => {
                let err = SessionError::remote(message);
                if let Some(id) = request_id {
                    if let Some(tx) = self
                        .launch_waiters
                        .lock()
                        .ok()
                        .and_then(|mut m| m.remove(&id))
                    {
                        let _ = tx.send(Err(err.clone()));
                    }
                    if let Some(tx) = self
                        .shutdown_waiters
                        .lock()
                        .ok()
                        .and_then(|mut m| m.remove(&id))
                    {
                        let _ = tx.send(Err(err.clone()));
                    }
                    if let Some(tx) = self
                        .exit_waiters
                        .lock()
                        .ok()
                        .and_then(|mut m| m.remove(&id))
                    {
                        let _ = tx.send(Err(err.clone()));
                    }
                } else {
                    if let Some(tx) = self.ready_waiter.lock().ok().and_then(|mut m| m.take()) {
                        let _ = tx.send(Err(err.clone()));
                    }
                    self.set_fatal(err);
                }
            }
            SessionEvent::Stopped => {
                self.mark_stopped();
            }
            SessionEvent::Ready {
                protocol_version,
                supervisor_pid,
                prefix,
                subreaper,
            } => {
                if let Some(tx) = self.ready_waiter.lock().ok().and_then(|mut m| m.take()) {
                    let _ = tx.send(Ok(ReadyInfo {
                        protocol_version,
                        supervisor_pid,
                        prefix,
                        subreaper,
                    }));
                }
            }
            SessionEvent::Idle => {}
        }
    }

    pub fn new(stdin: ChildStdin) -> Arc<Self> {
        Arc::new(Self {
            stdin: Arc::new(Mutex::new(stdin)),
            launch_waiters: Arc::new(StdMutex::new(HashMap::new())),
            exit_waiters: Arc::new(StdMutex::new(HashMap::new())),
            shutdown_waiters: Arc::new(StdMutex::new(HashMap::new())),
            ready_waiter: Arc::new(StdMutex::new(None)),
            completed_exits: Arc::new(StdMutex::new(HashMap::new())),
            on_controller_exited: Arc::new(StdMutex::new(None)),
            on_launch_accepted: Arc::new(StdMutex::new(None)),
            on_lost: Arc::new(StdMutex::new(None)),
            stopped_flag: Arc::new(AtomicBool::new(false)),
            stopped_notify: Arc::new(Notify::new()),
            fatal: Arc::new(StdMutex::new(None)),
        })
    }

    pub fn set_controller_exited_hook(self: &Arc<Self>, hook: Arc<dyn Fn(&str) + Send + Sync>) {
        if let Ok(mut slot) = self.on_controller_exited.lock() {
            *slot = Some(hook);
        }
    }

    pub fn set_launch_accepted_hook(self: &Arc<Self>, hook: Arc<dyn Fn() + Send + Sync>) {
        if let Ok(mut slot) = self.on_launch_accepted.lock() {
            *slot = Some(hook);
        }
    }

    /// Runs once nothing more will be heard from the supervisor, now if that already happened.
    pub fn set_lost_hook(self: &Arc<Self>, hook: Arc<dyn Fn() + Send + Sync>) {
        if let Ok(mut slot) = self.on_lost.lock() {
            *slot = Some(hook.clone());
        }
        if self.try_fatal().is_some() {
            hook();
        }
    }

    pub async fn send_request(
        self: &Arc<Self>,
        request: &SessionRequest,
    ) -> Result<(), SessionError> {
        let mut line = serde_json::to_vec(request)
            .map_err(|e| SessionError::internal(format!("serialize request: {e}")))?;
        if line.len() > MAX_MESSAGE_BYTES {
            return Err(SessionError::validation(
                "request exceeds MAX_MESSAGE_BYTES",
            ));
        }
        line.push(b'\n');
        let protocol = Arc::clone(self);
        // Cancellation cannot leave half a JSON frame in the pipe for the next writer.
        tokio::spawn(async move {
            let result = tokio::time::timeout(std::time::Duration::from_secs(10), async {
                let mut stdin = protocol.stdin.lock().await;
                if let Some(error) = protocol.try_fatal() {
                    return Err(error);
                }
                stdin
                    .write_all(&line)
                    .await
                    .map_err(|e| SessionError::protocol(format!("write stdin: {e}")))?;
                stdin
                    .flush()
                    .await
                    .map_err(|e| SessionError::protocol(format!("flush stdin: {e}")))
            })
            .await
            .unwrap_or_else(|_| Err(SessionError::protocol("request write timed out")));
            if let Err(error) = &result {
                protocol.set_fatal(error.clone());
            }
            result
        })
        .await
        .map_err(|error| SessionError::internal(format!("request writer task failed: {error}")))?
    }

    pub async fn handshake(self: &Arc<Self>) -> Result<ReadyInfo, SessionError> {
        let (tx, rx) = oneshot::channel();
        *self.ready_waiter.lock().unwrap() = Some(tx);
        if let Err(e) = self
            .send_request(&SessionRequest::Hello {
                protocol_version: PROTOCOL_VERSION,
            })
            .await
        {
            *self.ready_waiter.lock().unwrap() = None;
            return Err(e);
        }
        match rx.await {
            Ok(Ok(info)) => Ok(info),
            Ok(Err(e)) => Err(e),
            Err(_) => Err(SessionError::handshake("ready waiter dropped")),
        }
    }

    pub async fn launch(
        self: &Arc<Self>,
        request_id: String,
        spec: ProcessSpec,
    ) -> Result<ProcessIdentity, SessionError> {
        let rid = request_id.clone();
        let (tx, rx) = oneshot::channel();
        self.launch_waiters.lock().unwrap().insert(rid.clone(), tx);
        if let Err(e) = self
            .send_request(&SessionRequest::Launch { request_id, spec })
            .await
        {
            self.launch_waiters.lock().unwrap().remove(&rid);
            return Err(e);
        }
        match rx.await {
            Ok(result) => result,
            Err(_) => Err(SessionError::internal("launch waiter dropped")),
        }
    }

    pub fn try_controller_exit(&self, request_id: &str) -> Option<ControllerExit> {
        if let Some(exit) = self.take_completed_exit(request_id) {
            return Some(exit);
        }
        if self.try_fatal().is_some() {
            return Some(ControllerExit {
                exit_code: None,
                signal: None,
            });
        }
        None
    }

    fn resolve_controller_exit_wait(
        &self,
        request_id: &str,
    ) -> Result<Option<ControllerExit>, SessionError> {
        if let Some(exit) = self.take_completed_exit(request_id) {
            return Ok(Some(exit));
        }
        if let Some(err) = self.try_fatal() {
            return Err(err);
        }
        Ok(None)
    }

    pub async fn wait_controller_exit(
        &self,
        request_id: String,
    ) -> Result<ControllerExit, SessionError> {
        match self.resolve_controller_exit_wait(&request_id) {
            Ok(Some(exit)) => return Ok(exit),
            Err(err) => return Err(err),
            Ok(None) => {}
        }
        let (tx, rx) = oneshot::channel();
        self.exit_waiters
            .lock()
            .unwrap()
            .insert(request_id.clone(), tx);
        match self.resolve_controller_exit_wait(&request_id) {
            Ok(Some(exit)) => {
                self.exit_waiters.lock().unwrap().remove(&request_id);
                return Ok(exit);
            }
            Err(err) => {
                self.exit_waiters.lock().unwrap().remove(&request_id);
                return Err(err);
            }
            Ok(None) => {}
        }
        match rx.await {
            Ok(result) => {
                if result.is_ok() {
                    self.completed_exits.lock().unwrap().remove(&request_id);
                }
                result
            }
            Err(_) => Err(SessionError::internal("exit waiter dropped")),
        }
    }

    pub async fn shutdown(
        self: &Arc<Self>,
        request_id: String,
        shutdown_spec: ProcessSpec,
        grace_ms: u64,
    ) -> Result<(), SessionError> {
        let rid = request_id.clone();
        let (tx, rx) = oneshot::channel();
        self.shutdown_waiters
            .lock()
            .unwrap()
            .insert(rid.clone(), tx);
        if let Err(e) = self
            .send_request(&SessionRequest::Shutdown {
                request_id,
                shutdown_spec,
                grace_ms,
            })
            .await
        {
            self.shutdown_waiters.lock().unwrap().remove(&rid);
            return Err(e);
        }
        match rx.await {
            Ok(result) => result,
            Err(_) => Err(SessionError::internal("shutdown waiter dropped")),
        }
    }

    pub async fn wait_stopped(&self) -> Result<(), SessionError> {
        loop {
            if self.stopped_flag.load(Ordering::SeqCst) {
                return self.stopped_result();
            }
            let notified = self.stopped_notify.notified();
            if self.stopped_flag.load(Ordering::SeqCst) {
                return self.stopped_result();
            }
            notified.await;
        }
    }

    fn stopped_result(&self) -> Result<(), SessionError> {
        if let Some(err) = self.fatal.lock().unwrap().clone() {
            return Err(err);
        }
        Ok(())
    }
}

async fn read_bounded_line(
    reader: &mut BufReader<ChildStdout>,
) -> Result<Option<String>, SessionError> {
    let mut buf = Vec::new();
    let mut one = [0u8; 1];
    while buf.len() <= MAX_MESSAGE_BYTES {
        let n = reader
            .read(&mut one)
            .await
            .map_err(|e| SessionError::protocol(format!("read stdout: {e}")))?;
        if n == 0 {
            return Ok(if buf.is_empty() {
                None
            } else {
                Some(String::from_utf8_lossy(&buf).into_owned())
            });
        }
        if one[0] == b'\n' {
            return Ok(Some(String::from_utf8_lossy(&buf).into_owned()));
        }
        buf.push(one[0]);
    }
    // This reader fails the session; waiting for a newline would leave every waiter blocked
    // if a broken sidecar stops writing immediately after exceeding the limit.
    Err(SessionError::protocol(
        "event line exceeds MAX_MESSAGE_BYTES",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_session_protocol::SessionRequest;
    #[cfg(unix)]
    use std::os::unix::ffi::OsStringExt;

    #[tokio::test]
    async fn cancelled_exit_receiver_does_not_lose_the_completed_exit() {
        let mut child = tokio::process::Command::new("/bin/cat")
            .stdin(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let protocol = SessionProtocol::new(child.stdin.take().unwrap());
        let (tx, rx) = oneshot::channel();
        protocol
            .exit_waiters
            .lock()
            .unwrap()
            .insert("cancelled".into(), tx);
        drop(rx);
        protocol.dispatch(SessionEvent::ControllerExited {
            request_id: "cancelled".into(),
            controller_pid: 1,
            exit_code: Some(7),
            signal: None,
        });
        let exit = tokio::time::timeout(
            std::time::Duration::from_secs(1),
            protocol.wait_controller_exit("cancelled".into()),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(exit.exit_code, Some(7));
        child.kill().await.unwrap();
    }

    #[tokio::test]
    async fn request_after_fatal_returns_without_registering_an_abandoned_waiter() {
        let mut child = tokio::process::Command::new("/bin/cat")
            .stdin(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let protocol = SessionProtocol::new(child.stdin.take().unwrap());
        protocol.set_fatal(SessionError::protocol("closed"));
        let result = tokio::time::timeout(std::time::Duration::from_secs(1), protocol.handshake())
            .await
            .unwrap();
        assert_eq!(result.unwrap_err().message, "closed");
        assert!(protocol.ready_waiter.lock().unwrap().is_none());
        child.kill().await.unwrap();
    }

    #[tokio::test]
    async fn cancelled_partial_write_completes_before_the_next_frame() {
        use tokio::io::AsyncBufReadExt;
        let mut child = tokio::process::Command::new("/bin/cat")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let identity = ro_tools_linux::capture_process_identity(child.id().unwrap()).unwrap();
        ro_tools_linux::signal_process_identity(&identity, libc::SIGSTOP).unwrap();
        let protocol = SessionProtocol::new(child.stdin.take().unwrap());
        let request = SessionRequest::Launch {
            request_id: "large".into(),
            spec: ProcessSpec {
                program: "/bin/true".into(),
                args: vec!["x".repeat(128 * 1024)],
                cwd: "/tmp".into(),
                env: vec![],
            },
        };
        let writer = tokio::spawn({
            let protocol = Arc::clone(&protocol);
            async move { protocol.send_request(&request).await }
        });
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            while protocol.stdin.try_lock().is_ok() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        writer.abort();
        let _ = writer.await;
        ro_tools_linux::signal_process_identity(&identity, libc::SIGCONT).unwrap();
        let read = tokio::spawn(async move {
            let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
            let first: SessionRequest =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            let second: SessionRequest =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            child.kill().await.unwrap();
            (first, second)
        });
        protocol
            .send_request(&SessionRequest::Hello {
                protocol_version: PROTOCOL_VERSION,
            })
            .await
            .unwrap();
        let (first, second) = tokio::time::timeout(std::time::Duration::from_secs(2), read)
            .await
            .unwrap()
            .unwrap();
        assert!(
            matches!(first, SessionRequest::Launch { request_id, .. } if request_id == "large")
        );
        assert!(matches!(second, SessionRequest::Hello { .. }));
    }

    #[test]
    fn canonical_hello_json() {
        let req = SessionRequest::Hello {
            protocol_version: 1,
        };
        let json = serde_json::to_string(&req).unwrap();
        assert_eq!(json, r#"{"type":"hello","protocolVersion":1}"#);
    }

    #[test]
    fn rejects_non_utf8_invocation_fields() {
        let dir = std::env::temp_dir().join(format!("ro-inv-utf8-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let owned = canonicalize_prefix_path(&dir).unwrap();
        let inv = RunnerInvocation {
            program: PathBuf::from(std::ffi::OsString::from_vec(vec![0xff, 0xfe])),
            args: vec![],
            cwd: owned.clone(),
            env: vec![],
        };
        let err = invocation_to_spec(&inv, &owned).unwrap_err();
        assert!(err.message.contains("UTF-8"));
    }

    #[test]
    fn rejects_wineprefix_mismatch() {
        let dir = std::env::temp_dir().join(format!("ro-inv-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let owned = canonicalize_prefix_path(&dir).unwrap();
        let inv = RunnerInvocation {
            program: PathBuf::from("/usr/bin/true"),
            args: vec![],
            cwd: owned.clone(),
            env: vec![(
                std::ffi::OsString::from("WINEPREFIX"),
                Some(std::ffi::OsString::from("/other/prefix")),
            )],
        };
        let err = invocation_to_spec(&inv, &owned).unwrap_err();
        assert!(err.message.contains("WINEPREFIX"));
    }

    #[test]
    fn serializes_explicit_umu_runtime_and_certificate_environment() {
        let owned = canonicalize_prefix_path(&std::env::temp_dir()).unwrap();
        let inv = RunnerInvocation {
            program: PathBuf::from("/usr/bin/true"),
            args: vec![],
            cwd: owned.clone(),
            env: [
                ("UMU_RUNTIME_UPDATE", "0"),
                ("CURL_CA_BUNDLE", "/etc/ssl/certs/ca-certificates.crt"),
                ("SSL_CERT_FILE", "/etc/ssl/certs/ca-certificates.crt"),
            ]
            .map(|(key, value)| (key.into(), Some(value.into())))
            .into(),
        };

        let spec = invocation_to_spec(&inv, &owned).unwrap();
        for (key, value) in [
            ("UMU_RUNTIME_UPDATE", "0"),
            ("CURL_CA_BUNDLE", "/etc/ssl/certs/ca-certificates.crt"),
            ("SSL_CERT_FILE", "/etc/ssl/certs/ca-certificates.crt"),
        ] {
            assert!(spec
                .env
                .iter()
                .any(|change| { change.key == key && change.value.as_deref() == Some(value) }));
        }
    }

    #[tokio::test]
    async fn ownership_hooks_run_before_launch_and_exit_become_observable() {
        use std::process::Stdio;

        let mut child = tokio::process::Command::new("/bin/cat")
            .stdin(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let protocol = SessionProtocol::new(child.stdin.take().unwrap());
        let (launch_tx, launch_rx) = oneshot::channel();
        let launch_rx = Arc::new(StdMutex::new(launch_rx));
        protocol
            .launch_waiters
            .lock()
            .unwrap()
            .insert("req".into(), launch_tx);
        protocol.set_launch_accepted_hook(Arc::new({
            let launch_rx = Arc::clone(&launch_rx);
            move || {
                assert!(
                    launch_rx.lock().unwrap().try_recv().is_err(),
                    "ownership must be updated before launch is visible"
                )
            }
        }));
        protocol.dispatch(SessionEvent::LaunchAccepted {
            request_id: "req".into(),
            controller_pid: 123,
            controller_start_time: 456,
        });
        assert_eq!(
            launch_rx.lock().unwrap().try_recv().unwrap().unwrap(),
            ProcessIdentity {
                pid: 123,
                start_time: 456
            }
        );

        protocol.set_controller_exited_hook(Arc::new({
            let weak = Arc::downgrade(&protocol);
            move |id| {
                assert!(
                    weak.upgrade().unwrap().try_controller_exit(id).is_none(),
                    "ownership must be released before exit is visible"
                )
            }
        }));
        protocol.dispatch(SessionEvent::ControllerExited {
            request_id: "req".into(),
            controller_pid: 123,
            exit_code: Some(0),
            signal: None,
        });
        assert_eq!(
            protocol.try_controller_exit("req").unwrap().exit_code,
            Some(0)
        );
        child.kill().await.unwrap();
    }

    #[tokio::test]
    async fn try_controller_exit_reads_completed_exits_without_wait() {
        use std::process::Stdio;

        let mut child = tokio::process::Command::new("/bin/cat")
            .stdin(Stdio::piped())
            .spawn()
            .expect("spawn cat");
        let stdin = child.stdin.take().expect("stdin");
        let protocol = SessionProtocol::new(stdin);
        protocol.dispatch(SessionEvent::ControllerExited {
            request_id: "req-1".to_string(),
            exit_code: Some(7),
            signal: None,
            controller_pid: 0,
        });
        let exit = protocol
            .try_controller_exit("req-1")
            .expect("exit should be visible");
        assert_eq!(exit.exit_code, Some(7));
        assert!(protocol.try_controller_exit("req-1").is_none());
        assert!(protocol.try_controller_exit("other").is_none());
        let _ = child.kill().await;
    }

    #[tokio::test]
    async fn try_controller_exit_reflects_fatal_without_controller_exited() {
        use std::process::Stdio;

        let mut child = tokio::process::Command::new("/bin/cat")
            .stdin(Stdio::piped())
            .spawn()
            .expect("spawn cat");
        let stdin = child.stdin.take().expect("stdin");
        let protocol = SessionProtocol::new(stdin);
        protocol.set_fatal_for_test(SessionError::protocol("supervisor stdout closed"));
        let exit = protocol
            .try_controller_exit("any-request")
            .expect("fatal should surface as synthetic exit");
        assert_eq!(exit.exit_code, None);
        assert_eq!(exit.signal, None);
        let _ = child.kill().await;
    }

    #[tokio::test]
    async fn controller_exited_wins_over_fatal_for_request_id() {
        use std::process::Stdio;

        let mut child = tokio::process::Command::new("/bin/cat")
            .stdin(Stdio::piped())
            .spawn()
            .expect("spawn cat");
        let stdin = child.stdin.take().expect("stdin");
        let protocol = SessionProtocol::new(stdin);
        protocol.set_fatal_for_test(SessionError::protocol("sidecar died"));
        protocol.dispatch(SessionEvent::ControllerExited {
            request_id: "req-1".to_string(),
            exit_code: Some(3),
            signal: None,
            controller_pid: 0,
        });
        let exit = protocol
            .try_controller_exit("req-1")
            .expect("completed exit");
        assert_eq!(exit.exit_code, Some(3));
        let _ = child.kill().await;
    }

    #[tokio::test]
    async fn wait_controller_exit_returns_fatal_without_hanging() {
        use std::process::Stdio;
        use std::time::Duration;

        let mut child = tokio::process::Command::new("/bin/cat")
            .stdin(Stdio::piped())
            .spawn()
            .expect("spawn cat");
        let stdin = child.stdin.take().expect("stdin");
        let protocol = SessionProtocol::new(stdin);
        let fatal = SessionError::protocol("supervisor stdout closed");
        protocol.set_fatal_for_test(fatal.clone());
        let result = tokio::time::timeout(
            Duration::from_millis(200),
            protocol.wait_controller_exit("req-late".to_string()),
        )
        .await
        .expect("wait_controller_exit should not hang");
        let err = result.expect_err("fatal should fail the waiter");
        assert_eq!(err.message, fatal.message);
        let _ = child.kill().await;
    }

    #[tokio::test]
    async fn wait_stopped_returns_immediately_when_already_stopped() {
        use std::process::Stdio;
        use std::time::Duration;

        let mut child = tokio::process::Command::new("/bin/cat")
            .stdin(Stdio::piped())
            .spawn()
            .expect("spawn cat");
        let stdin = child.stdin.take().expect("stdin");
        let protocol = SessionProtocol::new(stdin);
        SessionProtocol::mark_stopped_for_test(&protocol);
        let result = tokio::time::timeout(Duration::from_millis(200), protocol.wait_stopped())
            .await
            .expect("wait_stopped should not hang");
        assert!(result.is_ok());
        let _ = child.kill().await;
    }
}
