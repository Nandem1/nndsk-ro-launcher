use std::ffi::OsStr;
use std::ffi::OsString;

use crate::tools::runners::{ProcessEnv, RunnerInvocation};
use crate::tools::runtime::WineContext;

use super::environment::{EnvironmentChange, GraphicsEnvironment, GraphicsEnvironmentError};
use super::model::{
    GraphicsProfile, InvocationTarget, RunnerSelectionSource, RuntimePlan, RuntimeProfile,
};
use super::resolver::{
    profile_from_legacy, resolve_runtime, DgVoodooState, LegacyProfileInput,
    RuntimeResolutionError, RuntimeResolutionInput,
};

pub(crate) struct OperationalRuntimeInput<'a> {
    pub server_runner: Option<&'a str>,
    pub default_runner: Option<&'a str>,
    pub context: &'a WineContext,
    pub dgvoodoo: DgVoodooState,
    pub webview2_required: bool,
}

pub(crate) fn resolve_operational_plan(
    input: OperationalRuntimeInput<'_>,
) -> Result<RuntimePlan, RuntimeResolutionError> {
    resolve_operational_plan_with_profile(input).map(|(_, plan)| plan)
}

pub(crate) fn resolve_operational_plan_with_profile(
    input: OperationalRuntimeInput<'_>,
) -> Result<(RuntimeProfile, RuntimePlan), RuntimeResolutionError> {
    let profile = profile_from_legacy(LegacyProfileInput {
        server_runner: input.server_runner,
        default_runner: input.default_runner,
        resolved: &input.context.resolved,
        dgvoodoo: input.dgvoodoo,
    })?;
    let plan = resolve_runtime(RuntimeResolutionInput {
        profile: profile.clone(),
        resolved: &input.context.resolved,
        prefix: input.context.location.clone(),
        probe: input.context.probe.clone(),
        dgvoodoo: input.dgvoodoo,
        webview2_required: input.webview2_required,
    })?;
    Ok((profile, plan))
}

/// What a plan chose, in the words the observations are kept with.
pub(crate) struct PlanSummary {
    pub selection_source: &'static str,
    pub graphics_profile: &'static str,
    pub dxvk_provider: &'static str,
    pub dxvk_component_id: String,
}

pub(crate) fn plan_summary(profile: &RuntimeProfile, plan: &RuntimePlan) -> PlanSummary {
    let provider = plan.graphics().dxvk_provider();
    PlanSummary {
        selection_source: selection_source_label(profile.selection_source()),
        graphics_profile: graphics_profile_label(profile.graphics()),
        dxvk_provider: dxvk_provider_label(provider),
        dxvk_component_id: provider.component_id().to_string(),
    }
}

fn selection_source_label(source: RunnerSelectionSource) -> &'static str {
    match source {
        RunnerSelectionSource::ServerOverride => "serverOverride",
        RunnerSelectionSource::GlobalSetting => "globalSetting",
        RunnerSelectionSource::ProductDefault => "productDefault",
    }
}

fn graphics_profile_label(profile: GraphicsProfile) -> &'static str {
    match profile {
        GraphicsProfile::Dxvk => "dxvk",
        GraphicsProfile::DgVoodooDxvk => "dgVoodooDxvk",
    }
}

fn dxvk_provider_label(provider: &super::model::DxvkProvider) -> &'static str {
    match provider.kind_label() {
        "runner-owned" => "runnerOwned",
        "managed-prefix" => "managedPrefix",
        "winetricks-prefix" => "winetricksPrefix",
        _ => "unknown",
    }
}

pub(crate) struct InvocationPlan<'a> {
    pub target: InvocationTarget,
    pub plan: &'a RuntimePlan,
}

impl InvocationPlan<'_> {
    pub fn environment(&self) -> Result<GraphicsEnvironment, GraphicsEnvironmentError> {
        self.plan
            .graphics()
            .environment_for(self.target, self.plan.prefix())
    }
}

const GUARDED_ENV_KEYS: &[&str] = &[
    "WINEDLLOVERRIDES",
    "WINE_LARGE_ADDRESS_AWARE",
    "DXVK_CONFIG_FILE",
    "DXVK_LOG_PATH",
    "DXVK_STATE_CACHE_PATH",
];

pub(crate) fn apply_graphics_environment<E: ProcessEnv>(
    env: &mut E,
    graphics: &GraphicsEnvironment,
) {
    env.unset_env("WINEDLLOVERRIDES");
    for (key, contribution) in graphics.variables.changes() {
        match &contribution.change {
            EnvironmentChange::Set(value) => env.set_env(key, value),
            EnvironmentChange::Unset => env.unset_env(key),
        }
    }
    let rendered = graphics.dll_overrides.render_wine();
    if !rendered.is_empty() {
        env.set_env("WINEDLLOVERRIDES", rendered);
    }
}

pub(crate) fn apply_graphics_environment_to_invocation(
    invocation: &mut RunnerInvocation,
    graphics: &GraphicsEnvironment,
) -> Result<(), GraphicsEnvironmentError> {
    let expected = expected_guarded_values(graphics)?;
    for key in GUARDED_ENV_KEYS {
        let existing = invocation_env_value(invocation, key);
        if let Some(existing) = existing {
            let expected_value = expected.get(*key).and_then(|value| value.as_ref());
            if expected_value != Some(&existing) {
                return Err(GraphicsEnvironmentError::EnvironmentConflict(
                    super::environment::EnvironmentConflict {
                        key: (*key).to_string(),
                    },
                ));
            }
        }
    }
    apply_graphics_environment(invocation, graphics);
    Ok(())
}

fn expected_guarded_values(
    graphics: &GraphicsEnvironment,
) -> Result<std::collections::BTreeMap<String, Option<OsString>>, GraphicsEnvironmentError> {
    let mut expected = std::collections::BTreeMap::new();
    for key in GUARDED_ENV_KEYS {
        if *key == "WINEDLLOVERRIDES" {
            let rendered = graphics.dll_overrides.render_wine();
            expected.insert(
                key.to_string(),
                if rendered.is_empty() {
                    None
                } else {
                    Some(OsString::from(rendered))
                },
            );
            continue;
        }
        let value = match graphics.variables.changes().get(*key) {
            None => None,
            Some(contribution) => match &contribution.change {
                EnvironmentChange::Set(value) => Some(value.clone()),
                EnvironmentChange::Unset => None,
            },
        };
        expected.insert((*key).to_string(), value);
    }
    Ok(expected)
}

fn invocation_env_value(invocation: &RunnerInvocation, key: &str) -> Option<OsString> {
    let key_os = OsStr::new(key);
    invocation
        .env
        .iter()
        .rev()
        .find(|(existing, _)| existing == key_os)
        .and_then(|(_, value)| value.clone())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::tools::prefix_store::{PrefixLocation, PrefixScope};
    use crate::tools::runners::RunnerInvocation;
    use crate::tools::runtime::model::{
        ArtifactId, ComponentId, ComponentProvenance, DgVoodooOverlayPlan, DxvkProvider,
        GraphicsPlan, LegacyUnpinned,
    };
    use crate::tools::runtime::MANAGED_DXVK_COMPONENT;

    #[derive(Default)]
    struct EnvCapture {
        values: BTreeMap<String, Option<OsString>>,
    }

    impl ProcessEnv for EnvCapture {
        fn set_env(&mut self, key: impl AsRef<OsStr>, val: impl AsRef<OsStr>) {
            self.values.insert(
                key.as_ref().to_string_lossy().to_string(),
                Some(val.as_ref().to_os_string()),
            );
        }

        fn unset_env(&mut self, key: impl AsRef<OsStr>) {
            self.values
                .insert(key.as_ref().to_string_lossy().to_string(), None);
        }
    }

    fn prefix_location(path: &str) -> PrefixLocation {
        PrefixLocation {
            path: path.to_string(),
            scope: PrefixScope::Isolated,
            managed: true,
            server_id: Some("fixture".to_string()),
        }
    }

    fn overlay() -> DgVoodooOverlayPlan {
        DgVoodooOverlayPlan {
            provenance: ComponentProvenance::BundledResource {
                resource_id: "bundled/dgvoodoo".to_string(),
            },
            component_id: ComponentId::new("game-dir/dgvoodoo").unwrap(),
        }
    }

    fn managed_dxvk() -> DxvkProvider {
        DxvkProvider::managed_prefix(ArtifactId::new(MANAGED_DXVK_COMPONENT).expect("artifact id"))
    }

    fn managed_dgvoodoo_plan() -> GraphicsPlan {
        GraphicsPlan::dgvoodoo_dxvk(overlay(), managed_dxvk())
    }

    fn wine_override_claims(capture: &EnvCapture) -> BTreeMap<String, String> {
        let Some(value) = capture
            .values
            .get("WINEDLLOVERRIDES")
            .and_then(|value| value.as_ref())
        else {
            return BTreeMap::new();
        };
        value
            .to_string_lossy()
            .split(';')
            .filter(|entry| !entry.is_empty())
            .map(|entry| {
                let (name, order) = entry
                    .split_once('=')
                    .expect("override entry must contain '='");
                (name.to_string(), order.to_string())
            })
            .collect()
    }

    #[test]
    fn structured_env_matches_contract_fixture_for_game_and_maintenance() {
        let fixture = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../contract-fixtures/runtime-graphics-env-v1.json"
        ))
        .expect("fixture");
        let parsed: serde_json::Value = serde_json::from_str(&fixture).expect("json");
        let prefix = prefix_location("/tmp/prefix");
        let plan = managed_dgvoodoo_plan();
        for (target, key) in [
            (InvocationTarget::Game, "managedDxvkWithOverlay"),
            (
                InvocationTarget::MaintenancePatcher,
                "managedDxvkMaintenancePatcher",
            ),
        ] {
            let expected = parsed[key].as_object().expect("object");
            let structured = plan
                .environment_for(target, &prefix)
                .expect("structured environment");
            let mut capture = EnvCapture::default();
            apply_graphics_environment(&mut capture, &structured);
            let claims = wine_override_claims(&capture);
            assert_eq!(claims.len(), expected.len(), "target {:?}", target);
            for (dll, order) in &claims {
                assert_eq!(
                    expected.get(dll).and_then(|v| v.as_str()),
                    Some(order.as_str())
                );
            }
        }
    }

    /// Exact environment of every target and DXVK provider. These literals were produced by the
    /// retired builder, so they pin the behavior validated with real clients.
    #[test]
    fn every_target_keeps_the_validated_environment() {
        const DXVK: [&str; 5] = ["d3d10core", "d3d11", "d3d8", "d3d9", "dxgi"];
        const OVERLAY: [&str; 2] = ["d3dimm", "ddraw"];
        let prefix = prefix_location("/tmp/prefix");
        let runner_dxvk = || DxvkProvider::runner_owned(ComponentId::new("runner/dxvk").unwrap());
        let winetricks_dxvk = || {
            DxvkProvider::winetricks_prefix(ComponentProvenance::LegacyUnpinned(LegacyUnpinned {
                recipe_id: "winetricks/dxvk-legacy-unpinned".to_string(),
            }))
        };
        for (provider, managed) in [
            (managed_dxvk(), true),
            (runner_dxvk(), false),
            (winetricks_dxvk(), false),
        ] {
            for with_overlay in [true, false] {
                let plan = if with_overlay {
                    GraphicsPlan::dgvoodoo_dxvk(overlay(), provider.clone())
                } else {
                    GraphicsPlan::dxvk(provider.clone())
                };
                for (target, accepts_overlay) in [
                    (InvocationTarget::Game, true),
                    (InvocationTarget::LaunchPatcher, true),
                    (InvocationTarget::MaintenancePatcher, false),
                    (InvocationTarget::OpenSetup, true),
                    (InvocationTarget::GraphicsControlPanel, true),
                    (InvocationTarget::Installer, false),
                ] {
                    let label = format!("{provider:?} overlay={with_overlay} {target:?}");
                    let mut capture = EnvCapture::default();
                    apply_graphics_environment(
                        &mut capture,
                        &plan.environment_for(target, &prefix).expect("environment"),
                    );

                    let mut dlls: Vec<&str> = Vec::new();
                    if managed {
                        dlls.extend(DXVK);
                    }
                    if with_overlay && accepts_overlay {
                        dlls.extend(OVERLAY);
                    }
                    let expected_claims: BTreeMap<_, _> = dlls
                        .into_iter()
                        .map(|dll| (dll.to_string(), "n,b".to_string()))
                        .collect();
                    assert_eq!(wine_override_claims(&capture), expected_claims, "{label}");
                    if expected_claims.is_empty() {
                        // Explicitly removed, so an inherited value cannot reach the runner.
                        assert_eq!(
                            capture.values.get("WINEDLLOVERRIDES"),
                            Some(&None),
                            "{label}"
                        );
                    }

                    let variables: BTreeMap<_, _> = capture
                        .values
                        .iter()
                        .filter(|(key, _)| *key != "WINEDLLOVERRIDES")
                        .map(|(key, value)| {
                            let value = value
                                .as_ref()
                                .map(|value| value.to_string_lossy().to_string());
                            (key.as_str(), value)
                        })
                        .collect();
                    let mut expected = BTreeMap::from([("WINE_LARGE_ADDRESS_AWARE", "1")]);
                    if managed {
                        expected.extend([
                            (
                                "DXVK_CONFIG_FILE",
                                "/tmp/prefix/.ro-launcher-dxvk/dxvk.conf",
                            ),
                            ("DXVK_LOG_PATH", "/tmp/prefix/.ro-launcher-dxvk/logs"),
                            (
                                "DXVK_STATE_CACHE_PATH",
                                "/tmp/prefix/.ro-launcher-dxvk/cache",
                            ),
                        ]);
                    }
                    let expected: BTreeMap<_, _> = expected
                        .into_iter()
                        .map(|(key, value)| (key, Some(value.to_string())))
                        .collect();
                    assert_eq!(variables, expected, "{label}");
                }
            }
        }
    }

    #[test]
    fn conflicting_wine_overrides_are_rejected_before_apply() {
        let prefix = prefix_location("/tmp/prefix");
        let graphics = managed_dgvoodoo_plan()
            .environment_for(InvocationTarget::Game, &prefix)
            .expect("environment");
        let mut invocation = RunnerInvocation {
            program: std::path::PathBuf::from("/usr/bin/wine"),
            args: vec![],
            cwd: std::path::PathBuf::from("/game"),
            env: vec![(
                OsString::from("WINEDLLOVERRIDES"),
                Some(OsString::from("d3d9=b")),
            )],
        };
        assert!(apply_graphics_environment_to_invocation(&mut invocation, &graphics).is_err());
    }
}
