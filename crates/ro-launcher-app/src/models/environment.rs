//! Versioned UI contract. Capability observations never change runner/prefix identity.

use super::dependency::RuntimeCheckSeverity;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvironmentDomain {
    System,
    Tools,
    Runner,
    Prefix,
    Graphics,
    Feature,
    Compatibility,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvironmentIntent {
    Launch,
    Prepare,
    Rebuild,
    Feature,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchReadiness {
    Ready,
    NeedsPreparation,
    Blocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostFamily {
    Arch,
    Other,
}

#[derive(Debug, Clone)]
pub enum EnvironmentAction {
    Recheck,
    Prepare,
    HostGuide {
        family: HostFamily,
        packages: Vec<String>,
    },
}

#[derive(Debug, Clone)]
pub struct EnvironmentIssue {
    pub code: String,
    pub domain: EnvironmentDomain,
    pub severity: RuntimeCheckSeverity,
    pub affects: Vec<EnvironmentIntent>,
    pub title: String,
    pub message: String,
    pub remediation: Option<String>,
}

#[derive(Debug, Clone)]
pub struct EnvironmentAssessment {
    pub launch: LaunchReadiness,
    pub issues: Vec<EnvironmentIssue>,
    pub actions: Vec<EnvironmentAction>,
}
