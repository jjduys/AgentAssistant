//! AgentAssistantRS 平台无关核心。
//!
//! 职责：承载全部业务规则；外壳（目前只有 macOS）只做“事件 → 核心动作”“核心结果 → 界面”
//! 和“实现 [`ports`] 里的系统接口”。外壳只通过门面 [`Assistant`] 使用核心。
//!
//! 模块按功能一一对应任务单（见 `rust/docs/architecture.md`），后续任务只改自己的模块文件。
//! 约束（ADR 0003）：只依赖标准库与纯 Rust crate，能为 Windows、Linux 目标通过 `cargo check`。

pub mod assistant;
pub mod data_root;
pub mod error;
pub mod ports;

// —— 业务模块（每个文件归属一张任务单，先占位，由对应任务填充）——
pub mod clipboard;
pub mod documents;
pub mod screenshot;
pub mod settings;
pub mod shelf_policy;
pub mod sleep;
pub mod store;

#[cfg(feature = "testing")]
pub mod testing;

pub use assistant::Assistant;
pub use data_root::DataRoot;
pub use error::{CoreError, CoreResult};
pub use ports::Ports;
