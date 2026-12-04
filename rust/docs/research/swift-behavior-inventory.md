# AgentAssistant（原 TCenter / tuskfish）行为清单 —— 供 Rust 重写使用

项目根：`/Users/duyongsheng/orca/workspaces/AgentAssistant/tuskfish`。形态：macOS 13+ 菜单栏（LSUIElement）应用，Swift 5.9 + AppKit，单可执行目标 `AgentAssistant`，源码 `Sources/*.swift` 共约 2200 行（`Package.swift:4-8`）。
行号引用格式为 `文件:行号`；“推断”表示代码未直接声明、由 API 语义推出。
Info.plist（`Resources/Info.plist`）：BundleID `local.tcenter.app`、版本 `1.4.0`、构建号 `13`、`LSUIElement=true`、`LSMinimumSystemVersion=13.0`、声明 `NSScreenCaptureUsageDescription`、文档类型扩展名 md/txt/json/xml/csv/png/jpg/jpeg/heic/heif/gif/webp（Alternate 优先级）。
Resources/ 目录内容：`AppIcon.icns`、`AppIcon.png`、`Info.plist`（共 3 个文件）。构建脚本还引用 `Tools/GenerateIcons.swift`（`scripts/build.sh:5`），该目录不在 Resources 内。

---
## 0. 全局持久化与路径总表

| 项 | 路径 / 键 | 格式 | 出处 |
|---|---|---|---|
| 文件存储目录 | `~/Library/Application Support/TCenter/Files/`（保留旧名 TCenter） | 平铺目录，仅一层 | `Models.swift:24` |
| 访问历史 | `<存储目录>/.access-history.json` | JSON 对象 `{ "<文件名>": <Date> }` | `Models.swift:20,27,49` |
| 剪贴板记录（隐藏） | `<存储目录>/.clipboard-history.json` | JSON 数组，iso8601 日期 | `ClipboardHistory.swift:88,94,131` |
| 剪贴板 Markdown | `<存储目录>/剪贴板历史.md` | 由记录重新生成的 Markdown | `ClipboardHistory.swift:3,87` |
| 截图去重账本 | `<存储目录的父目录>/screenshot-history.json`，即 `~/Library/Application Support/TCenter/screenshot-history.json` | JSON 数组 Receipt | `ScreenshotMonitor.swift:37` |
| 设置 | UserDefaults 键 `TCenter.settings`（标准域，推断域名即 BundleID `local.tcenter.app`） | `Data`，内容为 JSON | `Settings.swift:76,88` |
| 系统截图偏好（只读） | CFPreferences 域 `com.apple.screencapture`，键 `target-screenshot`/`target`、`location-screenshot`/`location` | 字符串 | `ScreenshotMonitor.swift:46-65` |
| 应用内通知名 | `AgentAssistantPasteboardDrop`（NotificationCenter，object 为 NSPasteboard） | — | `App.swift:52`、`Shelf.swift:209` |

JSON 日期编码注意（推断，依据 Swift 默认策略）：`.access-history.json` 与 `screenshot-history.json` 使用 `JSONEncoder()` 默认策略，Date 编码为“自 2001-01-01 00:00:00 UTC（Apple 参考日期）起的秒数浮点数”；只有 `.clipboard-history.json` 显式 `.iso8601`（`ClipboardHistory.swift:94,131`）。Rust 重写若要兼容旧数据必须按此区分。

---
## 1. main.swift（21 行）—— 启动参数分发

1. 职责：解析命令行参数，在 GUI 启动前分流到自测、UI 冒烟测试、截图探针，否则启动正式 AppDelegate。
2. 行为：
   - 参数用 `CommandLine.arguments.contains(...)` 判断，无位置/值参数（`main.swift:3,10,14`）。
   - `--self-test`：在进入 NSApplication 之前执行 `runSelfTests()`，成功打印 `AgentAssistant self-test: PASS` 并 exit 0；失败写 stderr `AgentAssistant self-test: FAIL: ...` 并 exit 1（`main.swift:3-6`）。
   - 其余路径：`NSApplication.shared`，激活策略 `.accessory`（无 Dock 图标）（`main.swift:8-9`）。
   - `--ui-test`：`runUITests()`，打印 `AgentAssistant UI smoke: PASS`/FAIL，退出码同上（`main.swift:10-13`）。
   - `--capture-probe`：改为 `.regular` 激活策略，`runCaptureProbe()`，失败 stderr `Capture probe failed:` exit 1（`main.swift:14-17`）。
   - 默认：创建 `AppDelegate()`，`app.run()`；`--show` 在 `applicationDidFinishLaunching` 末尾读取，启动后立即展开吊栏（`App.swift:60`）。
3. 持久化：无。4. 系统能力：NSApplication、activationPolicy。5. 纯逻辑：参数分发本身可纯化；其余依赖 AppKit。

---
## 2. Models.swift（194 行）—— 存储、CSV/JSON/XML 编解码、文本读取

1. 职责：文件存储层（含访问时间排序与 3 天可见窗口）、CSV 编解码、JSON/XML 树模型、文本编码读取、错误弹窗。
2. 行为与业务规则：
   - **支持扩展名**（小写比较）：`md markdown json xml txt csv png jpg jpeg gif heic heif tif tiff webp bmp`；**图片扩展名**：`png jpg jpeg gif heic heif tif tiff webp bmp`（`Models.swift:4-5`）。
   - `MountedFile`：`name`=文件名，`ext`=小写扩展名，`isImage`=扩展名在图片集合，`isClipboardHistory`=文件名等于 `剪贴板历史.md`（`Models.swift:10-13`）。
   - `files()`：列目录（跳过隐藏文件，`.skipsHiddenFiles`），仅保留支持扩展名且为常规文件；`lastAccessed` = `accessHistory[文件名]`，缺失时回退为 `max(创建时间, 修改时间)`；排序按 `lastAccessed` 升序（旧→新），相等按文件名升序（`Models.swift:30-38`）。注意：读取文件内容不改变访问序（自测断言，`SelfTests.swift:36-37`）。
   - **吊栏保留期**：`shelfRetention = 3 * 24 * 60 * 60` 秒（3 天）；`recentFiles(now:within:)` 取 `lastAccessed >= now-3天` 的文件（含边界）；更早文件只隐藏不删除（`Models.swift:39-44`）。
   - `latestFile()` = `files().last`（不受 3 天窗口限制）（`Models.swift:45`）。
   - `recordAccess(url, at)`：以**文件名**（非路径）为键，整份历史重写为 JSON，原子写入，成功后更新内存并触发 `onChange`（`Models.swift:46-52`）。
   - `uniqueURL(name)`：取 `lastPathComponent` 去目录；重名则追加 ` 2`、` 3`…（空格+数字，位于扩展名之前，例如 `a 2.txt`）（`Models.swift:56-65`）。
   - `importFile(source)`：扩展名必须受支持且是常规文件，否则抛 `不支持这个文件：<名>`；复制到 `uniqueURL`；复制后把修改时间设为当前时间；记录访问（`Models.swift:66-72`）。
   - `create(name,data)`：`uniqueURL` + 原子写 + 记录访问；`save(text,url)`：UTF-8 原子写 + 记录访问；`trash(url)`：`trashItem`（进系统废纸篓）并触发 `onChange`，**不**修改访问历史（`Models.swift:73-77`）。
   - `createPastedText(text, stamp)`：文件名 `便签-<stamp>.md`（`Models.swift:53-55`）。
   - 构造：创建目录（含中间目录）；若 `.access-history.json` 存在则解码，失败即抛错（构造失败，App 启动时弹窗并退出，`App.swift:34`）（`Models.swift:22-29`）。
   - **CSVCodec.parse**（`Models.swift:86-113`）：空串 → `[[""]]`；字段分隔 `,`；行分隔 `\n`、`\r`、`\r\n`（注意 Swift `Character` 把 `\r\n` 视为单个字符，已处理）；引号字段内 `""` 转义为 `"`；引号只能出现在字段起始，否则（引号后继续追加字符、或字段中部出现引号）抛 `CSV 引号格式不正确，请在源码视图修正。`；文件结束时仍在引号内抛 `CSV 包含未闭合的引号。`；末尾若不是换行结尾则补最后一行；结果空则 `[[""]]`；**不要求矩形**。
   - **CSVCodec.encode**（`Models.swift:114-118`）：字段含 `,` `"` `\n` `\r` 之一则加引号并把 `"` 翻倍；行以 `\n` 连接，**末尾不加换行**（因此 `"a,b\r\n1,2\r\n"` 解析后再编码不保留尾换行）。
   - **JSONNode**：键 `根节点`（根）；对象子节点按键名排序；数组子节点键为下标字符串；种类 `object/array/string/number/boolean/null`；布尔通过 `CFBoolean` 区分（`Models.swift:121-139`）。`object()` 还原：对象内键重复抛 `JSON 字段名重复：<key>`；number 必须是合法 JSON 数字（以 fragmentsAllowed 重新解析且非布尔）否则 `请输入合法 JSON 数字。`；boolean 只能 `true`/`false`，否则 `布尔值只能为 true 或 false。`（`Models.swift:141-156`）。`encode()` 选项：prettyPrinted + sortedKeys + fragmentsAllowed + withoutEscapingSlashes（`Models.swift:158`）。允许顶层为标量（fragmentsAllowed）。
   - **XMLTreeNode**：元素先列属性节点再列子节点；标签文案 文档→`文档`、属性→`@名`、文本→`#text`、注释→`#comment`、其他→名或`节点`；解析选项 `.nodePreserveAll` + `.nodeLoadExternalEntitiesNever`（禁外部实体）（`Models.swift:161-182`，选项见 `Editor.swift:90`）。
   - **readText**：先试 UTF-8（去掉开头 BOM U+FEFF）；否则若以 `FF FE` 或 `FE FF` 开头则按 UTF-16 解码；否则抛 `文件不是 UTF-8 或带 BOM 的 UTF-16 文本。请转换编码后导入。`（`Models.swift:184-189`）。保存始终写 UTF-8（无 BOM）。
   - `showError`：NSAlert，标题 `操作未完成`，警告样式；有窗口时 sheet（`Models.swift:191-194`）。
3. 持久化格式：
   - `.access-history.json` 示例：`{"便签-20261115-101500.md": 782000000.123, "a.txt": 782000100.0}`（数值为 Apple 参考日期秒，推断）。
4. 系统能力：FileManager（`trashItem`、`contentsOfDirectory` + 资源键 creation/modification/isRegularFile）、原子写、`Date` 属性设置；JSON 用 Foundation `JSONSerialization`；XML 用 Foundation `XMLDocument`（Rust 无等价物，需 libxml2/roxmltree 且行为需对齐 nodePreserveAll）。
5. 纯逻辑（可脱离 GUI）：`FileStore` 全部（只依赖文件系统，除 `trash`）、`CSVCodec`、`JSONNode`、`XMLTreeNode`（依赖 Foundation XML）、`readText`。依赖系统：`trash`、`showError`。

---
## 3. ClipboardHistory.swift（184 行）—— 剪贴板文字历史

1. 职责：轮询通用剪贴板，把复制的纯文字写入隐藏 JSON 并重新生成 `剪贴板历史.md`；判断是否代码并用围栏代码块输出。
2. 行为与业务规则：
   - **轮询**：0.5 秒定时器（`.common` 运行循环模式）比较 `NSPasteboard.changeCount`；启动时已有的剪贴板内容不记录（`ClipboardHistory.swift:152-162`）。
   - **忽略类型**（剪贴板 types 与之相交即忽略）：`org.nspasteboard.ConcealedType`、`org.nspasteboard.TransientType`、`org.nspasteboard.AutoGeneratedType`、`com.agilebits.onepassword`、`de.petermaurer.TransientPasteboardType`（`:146`）；含 `public.file-url`（`.fileURL`）或 `NSFilenamesPboardType` 即忽略（`:173-174`）；只取 `.string` 文本（`:175`）。
   - **来源提示**：前台应用 bundleID；若前台应用就是本进程（`pid==getpid()`），取 `NSApp.keyWindow.representedURL.path`（编辑器窗口当前文件）（`:179-183`）。来源信息仅用于判断代码，**不写入文件**（自测 `SelfTests.swift:124`）。
   - **记录条件**：`trim(空白+换行)` 非空，且 `text.count <= 1_000_000`（字符数，Swift Character 计数）（`:83,100`）。
   - **去重键**：仅与“最新一条”（日期最大的）比较，`text` 完全相同则替换该条（刷新时间与语言），否则插入最前；不做全局去重（`:102-104`）。
   - **保留期**：`retentionDays`（至少 1，`max(1,…)`）× 86400 秒，`date >= now-cutoff` 保留；结果按日期降序（`:125-128`）。
   - `prune(now)`：仅当结果与现有不同，或“文件不存在且结果非空”时才重写（`:109-112`）。启动时及每 600 秒定时执行（`App.swift:75-78`）。
   - `ensureFile()`：若 `.md` 不存在则强制写出（即使无记录，内容为 `暂无记录。`）（`:115-118`），供 ⌃⌥V 打开。
   - `clear()`：清空内存并删除 `.clipboard-history.json`；**不**删 `.md`（`:120-123`）；删除吊栏上的“剪贴板历史”卡片时先 `clear()` 再移入废纸篓（`App.swift:194`）。
   - `write()`：先写 JSON（原子），再决定是否写 `.md`：`.md` 已存在 或 列表非空 或 force 才写；`.md` 此前不存在时调用 `store.recordAccess(fileURL)`（使其出现在吊栏），已存在时仅触发 `store.onChange`（保持原排序）；最后回调 `onWrite`（编辑器若无未保存改动则热重载）（`:130-140`）。
   - **代码识别**（`language(for:source:)`，返回 `nil`=普通文字原样保留；`""`=代码块无语言标签；其它=语言标签）（`:40-48`）：
     1. 来源路径扩展名（小写）命中 `codeExtensions` 表则返回对应语言（表见 `:19-26`，如 swift→swift、py→python、js/mjs/cjs→javascript、rs→rust、h→c、m/mm→objectivec、sh/bash→bash、yml→yaml、plist→xml、htm→html、dockerfile→dockerfile 等，共约 60 项）；
     2. bundleID 在 `editorApps`（Xcode、VSCode、VSCodeInsiders、vscode.oss、vscodium、todesktop Cursor、Zed、Sublime 3/4、Nova、Android Studio、Windsurf，`:27-30`）或以 `com.jetbrains.` 开头 → `""`；在 `terminalApps`（Terminal、iTerm2、Warp、kitty、wezterm、alacritty、ghostty，`:31-33`）→ `""`；
     3. 否则：文本**不含** ```` ``` ``` 且 `looksLikeCode` → `""`，否则 `nil`。
   - **looksLikeCode**（`:50-55`）：按换行拆分，每行 trim 空格/制表（`.whitespaces`，不含换行），丢弃空行；行数 `< 2` → false；统计“类代码行”=以 `codeSuffixes`（`; { } }; ): => -> */`）之一结尾，或以 `codePrefixes`（`func ` `def ` `class ` `import ` `from ` `return ` `if (` `for (` `while (` `switch ` `#include` `#import` `#define` `const ` `let ` `var ` `public ` `private ` `protected ` `static ` `fn ` `pub ` `package ` `struct ` `enum ` `interface ` `<?php` `#!/` `async ` `await ` `try {` `} else` `elif ` `SELECT ` `INSERT ` `UPDATE ` `CREATE `，`:34-36`）之一开头；要求 `类代码行 >= 2` 且 `类代码行/总非空行 >= 0.4`。
   - **围栏反引号规则**（`fence(for:)`，`:58-62`）：取文本内最长连续反引号串长度 L，围栏 = `max(3, L+1)` 个反引号。
   - **Markdown 输出格式**（`render`，`:64-78`）：
     ```
     # 剪贴板历史

     > 自动记录最近 <N> 天复制的文字（不含文件），最新的排在最前。本文件由 AgentAssistant 自动生成。
     ```
     无记录追加 `\n暂无记录。\n`；否则每条（按日期降序）输出 `\n---\n\n### yyyy-MM-dd HH:mm:ss\n\n`（`zh_CN` locale、本地时区、24 小时制），随后：代码条目为 `围栏+语言\n文本(末尾无换行则补\n)围栏\n`；普通条目为文本(末尾无换行则补\n)。
3. 持久化：
   - `.clipboard-history.json`：`[{"date":"2026-11-15T10:15:00Z","text":"…","language":"swift"|""|缺省}]`；`language` 为 Optional，nil 时 Swift 默认**省略该键**（推断：`Codable` 合成对 Optional 使用 `encodeIfPresent`）；字段名 `date`、`text`、`language`（`:11-16`）。解码失败时视为空数组（`:95`）。
   - 日期为 ISO8601（Swift 默认 `.iso8601` 形如 `2026-11-15T10:15:00Z`，无小数秒，UTC）。
4. 系统能力：`NSPasteboard`（`changeCount`、`types`、`string(forType:)`）、`NSWorkspace.shared.frontmostApplication`、`NSApp.keyWindow.representedURL`、`Timer`、`DateFormatter`（zh_CN）。
5. 纯逻辑：`ClipboardFormatter`（全部）、`ClipboardHistory`（只依赖 FileStore）。依赖系统：`ClipboardMonitor`（`copiedText(from:)` 需 NSPasteboard，`currentSource`）。

---
## 4. Settings.swift（174 行）—— 设置模型、快捷键、设置窗口

1. 职责：快捷键/触发角/剪贴板选项的数据模型与持久化校验；快捷键录入控件与设置窗口 UI。
2. 行为与业务规则：
   - **KeyboardShortcut**：字段 `keyCode:UInt32`、`modifiers:UInt32`（Carbon 修饰位：control=4096、option=2048、shift=512、cmd=256）、`keyLabel:String`。默认：shelf=Space(kVK=49)+⌃⌥（6144），latest=Return(36)+⌃⌥，clipboard=V(9)+⌃⌥（`Settings.swift:8-10`）。
   - `display`：按 ⌃⌥⇧⌘ 顺序拼接修饰符后接 keyLabel（`:12-17`）。
   - `isValid`：`keyCode < 128`、keyLabel 非空、无未知修饰位、且修饰位含 control/option/cmd 之一（仅 shift 不合法）（`:18-21`）。
   - `capture(event)`：从 NSEvent 取修饰符；键名表（Return 36、Tab 48、Space 49、⌫ 51、Esc 53、Enter 76、⌦ 117、方向键 123-126、Home 115、End 119、PageUp 116、PageDown 121、F1-F12 的键码 122/120/99/118/96/97/98/100/101/109/103/111），否则取 `characters(byApplyingModifiers: [])` 大写 / `charactersIgnoringModifiers` 大写；无效返回 nil（`:22-31`）。
   - **TriggerCorner**：`topLeft/topRight/bottomLeft/bottomRight`，JSON 即枚举 rawValue 字符串；中文名 左上角/右上角/左下角/右下角；触发区为屏幕 `frame` 角落 **32×32 点**；吊栏窗口 frame：`x=visible.minX+10`，`width=visible.width-20`，`height=84`，上角 `y=visible.maxY-88`，下角 `y=visible.minY+4`（`:34-49`）。
   - **AppSettings** 字段与默认：`shelfShortcut`、`latestShortcut`、`triggerCorner=topLeft`、`clipboardShortcut`、`recordsClipboard=true`、`clipboardRetentionDays=3`；可选保留天数 `[1,2,3,5,7,14,30]`（`:51-58`）。
   - **解码兼容**：前三项必须有；`clipboardShortcut`/`recordsClipboard`/`clipboardRetentionDays` 缺失则取默认（旧版迁移）（`:65-73`）。
   - **load 规则**（`:75-84`）：键 `TCenter.settings` 的 Data 解码失败、或 shelf/latest 任一无效、或二者按键相同 → 整体回落默认 `AppSettings()`；剪贴板快捷键无效或与 shelf/latest 冲突 → 先重置为默认 ⌃⌥V；若仍冲突 → 改为 ⌃⌥⇧V（keyCode 9、modifiers=4096|2048|512）；保留天数 clamp 到 `[1,30]`。
   - 冲突判定：shelf==latest；clipboard 与 shelf 或 latest 相同（`:85-87`）。
   - `ShortcutRecorder`（NSButton）：点击进入录入；Esc(53) 取消；无效组合 `NSSound.beep()`；失去焦点退出录入（`:91-114`）。
   - **SettingsController** 窗口 520×420，标题 `AgentAssistant 设置`；6 行：展开/收起吊栏、打开最近访问文件、鼠标触发位置、打开剪贴板历史、剪贴板历史保留（下拉 `N 天`，若当前值不在候选则并入排序）、剪贴板记录（复选框 `记录复制的文字（不含文件）`）；按钮 恢复默认/取消/保存（回车）；保存校验：录入中不可保存（提示 `请先完成快捷键录入，或按 Esc 取消录入。`）、冲突提示 `不同功能不能使用相同的快捷键。`；`onApply` 抛错则显示在窗口内（`:116-174`）。
3. 持久化：UserDefaults 键 `TCenter.settings`，值为 `Data`（JSON）。示例（Swift 合成 Codable，键名同属性名）：
   `{"shelfShortcut":{"keyCode":49,"modifiers":6144,"keyLabel":"Space"},"latestShortcut":{"keyCode":36,"modifiers":6144,"keyLabel":"Return"},"triggerCorner":"topLeft","clipboardShortcut":{"keyCode":9,"modifiers":6144,"keyLabel":"V"},"recordsClipboard":true,"clipboardRetentionDays":3}`
   旧版（无 clipboard 三键）样例见 `SelfTests.swift:84`。
4. 系统能力：Carbon 常量（`kVK_*`、`controlKey/optionKey/shiftKey/cmdKey`）、`NSEvent`、`NSPopUpButton`/`NSButton`/`NSStackView`、`NSSound.beep`、UserDefaults。
5. 纯逻辑：`KeyboardShortcut`（`display/isValid/sameKeys`，除 `capture`）、`TriggerCorner`（`contains/shelfFrame` 只用几何类型）、`AppSettings` 全部（`load` 依赖 UserDefaults 可抽象为 KV 读写）。依赖 GUI：`ShortcutRecorder`、`SettingsController`、`capture`。

---
## 5. ShelfHotKey.swift（34 行）—— Carbon 全局热键

1. 职责：用 Carbon `RegisterEventHotKey` 注册系统级热键，不需辅助功能权限。
2. 行为：
   - 在应用事件目标上安装 `kEventClassKeyboard/kEventHotKeyPressed` 处理器；热键签名常量 `0x54434E54`（ASCII "TCNT"），`id` 区分动作（`ShelfHotKey.swift:16-27`）。
   - 处理器仅当 `signature==0x54434E54 && id==自身identifier` 时执行回调并返回 `noErr`，否则 `eventNotHandledErr`（`:22-23`）。
   - 注册结果状态保存在 `registrationStatus`；`isRegistered` = 返回的 `EventHotKeyRef` 非空；冲突（被系统/他应用占用）时为 false（`:10-11,26-27`）。
   - 析构时 `UnregisterEventHotKey` + `RemoveEventHandler`（`:30-33`）。
   - App 使用的 id：1=展开/收起吊栏，2=打开最近文件，3=打开剪贴板历史（`App.swift:222-224`）。
3. 持久化：无。4. 系统能力：Carbon.HIToolbox（`InstallEventHandler`、`RegisterEventHotKey`、`GetEventParameter`）。5. 全部依赖系统。

---
## 6. App.swift（281 行）—— AppDelegate：菜单栏、动作编排

1. 职责：状态栏图标/右键菜单、主菜单、吊栏触发（角落悬停/热键）、文件新建导入粘贴删除、编辑器窗口复用、设置/关于、退出保护。
2. 行为与业务规则：
   - 启动：创建 `FileStore`（失败则弹错并退出，`:34`）；安装主菜单；创建吊栏；状态栏图标方形长度；**100ms** 定时器采样鼠标位置检查角落悬停（`:48-51`）；**2 秒**定时器在吊栏可见时刷新卡片（`:53-55`）；启动截图监听（`monitorsScreenshots`）、剪贴板历史（`:72-89`）、注册三个热键、启动睡眠菜单（`:56-59`）。
   - **角落悬停触发**：指针由“不在”进入“在”所选角落 32×32 区域（任一屏幕 `frame`，`:112-114`）时展开吊栏，但需：无状态栏菜单、无模态窗口、非关于对话框、设置窗口不可见、无鼠标键按下、吊栏当前不可见（`:115-123`）。
   - 状态栏图标：左键切换吊栏；右键弹出上下文菜单（先收起吊栏）（`:108-111`）。
   - **右键菜单顺序**（`:127-143`）：睡眠三项（状态行禁用、开关、刷新）+分隔线 → `展开 / 收起挂载线（<快捷键>）` → `打开最近访问文件（…）` → `打开剪贴板历史（…）`（任一热键未注册，标题追加 `（全局快捷键不可用）`）→ 分隔线 → `新建`子菜单（MD/TXT/JSON/XML/CSV 文档，标题为扩展名大写+` 文档`）、`导入文件…` → `打开存储目录`、`设置…`、`关于 AgentAssistant` → 分隔线 → `退出 AgentAssistant`。
   - **新建文档**：弹窗输入名称，默认 `未命名`；trim 后为空则 `未命名.<ext>`；已以 `.<ext>`（不区分大小写）结尾则不重复追加；初始内容：json=`{\n  "note": ""\n}\n`，xml=`<?xml version="1.0" encoding="UTF-8"?>\n<note>\n  <text></text>\n</note>\n`，csv=`名称,内容\n便签,\n`，md=`# 便签\n\n`，txt=空（`:167-176`）。
   - **导入**：NSOpenPanel 多选、不可选目录、类型限制为受支持扩展名、提示 `文件会复制到 AgentAssistant，原文件保留。`；逐个 `importFile`，错误合并用换行显示；导入后展开吊栏（`:156-165`）。`application(_:openFiles:)` 同样走导入（`:280`）。
   - **粘贴/拖放（pasteFrom）**（`:200-211`）：优先文件 URL（仅 file URL）→ 导入；否则 PNG 数据 → `截图-yyyyMMdd-HHmmss.png`；否则 TIFF 转 PNG 同名；否则文字 → `便签-yyyyMMdd-HHmmss.md`；否则错误 `剪贴板中没有可挂载的文件、图片或文字。`。成功后展开吊栏。
   - **打开文件**：以 `standardizedFileURL` 为键复用已开编辑器（取消最小化并置前）；新建编辑器时 `recordAccess`；编辑器关闭后移出字典（`:177-188`）。
   - **删除**：若有编辑器先 `flush`，失败提示 `当前修改保存失败，请先处理编辑窗口。`；成功关闭；`剪贴板历史.md` 额外清空隐藏记录；`trash`（`:189-197`）。
   - `openLatestFile`：`latestFile()` 为空则展开吊栏（`:216-219`）。
   - **设置应用**（`:231-249`）：打开设置时释放三个全局热键（让录入器可接收）；保存前**试注册**三个新热键，任一失败抛 `快捷键被系统或其他应用占用，请更换组合键。`；成功才 `save`、更新触发角、剪贴板保留天数、立即 prune、重建/停止监视器；窗口关闭后重新注册热键。
   - **关于**：版本/构建号取自 Info.plist；文本含触发角、`停留时保持显示，离开后 3 秒收起。`、三个热键及可用状态（`可用`/`不可用（设置中暂停，或已被占用）`）、剪贴板记录状态（`已关闭`/`已开启，保留 N 天`）、截图监听状态、存储目录（`:250-272`）。
   - **退出保护**：睡眠切换进行中取消退出；任一编辑器 `flush` 失败提示 `有文件保存失败，已取消退出。` 并取消退出（`:273-276`）；最后窗口关闭不退出；Reopen 展开吊栏。
   - 主菜单：应用菜单（关于、设置… ⌘,、退出 ⌘Q）、编辑（撤销/剪切/复制/粘贴/全选）、文件（导入文件… ⌘O、关闭窗口 ⌘W）（`:96-107`）。
   - 截图导入文件名：剪贴板来源 `截图-<Unix秒>.png`（`:64`）。
3. 持久化：调用 FileStore/ClipboardHistory/AppSettings，不自有格式。
4. 系统能力：`NSStatusBar`/`NSStatusItem`、`NSMenu`、`NSEvent.mouseLocation`、`NSScreen.screens`、`NSOpenPanel`、`NSAlert`、`NSWorkspace.open`、`NSPasteboard`、`NSBitmapImageRep`（TIFF→PNG）、`UTType`、Timer、Notification。
5. 纯逻辑：新建文档的命名/初始内容规则、粘贴分支优先级；其余为 GUI 编排。

---
## 7. Shelf.swift（289 行）—— 吊栏面板与卡片

1. 职责：屏幕边缘的透明浮动面板，按“旧→新”展示最近 3 天文件卡片，支持拖入、粘贴、拖出、点击打开、删除、自动收起。
2. 行为与业务规则：
   - **自动收起策略**（`ShelfDismissalPolicy`，纯逻辑，`:9-16`）：指针在区域内或正在拖拽 → 清空倒计时；离开且无倒计时 → 设定 `now+3 秒`；`now >= deadline` 即收起；重新进入取消倒计时。区域 = 吊栏窗口 frame ∪ 触发角落区域（`App.swift:47`）。每 **0.1 秒**采样（`:126`）。
   - **条带布局**（`ShelfStripLayout`，纯逻辑，`:19-31`）：`cardWidth=112`、`spacing=24`、`inset=8`、`maxVisible=7`、`pitch=136`；`visibleCount=0`(total=0) 否则 `max(1, min(7, total, floor((available-16+24)/136)))`；`width(n)=n*136-24+16`；`cardX(i)=8+i*136`；`newestOffset=max(0,width(total)-viewport)`。可用宽度 = 画布宽 − 2×76(foldGutter) − 12 − 28（`:144`）。
   - 面板：无边框、非激活、透明、无阴影、层级 floating、`canJoinAllSpaces`+`fullScreenAuxiliary`、高度 84、`canBecomeKey=true`、`canBecomeMain=false`（`:4-7,64-66`）。卡片条左旧右新，展开时滚动到最新端，超出的折叠在左侧；折叠提示文案 `‹ 更早 N`、`更新 N ›`（N=0 隐藏）（`:98-102`）。
   - 空态文案 `拖入文件，或按 ⌘V 粘贴`；`+` 按钮菜单（新建/导入）（`:49,160-165`）。
   - **自动滚动**：鼠标在条带垂直范围内、且位于条带左边缘（左侧 76 点 gutter 到 +40 点）向更早滚，右边缘反之；每 tick 步长 34 点、动画 0.1 秒，拖拽中或有按键按下时不滚（`:104-118`）。
   - **刷新判据**：签名 = 各文件 `path:修改时间:lastAccessed` 以 `|` 连接，不变则不重建（`:139-140`）。
   - **外部点击收起**：全局监视 left/right/otherMouseDown；本地监视排除吊栏自身窗口、状态栏图标事件、`+` 菜单弹出期间（`:128-136`）。吊栏窗口内 ⌘V → 触发 `paste`（`:132`）；Esc(53) 隐藏窗口（`:211`）。
   - **拖入**：画布注册 `fileURL/png/tiff/string`；有文件 URL → 导入，否则发 `AgentAssistantPasteboardDrop` 通知交给粘贴逻辑（`:190,205-210`）。
   - **卡片**（`FileCard`，`:215-289`）：尺寸 112×76；图片文件显示缩略图（宽 104，高在 12–46 之间），文本文件取前 **1800 字节**按 UTF-8 解码作摘录；悬停显示 × 删除按钮；剪贴板历史卡片边框橙色并带剪贴板徽标，tooltip 带 `（剪贴板历史，自动记录复制的文字）`；显示时间 `lastAccessed` 的本地短时间；鼠标移动 >5 点开始拖拽（`NSDraggingItem`，复制语义，文件 URL）；未拖拽的 mouseUp 触发打开；拖拽被成功接收（operation 非空）触发 `onAccess`（更新访问时间）。
3. 持久化：无（读 FileStore）。
4. 系统能力：`NSPanel`、`NSScrollView`、`NSTrackingArea`、`NSDraggingSource/Destination`、`NSEvent` 全局/本地监视器、Core Animation、SF Symbols、`NSWorkspace.icon(forFile:)`。
5. 纯逻辑：`ShelfDismissalPolicy`、`ShelfStripLayout`、`foldedCounts` 的算法（依赖视图 frame，推断可抽象）。其余为 GUI。

---
## 8. Editor.swift（298 行）—— 文档编辑窗口

1. 职责：按扩展名提供编辑视图：文本源码、Markdown 预览、CSV 表格、JSON/XML 树、图片预览；自动保存。
2. 行为与业务规则：
   - 窗口 1000×720，最小 620×420；`representedURL`=文件 URL；图片文件不读文本（`:25-31`）。
   - 模式切换仅对 `csv/json/xml/md/markdown`：csv 标签 `表格|源码`，json/xml `树状|源码`，md `编辑|预览`（`:36-40`）。
   - **自动保存**：每次改动标记 dirty，**0.35 秒**防抖后 `flush`（原子写 UTF-8 并记录访问）；关闭窗口/退出前强制 flush；失败显示 `保存失败：…` 并阻止关闭（提示 `文件尚未保存，窗口将保留。请检查存储目录和可用空间，然后重试。`）（`:104-131`）。窗口成为 key 时 `onAccess` 记录访问（`:132`）。
   - 解析失败自动切源码并提示 `格式有误，已打开源码：<错误>`（`:93-95`）。
   - **外部热重载**：`reloadFromDiskIfClean`——无未保存改动且磁盘文本不同才重载（剪贴板历史写入后触发）（`:118-122`）。
   - CSV：行号列 `行`；列名 A..Z、AA…；增删行列；删除列需输入字母（最多 4 位，大写 A–Z），未输入合法则忽略；删除全部行后保留 `[[""]]`；新增行宽度取当前最大列数（`:136-170`）。
   - JSON 树：列 `字段 / 节点`、`类型`、`值（双击编辑）`；键仅在父为 object 时可编辑；容器行值显示 `N 项`；改类型需确认并清空（number→`0`，boolean→`false`）；新增节点键 `newField`、冲突则 `newField2…`（数组为下标）；根非容器时提示 `先将根节点类型改为 object 或 array。`；数组删除后重新编号（`:172-258`）。
   - XML 树：属性显示为 `@name`；可新增 子元素（`element`）/属性（`attribute`、`attribute2`…）/文本（`文本`）；不可删除文档或根元素；每次修改先把序列化结果重新解析验证，失败回滚（`:196-257`）。
   - **Markdown 预览**（基础子集，`:259-280`）：按 `\n` 逐行；```` ``` ```` 开头行（任意长度前缀，仅检测 3 个反引号起始）切换代码态且该行不显示；`#`×1–6 + 空格为标题，字号 `30-3×级数`；`- `/`* ` 行首替换为 `• `；行内 `**粗体**`、`` `行内代码` ``（正则 `\*\*(.+?)\*\*`、`` `([^`]+)` ``）。
3. 持久化：写回原文件（UTF-8、原子）。
4. 系统能力：`NSTextView`、`NSTableView`、`NSOutlineView`、`XMLDocument`、`NSImageView`、`NSWorkspace.activateFileViewerSelecting`、`DispatchWorkItem`。
5. 纯逻辑：自动保存防抖/脏标记、CSV 列名↔索引算法、Markdown 行分类；其余 GUI。

---
## 9. ScreenshotMonitor.swift（214 行）—— 截图会话监听

1. 职责：仅在“截图会话”内接收新截图（文件或剪贴板），持久化去重，绝不把截图目录当导入队列。
2. 行为与业务规则：
   - **会话开启来源**（非测试目录模式）：NSWorkspace `didLaunchApplication`/`didActivateApplication` 通知且应用 bundleID ∈ {`com.apple.screencaptureui`, `com.apple.screenshot.launcher`}（`:27,78-83`）；键盘（本地+全局监视）⇧⌘ + keyCode ∈ {20(3), 21(4), 23(5)}，若同时按 ⌃ 则 `clipboardRequested=true`，否则 nil，且 `restart=true`（`:91-95`）；Esc(53) 取消会话（`:92`）；窗口检测：`CGWindowListCopyWindowInfo` 查找截图相关进程的屏上窗口，尺寸宽 400–1100 且高 35–200 判为工具栏，出现即开始会话，消失且会话在身则把 deadline 压缩到 `min(deadline, 现在+30秒)`（`:111-124`）。
   - **定时器**：**0.4 秒** `scan()`（`:89`）。
   - **会话**：默认时长 **120 秒**（`beginCaptureSession(duration:120)`）；已有会话且非 restart 则忽略；`historyReady=false` 时拒绝（`:97-106`）；会话开始记录 `sessionStart`、deadline、剪贴板 changeCount；状态文案 `等待本次截图写入剪贴板` / `等待本次截图保存为文件`；取消后状态 `等待截图操作；历史图片不会自动导入`（`:33,105,109`）。
   - **输出目标判断**：读 `com.apple.screencapture` 的 `target-screenshot`，否则 `target`，值 `== "clipboard"` 即剪贴板模式（`:46-53`）；监视目录读 `location-screenshot` 否则 `location`（须以 `/` 或 `~` 开头，展开 `~`），否则 `~/Desktop`（`:54-65`）。每次读前 `CFPreferencesAppSynchronize`。
   - **文件模式**：会话开始先建基线（目录中现有文件路径集）；之后新文件须满足：路径不在基线、不在排除目录（本应用存储目录）下、扩展名属图片集合、是截图（xattr `com.apple.metadata:kMDItemIsScreenCapture` 存在，或文件名小写前缀 ∈ {`screenshot`,`screen shot`,`截屏`,`截图`,`屏幕快照`}）、常规文件、创建时间 `>= sessionStart`、大小 > 0、身份 id 未处理（`:125-129,172-180`）。
   - **稳定等待**：同一文件 size 与 mtime 不变连续 ≥ **0.8 秒** 后才导入；变化则重置计时；读入数据后必须能解码为图片（`:181-187`）。
   - **去重键（身份）**：`file:<st_dev>:<st_ino>:<birthtime.sec>:<birthtime.nsec>`（lstat）；内容键 `sha256:<小写十六进制>`；文件导入同时登记两键，剪贴板导入登记 `sha256:`（`:130-135,184,206`）。
   - **剪贴板模式**：changeCount 变化后取 `.png`，否则 `.tiff`/`public.heic`/`public.heif` 转 PNG；条件：会话在身且未超时、changeCount 变化、且（类型含 `screencapture`（不区分大小写）或 `clipboardExpected` 或系统配置为剪贴板），且数据可解码为图片（`:191-207`）。
   - **先落账再导入**：`deliver` 先追加 Receipt 并原子持久化，再执行导入；成功则结束会话、状态 `已挂载本次截图`；失败回滚账本，状态 `本次截图导入失败，可用 ⌘V 重试`；持久化失败状态 `截图记录保存失败，未导入：…`（`:140-155`）。
   - 账本不可读 → `historyReady=false`，状态 `截图记录无法读取，已暂停自动挂载；可用 ⌘V`（`:44`）；目录不可读 → `无法读取截图目录，自动挂载暂停：…`（`:71`）。
   - 空闲时不访问截图目录（避免启动阻塞，`:73-75`；VALIDATION.md 1.4.0 补充记录）。
   - 测试模式（`watchDirectory != nil`）：仅监视该目录，不挂系统监听，账本文件名 `screenshot-history-<存储目录名>.json`（`:37`）。
3. 持久化：`screenshot-history.json`：`[{"identifiers":["file:16777234:12345:1760000000:123456789","sha256:ab12…"],"source":"/Users/x/Desktop/截屏….png"|"system-screenshot-clipboard","processedAt":<Date，Apple 参考日期秒，推断>}]`（`:7-11`）。
4. 系统能力：`NSWorkspace` 通知、`NSEvent` 全局/本地键盘监视（全局需辅助功能，代码注释称可选）、`CGWindowListCopyWindowInfo`（可能涉及屏幕录制权限，推断）、`CFPreferences`、`getxattr`、`lstat`（birthtimespec）、CryptoKit SHA256、`NSImage`/`NSBitmapImageRep` 解码与转码（HEIC/TIFF→PNG）、`NSPasteboard`。
5. 纯逻辑：账本读写/去重、`isScreenshot` 文件名规则、稳定性判定、`receiveClipboard`（对外暴露的可注入入口）、`beginCaptureSession/cancel`；依赖系统：事件源（通知/键盘/窗口列表）、剪贴板读取、图片解码、xattr。

---
## 10. CaptureProbe.swift（24 行）—— 截图实机探针

1. 职责：`--capture-probe` 隔离窗口，提示用户用 ⇧⌘5 截图，结果只写工程目录。
2. 行为：输出目录 = 应用包所在目录下 `capture-probe/`（存储 `capture-probe/Files`），成功后写 `capture-probe/success.txt`（内容为副本路径）；剪贴板截图文件名固定 `live-system-screenshot.png`；窗口 640×220 每 **0.5 秒**刷新状态/接收数量/剪贴板类型列表（`CaptureProbe.swift:5-21`）。
3. 持久化：`success.txt`。4. 系统能力：NSWindow、NSTextField、主菜单、`NSApp.run`。5. 全部依赖 GUI，重写可省略。

---
## 11. PowerService.swift（128 行）—— pmset 电源后端

1. 职责：读取/设置系统“永不睡眠”（`pmset disablesleep`），可注入命令运行器以便测试。
2. 行为：
   - `SystemCommandRunner.run`：`Process` 执行指定可执行文件，stdout 与 stderr 合并到同一管道、stdin 为空，读到 EOF 后等待退出；返回 `(状态码, UTF-8文本)`（`PowerService.swift:12-28`）。
   - **读取**：执行 `/usr/bin/pmset -g`；退出码非 0 → `commandFailed(trim(输出))`；解析：逐行按空白拆分，仅当恰好 2 个字段且首字段为 `SleepDisabled` 时，`1`→true、`0`→false、其他值抛 `unreadableState`；无此行也抛 `unreadableState`（`:63-92`）。含制表符、首字段如 `OtherSleepDisabled`、字段数 ≠ 2 均不识别（`PowerTests.swift:107`）。
   - **写入**：执行 `/usr/bin/osascript -e <脚本>`，脚本固定为 `do shell script "/usr/bin/pmset -a disablesleep 1|0" with prompt "AgentAssistant 需要管理员权限来修改永不睡眠设置。" with administrator privileges`（`:78-84,95-97`）；退出码非 0：若输出匹配正则 `\(-128\)\s*$` → `cancelled`（与语言无关），否则 `commandFailed(trim(输出))`；成功后**回读** `pmset -g`，不一致抛 `verificationFailed`（`:98-108`）。
   - `trim`：去首尾空白换行，空则 `命令未返回错误详情。`，最长取前 2000 字符（`:110-113`）。
   - 错误中文文案：`无法从系统读取 SleepDisabled 状态。请右键选择“刷新状态”重试。`、`系统命令执行失败：\n<detail>`、`已取消管理员授权。`、`命令已执行，但系统状态与请求不一致。请刷新状态后重试。`（`:36-47`）。
   - `DemoPowerService`：内存假后端，用于测试/UI 测试（`:117-128`）。
3. 持久化：无（系统电源设置由 pmset 持久化）。
4. 系统能力：`/usr/bin/pmset`、`/usr/bin/osascript`（AppleScript `with administrator privileges` 弹系统授权框；**未**使用 AuthorizationExecuteWithPrivileges / SMJobBless，亦未用 sudo）。
5. 纯逻辑：`parseEnabled`、`authorizationScript`、错误映射、`trim`、状态机均纯；仅 `SystemCommandRunner` 触系统。以 `CommandRunning` 协议隔离，非常适合 Rust trait 注入。

---
## 12. SleepController.swift（85 行）—— 睡眠状态机

1. 职责：串行化 读取/切换 操作，维护 UI 状态，保证不出现重叠的特权命令。
2. 行为：
   - 状态：`loading`、`ready(Bool)`、`changing(previous)`、`unavailable(msg)`；标题 `正在读取系统状态…`/`永不睡眠：已开启`/`永不睡眠：已关闭`/`正在切换睡眠设置…`/`永不睡眠：状态未知`（`SleepController.swift:3-26`）。
   - `refresh()`：若 `isWorking` 则忽略；后台读取，成功 `ready`，失败 `unavailable(描述)`（`:44-55`）。
   - `toggle()`：若 `isWorking` 则忽略；先置 `changing`；后台**重新读取**当前值再写入其取反值（防外部变更），成功 `ready(新值)`（`:57-70`）；失败则回读真实值并置 `ready(actual)`（回读也失败置 `unavailable`），除 `cancelled` 外调用 `onError`（`:71-83`）。
3. 持久化：无。4. 系统能力：Swift 并发（`Task.detached`、`@MainActor`）。5. 全部纯逻辑，可脱离 GUI（Rust 用 trait + 互斥标志实现）。

---
## 13. SleepMenu.swift（68 行）—— 睡眠菜单项

1. 职责：把睡眠控制器接到右键菜单，定时同步状态。
2. 行为：启动即刷新；**5 秒**重复定时器刷新；订阅 `NSWorkspace.didWakeNotification` 唤醒即刷新（`SleepMenu.swift:20-32`）。菜单项：状态行（禁用，tooltip `系统睡眠开关；退出 AgentAssistant 后保留当前设置。切换时需要管理员授权。`，unavailable 时 tooltip 为错误信息）、分隔线、开关项（`开启永不睡眠`/`关闭永不睡眠`，工作中禁用）、`刷新状态`（工作中禁用）、分隔线（`:40-59`）。点击开关先 `NSApp.activate`（使授权框前置）（`:61-65`）。错误通过 `showError` 弹窗（`:17`）。
3. 持久化：无。4. 系统能力：NSMenuItem、NSWorkspace 通知、Timer、NSApp.activate。5. 状态→文案映射纯逻辑；菜单本体依赖 GUI。

---
## 14. BrandIcon.swift（82 行）—— 矢量图标

1. 职责：用 AppKit 绘制菜单栏模板图（22×22，`isTemplate=true`，accessibilityDescription `AgentAssistant 智能体助手`）与应用图标（1024 基准、圆角方形 84..940、半径 194、蓝紫渐变、白色对话气泡+双眼+青色星芒；小于 64px 不画外阴影）。
2. 几何常量见 `BrandIcon.swift:18-82`。3. 持久化：构建时生成 `Resources/AppIcon.icns/png`。4. 系统能力：NSBezierPath、NSGradient、NSBitmapImageRep。5. 纯绘制；Rust 重写可直接复用现有 `AppIcon.png/icns` 与模板图资源，无需重画。

---
## 15. 现有测试覆盖

### 15.1 SelfTests.swift（`--self-test`，148 行，无 GUI，可脱离窗口运行；个别用 NSPasteboard/XMLDocument）
- CSV：6 组往返（空、普通、含逗号/引号/换行、空字段、`\r\n`+emoji、非矩形）；`a,b\r\n1,2\r\n` 解析；未闭合引号必须抛错（`SelfTests.swift:5-8`）。
- JSON：5 个输入（对象含数组/null/中文/空对象、数组、`null`、字符串、`1.25e3`）语义往返；标量类型识别（number/boolean）；编辑后编码含新值（`:9-16`）。
- XML：属性节点在子节点首位；注释保留；属性值 `2&3` 转义往返（`:17-20`）。
- FileStore：重名避让；原子保存；旧→新排序；导入复制不覆盖原文件；重开应用后访问序保留；后台读取不改变访问序；删除文件后 latest 回退；空目录 latest 为 nil；粘贴 Markdown 内容保真；新建/导入/编辑后均成为 latest；空 PNG 文件可成为 latest 且 `isImage`（`:21-50`）。
- 3 天保留：fresh/edge(差 60 秒)/stale(超 60 秒)；`recentFiles` 仅返回 `[edge, fresh]` 旧→新；过期文件仍在磁盘（`:51-61`）。
- ShelfStripLayout：0 张→0；5 张全显；12 张上限 7；窄屏按宽度取 4；极窄至少 1；最新端偏移（12 张/7 视口= `cardX(5)-inset`；3 张全显偏移 0）（`:62-68`）。
- 设置：默认值；旧键 `TCenter.settings` 兼容；保存后重读相等；shelf==latest 视为冲突并回落默认；旧版 JSON（无剪贴板三键）迁移并取默认；剪贴板快捷键与 latest 冲突被检出；保留天数 99→30、`recordsClipboard=false` 可持久化；默认剪贴板快捷键与已有 shelf 快捷键相同时让位（`:69-95`）。
- 剪贴板历史（`checkClipboardHistory`，`:111-148`）：首次复制前无 `.md`；超过保留期条目丢弃；最新在前；来源路径/应用名不写入；代码围栏用 4 个反引号包住含 ``` 的内容（Swift 来源）；普通文字（含缩进、空行、`**粗体**`）原样保留；条目标题为 `### yyyy-MM-dd HH:mm:ss`；文件出现在 `store.files()` 且 `isClipboardHistory`；同文再次复制不重复（条数 2）；启发式：`func a() {…}` 来自 Notes→`""`，两行中文文字→nil，`ls -la` 来自 Terminal→`""`；重启后条目保留；保留期改 1 天并 prune 后清空且文件含 `暂无记录`；剪贴板读取：纯文本捕获、文件复制忽略、ConcealedType 忽略；`clear()` 后重开为空。
- 四角几何（两个屏幕 frame，含负坐标）：所选角触发、菜单栏中部不触发、其它角不触发、`shelfFrame` 在屏幕内（`:97-105`）。

### 15.2 UITests.swift（`--ui-test`，281 行，需 AppKit 窗口/渲染，写 `build/ui-check/`）
- 图标：菜单图标为模板、22×22、描述文案；`appIcon` 在 16/32/128/256/512/1024 尺寸像素尺寸正确，角像素透明(<0.01)、中心不透明(>0.99)、可编码 PNG（`UITests.swift:6-15`）。
- 编辑器：5 个样例（md/json/xml/csv/txt）渲染；备选视图切换；txt 经文本视图写入后磁盘一致；csv 经单元格修改后 `parse` 一致；json 树第 7 行值编辑后最后子节点值更新；xml 树第 2 行编辑后根属性 `name` 变更；PNG 图片编辑器渲染（`:26-60`）。
- 剪贴板卡片：记录一条代码后 `files()` 含 `isClipboardHistory`（`:61-62`）。
- 吊栏：`+` 菜单“新建”子项 representedObject 恰为 `["md","txt","json","xml","csv"]` 且 target/action 就位，最后项 `导入文件…`；`+` 按钮存在、宽 28、位于滚动区右侧；10 个近期+1 过期文件→卡片 10 张、不含过期、可见 `卡片-3..卡片-9`（7 张）、左折叠 3/右折叠 0、折叠文案 `‹ 更早 3` 可见；滚到最左→折叠 `(0,3)`；空吊栏仍有添加按钮；窗口背景透明、宽=`visibleFrame.width-20`、高=84；四个角位置 `frame == shelfFrame`（`:62-117`）。
- 自动收起时钟（纯逻辑）：悬停保持；离开 2.9 秒不收、3 秒收；重新进入取消；拖拽保持；拖拽结束于外部重新计时 3 秒（`:93-107`）。
- 设置窗口：3 个录入器、角落下拉、保存按钮存在；模拟 ⌃⌘J 录入成功；重复快捷键保存被拒（`applied==nil` 且窗口仍可见）；恢复后选右下角可应用（`:108-127`）。
- 截图监视器（隔离目录）：空闲启动不访问目录；会话中才校验目录（出现 `无法读取`）；会话外/历史图片不导入；普通命名图片不导入；会话内 `截图-current-session.png` 恰导入 1 张；删除副本、重启监视器、改名同图不再次导入；取消/超时(`duration:0.1`)不导入；新会话中不同图片导入（共 2 张）；剪贴板：会话外不导入、`clipboardRequested:true` 下纯 `public.png` 导入、文件模式下普通复制图不导入、同图第二次被持久化去重（`:128-196`）。
- 应用集成（`AppDelegate` 用 F17/F18/F19 +⌃⌥⌘ 热键、内存电源后端、关闭监视）：右键菜单前 5 项结构（状态行禁用、分隔线、开关、`刷新状态`、分隔线）；菜单状态更新到 `永不睡眠：已关闭`→点击→`已开启`→外部改回→刷新→`已关闭`；Carbon 热键冲突检测（同组合再注册 `isRegistered==false`）；通过 `CreateEvent/SendEventToEventTarget` 注入 id=1/2/3 热键事件；空存储 latest 不崩溃；粘贴通知生成 `.md` 且内容一致；latest 打开文本编辑器、最小化后恢复、图片预览含 NSImageView；窗口成为 key 回调更新访问序；同文件不重复创建窗口；剪贴板热键打开 `剪贴板历史.md` 窗口；右键菜单含 `打开剪贴板历史（⌃⌥⌘F17）`（`:197-280`）。

### 15.3 Tests/PowerTests.swift（`zsh scripts/test-power.sh`，18 项，仅编译 PowerService+SleepController+PowerTests，无 AppKit）
解析 `SleepDisabled\t\t1` 与 `SleepDisabled    0`；非法输入 `sleep 0`/`SleepDisabled 2`/`10`/`1 extra`/空串/`OtherSleepDisabled 1` 全部 `unreadableState`；读取只调用 `/usr/bin/pmset -g`；读取失败 `commandFailed("not available")`；两方向写入先 osascript（含 `pmset -a disablesleep 0/1` 与 `with administrator privileges`）再回读 `pmset -g`；`osacompile` 编译授权脚本（需本机，不执行）；`-128` 输出（中文"用户已取消。 (-128)"）→ `cancelled` 且只调用 1 次；命令失败文案透传；成功但回读不一致 → `verificationFailed`；控制器：启动只读不写；两次 toggle 写入序列 `[true,false]`；外部改变后 toggle 重读；取消不弹错误且状态保持；命令失败只报错一次；读取失败 → `unavailable` 且 `enabled==nil`；刷新可恢复；阻塞写期间再次 toggle/refresh 不产生重叠写入（并发互斥）。

---
## 启动参数清单（`main.swift:3-17`，`App.swift:60`）

| 参数 | 作用 | 退出码 |
|---|---|---|
| 无 | 正式运行：accessory 应用，菜单栏图标 + 三个全局热键 + 监视器 | 常驻 |
| `--show` | 启动完成后立即展开吊栏（`App.swift:60`） | 常驻 |
| `--self-test` | 运行 `runSelfTests()`，不启动 NSApplication 事件循环；输出 `AgentAssistant self-test: PASS` | 0 / 1 |
| `--ui-test` | 在 accessory 应用上下文运行 UI 冒烟测试；输出 `AgentAssistant UI smoke: PASS`；产物写 `./build/ui-check/` | 0 / 1 |
| `--capture-probe` | 切 `.regular`，开窗口验证 ⇧⌘5 实机截图，结果写应用包同级 `capture-probe/` | 正常退出 0；失败 1 |

另：`application(_:openFiles:)` 处理系统“用此应用打开”文件列表（Info.plist 声明的文档类型），按导入处理（`App.swift:280`）。构建脚本：`scripts/build.sh`（生成图标→`swift build -c release`→打包 `.app`→ad-hoc `codesign --sign -`）；`scripts/test-power.sh`（`swiftc -swift-version 6` 仅编译 Power 相关三文件并运行）。

---
## 纯逻辑 vs 系统边界总览（供 Rust crate 划分，含“推断”）

可脱离 GUI、适合放进纯 Rust core crate：
- `FileStore`（除 `trash`）、访问历史 JSON、3 天窗口、重名规则、扩展名集合（`Models.swift`）
- `CSVCodec`、JSON 树编解码（语义；注意 `sortedKeys`、`withoutEscapingSlashes`、顶层标量，与 serde_json 的 pretty 缩进（Foundation 为 2 空格，推断）需对齐）、`readText`
- `ClipboardFormatter`、`ClipboardHistory`（含 Markdown 生成）
- `KeyboardShortcut`/`AppSettings`/`TriggerCorner` 的校验、迁移、几何
- `ShelfDismissalPolicy`、`ShelfStripLayout`
- `PmsetService.parseEnabled`/授权脚本/错误映射、`SleepController` 状态机（命令运行器注入）
- `ScreenshotMonitor` 的账本/去重/稳定性/会话逻辑（若把事件源与剪贴板、图片解码抽象成 trait；当前类内部耦合了 NSEvent/NSWorkspace，推断需要重构）

必须依赖 macOS 系统：状态栏与菜单、NSPanel 浮动吊栏、拖放（源与目标）、Carbon 热键、NSEvent 全局/本地监视、NSWorkspace 通知与前台应用、NSPasteboard 轮询、CGWindowList、CFPreferences、xattr/lstat、`trashItem`、NSOpenPanel/NSAlert、AppKit 编辑器控件、`XMLDocument`、UserDefaults、osascript 授权。

---
## Rust 重写难点（按难度从高到低）

1. **整套 AppKit GUI（吊栏面板 + 编辑器 + 设置窗口）**：自绘卡片/阴影/挂绳、`NSPanel` 非激活浮动且 `canJoinAllSpaces+fullScreenAuxiliary`、拖放源/目标、`NSTableView/NSOutlineView` 树表编辑、`NSTextView`、NSSegmentedControl。需要 `objc2` + `objc2-app-kit`（或 Tauri/egui 重做，但面板层级与非激活行为跨框架难以复刻）。工作量最大、行为一致性最难。
2. **ScreenshotMonitor 的事件源组合**：NSWorkspace 通知（launch/activate screencaptureui 与 screenshot.launcher）、NSEvent 全局键盘监视（需辅助功能授权，`objc2` 可调但 block 回调/生命周期复杂）、`CGWindowListCopyWindowInfo` 窗口尺寸启发式、`CFPreferences` 读取 `com.apple.screencapture`、`getxattr`、剪贴板 HEIC/TIFF→PNG 转码（需 ImageIO/`image` crate + libheif）。
3. **拖放（作为拖拽源把文件 URL 拖到其他应用 + 接收 fileURL/png/tiff/string）**：依赖 `NSDraggingSource/Destination` 协议，Rust 里要用 `objc2` 的 `declare_class!` 子类化 NSView，难度高。
4. **Carbon 全局热键**：`InstallEventHandler`/`RegisterEventHotKey`（`carbon` 框架），可用 `global-hotkey` crate（底层同为 Carbon，推断）；但需保留“注册失败即冲突”语义与 ⌘⌥⌃ 修饰位映射、设置窗口打开时暂停。难度中。
5. **NSStatusItem 左右键区分 + 鼠标位置每 100ms 轮询的触发角落**：可用 `tray-icon` + `NSEvent.mouseLocation`（`objc2`）；右键菜单需动态构建并 `performClick`。难度中。
6. **NSPasteboard 轮询**（`changeCount`、types、`NSFilenamesPboardType`、前台应用 bundleID、本应用 keyWindow.representedURL）：`objc2-app-kit` 可实现，难度中；`arboard` 不暴露 types/changeCount，需直接绑定。
7. **XMLDocument 等价物**：`nodePreserveAll`、属性节点可编辑、序列化再解析验证；Rust 缺少同等 DOM（`roxmltree` 只读，`xmltree`/`quick-xml` 需自建保真层）。难度中，主要是行为保真（注释、实体、空白）。
8. **管理员授权的 pmset**：`std::process::Command` 调 `/usr/bin/osascript` 即可，几乎零难度；若改用 `AuthorizationExecuteWithPrivileges`（已废弃）则更难，现有代码**未使用**。
9. **其他**：`trashItem`（`trash` crate）、原子写（`tempfile`+rename）、SHA-256、`lstat` birthtime（`std::os::macos::fs::MetadataExt`）、JSON/日期（Apple 参考日期 vs ISO8601 的兼容）均为低难度。
10. 构建与分发：`.app` 打包、Info.plist（LSUIElement、`NSScreenCaptureUsageDescription`）、ad-hoc `codesign`、BundleID `local.tcenter.app` 需保持以延续 UserDefaults 与权限授予（推断：BundleID/签名变化会使 TCC 授权失效）。

---
## VALIDATION.md 记录的“未验证 / 残留风险”要点（均摘自 `VALIDATION.md`，行号为文内行）

- 真实 ⇧⌘5 截图到自动挂载的端到端验证**始终未完成**（`:61,86-88,101,112,121,129`）；截图回归靠内部会话入口注入事件，不等同真实系统事件；剪贴板截图场景代码 1.3.1 时未重新运行测试（`:128`），后续版本的 `--ui-test` 覆盖了注入式场景。1.4.0 的实机检查明确“真实截图流程没有在本轮扩展验收”（`:50`）。
- 向外部软件拖放文件（Finder、聊天软件）未实机验证（`:50,61,88`）。
- 多屏、全屏应用、长时间运行、大文件性能未验收（`:50,91`）；实机仅单屏 1920×1243（`:50`）。
- 点击 × 后系统废纸篓恢复流程未验证（`:90`）。
- 真实管理员授权切换睡眠未验证：界面工具报告 Mac 已锁定，未记为通过；仅用内存后端和只读 `pmset -g` 实测（`:32,34`）；18 项测试均使用模拟后端（`:30`）。
- 全局快捷键实机验证使用合成 CGEvent，而非物理键盘；鼠标受干扰的轮次未计入（`:50`）。
- 剪贴板历史：AgentAssistant 自身无法被 Computer Use 授权，吊栏角标与设置窗口点击由界面回归覆盖，非实机（`:7`）。
- 截图目录访问在真实会话中取决于系统权限与文件系统响应（`:61`）；曾发现启动时同步读取下载目录阻塞主界面，已改为会话开始时才读（`:59`）。
- Markdown 预览仅为基础子集（标题/列表/粗体/行内代码/围栏）；应用为 ad-hoc 临时签名，未做 Developer ID 公证（`:93`）。
- 历史小问题（已修复）：Markdown 属性字典重复键崩溃（`:93`）；旧版全用户目录 Spotlight 查询曾把测试图片当截图导入（`:110`）；小尺寸图标外阴影溢出（`:20`）。
- 历史版本中的若干“未运行自动测试”条目（1.3.2、1.3.3、1.3.4，`:136,142,149`）后续由 1.4.0 的回归覆盖，但当时的实机交互未单独记录。
- 代码层面的潜在差异点（推断，非 VALIDATION 所述）：①`.access-history.json` 以文件名为键，目录内同名替换/移出再放回会继承旧访问时间；②`ClipboardHistory.record` 的去重只比较最新一条；③`maximumLength` 以字符数而非字节数；④CSV `encode` 不输出尾换行；⑤JSON 日期编码在三个文件中不一致（见第 0 节）。
