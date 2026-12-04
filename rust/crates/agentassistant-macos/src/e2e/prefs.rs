//! e2e 偏好域隔离（复审3-1）。
//!
//! e2e 测试包必须使用独立的 bundle id（[`E2E_BUNDLE_ID`]），绝不与正式版共用偏好域：
//! 正式版域里持久化的界面状态（如 `NSWindowTabbingShoudShowTabBarKey-*`）会让“单标签也显示标签栏”
//! 之类的断言不封闭；e2e 也不应读写主人正式版的偏好文件。
//! 本模块提供：进程启动时清空 e2e 自己的偏好域（[`reset_own_domain`]，只清 e2e 域，从不碰正式域），
//! 以及首个场景 [`run`]：断言身份与域干净。

use objc2_foundation::{NSBundle, NSUserDefaults};

use super::{ensure, E2e, E2eResult};

/// e2e 测试包的 bundle id（`AARS_E2E=1 build-app.sh` 写入 Info.plist）。
pub const E2E_BUNDLE_ID: &str = "local.agentassistant.rs.e2e";
/// 正式版 bundle id：e2e 绝不能以此身份运行。
const RELEASE_BUNDLE_ID: &str = "local.agentassistant.rs";

fn bundle_id() -> Option<String> {
    NSBundle::mainBundle()
        .bundleIdentifier()
        .map(|s| s.to_string())
}

/// 清空 e2e 自己的偏好域。输出：错误文案（身份不是 e2e 包时拒绝执行，避免误清正式域）。
pub fn reset_own_domain() -> Result<(), String> {
    match bundle_id().as_deref() {
        Some(E2E_BUNDLE_ID) => {
            let id = objc2_foundation::NSString::from_str(E2E_BUNDLE_ID);
            NSUserDefaults::standardUserDefaults().removePersistentDomainForName(&id);
            Ok(())
        }
        Some(RELEASE_BUNDLE_ID) => Err(format!(
            "e2e 不能以正式版 bundle id {RELEASE_BUNDLE_ID} 运行（会读写正式版偏好域）；请用 AARS_E2E=1 构建的测试包"
        )),
        other => Err(format!(
            "e2e 的 bundle id 应为 {E2E_BUNDLE_ID}，实际 {other:?}"
        )),
    }
}

/// 场景：身份是 e2e 独立 bundle id，且自己的偏好域里没有残留的标签栏状态。
pub fn run(_e: &mut E2e) -> E2eResult {
    ensure!(
        bundle_id().as_deref() == Some(E2E_BUNDLE_ID),
        "e2e 应以独立 bundle id {E2E_BUNDLE_ID} 运行，实际 {:?}",
        bundle_id()
    );
    let id = objc2_foundation::NSString::from_str(E2E_BUNDLE_ID);
    let domain = NSUserDefaults::standardUserDefaults().persistentDomainForName(&id);
    let leftover: Vec<String> = domain
        .map(|d| d.allKeys().iter().map(|k| k.to_string()).collect())
        .unwrap_or_default();
    ensure!(
        !leftover.iter().any(|k| k.contains("NSWindowTabbing")),
        "e2e 偏好域启动时应已清空，残留 {leftover:?}"
    );
    Ok(())
}
