# 按全平台架构设计，本轮只实现 macOS 外壳

主人要求将来能覆盖 Linux、Windows、macOS，但本机只有 macOS，且调研（`docs/research/20261202-cross-platform.md`）表明没有单一框架能覆盖全部需求，Wayland 还有合成器级硬限制。因此采用“平台无关核心 + 每平台一层外壳与系统适配”：核心 crate 只依赖纯 Rust 与标准库，所有系统能力（时钟、命令执行、回收站、截图系统偏好、文件截图标记、图片解码）都通过核心定义的接口注入；本轮只实现 macOS 外壳（见 ADR 0001），并用 `cargo check` 对 Windows、Linux 目标守住核心可编译。

## Consequences

- 以后加平台只需新写外壳与系统适配，核心与测试不动。
- 跨平台后“永不睡眠”在 Windows/Linux 只能是进程级断言，语义与 macOS 的系统级开关不同，届时要在该平台外壳里单独定义。
