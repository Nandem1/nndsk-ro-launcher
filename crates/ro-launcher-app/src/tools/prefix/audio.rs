use crate::host::AppHost;

use std::path::Path;

use crate::tools::runner_sessions::RunnerOperation;
use crate::utils::emit_log;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioDriver {
    Pulse,
    Alsa,
    None,
}

impl AudioDriver {
    pub fn as_str(self) -> &'static str {
        match self {
            AudioDriver::Pulse => "pulse",
            AudioDriver::Alsa => "alsa",
            AudioDriver::None => "none",
        }
    }

    pub fn as_reg_value(self) -> Option<&'static str> {
        match self {
            AudioDriver::None => None,
            driver => Some(driver.as_str()),
        }
    }
}

pub fn lib32_pulse_available() -> bool {
    Path::new("/usr/lib32/libpulse.so.0").exists()
}

pub fn lib32_alsa_available() -> bool {
    Path::new("/usr/lib32/libasound.so.2").exists()
}

pub fn pulse_session_socket_available() -> bool {
    if let Ok(xdg) = std::env::var("XDG_RUNTIME_DIR") {
        if Path::new(&format!("{xdg}/pulse/native")).exists() {
            return true;
        }
    }
    false
}

pub fn pipewire_alsa_shim_available() -> bool {
    Path::new("/etc/alsa/conf.d/50-pipewire.conf").exists()
}

pub fn desktop_audio_session_active() -> bool {
    pulse_session_socket_available() || pipewire_alsa_shim_available()
}

pub fn recommended_driver() -> AudioDriver {
    if lib32_pulse_available() {
        AudioDriver::Pulse
    } else if lib32_alsa_available() {
        AudioDriver::Alsa
    } else {
        AudioDriver::None
    }
}

/// What to install for Wine to have sound; nothing if it can already play it.
pub fn missing_libraries() -> Option<String> {
    (recommended_driver() == AudioDriver::None).then(|| {
        "Sin librerías de audio 32-bit. Instala lib32-libpulse o lib32-alsa-lib.".to_string()
    })
}

fn read_current_driver_from_registry(prefix_path: &str) -> Option<AudioDriver> {
    let registry = std::fs::read_to_string(Path::new(prefix_path).join("user.reg")).ok()?;
    let mut in_drivers = false;
    for line in registry.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_drivers = trimmed.starts_with(r"[Software\\Wine\\Drivers]");
            continue;
        }
        if !in_drivers {
            continue;
        }
        let Some(value) = trimmed.strip_prefix(r#""Audio"="#) else {
            continue;
        };
        let value = value.trim_matches('"');
        return match value.to_ascii_lowercase().as_str() {
            "pulse" => Some(AudioDriver::Pulse),
            "alsa" => Some(AudioDriver::Alsa),
            _ => None,
        };
    }
    None
}

async fn set_audio_driver(op: &RunnerOperation, driver: AudioDriver) -> Result<(), String> {
    let value = driver
        .as_reg_value()
        .ok_or_else(|| "No hay driver de audio disponible".to_string())?;

    let ctx = op.ctx();
    op.run_ok(
        ctx.resolved.builtin_invocation(
            &ctx.prefix,
            "reg",
            [
                "add",
                r"HKCU\Software\Wine\Drivers",
                "/v",
                "Audio",
                "/t",
                "REG_SZ",
                "/d",
                value,
                "/f",
            ],
        )?,
        "Error al configurar audio",
    )
    .await?;

    if !wait_user_reg_driver(&ctx.prefix, driver) {
        return Err("No se pudo confirmar el driver de audio en user.reg".to_string());
    }
    Ok(())
}

fn wait_user_reg_driver(prefix_path: &str, driver: AudioDriver) -> bool {
    for _ in 0..10 {
        if read_current_driver_from_registry(prefix_path) == Some(driver) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    false
}

pub async fn ensure_audio_driver(app: &AppHost, op: &RunnerOperation) -> Result<(), String> {
    let current = read_current_driver_from_registry(&op.ctx().prefix);

    match (recommended_driver(), current) {
        (AudioDriver::None, _) => {
            if let Some(message) = missing_libraries() {
                emit_log(app, message);
            }
        }
        (AudioDriver::Pulse, Some(AudioDriver::Alsa)) => {
            emit_log(app, "Audio: ALSA (configurado manualmente)");
        }
        (AudioDriver::Pulse, None) => {
            set_audio_driver(op, AudioDriver::Pulse).await?;
            emit_log(app, "Audio configurado: PulseAudio");
        }
        (AudioDriver::Alsa, current) if current != Some(AudioDriver::Alsa) => {
            set_audio_driver(op, AudioDriver::Alsa).await?;
            emit_log(
                app,
                if desktop_audio_session_active() {
                    "Audio configurado: ALSA (PipeWire)"
                } else {
                    "Audio configurado: ALSA"
                },
            );
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alsa_only_backend_is_ok_without_warning() {
        if lib32_alsa_available() && !lib32_pulse_available() {
            assert!(missing_libraries().is_none());
            assert_eq!(recommended_driver(), AudioDriver::Alsa);
        }
    }

    #[test]
    fn missing_libs_is_not_ok() {
        if lib32_alsa_available() || lib32_pulse_available() {
            return;
        }
        assert!(missing_libraries().is_some());
    }

    #[test]
    fn parses_audio_driver_from_user_registry_without_running_wine() {
        let dir =
            std::env::temp_dir().join(format!("ro-launcher-audio-registry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("user.reg"),
            "WINE REGISTRY Version 2\n\n[Software\\\\Wine\\\\Drivers] 1\n\"Audio\"=\"pulse\"\n",
        )
        .unwrap();
        assert_eq!(
            read_current_driver_from_registry(dir.to_str().unwrap()),
            Some(AudioDriver::Pulse)
        );
        assert!(wait_user_reg_driver(
            dir.to_str().unwrap(),
            AudioDriver::Pulse
        ));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
