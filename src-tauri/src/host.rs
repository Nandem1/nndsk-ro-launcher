//! Connects the backend to this Tauri process. Event names and payloads are the contract with the
//! WebView: `src/` listens to these exact strings.

use std::io::Write;
use std::path::PathBuf;

use ro_launcher_app::host::{AppEvent, AppHost, HostAdapter};
use ro_launcher_app::models::update::UpdateUnavailableReason;
use tauri::{AppHandle, Emitter, Manager, Runtime};

const EVENT_LOG: &str = "ro-launcher://log";
const EVENT_TOOL_LOG: &str = "ro-launcher://tool-log";
const EVENT_PROGRESS: &str = "ro-launcher://progress";
const EVENT_GAME_EXIT: &str = "ro-launcher://game-exit";
const EVENT_GAME_CLIENT: &str = "ro-launcher://game-client";
const EVENT_AUTOPOT_STATUS: &str = "ro-launcher://autopot-status";
const EVENT_AUTOBUFF_STATUS: &str = "ro-launcher://autobuff-status";
const EVENT_SPAMMER_STATUS: &str = "ro-launcher://spammer-status";
const EVENT_UPDATE: &str = "ro-launcher://update";

struct TauriAdapter<R: Runtime>(AppHandle<R>);

/// Background work always runs on Tauri's own runtime, whatever thread the command arrived on.
pub fn host<R: Runtime>(app: AppHandle<R>) -> AppHost {
    let runtime = tauri::async_runtime::handle().inner().clone();
    AppHost::new(TauriAdapter(app), runtime)
}

impl<R: Runtime> HostAdapter for TauriAdapter<R> {
    fn emit(&self, event: AppEvent) {
        let app = &self.0;
        let sent = match event {
            AppEvent::Log(payload) => app.emit(EVENT_LOG, payload),
            AppEvent::ToolLog(payload) => app.emit(EVENT_TOOL_LOG, payload),
            AppEvent::Progress(payload) => app.emit(EVENT_PROGRESS, payload),
            AppEvent::GameExit(payload) => app.emit(EVENT_GAME_EXIT, payload),
            AppEvent::GameClient(payload) => app.emit(EVENT_GAME_CLIENT, payload),
            AppEvent::AutopotStatus(payload) => app.emit(EVENT_AUTOPOT_STATUS, payload),
            AppEvent::AutobuffStatus(payload) => app.emit(EVENT_AUTOBUFF_STATUS, payload),
            AppEvent::SpammerStatus(payload) => app.emit(EVENT_SPAMMER_STATUS, payload),
            AppEvent::Update(payload) => app.emit(EVENT_UPDATE, payload),
        };
        // Not `report`: it mirrors to the UI and would come straight back here. Not `eprintln!`: it
        // panics when stderr is closed, in the middle of whatever operation was reporting.
        if let Err(error) = sent {
            let _ = writeln!(
                std::io::stderr(),
                "[ro-launcher] [host] event not delivered: {error}"
            );
        }
    }

    fn resource_dirs(&self) -> Vec<PathBuf> {
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources");
        self.0
            .path()
            .resource_dir()
            .into_iter()
            .chain([source])
            .collect()
    }

    fn packaged_appimage(&self) -> Result<PathBuf, UpdateUnavailableReason> {
        crate::updater::packaged_appimage(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use ro_launcher_app::host::{ExitEvent, LogEvent};
    use ro_launcher_app::models::{
        autobuff::AutobuffStatusEvent,
        autopot::AutopotStatusEvent,
        game_client::{GameClientSnapshot, GameClientStatus},
        progress::ProgressEvent,
        spammer::SpammerStatusEvent,
        update::{UpdatePhase, UpdateSnapshot},
    };
    use serde::Serialize;
    use serde_json::Value;
    use tauri::Listener;

    use super::*;

    /// Every variant reaches the WebView under the name `src/shared/constants.ts` listens to, with
    /// its payload unwrapped.
    #[test]
    fn events_keep_their_webview_contract() {
        fn check<T: Clone + Serialize>(name: &str, payload: T, event: fn(T) -> AppEvent) {
            let app = tauri::test::mock_app();
            let (send, receive) = mpsc::channel();
            app.listen(name, move |event| {
                send.send(event.payload().to_string()).unwrap()
            });
            TauriAdapter(app.handle().clone()).emit(event(payload.clone()));
            let received = receive
                .try_recv()
                .unwrap_or_else(|_| panic!("{name} not received"));
            assert_eq!(
                serde_json::from_str::<Value>(&received).unwrap(),
                serde_json::to_value(payload).unwrap(),
                "{name}"
            );
            assert!(receive.try_recv().is_err(), "{name} emitted twice");
        }

        let line = LogEvent { line: "x".into() };
        check("ro-launcher://log", line.clone(), AppEvent::Log);
        check("ro-launcher://tool-log", line, AppEvent::ToolLog);
        check(
            "ro-launcher://progress",
            ProgressEvent {
                step: "s".into(),
                percent: 7,
                operation_id: None,
            },
            AppEvent::Progress,
        );
        check(
            "ro-launcher://game-exit",
            ExitEvent {
                client_id: "c".into(),
                server_id: "s".into(),
                server_name: "S".into(),
                code: 3,
                requested: true,
            },
            AppEvent::GameExit,
        );
        check(
            "ro-launcher://game-client",
            GameClientSnapshot {
                client_id: "c".into(),
                server_id: "s".into(),
                server_name: "S".into(),
                status: GameClientStatus::Running,
                pid: Some(1),
                memory_access: None,
                profile_memory: None,
            },
            AppEvent::GameClient,
        );
        check(
            "ro-launcher://autopot-status",
            AutopotStatusEvent::default(),
            AppEvent::AutopotStatus,
        );
        check(
            "ro-launcher://autobuff-status",
            AutobuffStatusEvent::default(),
            AppEvent::AutobuffStatus,
        );
        check(
            "ro-launcher://spammer-status",
            SpammerStatusEvent::default(),
            AppEvent::SpammerStatus,
        );
        check(
            "ro-launcher://update",
            UpdateSnapshot {
                current_version: "0.4.1".into(),
                phase: UpdatePhase::Current,
            },
            AppEvent::Update,
        );
    }

    #[test]
    fn source_resources_are_the_last_resort() {
        let app = tauri::test::mock_app();
        let dirs = TauriAdapter(app.handle().clone()).resource_dirs();
        assert!(dirs.last().unwrap().join("dgvoodoo").is_dir());
    }
}
