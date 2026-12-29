use crate::application::Application;
use crate::models::settings::AppSettings;

pub async fn load_settings(state: &Application) -> Result<AppSettings, String> {
    let settings = state.settings.load(&state.notices)?;
    state.presence.set_enabled(settings.rich_presence_enabled);
    Ok(settings)
}

pub async fn save_settings(state: &Application, settings: AppSettings) -> Result<(), String> {
    state.settings.save(&settings)?;
    state.presence.set_enabled(settings.rich_presence_enabled);
    Ok(())
}
