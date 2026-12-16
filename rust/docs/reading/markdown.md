# Markdown 渲染预览

在 /Users/duyongsheng/work/AgentAssistant 阅读 rust/docs/reading/PLAN.md 与 Sources/Editor.swift 的相关行为。仅修改 rust/crates/agentassistant-macos/src/preview/markdown.rs（如需拆分，仅限同名子目录）。替换占位实现，完成原生只读视图和纯 Rust 单测。

支持 .md/.markdown。原生可选中文字的富文本阅读，区分多级标题、正文、粗体、无序和有序列表、行内及围栏代码，代码内标记不再解释。保留中文、emoji、缩进和换行。测试未闭合标记、混合 Unicode 和代码。根视图 NSScrollView，文档 NSTextView。

保持 build 签名。返回 super::Preview，view 为 NSScrollView 向上转换到 NSView，_owner 强持有数据源等，无需时 Box::new(())。由本地统一挂载、调整根视图尺寸和处理 Err(String)。限制极端输入资源，错误用中文，禁止硬编码用例。禁止改公共文件、清理他人改动、提交、派生任务和运行 GUI/e2e。只对自己文件 rustfmt。运行 cd rust && cargo test --offline -p agentassistant-macos preview::markdown，报告测试数量、命令、风险、如何观测实际控件。共享编译被其他模块阻塞时说明原因。按 Orca 任务回执协议返回结果。
