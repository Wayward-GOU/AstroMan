# relay 控制协议与隧道协议（v1）

> 面向 Rust（主控 / agent）与 Python（relay）双端实现者。
> 本文件的字段与语义以 `relay/CONTRACT.md` 为准；`docs/design/distributed-relay-enterprise-plan.md` §3、附录 A/B 为设计来源。
> 参考实现客户端：`tools/relay_probe.py`（只用标准库，可直接对照字段）。

## 1. 角色与通道

| 角色 | 说明 |
| --- | --- |
| relay | 公网会合服务，单进程 asyncio，只转发与鉴权，不解析隧道内容 |
| master | 主控，组织的调度入口；持有 `masterToken` |
| agent | 从机，常驻等待邀请；持有 `deviceToken` |
| admin | 运维面板，独立 HTTP(S) 与 Bearer token，不属于本控制协议 |

| 通道 | 默认端口 | 协议 | 用途 |
| --- | --- | --- | --- |
| 控制面 | 443 | TLS + NDJSON | 注册、票据、设备池、邀请、心跳、事件 |
| 隧道面 | 8443 | TLS 原始字节 | 握手头之后双向字节拼接 |
| 运维面板 | 9443 | HTTP(S) | 只读面板与熔断接口，默认仅回环 |

控制面与隧道面物理分离：控制连接断开不影响已建立的隧道。

## 2. 帧格式

- 一条消息一行，UTF-8 JSON，行尾 `\n`（LF）。服务端解析时应容忍行尾 `\r\n`。
- 单行上限默认 1 MiB（`limits.maxLineBytes`），超限直接断开连接，不返回错误帧。
- 不允许空行；不允许一行多帧；不允许裸 JSON 数组。
- 所有时间字段为毫秒时间戳整数（`int(time.time()*1000)`）。
- 未识别的字段必须忽略（Rust 侧 `#[serde(default)]`，Python 侧取已知键即可）；未识别的 `type` 返回 `error`，不得崩溃。

## 3. 字段编码约定

| 字段 | 编码 | 说明 |
| --- | --- | --- |
| `orgId` | 小写 hex（32 字符） | 由组织密钥派生，见 §4 |
| `orgAuth` | 小写 hex（64 字符） | 由组织密钥派生，仅用于 `org.register` / `org.rotate` |
| `masterToken` / `deviceToken` / `jobToken` | urlsafe Base64 字符串 | 32 字节随机，服务端只存 `sha256(token)` |
| `ticket`（登记/隧道） | urlsafe Base64 字符串 | 32 字节随机，一次性或限次 |
| `relayId` | 字符串 | 配置中的 `relayId`，用于多 relay 区分 |
| `reqId` | 字符串 | 建议 `r-<递增>` 或 `probe-<hex>`；每逻辑请求唯一 |
| `deviceId` | 字符串 | 客户端生成并保持稳定（重装系统后可变化） |

> 二进制字段（`orgAuth`）统一用小写 hex。Rust/Python 双端必须按此编码，否则 `org.register` 必然失败。

## 4. 组织身份派生

标准库没有 HKDF，双方用 HMAC-SHA256 + 固定 label 实现等价派生（`relay/CONTRACT.md` §4）：

```python
org_id   = hex_lower(hmac_sha256(b"astroman-org-id",   org_key)[:16])   # 32 字符
org_auth = hmac_sha256(b"astroman-org-auth", org_key)                    # 32 字节
```

- `org_key`：32 字节随机，Base32（无填充）展示给用户；工具同时接受 hex 输入。
- `org_id` 取摘要前 16 字节并转为小写 hex，与 `relay/auth.py::derive_org` 完全一致。
- relay 侧存储 `pbkdf2_hmac("sha256", org_auth, salt, 310000)` 与随机 `salt`（16 字节），不存明文。
- `org_id` 一旦由组织密钥确定，relay 应以 `orgId + orgAuth` 同时校验，防止伪造。
- 更换组织密钥 = 生成新 `org_id`，所有设备需重新登记；仅重置 relay 侧盐/哈希不影响 `org_id`。

## 5. 连接生命周期

```text
TCP 连接（TLS 握手 10s 超时）
  → 客户端发送 hello
  → 服务端返回 welcome（10s 内未收到 hello 则断开）
  → 请求/响应 + 事件
  → 空闲 45s / 协议错误 / 被吊销 → 断开
```

### 5.1 hello

客户端首帧，无 `reqId`：

```json
{"type":"hello","v":1,"role":"master","token":"","orgId":"...","deviceId":"...","ts":1760000000000}
```

| 字段 | 必填 | 说明 |
| --- | --- | --- |
| `type` | 是 | 固定 `hello` |
| `v` | 是 | 协议版本，当前 `1` |
| `role` | 是 | `master` 或 `agent` |
| `token` | 是 | 已登记的 token；首次注册/登记时传空串 |
| `orgId` | 否 | master 注册时建议带上；agent 登记时必带 |
| `deviceId` | 否 | agent 上线时带；服务端可用 token 绑定关系校正 |
| `ts` | 是 | 客户端毫秒时间戳 |

### 5.2 welcome

服务端首帧响应：

```json
{"type":"welcome","v":1,"relayId":"relay-01","serverTime":1760000000000,"tunnelPort":8443,"limits":{"maxNodesPerJob":64}}
```

- `v` 与客户端不一致：客户端应提示升级并断开；relay 返回 `E_VERSION` 也可接受。
- `tunnelPort` 是隧道面监听端口：客户端未显式配置（仍为默认 8443）时可直接采用，避免加入串里的端口与服务端不一致。
- `limits` 至少含 `maxNodesPerJob`；当前实现还会带回 `maxOnlineAgentsPerOrg`、`maxConcurrentJobsPerOrg`、`controlMessagesPerSec`、`tunnelTicketTtlSec`。
- `serverTime` 可用于粗略时钟校正；精确对齐仍走任务内 `TimeProbe/TimeAck`。

## 6. 请求、响应、事件、错误

### 6.1 请求

```json
{"type":"job.invite","reqId":"r-1","jobId":"j-1","deviceIds":["d1","d2"]}
```

### 6.2 响应

响应必须回填同一 `reqId`：

```json
{"type":"invite.result","reqId":"r-1","results":[{"deviceId":"d1","status":"pending","inviteId":"i-1"}]}
```

### 6.3 事件（推送，无 reqId）

```json
{"type":"master.events","event":"tunnelOpened","jobId":"j-1","deviceId":"d1","tunnelId":"t-1"}
```

客户端必须区分事件与响应：只有 `reqId` 等于在途请求的帧才是响应，其余一律按事件处理。
事件可能在响应之前、之后或独立到达，不保证与请求顺序相关。

### 6.4 错误

```json
{"type":"error","reqId":"r-1","code":"E_LIMIT","message":"org online agents exceeded","retryable":false}
```

- `reqId` 可为 `null`（连接级错误，如 hello 失败）。
- `retryable=true` 表示同参数重试可能成功（如 `E_BUSY`、`E_TIMEOUT`）。
- 客户端不得因单个错误帧关闭连接，除非错误为认证类或版本类。

## 7. 幂等与 reqId

- 同一连接内 `reqId` 必须唯一；跨连接也必须唯一（relay 当前按 `reqId` 全局缓存响应 5 分钟）。
- relay 缓存首次响应：重试相同 `reqId` 返回首次结果，不重复执行副作用。
- 客户端超时重试必须复用原 `reqId`；换新 `reqId` 会被当成新请求（可能重复建票据/重复邀请）。
- 事件与心跳不需要响应缓存。

## 8. 消息目录

方向记法：`M→R` master 到 relay，`R→M` relay 到 master，`A→R` / `R→A` 同理。

### 8.1 组织与票据

| 消息 | 方向 | 字段 | 说明 |
| --- | --- | --- | --- |
| `org.register` | M→R | `orgId`, `orgAuth`(hex), `masterName` | 首次注册或重新认证组织；成功即绑定当前连接 |
| `org.registered` | R→M | `masterToken`, `role`, `expiresAt` | 当前实现 `role` 固定为 `owner` |
| `org.ticket.create` | M→R | `count`, `ttlSec`, `maxUses` | 批量生成登记票据 |
| `org.ticket.created` | R→M | `tickets[]`：`ticketId`, `ticket`, `maxUses`, `expiresAt` | 明文 `ticket` 仅此一次返回 |
| `org.ticket.list` | M→R | 无 | 列出组织内票据（不含明文） |
| `org.ticket.list.result` | R→M | `tickets[]`：`ticketId`, `maxUses`, `used`, `expiresAt`, `revoked` | 供设备池页面展示 |
| `org.ticket.revoke` | M→R | `ticketId` | 吊销未用票据 |
| `org.rotate` | M→R | `orgId`, `newOrgAuth`(hex) | 轮换组织认证值（保留 `org_id`） |
| `org.kill` | M/面板→R | `orgId` | 熔断组织：断开全部连接并禁止新连接 |

`org.ticket.revoke` 的成功响应为 `org.ticket.revoked`。`org.rotate`、`org.kill`、`device.revoke` 已实现：`org.rotate` 保留 `org_id` 并使旧 master token 失效，`org.kill` 断开该组织全部连接。

`job.cancel_invites` → `job.invites.cancelled`；`job.close` → `job.closed`；`job.resume` → `job.tunnel.ticket`（携带 master 侧票据）；`device.revoke` → `device.revoked`。

### 8.2 设备登记与在线状态

| 消息 | 方向 | 字段 | 说明 |
| --- | --- | --- | --- |
| `agent.enroll` | A→R | `orgId`, `ticket`, `device` | 用登记票据换长期设备 token |
| `agent.enrolled` | R→A | `deviceToken`, `expiresAt`, `deviceId`(可选) | 同设备重复登记顶替旧连接并吊销旧 token |
| `agent.heartbeat` | A→R | `state`, `allowInvite`, `capacity`, `host`, `ts` | 建议 3 秒一次；relay 10 秒未刷新移出设备池 |
| `agents.list` | M→R | `filter`（可选） | `filter` 支持 `state`（字符串）与 `labels`（字符串数组，需全部命中） |
| `agents.list.result` | R→M | `devices[]` | 在线设备快照 |
| `device.revoke` | M/面板→R | `deviceId` | 立即吊销设备：断开连接并拒绝后续邀请 |
| `ping` | 任意 | `ts` | 保活/测量 RTT |
| `pong` | R→任意 | `ts`, `serverTime` | 对 `ping` 的响应 |

`device` 对象：

```json
{"deviceId":"dev-abc","name":"workstation-01","labels":["office","mac"],
 "os":"macos","arch":"arm64","cores":8,"memGb":16.0,"budget":4}
```

`agent.heartbeat` 载荷：

```json
{"type":"agent.heartbeat","reqId":"probe-1","ts":1760000000000,"state":"idle",
 "allowInvite":true,
 "capacity":{"cores":8,"memGb":16.0},
 "host":{"cpuPct":12.5,"memUsedMb":4096,"netKbps":230}}
```

- `state`：`idle` / `busy`；服务端可结合邀请状态机覆写展示状态。
- 心跳不强制要求响应：当前实现带 `reqId` 时回 `agent.heartbeat.ack`（含 `serverTime`），不带则不回。实现可用 `error` 帧反馈吊销/限流。心跳同样带 `reqId` 便于审计与排障。
- `capacity`、`host` 允许缺省；缺省字段视为未知，不得作为拒绝依据。

设备池中的设备对象（`agents.list.result.devices[]`）：

```json
{"deviceId":"dev-abc","name":"workstation-01","labels":["office"],
 "os":"macos","arch":"arm64","cores":8,"memGb":16.0,"budget":4,
 "online":true,"state":"idle","allowInvite":true,"currentJobId":null,
 "lastSeen":1760000000000,"rttMs":35,"version":"1.4.0",
 "host":{"cpuPct":12.5,"memUsedMb":4096,"netKbps":230}}
```

### 8.3 任务与邀请

| 消息 | 方向 | 字段 | 说明 |
| --- | --- | --- | --- |
| `job.create` | M→R | `summary` | 创建任务上下文；受并发/日配额限制 |
| `job.created` | R→M | `jobId`, `jobToken`, `expiresAt` | `jobToken` 用于任务级校验 |
| `job.invite` | M→R | `jobId`, `deviceIds[]` | 单任务节点数受 `maxNodesPerJob` 限制 |
| `invite.result` | R→M | `results[]`：`deviceId`, `status`, `inviteId`(可选) | `status` 初始为 `pending` |
| `job.cancel_invites` | M→R | `jobId` | 取消该任务全部待处理邀请并通知 agent |
| `job.resume` | M→R | `jobId`, `deviceId`（兼容 `nodeId`） | 手动重建隧道，响应携带 master 侧票据；relay 在检测到隧道断开且任务仍 open 时也会自动续签（每设备最多 3 次，推 `tunnelResumed`） |
| `job.close` | M→R | `jobId` | 关闭任务并关闭其隧道 |
| `invite.respond` | A→R | `inviteId`, `accept` | agent 同意/拒绝 |
| `invite.responded` | R→A | `tunnelId` | 接受后返回隧道 ID |
| `job.tunnel.ticket` | R→A 推送；R→M 推送或 `job.resume` 响应 | `tunnelId`, `role`, `ticket`, `expiresAt`, `jobId`, `deviceId` | agent 侧票据由 relay 主动推送；master 侧票据随同一条消息下发（`role=master`），自动续传时会直接推给主控，60 秒有效 |
| `agent.events` | R→A | `event`, 及邀请字段 | 当前实现的事件名：`invite`、`inviteCancelled`；`relay.draining` 是独立消息类型，不放在 `agent.events` 里 |
| `master.events` | R→M | `event`, `jobId`, `deviceId`, `tunnelId` | 当前实现的事件名：`deviceOffline`、`inviteAccepted`/`inviteRejected`/`inviteTimeout`、`invitesCancelled`、`tunnelIssued`、`tunnelResumed`、`jobClosed`；`tunnelIssued` 不带票据 |
| `relay.draining` | R→任意 | `drainAt`, `reason` | 服务端优雅退出广播，客户端应停止新任务并重连其他 relay |

`agent.events` 中 `event=invite` 时至少包含（邀请详情在 `job` 对象里）：

```json
{"type":"agent.events","event":"invite","inviteId":"i-1","jobId":"j-1",
 "expiresAt":1760000120000,"serverTime":1760000000000,
 "job":{"jobId":"j-1","orgId":"...","masterName":"master-01","name":"smoke",
        "target":"https://example.com","concurrency":4,"durationSec":600,
        "sensitivePool":false,"expiresAt":1760000120000,"inviteToken":"..."}}
```

`invite.result.results[]` 的 `status` 可能为 `pending` / `offline` / `busy` / `rejected` / `invalid`；只有 `pending` 才会推送 `agent.events`。

`invite.responded` 之后，隧道票据可能先于或后于该响应到达；客户端需同时处理。

### 8.4 实现状态

| 消息 | 状态 |
| --- | --- |
| `hello`、`org.register`、`org.ticket.create`、`org.ticket.revoke` | 已实现 |
| `agent.enroll`、`agent.heartbeat`、`agents.list` | 已实现 |
| `job.create`、`job.invite`、`job.cancel_invites`、`job.resume`、`job.close` | 已实现 |
| `invite.respond`、`ping` | 已实现 |
| `org.rotate`、`device.revoke`、`org.kill` | 已实现；`org.rotate` 后需重新 `org.register` 获取新 master token |

未识别的 `type` 统一返回 `error/E_NOT_FOUND`，连接保持可用；客户端应视为协议不匹配并记录。

### 8.5 邀请状态机

```text
idle → invited → consent_pending → accepted → tunnel → running → done / aborted
                     └─ rejected / timeout(120s) → idle
```

- 同一设备同时只允许一条待处理邀请；每设备每小时邀请次数受限。
- 邀请超时 120 秒；超时后 relay 主动回 `idle` 并写审计。

## 9. 错误码

| 码 | 含义 | 可重试 | 客户端动作 |
| --- | --- | --- | --- |
| `E_AUTH` | token/票据/orgAuth 认证失败 | 否 | 检查凭证，必要时重新登记 |
| `E_ORG_DISABLED` | 组织被吊销/熔断 | 否 | 停止重连，联系 owner |
| `E_LIMIT` | 超限（在线数、并发、频率、行大小） | 否 | 调整配额或等待窗口 |
| `E_NOT_FOUND` | 任务/设备/邀请不存在 | 否 | 刷新状态后重建 |
| `E_BUSY` | 设备忙碌或已有待处理邀请 | 是 | 退避后重试 |
| `E_VERSION` | 协议版本不兼容 | 否 | 升级客户端 |
| `E_TARGET_DENIED` | 目标未在白名单 | 否 | 由 owner 添加白名单 |
| `E_INVITE_EXPIRED` | 邀请已过期 | 是 | 重新发起邀请 |
| `E_TUNNEL_TICKET` | 隧道票据无效/过期/复用/角色不符 | 是 | 重新配对，勿复用票据 |
| `E_TIMEOUT` | 服务端处理超时 | 是 | 同 `reqId` 重试 |
| `E_INTERNAL` | 内部错误 | 是 | 重试并查看 relay 日志 |

## 10. 隧道握手与拼接

### 10.1 握手头

连接 8443 后，客户端立即发送文本握手头（不等待任何字节）：

```text
ASTROMAN-RELAY/1\r\n
role: master\r\n
tunnel: <tunnel_id>\r\n
ticket: <tunnel_ticket>\r\n
```

规则：

- 首行固定 `ASTROMAN-RELAY/1`，共 4 行；行尾用 `CRLF`。
- 头部为 `key: value`，键名小写，冒号后一个空格；未知键忽略。
- 接收端在 `role`、`tunnel`、`ticket` 三字段齐备时立即结束头部；需同时容忍 `CRLF` 与 `LF`（去掉行尾 `\r` 再比较）。
- 头部行数上限 8 行；握手读取超时 30 秒（`limits.tunnelPairTimeoutSec`），超时关闭连接。
- 发送端不要发送多余空行：实现可能在第三个字段后立即结束读取，未被读取的空行会被拼接到对端，成为 2 字节脏数据。
- relay **不回任何确认字节**：握手成功即进入字节拼接，失败直接关闭连接。客户端不能等待 ack，否则会阻塞。
- 头部结束之后的所有字节都视为隧道载荷，不得再插入任何协议行。

### 10.2 票据与配对

- `tunnel_ticket` 由 `job.tunnel.ticket` 下发，一次性、60 秒有效，绑定 `tunnel_id + role + device_id`。
- 每个 `tunnel_id` 需要 master 与 agent 各一条连接；双方 30 秒内到齐（`limits.tunnelPairTimeoutSec`），否则关闭已到一侧。
- ticket 过期、复用、角色不符、`tunnel_id` 不符：直接拒绝并写审计，不返回错误帧（隧道面无 JSON）。
- 配对成功后 relay 双向 `read(65536) → write → drain`；单方向缓冲上限 256 KiB（`limits.tunnelBufferBytes`），持续背压 30 秒断开。
- 任一侧关闭或出错，立即关闭另一侧。
- relay 不解析、不记录、不持久化隧道字节。

### 10.3 隧道内协议

隧道内是 master ⇄ agent 的既有 `ClusterMessage`（WebSocket + JSON，当前 `PROTOCOL_VERSION = 4`），relay 不关心其内容。
新增可选字段（全部 `serde(default)`）：`caps`、`resume_token`、`last_elapsed_sec`、`seq`。

## 11. 超时与限额

| 项 | 默认 | 配置键 |
| --- | --- | --- |
| TLS 握手 | 10 s | 代码常量 |
| hello 等待 | 10 s | 代码常量 |
| 隧道握手头读取 | 30 s | `limits.tunnelPairTimeoutSec` |
| 控制连接空闲 | 45 s | `limits.controlIdleTimeoutSec` |
| 控制单行 | 1 MiB | `limits.maxLineBytes` |
| 控制消息速率 | 50 条/秒/连接 | `limits.controlMessagesPerSec` |
| 心跳间隔 / 过期 | 3 s / 10 s | 客户端约定 / 代码常量 |
| 组织在线设备 | 200 | `limits.maxOnlineAgentsPerOrg` |
| 组织并发任务 | 20 | `limits.maxConcurrentJobsPerOrg` |
| 单任务节点 | 64 | `limits.maxNodesPerJob` |
| 邀请频率 | 60 次/分钟/组织 | `limits.invitesPerMinutePerOrg` |
| 组织日任务 | 200 | `limits.jobsPerDayPerOrg` |
| 单设备邀请 | 10 次/小时 | 代码常量 |
| 邀请等待用户 | 120 s | 代码常量 |
| 登记票据 | 24 h，单次或限次 | `limits.enrollTicketTtlHours` |
| 隧道配对 | 30 s | `limits.tunnelPairTimeoutSec` |
| 隧道空闲 | 45 s | `limits.tunnelIdleTimeoutSec` |
| 隧道票据 | 60 s，一次性 | `limits.tunnelTicketTtlSec` |
| 隧道缓冲 | 256 KiB | `limits.tunnelBufferBytes` |
| reqId 幂等缓存 | 5 min | 代码常量 |
| 隧道断开保留（重连） | 30 s | 代码常量 |

## 12. 状态机

- 设备（relay 视图）：`offline ⇄ idle ⇄ invited ⇄ consent_pending → busy → idle`
- 节点（master 视图）：`invited → accepted → tunnel → preparing → preflight → ready → running → done`；异常 `rejected / lost / reconnecting`
- 隧道：`pending → paired → splicing → closed`；断开后 `reserved(30s) → closed`
- 组织：`active → revoked`（面板吊销后不可恢复，需人工处理）

relay 的设备状态不覆盖 master 的节点状态；两者在 UI 上分区展示。

## 13. 兼容性矩阵

| master | agent | relay | 结果 |
| --- | --- | --- | --- |
| 旧 | 旧 | 不使用 | 局域网功能不变 |
| 新 | 旧 | 使用 | 主从协议版本不一致：旧 agent 可登记到设备池，但加入任务时会被拒绝，需升级 |
| 新 | 新 | 使用 | 全功能 |
| 新 | 新 | 不使用 | 局域网/直连，行为同旧版 |

协议版本策略：

- 控制协议 `v=1`；语义不兼容变更时提升 `v`，relay 对旧版本回 `E_VERSION` 并断开。
- 隧道内 `ClusterMessage` 当前为 `PROTOCOL_VERSION=4`（prepare 池数据分块下发），主从必须同版本；同版本内新增字段保持可选。
- 未知字段忽略、未知消息回 `error`，保证向前兼容的平滑降级。

## 14. 双端实现要点

### 14.1 Python（relay）

- `asyncio.start_server` + 行读取（`readuntil(b"\n")` 或等价方式），先判长度再 `json.loads`；超限或解析失败断开。
- `hello` 用 `asyncio.wait_for(..., 10)`；每条连接维护令牌桶（50 条/秒）。
- 请求处理函数统一 `try/except`，任何异常转 `E_INTERNAL`，不得让单连接异常拖垮进程。
- 写回必须 `drain()`；对端已关闭时捕获 `ConnectionError`。
- 事件推送与响应写同一 `StreamWriter` 时需保证不交错（单事件循环内 `write` 原子，但建议封装统一发送协程）。

### 14.2 Rust（master / agent）

- `serde` 结构体全部 `#[serde(default)]`，允许未知字段；`type` 用 `#[serde(tag = "type")]` 或自行分派。
- TLS 使用固定域名做 SNI 与主机名校验；自签场景按指纹 pin（见部署文档口径说明）。
- 控制连接读循环与请求等待分离：单读协程把帧分派到 `reqId → oneshot` 与事件通道，避免事件阻塞响应。
- `reqId` 在重连重试时复用；缓存响应 5 分钟需与 relay 行为对齐。
- 隧道侧握手后立即进入透传，不做行解析；两侧关闭要能互相传导。
- 时间统一毫秒；采样去重优先用 `seq`，缺失时用 `elapsed_sec`。

### 14.3 联调工具字段对照

`tools/relay_probe.py` 与协议的对应关系：

| 子命令 | 消息序列 |
| --- | --- |
| `org-register` | `hello(master)` → `welcome` → `org.register` → `org.registered` |
| `ticket-create` | `hello(master)` → `org.register` → `org.ticket.create` → `org.ticket.created` |
| `agent-enroll` | `hello(agent)` → `agent.enroll` → `agent.enrolled` |
| `agent-heartbeat` | `hello(agent, token)` → 周期 `agent.heartbeat` |
| `agents-list` | `hello(master, token)` → `agents.list` → `agents.list.result` |
| `job-create` | `hello(master, token)` → `job.create` → `job.created` |
| `job-resume` | `hello(master, token)` → `job.resume` → `job.tunnel.ticket`（master 侧票据） |
| `invite` | `hello(master, token)` → `job.invite` → `invite.result` |
| `respond` | `hello(agent, token)` → `invite.respond` → `invite.responded`，并收集 `job.tunnel.ticket` |
| `tunnel-echo` | 8443 TLS → 握手头 → 发送 stdin/`--text` → 打印收到的字节 |

示例（自签证书）：

```bash
python3 tools/relay_probe.py org-register --url relay.example.com \
    --org-key <BASE32> --name master-01 --insecure --json
```

## 15. 已知口径与后续变更

- **证书指纹口径**：设计文档写 `SHA-256(SPKI)`；契约明确 MVP 用“证书 DER 的 SHA-256”（标准库无 SPKI 解析）。部署与客户端必须按 MVP 口径计算与比对，后续切换到 SPKI 时需提升协议/配置版本并双读过渡。
- **隧道握手无 ack**：为保持字节流纯净，relay 不在握手成功时回写任何字节；客户端只能通过“能否收到对端数据”判断。
- **成功响应类型**：附录 A 未列出的 ack（`org.ticket.revoke`、`job.cancel_invites`、`job.resume`、`job.close`、`org.rotate`、`device.revoke`、`org.kill`）由实现约定类型名，唯一强制约定是回填同 `reqId`。
