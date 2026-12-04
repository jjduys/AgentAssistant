# 18: 只认鼠标点击标签记访问 + 验收开关与两处测试缺口

**What to build:** 按规格“v1.5 增量”修改访问记录规则，并修复复审（e7e0df7..b4e1f82）提出的测试问题，报告见 `~/wikiSpace/inbox/02-ClaudeCode与编码Agent源码/20261204-AgentAssistant-Rust关闭标签不记访问复审.md`。

**Blocked by:** None (can start immediately)

**Status:** done（分支 `rust/t18`，见 VALIDATION.md 第 12 节；键盘真实路径为未验证项）

- [x] 真实应用与真实窗口中断言（`.access-history.json`）：键盘切换标签不记访问；拖动标签调整顺序不记访问；鼠标点击标签记访问（含点击已选中的标签）；应用重新激活、点进编辑区使窗口成为 key 不记访问（先红）
- [x] `accept.sh` 不受 `AARS_E2E_ONLY`、`AARS_E2E_ASSUME_LOCKED` 等开发开关影响（检测到即判失败，或开头清除并醒目提示），并补自测证明规则生效（先红）
- [x] 事件泵兜底路径（关闭后一直没收到 key 通知）有测试：不补发 key 通知、只推进事件泵，之后用户点击标签仍记访问、自动选中仍不记；去掉兜底的变异被测试抓住
- [x] e2e 键盘切换在合成按键未生效时登记为未验证项，不得静默改用 selectNextTab:
