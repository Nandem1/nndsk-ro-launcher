//! Dominio tipado del runtime. Autoridad de la identidad de prefix y del entorno gráfico.

mod apply;
mod compatibility;
mod context;
mod encode;
mod environment;
mod fingerprint;
mod host_gpu;
mod identity;
mod inspection;
mod managed_identity;
mod material;
mod model;
mod observation;
mod observation_store;
mod probe;
mod resolver;
mod runtime_fingerprint;
mod session_anchor;

pub(crate) use apply::{
    apply_graphics_environment_to_invocation, resolve_operational_plan,
    resolve_operational_plan_with_profile, InvocationPlan, OperationalRuntimeInput,
};
pub(crate) use compatibility::{
    assess_compatibility, gepard_runtime_check, gepard_subject_warnings, AssessedRuntime,
};
pub(crate) use context::*;
pub(crate) use environment::GraphicsEnvironmentError;
#[cfg(test)]
pub(crate) use identity::{
    resolve_installation_prefix_binding, resolve_prefix_binding, PrefixBinding,
};
pub(crate) use identity::{resolve_prefix_binding_for_managed_descriptor_id, PrefixIdentityStatus};
pub(crate) use inspection::inspect_subject;
pub(crate) use model::InvocationTarget;
pub(crate) use model::{DxvkProvision, RuntimePlan, RuntimeProfile, MANAGED_DXVK_COMPONENT};
pub(crate) use observation::{
    classify_run_outcome, runtime_observe_enabled, OutcomeInput, PlanAvailability, RunOutcome,
    StartupFailureClass,
};
pub(crate) use observation_store::{
    count_observations, delete_observations, enqueue_persist_finished, enqueue_persist_started,
    enqueue_persist_unreached, export_observations, new_observation_id, ObservationFinishedPayload,
    ObservationStartedPayload,
};
#[cfg(test)]
pub(crate) use probe::probe_runner;
pub(crate) use resolver::DgVoodooState;
pub(crate) use session_anchor::{
    runtime_anchor_for_operation, session_anchor_unavailable, SessionAnchorV2,
};

#[cfg(test)]
pub(crate) use session_anchor::session_anchor_from_context;

pub(crate) fn operational_session_anchor(
    ctx: &crate::tools::runtime::WineContext,
    plan: Option<&model::RuntimePlan>,
) -> SessionAnchorV2 {
    // The plan already carries webview2_required, which the runtime fingerprint includes.
    match plan {
        Some(plan) => runtime_anchor_for_operation(plan, &ctx.identity),
        None => session_anchor_unavailable(),
    }
}
