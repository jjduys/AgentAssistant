//! 数据根解析：`--data-dir` > `AGENTASSISTANT_RS_HOME` > 平台默认（用户故事 68、70）。

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use agentassistant_core::DataRoot;

#[test]
fn cli_data_dir_wins_over_env_and_default() {
    let root = DataRoot::resolve(
        Some(Path::new("/tmp/cli-root")),
        Some(OsStr::new("/tmp/env-root")),
        Some(Path::new("/Users/someone")),
    )
    .unwrap();
    assert_eq!(root.path(), Path::new("/tmp/cli-root"));
}

#[test]
fn env_var_wins_over_platform_default() {
    let root = DataRoot::resolve(
        None,
        Some(OsStr::new("/tmp/env-root")),
        Some(Path::new("/Users/someone")),
    )
    .unwrap();
    assert_eq!(root.path(), Path::new("/tmp/env-root"));
}

#[test]
fn empty_env_var_is_treated_as_unset() {
    let home = Path::new("/Users/someone");
    let with_empty_env = DataRoot::resolve(None, Some(OsStr::new("")), Some(home)).unwrap();
    let without_env = DataRoot::resolve(None, None, Some(home)).unwrap();
    assert_eq!(with_empty_env, without_env);
}

#[cfg(target_os = "macos")]
#[test]
fn macos_default_is_application_support_agentassistantrs() {
    let root = DataRoot::resolve(None, None, Some(Path::new("/Users/someone"))).unwrap();
    assert_eq!(
        root.path(),
        Path::new("/Users/someone/Library/Application Support/AgentAssistantRS")
    );
}

#[test]
fn no_cli_no_env_and_no_home_is_an_error() {
    assert!(DataRoot::resolve(None, None, None).is_err());
}

#[test]
fn derived_locations_follow_spec_layout() {
    let root = DataRoot::new(PathBuf::from("/data"));
    assert_eq!(root.files_dir(), Path::new("/data/Files"));
    assert_eq!(
        root.screenshot_ledger(),
        Path::new("/data/screenshot-history.json")
    );
    assert_eq!(root.settings_file(), Path::new("/data/settings.json"));
}
