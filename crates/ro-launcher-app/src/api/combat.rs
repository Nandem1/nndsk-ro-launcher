//! What a window needs to keep AutoPot, AutoBuff and Spammer in step with the game being played.

use ro_tools_core::{AutobuffConfig, AutopotConfig, SpammerConfig};

use crate::application::Application;
use crate::host::AppHost;
use crate::models::game_client::GameClientStatus;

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

/// Which tools have a live session, whatever the window believes.
pub async fn running_tools(state: &Application) -> Vec<CombatTool> {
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
    let same_client = matches!(
        state.game.snapshots().as_deref(),
        Ok([client]) if client.client_id == changes.client_id
            && client.status == GameClientStatus::Running
    );
    if !same_client {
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
