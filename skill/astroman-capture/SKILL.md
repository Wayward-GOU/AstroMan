---
name: astroman-capture
description: AstroMan 抓包模块的开发与使用约定（HTTP/HTTPS 录制、根证书、系统代理、手机抓包、HAR / ZIP 导出、改参重发、断点改包、Map Local、弱网模拟）。触发词：抓包、HTTPS 解密、根证书、CA、系统代理、手机代理、微信小程序、HAR、ZIP、压缩包、导出、重发、改包、断点、Map Local、本地映射、弱网。
---

# 抓包模块（Charles 式流量分析）

抓包是**本机 MITM 代理**：`hudsucker` 在独立线程 + 独立 tokio runtime 上监听端口，解密 HTTPS、录制请求/响应，前端只通过 IPC 读取内存里的流量。数据**不写 SQLite**，重启应用即清空。

页面入口：侧边栏「抓包」（`/capture`，`name: 'capture'`）。

## 1. 文件地图

| 位置 | 职责 |
|---|---|
| `src-tauri/src/capture/mod.rs` | `CaptureManager`、状态机、端口绑定、代理线程生命周期 |
| `src-tauri/src/capture/proxy.rs` | hudsucker 服务装配、CONNECT 隧道、上游代理 |
| `src-tauri/src/capture/handler.rs` | 请求/响应录制管道、body 截断与解码、静态资源过滤、三类拦截的挂载点 |
| `src-tauri/src/capture/intercept.rs` | 断点 / 本地映射 / 弱网规则、持久化与挂起队列 |
| `src-tauri/src/capture/store.rs` | 内存流量仓库（5000 条 / 128 MB body）、分组与查询 |
| `src-tauri/src/capture/ca.rs` | 根证书生成、信任检测、一键安装、导出 |
| `src-tauri/src/capture/sysproxy.rs` | 系统代理接管/还原：全局 HTTP/HTTPS 代理与 PAC 两种模式、崩溃残留清理 |
| `src-tauri/src/capture/pac.rs` | PAC 分流：只把 LLM 接口域名指向本机，脚本自带 `DIRECT` 兜底；内置极小 HTTP 服务提供脚本 |
| `src-tauri/src/capture/auto.rs` | 自动捕获开关（`capture/auto.json`：`enabled` + `scope: llm / all`），默认开启 |
| `src-tauri/src/capture/har.rs` | HAR 1.2 渲染与导出 |
| `src-tauri/src/capture/archive.rs` | ZIP 导出：index.html、HAR、summary.json、flows 明细 |
| `src-tauri/src/capture/llm_usage.rs` | 大模型接口的 token 旁路嗅探与 `<数据目录>/capture/llm-usage.jsonl` 记账（Token 看板的 `capture` 来源） |
| `src-tauri/src/capture/tests.rs` | 代理链路与重发的 Rust 单测 |
| `src-tauri/src/commands/capture.rs` | 全部 IPC 命令，注册在 `lib.rs::generate_handler!` |
| `src/api/capture.ts` | 前端 invoke 封装 |
| `src/types/capture.ts` | 与 Rust camelCase 对齐的类型 |
| `src/views/Capture.vue` | 列表、详情、设置抽屉、分组右键菜单、重发弹窗、拦截入口 |
| `src/components/CaptureInterceptDrawer.vue` | 断点 / 本地映射 / 弱网规则编辑抽屉 |
| `src/components/CaptureBreakpointModal.vue` | 挂起队列与改包弹窗 |

## 2. 状态机与代理生命周期

```text
idle → starting → running → stopping → idle
                       ↘ error
```

- 启动：`capture_start`。默认端口 **8888**，被占用时向上扫描 **10** 个；端口传 `0` 由系统分配。
- 默认监听 `127.0.0.1`；手机抓包要切 `0.0.0.0`。
- 代理线程名固定 `capture-proxy`，`Runtime` 不能丢在 async 上下文里，也不要挪回 Tauri 主 runtime。
- 启动会清空上一轮流量；状态接口每 1.5 秒轮询一次，前端同时刷新列表。
- 停止：`capture_stop`。先还原系统代理，再发 shutdown 信号并 `join` 线程，最后把端口置 0。
- 代理线程异常退出时会把状态置 `error`，并把原因写进 `lastError`；同时兜底恢复系统代理。

## 3. 录制管道与硬上限

| 常量 | 值 | 行为 |
|---|---|---|
| `MAX_FLOWS` | 5000 | 超出淘汰最旧一条，`dropped` 累加 |
| `MAX_BODY_BYTES` | 128 MB | 所有流量 body 总预算，超出同样淘汰最旧 |
| `MAX_STORED_BODY` | 2 MB | 单条 body 只保留前缀，标记 `truncated` |
| `MAX_COLLECT_BODY` | 8 MB | 超过不缓冲，只转发不录制 body |
| `MAX_IMAGE_BODY` | 1 MB | 图片只对 1 MB 内做 base64 预览 |

- 文本 / 表单 / JSON / XML 直接存 `text`；图片存 `base64`；其它二进制只留 `size` 与 `contentType`。
- `text/event-stream`（SSE）不缓冲 body；压缩响应（gzip / br / deflate）先解码再记录，解不开时按二进制处理。
- `GET` / `HEAD` 不读请求体。
- **静态资源默认也录制**：前端 `captureStart` 固定传 `captureStatic: true`。`captureStatic=false` 时会按扩展名跳过 js/css/图片/字体/音视频。
- `ignorePatterns` 命中 host 或 path 即跳过；`sslHosts` 目前只是契约字段，尚未参与解密决策。前端两项都传空数组，也没有对应设置项——扩展前先补 UI 与 handler。
- `CONNECT` 请求本身不记一条。

### 3.1 LLM 用量旁路（`llm_usage.rs`）

录制期间对三类接口额外做一次「只抽数字」的旁听，供 Token 看板记账——解决桌面版直连别家中转时本地没有任何 usage 日志的问题：

| 路径 | 抽取位置 |
|---|---|
| `*/v1/messages` | `message_start.message.usage`（输入 / 缓存读写）+ `message_delta.usage`（累计输出）；`/v1/messages/count_tokens` 不匹配 |
| `*/chat/completions` | 末包 `usage`，`prompt_tokens` 要减掉 `prompt_tokens_details.cached_tokens` |
| `*/responses` | 流式 `response.completed.response.usage`，非流式顶层 `usage` |

- 命中路径才接线：SSE 分支用 `tap_response` 把 body 的分帧塞进 `tokio::sync::mpsc`（16 容量），泵任务一边喂嗅探器一边原样转发，**不改字节、不缓冲整段**；非流式响应在已缓冲的 `bytes` 上直接 `sniff_buffered`。
- 记账口径：`input` 不含缓存，`cacheRead` / `cacheWrite` 单列；一条 assistant 消息一行，id 用 `主机:message.id`，取不到时用 `主机:时间戳:序号` 兜底。
- 只写 `<数据目录>/capture/llm-usage.jsonl`，不碰 SQLite、不存正文；读侧在 `commands/token_usage.rs::read_capture`，费用按 cc-switch 价目表估算并标 `estimate`。
- 与 cc-switch 代理流水按「总量 + 输出 + 一分钟内」判重，避免同一次调用被记两遍。
- 验证：`cargo test --lib capture::tests::llm_usage_sniffed_from_streaming_response`（真实起代理 + chunked SSE 上游，断言客户端字节不变且记账正确）。

### 3.2 自动捕获与 PAC 分流（`auto.rs` + `pac.rs`）

默认关闭：`lib.rs` 的 setup 读完 `capture/auto.json`，只有用户显式开启（`enabled: true`）才调 `CaptureManager::start_auto()`；关闭时启动不会碰系统代理。

- `start_auto` 顺序：`start()` 起代理 → `PacServer::spawn(代理端口, scope)` 起脚本服务 → `sysproxy::enable_pac(pac_url)` 接管系统代理。PAC 起不来或接管失败时退回原来的全局代理（`sysproxy::enable`）；两者都失败就 `stop()` 回滚，不留「在跑但抓不到」的状态。
- PAC 只命中白名单（`api.deepseek.com`、`api.anthropic.com`、`api.openai.com`、`openrouter.ai`、`api.siliconflow.cn`、`open.bigmodel.cn` 等精确域名 + 少量窄后缀），其余 `DIRECT`。浏览器、iCloud、系统更新完全不经过 MITM。
- **脚本尾串是 `PROXY 127.0.0.1:<port>; DIRECT`**，不是裸 `PROXY`。代理被强杀后客户端连不上会自动回落直连，不会出现「系统代理指向死端口导致全机断网」——这是选 PAC 而不是全局代理的主要原因。
- PAC 服务：独立线程 + `new_current_thread` runtime，端口由系统随机分配（不落盘、不占固定端口），只响应 `/proxy.pac`，其它路径 404。`PacServer` 实现 `Drop` 自动停线程。
- 备份：`ProxyBackup.mode = pac`。macOS 在 `macos.pac` 存原来的 `-getautoproxyurl` 结果（url + enabled），还原顺序必须是**先 `-setautoproxyurl` 再 `-setautoproxystate`**，反过来会被前者重新打开；Windows 在 `windows.autoConfigUrl` / `windows.autoDetect` 存原 PAC 与 WPAD 设置，同时用 `proxyEnable` / `proxyServer` 存原全局代理，接管时写 `AutoConfigURL`、`AutoDetect=0`、`ProxyEnable=0`，还原按原值写回（原本不存在的键直接删除）。
- 三种还原路径：手动停止 / 代理线程退出 / 下次启动 `restore_stale`；退出应用时 `RunEvent::Exit` 会调 `capture.stop()`。
- **走上游代理**：系统里已经有 Clash / Surge 这类代理时，自动捕获把它的地址塞进 `CaptureConfig.upstream_proxy`，`proxy::run_via_upstream` 用 hyper-util 的 `Tunnel` 建 CONNECT 隧道、hyper-rustls 在隧道上做 TLS，出口仍是原代理 —— 抓得到流量又不抢原有分流。没有上游时仍走 `proxy::run`（hudsucker 自带 rustls 连接器），行为与改造前一致。两条路径靠 `match` 分支区分，不要试图合成一个泛型 connector，`Connect` 是 sealed trait，`Tunnel<C>` 和 `HttpConnector` 没法统一类型。
- 前端：抓包页工具栏「自动捕获」开关（`capture_auto_get` / `capture_auto_set`），切换立即启停；手动点「停止」会顺带把开关关掉，避免下次启动又悄悄接管；有上游时开关旁显示「经上游」。

实测记录（macOS 15，管理员组用户）：

- `networksetup -setwebproxy` / `-setautoproxyurl` **免密直接生效**，`osascript ... with administrator privileges` 只是兜底；文档里「接管系统代理需要一次管理员授权」的旧说法已过时。
- `kill -9` 后系统 PAC 会指向已消失的端口；此时 Safari 仍能正常打开网页（回落 DIRECT），验证了兜底串有效。下次启动应用会先 `restore_stale` 再重新接管，端口随之变化。
- 默认没有开机自启：应用关窗只是隐藏到托盘，进程还在就一直在抓；应用完全退出后停止捕获。

## 4. 根证书（HTTPS 解密前提）

证书与私钥落在 `<数据目录>/certs/`：

```text
astroman-ca.crt    PEM 证书
astroman-ca.key    PEM 私钥
astroman-ca.json   创建时间 / 过期时间 / 指纹元数据
```

- `capture_ca_info` 每次都会 `ensure`：不存在则自动生成；同时用系统证书库检测**当前这张证书**是否已信任。
- `capture_ca_generate(force=true)` 重新生成。**旧证书随即失效**，已安装的旧证书必须重新安装。
- `capture_ca_install`：Windows 走 `certutil -user -f -addstore Root`，装进「当前用户 → 受信任的根证书颁发机构」，不需要管理员权限；macOS 走 `security add-trusted-cert -r trustRoot -k <登录钥匙串>`，写入用户域信任设置。Linux 返回「请手动导入」。
- `capture_ca_export(path)`：把 PEM 证书导出到用户选择的位置，供手机或其它设备安装。
- 前端每 10 秒轮询一次信任状态（已信任后停止），装完证书通常几秒内变「CA 已信任」；外部卸载后点「刷新」重新检测。
- Firefox 使用独立证书库与代理设置，需要单独导入证书、单独填代理；系统层面信任对它不生效。
- Android 7+ 把用户证书与系统证书分开；App 默认只信系统证书。微信等 App 不认用户证书时，HTTPS 仍会失败。

## 5. 系统代理接管

- Windows 只改 **当前用户** 的 WinINET：`HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings` 的 `ProxyEnable` / `ProxyServer`。
- macOS 通过 `networksetup` 改默认路由网卡对应网络服务的 HTTP / HTTPS 代理（`-setwebproxy` / `-setsecurewebproxy`）；普通权限失败时用 `osascript` 请求一次管理员授权。
- 开启前把原值备份到 `<数据目录>/capture-proxy-backup.json`，关闭时按备份还原；原值为空则删除键值（macOS 则关闭代理状态）。
- 停止录制、代理线程退出、应用下次启动（`restore_stale`）都会尝试恢复，避免崩溃后系统断网。
- Linux **不支持一键接管**，命令返回明确错误，需用户手动把系统代理指向 `127.0.0.1:端口`。
- 接管只影响走系统代理的程序；自己指定代理的 App、Firefox、HTTP/3（QUIC）流量不会经过这里。

## 6. 手机抓包

1. 设置抽屉把「监听地址」切到 `0.0.0.0（手机）`，开始录制。
2. 手机与电脑连**同一 Wi-Fi**；手机 Wi-Fi 代理填设置里显示的「手机代理」`局域网IP:端口`（用 `capture_lan_ips` 取带网关的 IPv4，不要填 127.0.0.1）。
3. 手机浏览器打开任意 HTTP 页面确认代理生效，再装根证书：设置抽屉「导出」证书 → 传到手机安装。
4. iOS：安装描述文件后还要到「设置 → 通用 → 关于本机 → 证书信任设置」手动打开完全信任。Android：装到「用户」证书；Android 7+ 的 App 默认不信任用户证书。

**手机像“断网”**：几乎都是根证书没装 / 没信任。MITM 会拒绝所有它无法解密的 HTTPS，表现就是全部请求失败；先装证书，或临时关掉手机代理恢复上网。

**微信小程序边界**：

- 小程序请求走微信自己的网络栈，可能**绕过 Wi-Fi 代理**，也可能**不信任用户证书**；Android 上尤其明显。
- 自己的小程序：用「微信开发者工具 → 设置 → 代理 → 手动设置代理」指向 `127.0.0.1:8888`，并在「详情 → 本地设置」勾选「不校验合法域名、web-view（业务域名）、TLS 版本以及 HTTPS 证书」。开发者工具跑在本机，代理与证书都可用。
- 别人的小程序：优先用 iPhone（系统级信任用户证书后成功率更高）；Android 通常需要 root 把证书装进系统证书目录。
- AstroMan 不做 VPN / TUN 全局劫持，无法强制接管所有 App 流量。

## 7. 列表、详情与导出

- 列表按 **host 分组**，组内按时间倒序；支持关键字过滤（域名 / 路径 / 方法 / 状态）、只看错误、展开 / 折叠、自动滚动。
- 详情页签：概览（方法、URL、状态、耗时、大小、客户端地址）、请求（头 + body）、响应（头 + body）、原始报文。文本 body 可格式化 JSON、复制、另存；图片直接预览；二进制提示大小与类型。
- 导出 HAR：顶部「导出 HAR」= 当前全部流量；域名分组**右键 → 导出该分组 HAR**，只导出该 host 的流量。
- 导出 ZIP：顶部「导出 ZIP」或分组右键「导出该分组 ZIP」，适合把流量直接交给别人查看。解压后结构固定：

  ```text
  astroman-capture-YYYYMMDD-HHmmss/
    index.html          汇总 + 每条流量的请求 / 响应 / 元数据链接
    README.txt          目录说明
    summary.json        条数、域名、请求 / 响应体量汇总
    capture.har         标准 HAR，可导入 DevTools / Charles
    flows/0001-POST-host/
      meta.json         方法、URL、状态、耗时、头、body 元信息
      request.txt       请求行 + 请求头 + 文本 body
      response.txt      状态行 + 响应头 + 文本 body
      response.body.png 图片 / 二进制原始内容（有 base64 时）
  ```

  ZIP 用 `zip` crate 的 deflate 压缩，`archive.rs::export` 写失败会删除半成品。文本 body 只放 `.txt`，不重复写入；图片等 base64 内容额外解码成原始文件。HAR 的渲染统一走 `har::render()`，独立 `.har` 与 ZIP 内 `capture.har` 同源。
- 保存 body：`capture_save_body(id, part, path)`，`part` 只能是 `request` / `response`；文本直接写，base64 先解码。
- 流量只在内存：清空、停止后重新开始、重启应用都会丢失；需要留档及时导出 HAR / ZIP 或保存 body。

## 8. 改参重发

详情页「重发」打开弹窗，可改：**方法、URL、请求头（增删改）、请求体**。

| 场景 | 行为 |
|---|---|
| 录制中 | 请求经本机代理 `127.0.0.1:{port}` 发出，会生成一条**新流量**；成功后自动刷新并选中新记录 |
| 未录制 | 直连目标，响应只显示在「重发结果」弹窗，不写入列表，也不改变录制状态 |

实现要点（`commands/capture.rs::repeat_request`）：

- URL 缺协议时补 `http://`；只接受 `http` / `https`。
- 方法统一转大写并校验。
- 自动剔除 `host`、`content-length`、`connection`、`proxy-connection`、`transfer-encoding`、`upgrade`、`keep-alive`、`content-encoding`，这些由客户端重算。
- 不跟随重定向（3xx 原样展示），超时 120 秒，忽略目标证书错误（抓包场景常见自签名）。
- body 覆盖规则：用户改过才传 `body`；没改则沿用原文本；原 body 是二进制且未改时按 base64 原样发送；二进制且被改动时弹窗禁止编辑并提示。
- 录制中必须把响应体读完，否则新流量的响应可能来不及落库。

## 9. 断点 / 本地映射 / 弱网

三类能力共享 `CaptureManager.intercept: Arc<InterceptState>`，规则落盘 `<数据目录>/capture/intercept.json`（camelCase；临时 `.json.part` + rename）。UI 每次保存都会整体替换规则列表，后端归一化：清掉空 `pattern`、`id=0` 分配序号、最多 200 条。

执行顺序（`handler.rs`）：

```text
请求：弱网延迟/丢包 → 请求断点 → 本地映射 → 上游
响应：响应断点 → 弱网限速 → 下发
```

- 弱网丢包命中直接返回 504，不进入断点；本地映射命中后由 `RequestOrResponse::Response` 短路，不再走 `handle_response`，所以映射流量在 `handle_request` 里落库并标 `mapped=true`。
- 断点用 `oneshot` 把流量交给 UI：`InterceptState::pause()` 插入槽位后 await，**绝不持锁 await**。120 秒超时 / 停止录制 / 「全部放行」都按放行处理；队列满 32 条时新请求直接放行。
- 正文可编辑性：请求体只有被缓冲且为文本时 `request_editable=true`；响应体只有明文且未截断时 `response_editable=true`。流式（SSE / 大响应）仍可暂停，但只能改状态码与头。
- 头重建：`apply_header_list` 保留原逐跳头，按提交列表 append（保留多值 `set-cookie`）；`is_hop_by_hop` **不含 `content-encoding`**，未解码的压缩响应必须原样保留。改 URL 在改头之后应用，保证 Host 以新 URL 为准。
- 响应改写后重算 `content-length` / 移除 `transfer-encoding`；改过请求或响应的流量标 `modified=true`。
- 前端 `Capture.vue` 每 1.5 秒轮询 `capture_intercept_state`；挂起队列非空时弹窗常驻，不能点遮罩关闭。

## 10. IPC 契约

| 命令 | 入参（前端 camelCase） | 返回 |
|---|---|---|
| `capture_start` | `port?` `bindAddr?` `sslHosts?` `ignorePatterns?` `captureStatic?` `upstreamProxy?` | `CaptureStatus` |
| `capture_stop` | — | `CaptureStatus` |
| `capture_status` | — | `CaptureStatus` |
| `capture_flows` | `limit?` | `CaptureFlow[]` |
| `capture_flow_detail` | `id` | `CaptureFlowDetail` |
| `capture_flow_clear` | — | `CaptureStatus` |
| `capture_lan_ips` | — | `string[]` |
| `capture_ca_info` | — | `CaptureCaInfo` |
| `capture_ca_generate` | `force?` | `CaptureCaInfo` |
| `capture_ca_install` | — | `CaptureCaInfo` |
| `capture_ca_export` | `path` | — |
| `capture_sysproxy_enable` | — | `CaptureStatus` |
| `capture_sysproxy_disable` | — | `CaptureStatus` |
| `capture_repeat` | `id` `method?` `url?` `headers?` `body?` | `RepeatResult` |
| `capture_export_har` | `path` `ids?` | — |
| `capture_export_zip` | `path` `ids?` | — |
| `capture_save_body` | `id` `part` `path` | — |
| `capture_intercept_state` | — | `InterceptView` |
| `capture_breakpoint_set_rules` | `enabled?` `rules?` | `InterceptView` |
| `capture_map_set_rules` | `enabled?` `rules?` | `InterceptView` |
| `capture_weak_set` | `weak` | `InterceptView` |
| `capture_breakpoint_resolve` | `pauseId` `action`（`continue` / `abort` / `edit`）`request?` `response?` | `InterceptView` |
| `capture_breakpoint_release_all` | — | `InterceptView` |

```ts
const status = await api.captureStart({ port: 8888, bindAddr: '127.0.0.1', captureStatic: true })
const result = await api.captureRepeat({ id: flow.id, method: 'POST', url, headers, body })
```

增删命令时三处一起改：`commands/capture.rs` → `commands/mod.rs`（模块已存在，新增函数不用改）→ `lib.rs::generate_handler!`，再补 `src/api/capture.ts` 与 `src/types/capture.ts`。

## 11. 常见现象对照

| 现象 | 原因 | 处理 |
|---|---|---|
| 列表只有 CONNECT / 没有 HTTPS 内容 | 根证书未信任 | 看顶部「CA 未安装」，一键安装后重启目标 App |
| 装完仍显示未信任 | 重新生成过证书，装的是旧证书 | 再点「重新安装」覆盖 |
| 手机开代理后全部请求失败 | 手机没装 / 没信任 CA | 先装证书；iOS 还要打开「证书信任设置」 |
| 手机填了 `127.0.0.1:8888` 抓不到 | 127.0.0.1 指向手机自己 | 监听切 `0.0.0.0`，代理填电脑局域网 IP |
| 浏览器能抓、命令行走代理抓不到 | 程序没走系统代理 | 显式加 `curl -x http://127.0.0.1:8888`，或手动配置该程序 |
| 某些页面加载不了 | HTTP/3（QUIC）绕过代理，或 App 做了证书固定 | 关闭浏览器 QUIC；pinning 流量无法解密 |
| 微信小程序抓不到 | 微信绕过 Wi-Fi 代理 / 不认用户证书 | 自己的小程序走微信开发者工具；否则用 iPhone，Android 需 root |
| 停止后电脑上不了网 | 系统代理未恢复 | 再点一次「恢复系统代理」，或重启应用触发 `restore_stale` |
| 大响应 / 大文件没有 body | 超过 8 MB 不缓冲，超过 2 MB 只留前缀 | 用「保存 body」前先确认 `truncated` / `binary` |
| 流量突然变少、出现「丢弃」 | 超过 5000 条或 128 MB body | 及时导出 HAR 后清空 |

## 12. 验证

```bash
cd src-tauri && cargo test --lib capture   # 代理链路、重发、规则匹配、断点改包、Map Local、弱网
cd src-tauri && cargo check
npm run build                              # vue-tsc + vite
npm run tauri dev                          # 浏览器模式没有 IPC，必须桌面端验证
```

手工冒烟：开始录制 → 浏览器访问 `http://example.com` 与任意 HTTPS 站点 → 确认两条都进列表且 HTTPS 能看到明文 → 右键分组导出 HAR 与 ZIP → 解压 ZIP 打开 `index.html`，确认 request.txt / response.txt / meta.json 可读、图片能打开 → 在详情里改 URL/body 重发 → 停止录制后再重发一次（应弹「重发结果」且列表不新增）→ 「拦截」里加一条断点规则并触发，改 body 后「改包放行」，确认列表出现「已改」；加一条 Map Local 指向内联 JSON，确认返回 200 且带「本地」；弱网丢包设 100%，确认请求返回 504。
