//! 永不睡眠：对应原版 `Tests/PowerTests.swift` 的 18 项（行为清单 §15.3），
//! 电源后端经公开函数测试，控制器经门面 `Assistant` 的分步与同步接口测试。命令执行全部用脚本化假实现。

use std::io;
use std::sync::Arc;

use agentassistant_core::ports::CommandOutput;
use agentassistant_core::sleep::{self, PowerError, SleepState};
use agentassistant_core::testing::{fake_ports, ScriptedCommands, TempDir};
use agentassistant_core::{Assistant, DataRoot};

fn out(status: i32, text: &str) -> io::Result<CommandOutput> {
    Ok(CommandOutput {
        status: Some(status),
        stdout: text.to_string(),
        stderr: String::new(),
    })
}

fn call(program: &str, args: &[&str]) -> (String, Vec<String>) {
    (
        program.to_string(),
        args.iter().map(|a| a.to_string()).collect(),
    )
}

fn scripted(replies: Vec<io::Result<CommandOutput>>) -> Arc<ScriptedCommands> {
    let runner = Arc::new(ScriptedCommands::default());
    for reply in replies {
        runner.push_reply(reply);
    }
    runner
}

fn assistant_with(runner: &Arc<ScriptedCommands>) -> (Assistant, TempDir) {
    let tmp = TempDir::new("sleep");
    let mut ports = fake_ports();
    ports.commands = runner.clone();
    let assistant = Assistant::open(DataRoot::new(tmp.path().to_path_buf()), ports).unwrap();
    (assistant, tmp)
}

fn state_text(on: bool) -> String {
    format!("SleepDisabled\t\t{}\n", u8::from(on))
}

// —— 电源后端 ——

#[test]
fn parses_enabled_with_tabs_and_unrelated_settings() {
    let text = "System-wide power settings:\n SleepDisabled\t\t1\n sleep 0\n";
    assert_eq!(sleep::parse_enabled(text), Ok(true));
}

#[test]
fn parses_disabled_with_spaces() {
    assert_eq!(sleep::parse_enabled("SleepDisabled    0\n"), Ok(false));
}

#[test]
fn never_treats_a_sleep_timer_or_malformed_setting_as_the_switch() {
    for invalid in [
        "sleep 0",
        "SleepDisabled 2",
        "SleepDisabled 10",
        "SleepDisabled 1 extra",
        "",
        "OtherSleepDisabled 1",
    ] {
        assert_eq!(
            sleep::parse_enabled(invalid),
            Err(PowerError::UnreadableState),
            "{invalid:?}"
        );
    }
}

#[test]
fn read_invokes_only_the_fixed_read_only_pmset_command() {
    let runner = scripted(vec![out(0, "SleepDisabled 1")]);
    assert_eq!(sleep::read_enabled(&*runner), Ok(true));
    assert_eq!(runner.calls(), vec![call("/usr/bin/pmset", &["-g"])]);
}

#[test]
fn failed_read_cannot_produce_an_enabled_status() {
    let runner = scripted(vec![out(1, "not available")]);
    assert_eq!(
        sleep::read_enabled(&*runner),
        Err(PowerError::CommandFailed("not available".into()))
    );
}

#[test]
fn both_toggles_request_administrator_privileges_then_verify_live_state() {
    for enabled in [false, true] {
        let value = if enabled { "1" } else { "0" };
        let runner = scripted(vec![out(0, ""), out(0, &format!("SleepDisabled {value}"))]);
        sleep::set_enabled(&*runner, enabled).unwrap();
        let calls = runner.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "/usr/bin/osascript");
        assert_eq!(calls[0].1[0], "-e");
        assert!(calls[0].1[1].contains(&format!("pmset -a disablesleep {value}")));
        assert!(calls[0].1[1].contains("with administrator privileges"));
        assert_eq!(calls[1], call("/usr/bin/pmset", &["-g"]));
    }
}

#[test]
fn authorization_script_is_verbatim() {
    assert_eq!(
        sleep::authorization_script(true),
        "do shell script \"/usr/bin/pmset -a disablesleep 1\" with prompt \"AgentAssistant 需要管理员权限来修改永不睡眠设置。\" with administrator privileges"
    );
    assert_eq!(
        sleep::authorization_script(false),
        "do shell script \"/usr/bin/pmset -a disablesleep 0\" with prompt \"AgentAssistant 需要管理员权限来修改永不睡眠设置。\" with administrator privileges"
    );
}

/// 只编译不执行：osacompile 把脚本编译到临时目录，验证 AppleScript 语法有效。
#[cfg(target_os = "macos")]
#[test]
fn authorization_scripts_compile_without_executing() {
    let tmp = TempDir::new("osacompile");
    for enabled in [false, true] {
        let target = tmp.path().join(format!("auth-{enabled}.scpt"));
        let result = std::process::Command::new("/usr/bin/osacompile")
            .arg("-o")
            .arg(&target)
            .arg("-e")
            .arg(sleep::authorization_script(enabled))
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
}

#[test]
fn cancelled_authorization_is_recognized_independently_of_language() {
    let runner = scripted(vec![out(1, "execution error: 用户已取消。 (-128)\n")]);
    assert_eq!(
        sleep::set_enabled(&*runner, true),
        Err(PowerError::Cancelled)
    );
    assert_eq!(runner.calls().len(), 1, "取消不应再调用任何命令");
}

#[test]
fn authorization_or_command_errors_are_surfaced() {
    let runner = scripted(vec![out(1, "permission denied (1)")]);
    assert_eq!(
        sleep::set_enabled(&*runner, true),
        Err(PowerError::CommandFailed("permission denied (1)".into()))
    );
}

#[test]
fn success_with_mismatched_readback_fails_verification() {
    let runner = scripted(vec![out(0, ""), out(0, "SleepDisabled 0")]);
    assert_eq!(
        sleep::set_enabled(&*runner, true),
        Err(PowerError::VerificationFailed)
    );
}

#[test]
fn error_text_matches_the_original() {
    assert_eq!(
        PowerError::UnreadableState.to_string(),
        "无法从系统读取 SleepDisabled 状态。请右键选择“刷新状态”重试。"
    );
    assert_eq!(
        PowerError::CommandFailed("x".into()).to_string(),
        "系统命令执行失败：\nx"
    );
    assert_eq!(PowerError::Cancelled.to_string(), "已取消管理员授权。");
    assert_eq!(
        PowerError::VerificationFailed.to_string(),
        "命令已执行，但系统状态与请求不一致。请刷新状态后重试。"
    );
}

#[test]
fn failure_detail_is_trimmed_truncated_and_never_empty() {
    let runner = scripted(vec![out(1, "  \n"), out(1, &"x".repeat(2_500))]);
    assert_eq!(
        sleep::read_enabled(&*runner),
        Err(PowerError::CommandFailed("命令未返回错误详情。".into()))
    );
    match sleep::read_enabled(&*runner) {
        Err(PowerError::CommandFailed(detail)) => assert_eq!(detail.chars().count(), 2_000),
        other => panic!("{other:?}"),
    }
}

// —— 控制器（经门面） ——

#[test]
fn startup_state_is_loading_and_refresh_only_reads() {
    let runner = scripted(vec![out(0, &state_text(true))]);
    let (mut assistant, _tmp) = assistant_with(&runner);
    assert_eq!(assistant.sleep_state(), &SleepState::Loading);
    assert_eq!(assistant.sleep_status_title(), "正在读取系统状态…");

    assert_eq!(assistant.refresh_sleep_blocking(), None);

    assert_eq!(assistant.sleep_state(), &SleepState::Ready(true));
    assert_eq!(assistant.sleep_status_title(), "永不睡眠：已开启");
    assert_eq!(assistant.sleep_toggle_title(), "关闭永不睡眠");
    assert_eq!(runner.calls(), vec![call("/usr/bin/pmset", &["-g"])]);
}

#[test]
fn two_toggles_write_on_then_off() {
    let runner = scripted(vec![
        out(0, &state_text(false)), // 重读
        out(0, ""),                 // 授权写入
        out(0, &state_text(true)),  // 回读
        out(0, &state_text(true)),
        out(0, ""),
        out(0, &state_text(false)),
    ]);
    let (mut assistant, _tmp) = assistant_with(&runner);

    assert_eq!(assistant.toggle_sleep_blocking(), None);
    assert_eq!(assistant.sleep_state(), &SleepState::Ready(true));
    assert_eq!(assistant.toggle_sleep_blocking(), None);
    assert_eq!(assistant.sleep_state(), &SleepState::Ready(false));

    let writes: Vec<bool> = runner
        .calls()
        .iter()
        .filter(|(program, _)| program == "/usr/bin/osascript")
        .map(|(_, args)| args[1].contains("disablesleep 1"))
        .collect();
    assert_eq!(writes, vec![true, false]);
}

#[test]
fn toggle_rereads_after_external_change() {
    // 界面以为是关闭，但外部已开启：切换应写入“关闭”。
    let runner = scripted(vec![
        out(0, &state_text(false)),
        out(0, &state_text(true)), // 切换前重读到外部已开启
        out(0, ""),
        out(0, &state_text(false)),
    ]);
    let (mut assistant, _tmp) = assistant_with(&runner);
    assistant.refresh_sleep_blocking();

    assistant.toggle_sleep_blocking();

    assert_eq!(assistant.sleep_state(), &SleepState::Ready(false));
    assert!(runner.calls()[2].1[1].contains("disablesleep 0"));
}

#[test]
fn cancelled_toggle_shows_no_error_and_keeps_the_real_state() {
    let runner = scripted(vec![
        out(0, &state_text(false)),
        out(1, "execution error: User canceled. (-128)"),
        out(0, &state_text(false)), // 失败后回读真实值
    ]);
    let (mut assistant, _tmp) = assistant_with(&runner);

    assert_eq!(assistant.toggle_sleep_blocking(), None);

    assert_eq!(assistant.sleep_state(), &SleepState::Ready(false));
    assert!(!assistant.sleep_is_working());
}

#[test]
fn command_failure_reports_exactly_one_error() {
    let runner = scripted(vec![
        out(0, &state_text(false)),
        out(1, "permission denied (1)"),
        out(0, &state_text(false)),
    ]);
    let (mut assistant, _tmp) = assistant_with(&runner);

    let error = assistant.toggle_sleep_blocking();

    assert_eq!(
        error.as_deref(),
        Some("系统命令执行失败：\npermission denied (1)")
    );
    assert_eq!(assistant.sleep_state(), &SleepState::Ready(false));
}

#[test]
fn failed_read_makes_state_unavailable_and_refresh_recovers() {
    let runner = scripted(vec![out(1, "not available"), out(0, &state_text(true))]);
    let (mut assistant, _tmp) = assistant_with(&runner);

    assert_eq!(assistant.refresh_sleep_blocking(), None);
    assert!(matches!(
        assistant.sleep_state(),
        SleepState::Unavailable(_)
    ));
    assert_eq!(assistant.sleep_state().enabled(), None);
    assert_eq!(assistant.sleep_status_title(), "永不睡眠：状态未知");
    assert_eq!(
        assistant.sleep_status_tooltip(),
        "系统命令执行失败：\nnot available"
    );

    assistant.refresh_sleep_blocking();
    assert_eq!(assistant.sleep_state(), &SleepState::Ready(true));
    assert_eq!(
        assistant.sleep_status_tooltip(),
        "系统睡眠开关；退出 AgentAssistant 后保留当前设置。切换时需要管理员授权。"
    );
}

#[test]
fn requests_while_working_are_ignored_without_overlapping_commands() {
    let runner = scripted(vec![
        out(0, &state_text(false)),
        out(0, ""),
        out(0, &state_text(true)),
    ]);
    let (mut assistant, _tmp) = assistant_with(&runner);

    let job = assistant.begin_sleep_toggle().expect("空闲时应能开始");
    assert!(assistant.sleep_is_working());
    assert_eq!(
        assistant.sleep_status_title(),
        "正在切换睡眠设置…",
        "切换中标题"
    );
    assert!(assistant.begin_sleep_toggle().is_none());
    assert!(assistant.begin_sleep_refresh().is_none());
    assert!(runner.calls().is_empty(), "开始后、执行前不应有命令");

    assert_eq!(assistant.finish_sleep(job.run()), None);

    assert!(!assistant.sleep_is_working());
    assert_eq!(runner.calls().len(), 3, "只有这一次切换的三条命令");
    assert!(
        assistant.begin_sleep_refresh().is_some(),
        "完成后可再次开始"
    );
}

#[test]
fn changing_state_keeps_the_previous_known_value() {
    let runner = scripted(vec![out(0, &state_text(true))]);
    let (mut assistant, _tmp) = assistant_with(&runner);
    assistant.refresh_sleep_blocking();

    let _job = assistant.begin_sleep_toggle().unwrap();

    assert_eq!(
        assistant.sleep_state(),
        &SleepState::Changing {
            previous: Some(true)
        }
    );
    assert_eq!(assistant.sleep_toggle_title(), "关闭永不睡眠");
}
