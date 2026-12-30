use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use ro_tools_linux::ProcessIdentity;

use crate::models::game_client::{GameClientSnapshot, GameClientStatus};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunningClientFacts {
    pub identity: ProcessIdentity,
    pub controller: Option<ProcessIdentity>,
    pub server_id: String,
    pub server_name: String,
    pub runtime_plan_id: String,
    pub observation_id: Option<String>,
}
use crate::tools::runner_sessions::ClientRuntimeGuard;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaunchReservation {
    generation: u64,
}

pub struct PendingLaunchGuard {
    game: GameProcessHandle,
    reservation: LaunchReservation,
}

impl Drop for PendingLaunchGuard {
    fn drop(&mut self) {
        // cancel_launch only removes this generation while it is still Launching.
        self.game.cancel_launch(self.reservation);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ClientMetadata {
    client_id: String,
    server_id: String,
    server_name: String,
    /// Known before anything of this client is started.
    prefix: Option<PathBuf>,
}

#[derive(Debug)]
enum ProcessState {
    Launching {
        metadata: ClientMetadata,
        controller: Option<ProcessIdentity>,
        stop_requested: bool,
    },
    Running {
        metadata: ClientMetadata,
        identity: ProcessIdentity,
        controller: Option<ProcessIdentity>,
        runtime_plan_id: String,
        observation_id: Option<String>,
        runtime: ClientRuntimeGuard,
        stop_requested: bool,
    },
}

impl ProcessState {
    fn metadata(&self) -> &ClientMetadata {
        match self {
            Self::Launching { metadata, .. } | Self::Running { metadata, .. } => metadata,
        }
    }

    fn identity(&self) -> Option<ProcessIdentity> {
        match self {
            Self::Launching { .. } => None,
            Self::Running { identity, .. } => Some(*identity),
        }
    }

    fn snapshot(&self) -> GameClientSnapshot {
        let metadata = self.metadata();
        let (status, pid) = match self {
            Self::Launching { stop_requested, .. } => (
                if *stop_requested {
                    GameClientStatus::Stopping
                } else {
                    GameClientStatus::Launching
                },
                None,
            ),
            Self::Running {
                identity,
                stop_requested,
                ..
            } => (
                if *stop_requested {
                    GameClientStatus::Stopping
                } else {
                    GameClientStatus::Running
                },
                Some(identity.pid),
            ),
        };
        let (memory_access, profile_memory) = match self {
            Self::Running { runtime, .. } => (runtime.memory_access, runtime.profile_memory),
            _ => (None, None),
        };
        GameClientSnapshot {
            client_id: metadata.client_id.clone(),
            server_id: metadata.server_id.clone(),
            server_name: metadata.server_name.clone(),
            status,
            pid,
            memory_access,
            profile_memory,
        }
    }
}

#[derive(Default)]
struct RegistryState {
    clients: HashMap<u64, ProcessState>,
    relaunch_admission_closed: bool,
}

impl RegistryState {
    /// A new process in an environment where another client is still starting could be that
    /// client's game. A launch that uses another environment, or that did not reach the point of
    /// choosing one, cannot have started it.
    fn may_belong_to_another(
        &self,
        reservation: LaunchReservation,
        candidate: ProcessIdentity,
    ) -> bool {
        let own = self
            .clients
            .get(&reservation.generation)
            .and_then(|client| client.metadata().prefix.as_ref());
        self.clients.iter().any(|(generation, client)| {
            *generation != reservation.generation
                && match client {
                    ProcessState::Launching { metadata, .. } => metadata
                        .prefix
                        .as_ref()
                        .is_some_and(|theirs| own.is_none_or(|own| own == theirs)),
                    ProcessState::Running { identity, .. } => *identity == candidate,
                }
        })
    }
}

/// Sole owner of a reversible relaunch closure. Held until process exit by restart().
pub(crate) struct GameLaunchAdmission {
    game: GameProcessHandle,
}

impl Drop for GameLaunchAdmission {
    fn drop(&mut self) {
        match self.game.state.lock() {
            Ok(mut state) => state.relaunch_admission_closed = false,
            Err(_) => {
                crate::utils::report("relaunch", "no se pudo reabrir la admisión de clientes")
            }
        }
    }
}

pub struct StopRequest {
    pub identities: Vec<ProcessIdentity>,
    pub was_only_client: bool,
}

pub struct FinishedClient {
    pub client_id: String,
    pub server_id: String,
    pub server_name: String,
    pub stop_requested: bool,
    pub remaining_clients: usize,
}

#[derive(Clone)]
pub struct GameProcessHandle {
    state: Arc<Mutex<RegistryState>>,
    next_generation: Arc<AtomicU64>,
}

impl GameProcessHandle {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(RegistryState::default())),
            next_generation: Arc::new(AtomicU64::new(1)),
        }
    }

    pub fn begin_launch(
        &self,
        client_id: String,
        server_id: String,
        server_name: String,
    ) -> Result<LaunchReservation, String> {
        let mut state = self.lock()?;
        if state.relaunch_admission_closed {
            return Err("El launcher se está reiniciando".into());
        }
        if state
            .clients
            .values()
            .any(|client| matches!(client, ProcessState::Launching { .. }))
        {
            return Err("Ya hay otro cliente iniciándose; espera a que termine".to_string());
        }
        if state
            .clients
            .values()
            .any(|client| client.metadata().client_id == client_id)
        {
            return Err("El identificador de cliente ya está en uso".to_string());
        }
        let generation = self.next_generation.fetch_add(1, Ordering::Relaxed);
        state.clients.insert(
            generation,
            ProcessState::Launching {
                metadata: ClientMetadata {
                    client_id,
                    server_id,
                    server_name,
                    prefix: None,
                },
                controller: None,
                stop_requested: false,
            },
        );
        Ok(LaunchReservation { generation })
    }

    /// Says where this launch will run, before it starts anything there.
    pub fn use_prefix(&self, reservation: LaunchReservation, prefix: &Path) -> Result<(), String> {
        let prefix = super::protocol::canonicalize_prefix_path(prefix)
            .unwrap_or_else(|| prefix.to_path_buf());
        match self.lock()?.clients.get_mut(&reservation.generation) {
            Some(ProcessState::Launching { metadata, .. }) => {
                metadata.prefix = Some(prefix);
                Ok(())
            }
            _ => Err("La reserva de lanzamiento ya no es válida".to_string()),
        }
    }

    pub fn mark_running(
        &self,
        reservation: LaunchReservation,
        identity: ProcessIdentity,
        runtime: ClientRuntimeGuard,
        runtime_plan_id: String,
        observation_id: Option<String>,
    ) -> Result<GameClientSnapshot, String> {
        let mut state = self.lock()?;
        if state.clients.iter().any(|(generation, client)| {
            *generation != reservation.generation && client.identity() == Some(identity)
        }) {
            return Err("El proceso detectado ya pertenece a otro cliente".to_string());
        }
        let client = state
            .clients
            .get_mut(&reservation.generation)
            .ok_or_else(|| "La reserva de lanzamiento ya no es válida".to_string())?;
        match client {
            ProcessState::Launching {
                metadata,
                controller,
                stop_requested: false,
            } => {
                *client = ProcessState::Running {
                    metadata: metadata.clone(),
                    identity,
                    controller: *controller,
                    runtime_plan_id,
                    observation_id,
                    runtime,
                    stop_requested: false,
                };
                Ok(client.snapshot())
            }
            ProcessState::Launching {
                stop_requested: true,
                ..
            } => Err("El lanzamiento fue cancelado por el usuario".to_string()),
            ProcessState::Running { .. } => {
                Err("La reserva de lanzamiento ya está en ejecución".to_string())
            }
        }
    }

    pub fn mark_controller(
        &self,
        reservation: LaunchReservation,
        controller_identity: ProcessIdentity,
    ) -> Result<(), String> {
        let mut state = self.lock()?;
        let client = state
            .clients
            .get_mut(&reservation.generation)
            .ok_or_else(|| "La reserva de lanzamiento ya no es válida".to_string())?;
        match client {
            ProcessState::Launching {
                controller,
                stop_requested: false,
                ..
            } => {
                *controller = Some(controller_identity);
                Ok(())
            }
            ProcessState::Launching {
                stop_requested: true,
                ..
            } => Err("El lanzamiento fue cancelado por el usuario".to_string()),
            ProcessState::Running { .. } => {
                Err("La reserva de lanzamiento ya está en ejecución".to_string())
            }
        }
    }

    pub fn cancel_launch(&self, reservation: LaunchReservation) {
        if let Ok(mut state) = self.state.lock() {
            if matches!(
                state.clients.get(&reservation.generation),
                Some(ProcessState::Launching { .. })
            ) {
                state.clients.remove(&reservation.generation);
            }
        }
    }

    pub fn guard_pending_launch(&self, reservation: LaunchReservation) -> PendingLaunchGuard {
        PendingLaunchGuard {
            game: self.clone(),
            reservation,
        }
    }

    pub fn active_count(&self) -> Result<usize, String> {
        Ok(self.lock()?.clients.len())
    }

    pub(crate) fn close_admission_if_idle(&self) -> Result<GameLaunchAdmission, String> {
        let mut state = self.lock()?;
        if !state.clients.is_empty() {
            return Err("Cierra los clientes del juego antes de reiniciar".into());
        }
        if state.relaunch_admission_closed {
            return Err("El launcher se está reiniciando".into());
        }
        state.relaunch_admission_closed = true;
        Ok(GameLaunchAdmission { game: self.clone() })
    }

    pub fn snapshots(&self) -> Result<Vec<GameClientSnapshot>, String> {
        let state = self.lock()?;
        let mut clients: Vec<_> = state
            .clients
            .iter()
            .map(|(generation, client)| (*generation, client.snapshot()))
            .collect();
        clients.sort_by_key(|(generation, _)| *generation);
        Ok(clients.into_iter().map(|(_, client)| client).collect())
    }

    pub fn sole_running_pid_for(&self, server_id: &str) -> Result<u32, String> {
        let state = self.lock()?;
        if state.clients.is_empty() {
            return Err("No hay ningún cliente en ejecución".to_string());
        }
        if state.clients.len() != 1 {
            return Err(
                "Las herramientas sólo están disponibles cuando hay exactamente un cliente abierto"
                    .to_string(),
            );
        }
        let client = state.clients.values().next().expect("len checked");
        let (metadata, identity) = match client {
            ProcessState::Running {
                metadata,
                identity,
                stop_requested: false,
                ..
            } => (metadata, identity),
            ProcessState::Running {
                stop_requested: true,
                ..
            } => return Err("El cliente se está cerrando".to_string()),
            ProcessState::Launching { .. } => {
                return Err("El cliente todavía se está iniciando".to_string());
            }
        };
        if metadata.server_id != server_id {
            return Err(format!(
                "El cliente activo pertenece a {}; selecciona ese servidor para usar herramientas",
                metadata.server_name
            ));
        }
        Ok(identity.pid)
    }

    pub fn sole_running_identity(&self) -> Result<ProcessIdentity, String> {
        let state = self.lock()?;
        if state.clients.is_empty() {
            return Err("No hay ningún cliente en ejecución".to_string());
        }
        if state.clients.len() != 1 {
            return Err(
                "Las herramientas sólo están disponibles cuando hay exactamente un cliente abierto"
                    .to_string(),
            );
        }
        let client = state.clients.values().next().expect("len checked");
        match client {
            ProcessState::Running {
                identity,
                stop_requested: false,
                ..
            } => Ok(*identity),
            ProcessState::Running {
                stop_requested: true,
                ..
            } => Err("El cliente se está cerrando".to_string()),
            ProcessState::Launching { .. } => {
                Err("El cliente todavía se está iniciando".to_string())
            }
        }
    }

    pub fn running_facts_for(&self, client_id: &str) -> Result<RunningClientFacts, String> {
        let state = self.lock()?;
        let client = state
            .clients
            .values()
            .find(|client| client.metadata().client_id == client_id)
            .ok_or_else(|| "El cliente ya no está en ejecución".to_string())?;
        match client {
            ProcessState::Launching {
                stop_requested: true,
                ..
            } => Err("El cliente se está cerrando".to_string()),
            ProcessState::Launching {
                stop_requested: false,
                ..
            } => Err("El cliente todavía se está iniciando".to_string()),
            ProcessState::Running {
                stop_requested: true,
                ..
            } => Err("El cliente se está cerrando".to_string()),
            ProcessState::Running {
                metadata,
                identity,
                controller,
                runtime_plan_id,
                observation_id,
                stop_requested: false,
                ..
            } => Ok(RunningClientFacts {
                identity: *identity,
                controller: *controller,
                server_id: metadata.server_id.clone(),
                server_name: metadata.server_name.clone(),
                runtime_plan_id: runtime_plan_id.clone(),
                observation_id: observation_id.clone(),
            }),
        }
    }

    pub fn request_stop(&self, client_id: &str) -> Result<StopRequest, String> {
        let mut state = self.lock()?;
        let was_only_client = state.clients.len() == 1;
        let generation = state
            .clients
            .iter()
            .find_map(|(generation, client)| {
                (client.metadata().client_id == client_id).then_some(*generation)
            })
            .ok_or_else(|| "El cliente ya no está en ejecución".to_string())?;
        let client = state
            .clients
            .get_mut(&generation)
            .expect("generation found");
        let identities = match client {
            ProcessState::Launching {
                controller,
                stop_requested,
                ..
            } => {
                *stop_requested = true;
                controller.iter().copied().collect()
            }
            ProcessState::Running {
                identity,
                controller,
                stop_requested,
                ..
            } => {
                *stop_requested = true;
                let mut identities = vec![*identity];
                if controller.is_some_and(|candidate| candidate != *identity) {
                    identities.extend(*controller);
                }
                identities
            }
        };
        Ok(StopRequest {
            identities,
            was_only_client,
        })
    }

    pub fn contains_identity(&self, candidate: &ProcessIdentity) -> bool {
        let Ok(state) = self.state.lock() else {
            return false;
        };
        state.clients.values().any(|client| match client {
            ProcessState::Launching { controller, .. } => controller == &Some(*candidate),
            ProcessState::Running {
                identity,
                controller,
                ..
            } => *identity == *candidate || controller == &Some(*candidate),
        })
    }

    pub fn stop_requested(&self, reservation: LaunchReservation) -> bool {
        let Ok(state) = self.state.lock() else {
            return true;
        };
        matches!(
            state.clients.get(&reservation.generation),
            Some(
                ProcessState::Launching {
                    stop_requested: true,
                    ..
                } | ProcessState::Running {
                    stop_requested: true,
                    ..
                }
            )
        )
    }

    pub fn candidate_available_for_handoff(
        &self,
        reservation: LaunchReservation,
        candidate: ProcessIdentity,
    ) -> bool {
        let Ok(state) = self.state.lock() else {
            return false;
        };
        matches!(
            state.clients.get(&reservation.generation),
            Some(ProcessState::Running {
                stop_requested: false,
                ..
            })
        ) && !state.may_belong_to_another(reservation, candidate)
    }

    pub fn snapshot_for(&self, reservation: LaunchReservation) -> Option<GameClientSnapshot> {
        let state = self.state.lock().ok()?;
        state
            .clients
            .get(&reservation.generation)
            .map(ProcessState::snapshot)
    }

    pub fn replace_running(
        &self,
        reservation: LaunchReservation,
        expected: ProcessIdentity,
        replacement: ProcessIdentity,
        memory_lease: crate::tools::memory_sessions::MemoryLease,
        memory_access: crate::models::memory::MemoryAccess,
        profile_memory: crate::models::memory::ProfileMemory,
    ) -> bool {
        let Ok(mut state) = self.state.lock() else {
            return false;
        };
        if state.may_belong_to_another(reservation, replacement) {
            return false;
        }
        let Some(client) = state.clients.get_mut(&reservation.generation) else {
            return false;
        };
        match client {
            ProcessState::Running {
                identity,
                runtime,
                stop_requested: false,
                ..
            } if *identity == expected => {
                *identity = replacement;
                runtime.memory = Some(memory_lease);
                runtime.memory_access = Some(memory_access);
                runtime.profile_memory = Some(profile_memory);
                true
            }
            _ => false,
        }
    }

    pub fn finish(&self, reservation: LaunchReservation) -> Option<FinishedClient> {
        let Ok(mut state) = self.state.lock() else {
            return None;
        };
        if !matches!(
            state.clients.get(&reservation.generation),
            Some(ProcessState::Running { .. })
        ) {
            return None;
        }
        let ProcessState::Running {
            metadata,
            stop_requested,
            ..
        } = state.clients.remove(&reservation.generation)?
        else {
            unreachable!("running state checked before removal");
        };
        Some(FinishedClient {
            client_id: metadata.client_id,
            server_id: metadata.server_id,
            server_name: metadata.server_name,
            stop_requested,
            remaining_clients: state.clients.len(),
        })
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, RegistryState>, String> {
        self.state
            .lock()
            .map_err(|_| "El registro de clientes está bloqueado".to_string())
    }
}

impl Default for GameProcessHandle {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_runtime() -> ClientRuntimeGuard {
        ClientRuntimeGuard::fixture()
    }

    fn identity(pid: u32) -> ProcessIdentity {
        ProcessIdentity {
            pid,
            start_time: u64::from(pid),
        }
    }

    fn launch(process: &GameProcessHandle, id: &str) -> LaunchReservation {
        process
            .begin_launch(id.into(), "server".into(), "Server".into())
            .unwrap()
    }

    #[test]
    fn regression_relaunch_census_reserves_game_admission() {
        let game = GameProcessHandle::new();
        let _admission = game.close_admission_if_idle().unwrap();
        // Force the old schedule: idle decision, then a launch before restart.
        let admitted = game.begin_launch("late".into(), "server".into(), "Server".into());
        assert!(
            admitted.is_err(),
            "idle census did not reserve launch admission"
        );
    }

    #[test]
    fn relaunch_refuses_launching_running_and_stopping_clients_without_mutation() {
        let game = GameProcessHandle::new();
        let client = launch(&game, "active");
        assert!(game.close_admission_if_idle().is_err());
        assert!(!game.lock().unwrap().relaunch_admission_closed);
        game.mark_running(client, identity(42), fixture_runtime(), "plan".into(), None)
            .unwrap();
        assert!(game.close_admission_if_idle().is_err());
        game.request_stop("active").unwrap();
        assert!(game.close_admission_if_idle().is_err());
        assert!(!game.lock().unwrap().relaunch_admission_closed);
        game.finish(client).unwrap();
        drop(game.close_admission_if_idle().unwrap());
        launch(&game, "retry");
    }

    #[test]
    fn relaunch_guard_has_one_owner_and_reopens_on_drop() {
        let game = GameProcessHandle::new();
        let admission = game.close_admission_if_idle().unwrap();
        assert!(game.close_admission_if_idle().is_err());
        assert!(game
            .begin_launch("late".into(), "server".into(), "Server".into())
            .is_err());
        drop(admission);
        launch(&game, "retry");
    }

    #[test]
    fn game_launch_and_relaunch_race_have_exactly_one_winner() {
        for _ in 0..1_000 {
            let game = GameProcessHandle::new();
            let barrier = std::sync::Barrier::new(2);
            std::thread::scope(|scope| {
                let launch = scope.spawn(|| {
                    barrier.wait();
                    game.begin_launch("race".into(), "server".into(), "Server".into())
                });
                barrier.wait();
                let restart = game.close_admission_if_idle();
                // Keep the successful closure/client alive through both decisions.
                let launch = launch.join().unwrap();
                assert_ne!(launch.is_ok(), restart.is_ok());
            });
        }
    }

    #[test]
    fn running_facts_rejects_launching_client() {
        let process = GameProcessHandle::new();
        let reservation = launch(&process, "launching");
        assert!(process
            .running_facts_for("launching")
            .unwrap_err()
            .contains("iniciando"));
        process.cancel_launch(reservation);
    }

    #[test]
    fn permits_multiple_running_clients_but_serializes_detection() {
        let process = GameProcessHandle::new();
        let first = launch(&process, "first");
        assert!(process
            .begin_launch("parallel".into(), "server".into(), "Server".into())
            .is_err());
        process
            .mark_running(
                first,
                identity(42),
                fixture_runtime(),
                "plan-a".into(),
                None,
            )
            .unwrap();

        let second = launch(&process, "second");
        process
            .mark_running(
                second,
                identity(84),
                fixture_runtime(),
                "plan-b".into(),
                None,
            )
            .unwrap();

        assert_eq!(process.snapshots().unwrap().len(), 2);
        assert!(process.sole_running_identity().is_err());
    }

    #[test]
    fn cancellation_only_removes_the_requested_launch() {
        let process = GameProcessHandle::new();
        let first = launch(&process, "first");
        process.cancel_launch(first);
        let second = launch(&process, "second");
        process
            .mark_running(
                second,
                identity(84),
                fixture_runtime(),
                "plan-b".into(),
                None,
            )
            .unwrap();
        assert_eq!(process.snapshots().unwrap()[0].client_id, "second");
    }

    #[tokio::test]
    async fn cancelled_task_releases_only_its_pending_reservation() {
        let game = GameProcessHandle::new();
        let running = launch(&game, "running");
        game.mark_running(
            running,
            identity(84),
            fixture_runtime(),
            "plan".into(),
            None,
        )
        .unwrap();
        let pending = launch(&game, "pending");
        let guard = game.guard_pending_launch(pending);
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(async move {
            let _guard = guard;
            let _ = ready_tx.send(());
            std::future::pending::<()>().await;
        });
        ready_rx.await.unwrap();
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        assert_eq!(game.snapshots().unwrap()[0].client_id, "running");
        assert_eq!(game.active_count().unwrap(), 1);
        let retry = launch(&game, "retry");
        drop(game.guard_pending_launch(retry));
        assert_eq!(game.active_count().unwrap(), 1);
    }

    #[test]
    fn pending_guard_does_not_remove_a_promoted_running_client() {
        let game = GameProcessHandle::new();
        let reservation = launch(&game, "running");
        let guard = game.guard_pending_launch(reservation);
        game.mark_running(
            reservation,
            identity(84),
            fixture_runtime(),
            "plan".into(),
            None,
        )
        .unwrap();
        drop(guard);
        assert_eq!(game.active_count().unwrap(), 1);
    }

    #[test]
    fn stop_and_finish_are_scoped_to_one_client() {
        let process = GameProcessHandle::new();
        let first = launch(&process, "first");
        process
            .mark_running(
                first,
                identity(42),
                fixture_runtime(),
                "plan-a".into(),
                None,
            )
            .unwrap();
        let second = launch(&process, "second");
        process
            .mark_running(
                second,
                identity(84),
                fixture_runtime(),
                "plan-b".into(),
                None,
            )
            .unwrap();

        let stop = process.request_stop("first").unwrap();
        assert_eq!(stop.identities, vec![identity(42)]);
        assert!(!stop.was_only_client);
        let finished = process.finish(first).unwrap();
        assert!(finished.stop_requested);
        assert_eq!(finished.remaining_clients, 1);
        assert_eq!(process.sole_running_identity().unwrap().pid, 84);
    }

    #[test]
    fn handoff_never_claims_another_client_or_races_a_launch() {
        let process = GameProcessHandle::new();
        let first = launch(&process, "first");
        process.use_prefix(first, Path::new("/ro/a")).unwrap();
        process
            .mark_running(
                first,
                identity(42),
                fixture_runtime(),
                "plan-a".into(),
                None,
            )
            .unwrap();

        let second = launch(&process, "second");
        // Nothing of the second client runs yet, so the new process can only be the first one's.
        assert!(process.candidate_available_for_handoff(first, identity(84)));
        process.use_prefix(second, Path::new("/ro/b")).unwrap();
        assert!(process.candidate_available_for_handoff(first, identity(84)));
        process.use_prefix(second, Path::new("/ro/a")).unwrap();
        assert!(!process.candidate_available_for_handoff(first, identity(84)));
        process
            .mark_running(
                second,
                identity(84),
                fixture_runtime(),
                "plan-b".into(),
                None,
            )
            .unwrap();
        assert!(!process.candidate_available_for_handoff(first, identity(84)));
    }

    #[test]
    fn contains_identity_matches_controller_and_running_client() {
        let process = GameProcessHandle::new();
        let reservation = launch(&process, "first");
        let controller = identity(10);
        process.mark_controller(reservation, controller).unwrap();
        assert!(process.contains_identity(&controller));
        process
            .mark_running(
                reservation,
                identity(42),
                fixture_runtime(),
                "plan-a".into(),
                Some("observation-a".into()),
            )
            .unwrap();
        assert!(process.contains_identity(&identity(42)));
        assert!(!process.contains_identity(&identity(99)));
        let facts = process.running_facts_for("first").unwrap();
        assert_eq!(facts.runtime_plan_id, "plan-a");
        assert_eq!(facts.observation_id.as_deref(), Some("observation-a"));
    }

    #[test]
    fn replace_running_cas_failure_leaves_identity_unchanged() {
        use crate::models::memory::{MemoryAccess, ProfileMemory};
        use crate::tools::memory_sessions::{launcher_memory_ancestor, MemorySessionRegistry};
        use ro_tools_linux::capture_process_identity;

        let process = GameProcessHandle::new();
        let reservation = launch(&process, "first");
        let registry = MemorySessionRegistry::new();
        let identity = capture_process_identity(std::process::id()).expect("self");
        let lease = registry
            .register(identity, launcher_memory_ancestor())
            .expect("register");
        let runtime = ClientRuntimeGuard {
            memory: Some(lease),
            memory_access: Some(MemoryAccess::ProcessVmReadv),
            profile_memory: Some(ProfileMemory::Valid),
            ..ClientRuntimeGuard::fixture()
        };
        process
            .mark_running(reservation, identity, runtime, "plan-a".into(), None)
            .expect("running");
        let replacement = ProcessIdentity {
            pid: identity.pid,
            start_time: identity.start_time + 1,
        };
        let new_lease = registry
            .register(identity, launcher_memory_ancestor())
            .expect("reregister");
        assert!(!process.replace_running(
            reservation,
            replacement,
            identity,
            new_lease,
            MemoryAccess::ProcMem,
            ProfileMemory::InvalidRead,
        ));
        let snapshot = process.snapshot_for(reservation).expect("snapshot");
        assert_eq!(snapshot.pid, Some(identity.pid));
        assert_eq!(snapshot.memory_access, Some(MemoryAccess::ProcessVmReadv));
    }

    #[test]
    fn replace_running_success_updates_snapshot_fields() {
        use crate::models::memory::{MemoryAccess, ProfileMemory};
        use crate::tools::memory_sessions::{launcher_memory_ancestor, MemorySessionRegistry};
        use ro_tools_linux::capture_process_identity;

        let process = GameProcessHandle::new();
        let reservation = launch(&process, "first");
        let registry = MemorySessionRegistry::new();
        let identity = capture_process_identity(std::process::id()).expect("self");
        let lease = registry
            .register(identity, launcher_memory_ancestor())
            .expect("register");
        let runtime = ClientRuntimeGuard {
            memory: Some(lease),
            memory_access: Some(MemoryAccess::ProcessVmReadv),
            profile_memory: Some(ProfileMemory::NotConfigured),
            ..ClientRuntimeGuard::fixture()
        };
        process
            .mark_running(reservation, identity, runtime, "plan-a".into(), None)
            .expect("running");
        let new_lease = registry
            .register(identity, launcher_memory_ancestor())
            .expect("reregister");
        assert!(process.replace_running(
            reservation,
            identity,
            identity,
            new_lease,
            MemoryAccess::ProcMem,
            ProfileMemory::Valid,
        ));
        let snapshot = process.snapshot_for(reservation).expect("snapshot");
        assert_eq!(snapshot.memory_access, Some(MemoryAccess::ProcMem));
        assert_eq!(snapshot.profile_memory, Some(ProfileMemory::Valid));
    }

    #[test]
    fn tools_require_one_running_client_from_the_selected_server() {
        let process = GameProcessHandle::new();
        let reservation = process
            .begin_launch("first".into(), "sakura".into(), "Sakura".into())
            .unwrap();
        process
            .mark_running(
                reservation,
                identity(42),
                fixture_runtime(),
                "plan-a".into(),
                None,
            )
            .unwrap();

        assert_eq!(process.sole_running_pid_for("sakura").unwrap(), 42);
        assert!(process.sole_running_pid_for("other").is_err());
    }
}
