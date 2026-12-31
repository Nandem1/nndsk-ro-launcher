//! The managed folders depend on `HOME`, so each test runs again in a process with its own.

use super::*;
use crate::models::installation::{InstallationBinding, InstallationStatus};
use crate::tools::prefix_store::{
    isolated_prefix_path_v3, isolated_prefix_root, prefix_path, stored_prefixes,
    write_prefix_manifest, write_prefix_manifest_v3, PrefixFingerprintEnvelope, PrefixManifest,
    PrefixManifestV3, INSTALLATION_MARKER, LEGACY_PREFIX_MARKER, PREFIX_SCHEMA_V3,
    PROVISIONING_MARKER,
};
use crate::tools::runners::{
    managed_proton_path, managed_wine716_path, MANAGED_RUNNER_ID, MANAGED_RUNNER_LABEL,
    MANAGED_WINE716_LABEL, PREVIOUS_MANAGED_RUNNER_ID,
};
use std::fs;
use std::path::PathBuf;

const OWN_HOME: &str = "RO_LAUNCHER_USAGE_TEST_HOME";
const WINE_DIGEST: &str = "b23f2a940a9cb8e5110b0e454ad68a35a22af760c005bcd0ebdf47ab44330270";

/// Runs the rest of `test` in a process of its own. True there; false once it passed.
fn at_home(test: &str) -> bool {
    if std::env::var_os(OWN_HOME).is_some() {
        return true;
    }
    let home =
        std::env::temp_dir().join(format!("ro-launcher-usage-{test}-{}", std::process::id()));
    fs::create_dir_all(&home).unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            &format!("{}::{test}", module_path!().split_once("::").unwrap().1),
        ])
        .env("HOME", &home)
        .env(OWN_HOME, "1")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    fs::remove_dir_all(&home).unwrap();
    assert!(
        output.status.success() && said.contains("1 passed"),
        "{said}"
    );
    false
}

fn server(id: &str, runner: Option<PathBuf>) -> ServerConfig {
    ServerConfig {
        id: id.into(),
        runner: runner.map(|path| path.to_string_lossy().into_owned()),
        ..ServerConfig::new(format!("RO {id}"), "/games/client.exe")
    }
}

fn structure(path: &str) {
    fs::create_dir_all(format!("{path}/drive_c/windows")).unwrap();
    fs::create_dir_all(format!("{path}/dosdevices")).unwrap();
    std::os::unix::fs::symlink("../drive_c", format!("{path}/dosdevices/c:")).unwrap();
    for name in ["system.reg", "user.reg"] {
        fs::write(format!("{path}/{name}"), "reg").unwrap();
    }
}

fn v3(server_id: &str, kind: &str, runner: &Path, digest: &str) -> String {
    let path = isolated_prefix_path_v3(server_id, digest);
    structure(&path);
    let manifest = PrefixManifestV3 {
        schema_version: PREFIX_SCHEMA_V3,
        scope: PrefixScope::Isolated,
        server_id: Some(server_id.into()),
        runner_kind: kind.into(),
        runner_path: runner.to_string_lossy().into_owned(),
        components: Vec::new(),
        prefix_fingerprint: PrefixFingerprintEnvelope {
            schema_version: 1,
            algorithm: "sha256".into(),
            digest: digest.into(),
        },
    };
    write_prefix_manifest_v3(&path, &manifest).unwrap();
    path
}

fn proton(server_id: &str, id: &str) -> String {
    let binding = resolve_prefix_binding_for_managed_descriptor_id(None, id).unwrap();
    let digest = binding.desired_fingerprint.digest.hex_digest();
    let runner = managed_proton_path_for_id(id).unwrap();
    v3(server_id, "proton", &runner, &digest)
}

fn wine(server_id: &str) -> String {
    v3(server_id, "wine", &managed_wine716_path(), WINE_DIGEST)
}

fn v2(server_id: &str, folder: &str, runner: &str) {
    structure(folder);
    let manifest = PrefixManifest {
        schema_version: PREFIX_SCHEMA_VERSION,
        scope: PrefixScope::Isolated,
        server_id: Some(server_id.into()),
        runner_kind: "wine".into(),
        runner_path: runner.into(),
        components: Vec::new(),
    };
    write_prefix_manifest(folder, &manifest).unwrap();
}

fn look(
    servers: &[ServerConfig],
    drafts: &[InstallationDraft],
    games: &[KeptGame],
) -> Vec<StoredEnvironment> {
    let configured = Configured {
        servers,
        drafts,
        games,
        default_runner: "",
    };
    describe(&stored_prefixes().unwrap(), &configured)
}

#[track_caller]
fn usage(found: &[StoredEnvironment], path: &str) -> EnvironmentUse {
    let one = found.iter().find(|one| one.path == path);
    one.unwrap_or_else(|| panic!("{path} is missing"))
        .usage
        .clone()
}

fn is_unverified(usage: EnvironmentUse) -> bool {
    matches!(usage, EnvironmentUse::Unverified(_))
}

/// What the player asked for: the one made to try another runner is told apart, both ways.
#[test]
fn the_runner_a_server_left_behind_is_previous() {
    if !at_home("the_runner_a_server_left_behind_is_previous") {
        return;
    }
    let (now, older) = (
        proton("a", MANAGED_RUNNER_ID),
        proton("a", PREVIOUS_MANAGED_RUNNER_ID),
    );
    let tried = wine("a");
    // Neither the default nor its own: the product's runner.
    for runner in [None, Some(managed_proton_path())] {
        let found = look(&[server("a", runner)], &[], &[]);
        assert_eq!(usage(&found, &now), EnvironmentUse::Current);
        assert_eq!(usage(&found, &older), EnvironmentUse::Previous);
        assert_eq!(usage(&found, &tried), EnvironmentUse::Previous);
        assert_eq!(found[0].path, now, "the current one comes first");
        let names: Vec<_> = found
            .iter()
            .filter_map(|one| one.runner.as_deref())
            .collect();
        assert!(names.contains(&MANAGED_RUNNER_LABEL) && names.contains(&MANAGED_WINE716_LABEL));
    }
    // Which Wine it is would take running it.
    let found = look(&[server("a", Some(managed_wine716_path()))], &[], &[]);
    assert_eq!(usage(&found, &tried), EnvironmentUse::MaybeCurrent);
    assert_eq!(usage(&found, &now), EnvironmentUse::Previous);
}

#[test]
fn a_removed_server_leaves_orphans_and_a_game_inside_is_told() {
    if !at_home("a_removed_server_leaves_orphans_and_a_game_inside_is_told") {
        return;
    }
    let (gone, installed) = (wine("gone"), wine("installed-1"));
    fs::write(format!("{installed}/{INSTALLATION_MARKER}"), "{}").unwrap();
    let draft = InstallationDraft {
        id: "1".into(),
        server_id: "installed-1".into(),
        name: "Un juego".into(),
        installer_path: "/setup.exe".into(),
        destination_path: None,
        runner: "/wine".into(),
        require_webview2: false,
        status: InstallationStatus::Completed,
        binding: Some(InstallationBinding {
            installation_id: "1".into(),
            prefix_path: installed.clone(),
            prefix_fingerprint: WINE_DIGEST.into(),
        }),
        exit_code: Some(0),
        message: None,
    };
    let found = look(&[], &[draft], &[]);
    assert_eq!(usage(&found, &gone), EnvironmentUse::Orphan);
    assert_eq!(usage(&found, &installed), EnvironmentUse::Installation);
    let holds = |found: &[StoredEnvironment], path: &str| {
        found.iter().any(|one| one.path == path && one.holds_game)
    };
    assert!(holds(&found, &installed) && !holds(&found, &gone));
    assert_eq!(found[0].owner.as_deref(), Some("Un juego"));

    let game = KeptGame {
        name: "Otro".into(),
        path: format!("{gone}/drive_c/RO/Ragexe.exe").into(),
    };
    assert!(holds(&look(&[], &[], &[game]), &gone));
}

/// Recovery may bring back an environment that is not the one in use now.
#[test]
fn an_interrupted_preparation_leaves_the_whole_server_unverified() {
    if !at_home("an_interrupted_preparation_leaves_the_whole_server_unverified") {
        return;
    }
    let (now, tried, other) = (proton("a", MANAGED_RUNNER_ID), wine("a"), wine("b"));
    // A rebuild that stopped right after setting the old environment aside.
    let root = PathBuf::from(&tried);
    let name = root.file_name().unwrap().to_str().unwrap();
    let backup = root.with_file_name(format!(".{name}.reset-backup"));
    fs::rename(&root, &backup).unwrap();
    let servers = [server("a", None), server("b", None)];
    let found = look(&servers, &[], &[]);
    assert!(is_unverified(usage(&found, &now)));
    assert_eq!(
        usage(&found, backup.to_str().unwrap()),
        EnvironmentUse::Backup
    );
    assert_eq!(usage(&found, &other), EnvironmentUse::Previous);

    fs::rename(&backup, &root).unwrap();
    let half = isolated_prefix_path_v3("a", &WINE_DIGEST.replace('b', "c"));
    fs::create_dir_all(&half).unwrap();
    fs::write(format!("{half}/{PROVISIONING_MARKER}"), "damaged").unwrap();
    let found = look(&servers, &[], &[]);
    assert_eq!(usage(&found, &half), EnvironmentUse::Unfinished);
    assert!(is_unverified(usage(&found, &now)));
    assert!(is_unverified(usage(&found, &tried)));
}

#[test]
fn what_cannot_be_proved_is_never_called_unused() {
    if !at_home("what_cannot_be_proved_is_never_called_unused") {
        return;
    }
    let root = isolated_prefix_root();
    let at = |name: &str| root.join(name).to_string_lossy().into_owned();
    // A copy keeps the manifest, but not the folder it was made for.
    let copy = at("copy");
    fs::rename(wine("gone"), &copy).unwrap();
    let unknown = at("unknown");
    structure(&unknown);
    let old = at("old");
    structure(&old);
    fs::write(format!("{old}/{LEGACY_PREFIX_MARKER}"), "").unwrap();
    let renamed = isolated_prefix_path_for_runner("a", "/one/wine");
    v2("a", &renamed, "/another/wine");
    let first = isolated_prefix_path("a");
    v2("a", &first, "/one/wine");
    structure(&prefix_path());
    let link = at("link");
    std::os::unix::fs::symlink("/", &link).unwrap();
    fs::create_dir_all(at("empty")).unwrap();
    fs::write(at("file"), "").unwrap();

    let found = look(&[server("a", None)], &[], &[]);
    for path in [&copy, &unknown, &renamed, &link, &prefix_path()] {
        assert!(is_unverified(usage(&found, path)), "{path}");
    }
    assert_eq!(usage(&found, &old), EnvironmentUse::Legacy);
    assert_eq!(usage(&found, &first), EnvironmentUse::Previous);
    assert_eq!(
        found.len(),
        7,
        "an empty folder and a loose file are nothing"
    );
}

#[test]
fn looking_changes_nothing() {
    if !at_home("looking_changes_nothing") {
        return;
    }
    assert!(look(&[server("a", None)], &[], &[]).is_empty());
    proton("a", MANAGED_RUNNER_ID);
    let half = isolated_prefix_path_v3("a", WINE_DIGEST);
    fs::create_dir_all(&half).unwrap();
    fs::write(format!("{half}/{PROVISIONING_MARKER}"), "damaged").unwrap();
    let home = std::env::var("HOME").unwrap();
    let list = || {
        let mut command = std::process::Command::new("find");
        let output = command.args([&home, "-printf", "%p %T@ %s\\n"]).output();
        String::from_utf8(output.unwrap().stdout).unwrap()
    };
    let before = list();
    assert_eq!(look(&[server("a", None)], &[], &[]).len(), 2);
    assert_eq!(list(), before);
}
