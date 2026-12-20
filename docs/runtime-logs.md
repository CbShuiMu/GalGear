# 运行日志

桌面程序在加载配置、创建窗口之前，在 **GalGear.exe 所在目录的 `logs`** 下创建日志，例如 `galgear_2026-11-06_143025_123.log`。文件名使用启动时的本地时间（毫秒）；同一时间启动多个实例时增加数字后缀，已有文件不会被覆盖。工作目录、便携模式和用户配置目录不影响日志位置。日志保留到用户自行删除，不自动上传。

文件为 UTF-8 JSON Lines，每行一个记录。普通记录包含带时区的时间、启动后毫秒数、日志级别、进程/线程、模块和消息。日志直接写入文件，错误额外调用刷盘，减少崩溃前尾部信息丢失。

## 排查顺序

1. 按发生时间选择对应的日志，先查看 `session_start` 的版本、系统架构、程序位置和运行环境，以及 `webview_diagnostics_ready` 的实际 WebView2 版本、浏览器 PID 和程序路径。`desktop_setup` / `updater_start` 的 `available_webview_version` 来自系统可用运行时探测，旧日志中该字段名为 `webview_version`。
2. 搜索 `command_error`、`javascript_error`、`wasm_panic`、`galgear::panic`、`native_crash` 和后台警告。命令错误保留原有国际化错误码与脱敏后的错误详情，Rust panic 记录位置和强制捕获的堆栈。
3. 用 `request` 关联 `command_start` 与 `command_ok`/`command_error`，查看操作顺序与耗时；游戏操作同时记录合法的游戏哈希 ID。起点在后端接收命令时写入，结果由前端桥接报告，页面或进程提前退出时可能只留下起点，不能单凭缺少结束记录断定命令失败。
4. 结合 `state_loaded`、游戏进程 PID、运行状态变更，以及工具、自动备份、截图、资料更新和账号刷新事件判断上下文。原生后台事件直接记录，不依赖窗口仍然可用。
5. 完整退出流程具有 `shutdown_start` 和 `session_end`。`session_end webview_process_failed=true` 表示本会话曾收到 WebView2 的 `ProcessFailed` 事件，包括浏览器、渲染、GPU 等进程退出和渲染无响应，事件详情读取失败也会标记。`false` 表示本会话未观察到该事件；旧日志缺少此字段时应检查前面的故障记录。缺少退出记录可能由断电、强制结束或更新交接造成，需结合其他证据判断。

## 排查游戏库漏扫

从问题发生时的 `scan_start` 按编号查找同次扫描。启动、添加目录等自动扫描为 `full=false`，手动刷新为 `full=true`，两者均记录明细。自动扫描可复用文件缓存。日志可能包含游戏名称和目录路径，分享前请检查，优先截取相关行。

- `scan_detail` 的 `library` 按设置中的库顺序从 1 开始。`root_path` 记录脱敏后的库路径，普通遍历的 `path` 相对于对应库，空路径表示库根。搜索不到游戏名时逐级搜索父目录。被跳过的目录不会继续枚举其内容。
- `exe_choice` 记录候选数量和优先级，依次为 launcher、localized、new、default、patch，同级按路径排序。`cache` 的 decision 分为 miss（无旧条目）、hit（复用）、invalidated（文件指纹变化）和 refresh（强制重读）。`candidate_changed` 比较扫描候选与旧启动项，`preserved_executable` 标出沿用的旧路径，库外显示为 [external]。
- `child_game` 表示子目录已识别到游戏，忽略库根目录的 EXE。`root_fallback` 表示子目录没有找到游戏，改用根目录的 EXE。
- `user_blocked` 表示用户已屏蔽该目录，可在设置中打开相应游戏库的“已屏蔽文件夹”恢复。
- `folder_rule` 和 `tool_executable` 的 `rule` 表示命中的目录或程序过滤规则。`no_eligible_exe` 表示本层没有可选程序，`children` 为待查子目录数。`selected` 表示自动选中的候选，已有条目可能沿用已配置的启动程序。`lower_priority` 表示同目录有更优先的候选，`parent_executable` 表示上级已选中程序，停止递归。
- `symlink`、`already_visited`、`duplicate_id` 分别指链接、重复访问和条目合并。`depth_limit`、`folder_limit` 表示达到扫描限制。`error` 带有失败操作、错误类型和系统错误码。
- 按 `selected` 的 `id` 查找保存成功后的 `scan_result`。`pending` 表示待确认资料，`confirmed` 表示已确认，`excluded` 表示已排除，`invalid_exe` 表示启动路径不符合 EXE 要求，`removed_during_scan` 表示扫描过程中已移除。
- `scan_result` 中 `source` 区分 scan、cache、manual 和 excluded_entry。`reason=missing_from_scan` 表示本次未发现但从旧目录缓存保留，不代表文件一定被删除。`catalog_folder` 可按 ID 追溯旧目录。`previous_available` 和 `available` 对照启动路径可用性；不可用时在提交后检查目录，`directory` 区分 missing、not_directory、present、inaccessible 和 unchecked。离线磁盘也可能返回 missing。`missing_pending_folder` 表示游戏库仍可读但待确认游戏的目录已消失，该条目不再保留，不计入汇总中已保留的缺失项。`superseded_root` 表示子目录游戏取代旧版误识别的待确认根目录，`not_retained` 表示旧记录未被合并。
- `scan_stage` 分别记录遍历、封面、合并和保存耗时。`scan_candidates` 是去重后的候选数。`scan_summary` 的 EXE 数只含已遍历目录，detected = new + existing，catalog = confirmed + pending。retained 是其中未被本次扫描发现的保留项，unavailable 是启动路径不可用的条目，missing 只统计其中目录不存在的条目。检查 `scan_end` 的 cancelled 和警告数，取消时计数只代表已处理部分，`scan_failed` 按错误码排查。
- `scan_ui` 关联最近一次返回给前端的扫描，0 表示尚未收到扫描结果。`setup_state` 记录可展示数量、待确认行数和暂缓数，`setup_items` 分批记录待确认或暂缓 ID。`setup_search` 与 `setup_match` 通过 request 关联，记录数据源、自动匹配、候选数量、匹配或保存结果，不记录搜索词和响应正文。`setup_close` 记录关闭原因。`library_view` 的 matched 是实际进入游戏库或收藏页后筛选匹配的总数，含尚未滚动到的条目。
- `folder_action` 独立记录屏蔽、单项恢复、全部恢复及结果，成功时包含路径与前后计数，失败时记录错误码。

## 黑屏和界面无响应

- `webview_diagnostics_ready` 记录当前 WebView2 环境的 `BrowserVersionString`、`browser_pid` 和通过该 PID 查询的 `browser_exe`，主窗口与更新窗口共用此诊断入口。程序路径在写入时统一脱敏，支持含空格的 Windows 用户目录名。读取某项失败会记录具体错误，并将该项写为 `None` / `unavailable`，其余诊断继续工作。
- `webview_process_failed` 在同一条 ERROR 日志中记录窗口、进程异常类型、原因码、退出码（十进制及十六进制），以及启动时缓存的实际版本、浏览器 PID 和程序路径，并在返回前通过 `sync_data` 刷盘。即使事件详情读取失败，仍记录缓存的关联信息并刷盘。`browser_pid` 始终指所属浏览器主进程，JSON 顶层的 `pid` 指 GalGear 宿主；渲染和 GPU 故障需结合类型及转储定位。监听注册失败时记录 `webview_diagnostics_unavailable`。
- `webview_failure_report_folder` 记录运行时报告的崩溃转储目录；日志中的用户名仍会脱敏，故障机上需替换为实际用户目录。旧运行时不支持此接口时单独记录警告，不影响进程监听。转储由 WebView2 自行生成，GalGear 不复制或上传转储；转储可能含进程内存中的个人数据，分享前需确认内容与接收方。
- 主窗口的浏览器或主渲染进程退出后，后台线程只显示一次原生错误提示，指引用户退出并重新打开。提示不依赖 JavaScript，不自动退出或重启，不中断后台写入。GPU 或子框架退出只记录日志，由运行时或页面处理；渲染无响应仍记录事件，不能当成已退出。浏览器进程退出后仅刷新页面无法恢复，需重建 WebView 或重新打开程序（[微软进程故障处理说明](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/process-related-events)）。
- `view_applied` 表示 DOM 已应用。切换页面或弹窗类别时记录一次，例如资料确认关闭会从 `page=Home overlay=Setup` 变为 `page=Home overlay=None`。用同一页面加载内的 `view` 编号关联 `view_frames` 和 `view_frames_delayed`。页面可见且超过 2 秒仍未收到第二次帧回调时才记录延迟，回调随后到达时会记录实际耗时。新视图和页面隐藏会取消之前的帧检查，`frontend_visibility` 提供可见性上下文。
- `view_frames` 只说明浏览器执行了帧回调。即使回调正常，窗口合成或显示仍可能异常。如果 JavaScript 或 IPC 完全停止，前端也可能无法写出延迟记录。排查时结合原生进程事件和录像时间。

Windows 未处理异常回调使用预先打开的独立追加句柄，不使用普通日志锁或堆分配，尽力记录本地时间、异常码、故障地址、主模块基址及线程。它不阻止系统正常处理异常。Rust panic 堆栈在发行版中的符号信息取决于构建符号；需要精确映射原生地址时，应保留对应版本的可执行文件与构建符号。

## 覆盖与限制

- 前端诊断脚本由 Tauri 在页面脚本前注入，捕获未处理异常、Promise 拒绝、资源加载失败和 WASM panic；桥接报告命令结果时不改变原有成功值或错误对象。
- 不记录命令参数、成功响应正文、完整配置、按键、AI 对话、请求头或请求体。界面切换只记录预定义的页面与弹窗类别，不记录页面内容、截图或标题。普通日志只接受项目自身的 INFO/WARN/ERROR，不启用第三方 HTTP 调试日志。URL、常见凭据字段/请求头、Windows 用户目录用户名和邮件地址在写入前脱敏，单条普通消息限长。游戏 ID 用于关联，不记录游戏资料标题。手动刷新记录的相对路径可能含有游戏名。
- 诊断错误文本仍可能包含游戏/文件路径，分享前请检查业务相关的个人信息。文本脱敏不是任意外部文本中所有个人信息的识别器。
- 安装目录无写权限或磁盘不可用时会明确提示，不偷偷改为其他目录；业务可以继续运行。运行中写入失败只弹出一次提示。
- 系统断电、强制终止、内存耗尽、严重栈损坏、Windows fast-fail、WebView2 子进程原生崩溃可能来不及记录故障本身；本功能不生成内存转储，也不保证仅靠日志就能还原所有故障。更新辅助进程现在也记录独立会话，日志位于临时 `.galgear-update-*/logs` 中；管理员输入/Magpie 守护进程仍沿用各自退出机制。

## 访问冲突与更新窗口白屏

`browser_exited` 且 `exit_code_hex=0xC0000005`（旧日志为 `exit_code=Some(-1073741819)`）表示 WebView2 浏览器进程访问冲突，不等同于 Rust 主线程死锁。即使最后记录为 `session_end`，前面的子进程崩溃仍然有效，宿主程序可以在白屏后正常关闭。

2026-11-12 至 13 日反馈的 47 份日志中，4 份记录了该错误：`000858_679`、`080012_647`、`080808_983`、`080841_045`（均为 11 月 13 日）。发生于启动后 2375–3241ms，覆盖 GalGear 0.5.1/0.5.2 和空游戏库，WebView2 均为 155.0.4283.62。日志不足以确定访问冲突的故障模块，也不能将其他会话的无响应全部归为同一原因。需向故障机收集同一时刻的 Windows「应用程序错误 / Windows Error Reporting」记录（故障模块、版本、异常偏移）及上述目录内对应的转储，才能区分运行时缺陷、驱动、注入模块等。可先更新或修复 WebView2 后复测，不能据此保证根因已消除。

更新任务由原生 setup 派发后台线程，不再等待 `PageLoadEvent::Finished`。更新窗口使用本次交接目录下独立的 `handoff.webview` profile，避免与主程序共享浏览器故障；下载及替换流程仍沿用父进程等待、校验和回滚。页面加载失败或崩溃不阻止已经启动的任务，进度同时更新原生标题。窗口创建失败仍提示错误并尝试重新打开原程序。更新截图没有配套的旧辅助进程日志，因此只能确认原实现存在网页未加载就不启动任务的缺陷，不能反推该截图的具体故障。

## 维护与验证

`src-tauri/src/diagnostics.rs` 负责日志文件、panic、命令与后台事件；`diagnostics/privacy.rs` 负责脱敏，`diagnostics/windows.rs` 负责原生异常记录，`diagnostics/webview.rs` 使用 Tauri 依赖树已有的 WebView2 绑定订阅进程故障，`diagnostics/frontend.js` 负责帧检查和前端诊断传输。

```powershell
cargo test -p galgear --locked diagnostics::tests
node --test scripts/test-diagnostics.cjs
cargo test -p galgear --locked native_webview_records_frontend_view_and_renderer_failure -- --ignored --test-threads=1
# 同一测试在独立临时 profile 中触发浏览器进程崩溃。
$env:GALGEAR_TEST_BROWSER_CRASH = '1'
try { cargo test -p galgear --locked native_webview_records_frontend_view_and_renderer_failure -- --ignored --test-threads=1 }
finally { Remove-Item Env:GALGEAR_TEST_BROWSER_CRASH }
cargo test -p galgear --locked native_updater_starts_job_without_page_load -- --ignored --test-threads=1
```

崩溃测试派生独立测试进程，并写入临时目录，分别触发 Rust panic 和 Windows 测试异常。WebView2 验证需要 Windows 桌面和运行时，使用临时配置和隐藏窗口，在收到真实前端诊断后触发该测试窗口的渲染或浏览器进程退出，同时验证退出通知和转储目录日志。更新验证使用故意阻塞加载的测试脚本，只验证后台任务启动，不下载、替换文件或重启真实程序。后续新增后台错误事件时，应在原生诊断订阅中登记；新增前端直调命令应经过 `GalGearDiagnostics.invoke`。
