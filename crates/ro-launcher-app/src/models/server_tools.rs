#[derive(Clone)]
pub struct ToolInfo {
    pub found: bool,
    pub path: Option<String>,
    pub label: Option<String>,
}

#[derive(Clone)]
pub struct DgVoodooStatus {
    pub cpl: ToolInfo,
    pub d3dimm_dll: ToolInfo,
    pub ddraw_dll: ToolInfo,
    pub conf: ToolInfo,
    pub configured: bool,
    pub needs_install: bool,
    pub can_auto_install: bool,
    pub can_uninstall: bool,
    pub issues: Vec<String>,
}

#[derive(Clone, Default)]
pub struct ClientDiagnostics {
    pub architecture: Option<String>,
    pub graphics_apis: Vec<String>,
    pub webview2_required: bool,
    pub gepard_present: bool,
    pub gameguard_present: bool,
    pub warnings: Vec<String>,
}

#[derive(Clone)]
pub struct ServerToolsStatus {
    pub game_dir: String,
    pub open_setup: ToolInfo,
    pub patcher: ToolInfo,
    pub dgvoodoo: DgVoodooStatus,
    pub diagnostics: ClientDiagnostics,
}
