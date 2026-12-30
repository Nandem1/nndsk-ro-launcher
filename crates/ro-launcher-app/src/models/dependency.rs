pub use ro_tools_linux::{InputAccess, InputStep};

#[derive(Debug, Clone)]
pub struct RuntimeCheck {
    pub id: String,
    pub severity: RuntimeCheckSeverity,
    pub message: String,
    pub remediation: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeCheckSeverity {
    Ok,
    Warning,
    Error,
    Pending,
}

pub struct DependencyStatus {
    pub audio_warning: Option<String>,
    /// The combat tools' permissions. They belong to the computer, not to the server's environment.
    pub input: InputAccess,
    pub prefix_warning: Option<String>,
    pub runner_kind: String,
    pub runner_warning: Option<String>,
    pub prefix_path: String,
    pub prefix_scope: String,
    pub ready_to_launch: bool,
    pub can_setup: bool,
    pub can_reset: bool,
    pub checks: Vec<RuntimeCheck>,
    pub environment: Option<super::environment::EnvironmentAssessment>,
}
