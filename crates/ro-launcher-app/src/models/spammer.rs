use ro_tools_core::SpammerConfig;

#[derive(Debug, Clone, PartialEq)]
pub struct SpammerStatusEvent {
    pub active: bool,
    pub effective_delay_ms: u64,
    pub armed: bool,
    pub spamming: bool,
    pub key: String,
    pub delay_ms: u64,
    pub cycle_count: u64,
    pub error: Option<String>,
    /// Modo de equipo activo del gear switch: "atk", "def" o None si está desactivado.
    pub gear_mode: Option<String>,
    /// Shift sintético retenido por un trigger de Sharp Shooting/FAS.
    pub shift_active: bool,
}

impl Default for SpammerStatusEvent {
    fn default() -> Self {
        Self {
            active: false,
            effective_delay_ms: SpammerConfig::default().delay_ms,
            armed: false,
            spamming: false,
            key: String::new(),
            delay_ms: SpammerConfig::default().delay_ms,
            cycle_count: 0,
            error: None,
            gear_mode: None,
            shift_active: false,
        }
    }
}
