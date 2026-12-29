use crate::models::settings::AppSettings;
use crate::state::{GameState, SettingsRepository, StorageNotices};

pub async fn load_settings(
    repository: &SettingsRepository,
    notices: &StorageNotices,
    state: &GameState,
) -> Result<AppSettings, String> {
    let settings = repository.load(notices)?;
    state.presence.set_enabled(settings.rich_presence_enabled);
    Ok(settings)
}

pub async fn save_settings(
    repository: &SettingsRepository,
    state: &GameState,
    settings: AppSettings,
) -> Result<(), String> {
    repository.save(&settings)?;
    state.presence.set_enabled(settings.rich_presence_enabled);
    Ok(())
}
