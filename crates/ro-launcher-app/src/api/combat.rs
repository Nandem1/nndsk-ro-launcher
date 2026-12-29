//! What a window needs to keep AutoPot, AutoBuff and Spammer in step with the game being played.

use ro_tools_core::{AutobuffConfig, AutopotConfig, SpammerConfig};

use crate::application::Application;
use crate::host::AppHost;
use crate::models::game_client::{GameClientSnapshot, GameClientStatus};
use crate::models::server::ServerConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombatTool {
    Autopot,
    Autobuff,
    Spammer,
}

/// New settings for the tools acting on one client.
#[derive(Debug, Default, Clone)]
pub struct ToolChanges {
    pub client_id: String,
    pub autopot: Option<AutopotConfig>,
    pub autobuff: Option<AutobuffConfig>,
    pub spammer: Option<SpammerConfig>,
}

/// The open clients and the tools with a live session, both from the same moment.
pub async fn playing_now(
    state: &Application,
) -> Result<(Vec<GameClientSnapshot>, Vec<CombatTool>), String> {
    // Not under `tool_lifecycle`: closing a game holds it for seconds, and the window must show
    // that it is closing. Looking again until the clients did not change gives the same answer.
    let mut clients = state.game.snapshots()?;
    loop {
        let running = running_tools(state).await;
        let after = state.game.snapshots()?;
        let same = clients
            .iter()
            .map(|client| &client.client_id)
            .eq(after.iter().map(|client| &client.client_id));
        if same {
            return Ok((after, running));
        }
        clients = after;
    }
}

async fn running_tools(state: &Application) -> Vec<CombatTool> {
    let mut running = Vec::new();
    if state.autopot.is_running().await {
        running.push(CombatTool::Autopot);
    }
    if state.autobuff.is_running().await {
        running.push(CombatTool::Autobuff);
    }
    if state.spammer.is_running().await {
        running.push(CombatTool::Spammer);
    }
    running
}

/// Under `tool_lifecycle`: a request only acts on the client it was made for.
fn is_sole_client(state: &Application, client_id: &str) -> bool {
    matches!(
        state.game.snapshots().as_deref(),
        Ok([client]) if client.client_id == client_id
            && client.status == GameClientStatus::Running
    )
}

pub async fn start_tool(
    app: AppHost,
    state: &Application,
    client_id: &str,
    tool: CombatTool,
    server: ServerConfig,
) -> Result<(), String> {
    let _tool_lifecycle = state.tool_lifecycle.lock().await;
    if !is_sole_client(state, client_id) {
        return Err("Ese juego ya no está abierto".into());
    }
    match tool {
        CombatTool::Autopot => super::autopot::start_autopot_locked(app, state, server).await,
        CombatTool::Autobuff => super::autobuff::start_autobuff_locked(app, state, server).await,
        CombatTool::Spammer => super::spammer::start_spammer_locked(app, state, server).await,
    }
}

/// Closing a game already stops its tools, so there is nothing to do once it is gone.
pub async fn stop_tool(
    state: &Application,
    client_id: &str,
    tool: CombatTool,
) -> Result<(), String> {
    let _tool_lifecycle = state.tool_lifecycle.lock().await;
    if !is_sole_client(state, client_id) {
        return Ok(());
    }
    match tool {
        CombatTool::Autopot => state.autopot.stop().await,
        CombatTool::Autobuff => state.autobuff.stop().await,
        CombatTool::Spammer => state.spammer.stop().await,
    }
}

/// Hands new settings to the tools that are running. Never starts one, and does nothing if the
/// game they were meant for is no longer the one being played: that was decided when the player
/// made the change, and by now another game may be open. Returns the tools that kept their previous
/// settings, and why.
pub async fn update_running_tools(
    app: AppHost,
    state: &Application,
    changes: ToolChanges,
) -> Vec<(CombatTool, String)> {
    let _tool_lifecycle = state.tool_lifecycle.lock().await;
    if !is_sole_client(state, &changes.client_id) {
        return Vec::new();
    }
    let mut failures = Vec::new();
    let mut note = |tool, result: Result<(), String>| {
        failures.extend(result.err().map(|error| (tool, error)));
    };
    if let Some(config) = changes.autopot {
        if state.autopot.is_running().await {
            note(
                CombatTool::Autopot,
                super::update_autopot_config(state, config),
            );
        }
    }
    if let Some(config) = changes.autobuff {
        if state.autobuff.is_running().await {
            note(
                CombatTool::Autobuff,
                super::update_autobuff_config(state, config),
            );
        }
    }
    if let Some(config) = changes.spammer {
        if state.spammer.is_running().await {
            // Restarting with no keys is refused, which would leave the old key armed.
            let result = if config.keys.is_empty() {
                state.spammer.stop().await
            } else {
                crate::tools::spammer::start_session(
                    app,
                    &state.spammer,
                    state.input.clone(),
                    config,
                )
                .await
            };
            note(CombatTool::Spammer, result);
        }
    }
    failures
}
