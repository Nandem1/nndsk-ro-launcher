pub use ro_tools_linux::{InputAccess, InputStep};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeCheck {
    pub id: String,
    pub severity: RuntimeCheckSeverity,
    pub message: String,
    pub remediation: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RuntimeCheckSeverity {
    Ok,
    Warning,
    Error,
    Pending,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DependencyStatus {
    pub audio_warning: Option<String>,
    /// The combat tools' permissions. They belong to the computer, not to the server's environment.
    #[serde(skip)]
    pub input: InputAccess,
    pub prefix_ok: bool,
    pub prefix_warning: Option<String>,
    pub runner_kind: String,
    pub runner_ok: bool,
    pub runner_warning: Option<String>,
    pub prefix_path: String,
    pub prefix_scope: String,
    pub ready_to_launch: bool,
    pub can_setup: bool,
    pub can_reset: bool,
    pub checks: Vec<RuntimeCheck>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment: Option<super::environment::EnvironmentAssessment>,
}
