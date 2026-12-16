# AstroMan 分布式压测公网调度：企业级设计与实施方案

> 文档版本：v2.0（合并定稿）
> 状态：已实施（v2.0.0 起；当前实现与设计差异见下方进度说明）
> 适用对象：架构、后端（Rust）、前端（Vue）、测试、运维
> 适用范围：`src-tauri/src/services/cluster/*`、`src-tauri/src/commands/cluster.rs`、`src/views/Cluster.vue`、新增 `relay/`
> 关联文档：[cluster-wan-plan.md](./cluster-wan-plan.md)（讨论稿）、[roadmap.md](../guides/roadmap.md)
> 一句话：以"自带 relay + 组织邀请制 + 逐台同意"把现有局域网分布式压测扩展为公网可调度，调度权与数据主权始终在主控。

> 实施进度（2026-12-11）：P2 relay 服务端已完成（139 个 Python 测试通过）；P3 Rust 控制客户端与"公网设备池"UI 已完成；P4 邀请/同意/8443 隧道拼接/复用现有集群任务已完成；P4.3 看板可信度、P4.4 治理与 P5 工程护栏已完成：报告写入 `transport / relayId / clockQuality`、节点调度时间线、一键诊断、目标白名单（默认拒绝）、主控仅调度模式、主控侧调度审计、信任 relay 指纹固定、任务 journal、协议测试向量、relay 主机自监控、公网断线 15 秒宽限、引擎级采样补发（relay 自动续签票据 → 主控自动重拨 → `resumeToken` 重连 → 本地缓冲补发 + elapsed 去重）。完整联网流程见 [relay-online-operation-guide.md](../deployment/relay-online-operation-guide.md)；部署见 [relay-deployment.md](../deployment/relay-deployment.md)；验收审计见 [relay-enterprise-audit-plan.md](./relay-enterprise-audit-plan.md)。**设计文档功能项已全部实现**，剩余为 Linux 实机验收与法务合规事项。
>
> 当前实现差异（2026-12）：主从协议已升级到 **v4**（prepare 阶段池数据按 256 KB 分块下发，单节点切片上限 16 MB，主从必须同版本）；单任务节点上限为 **64**（`limits.maxNodesPerJob`，默认 64）；Linux 无头主控仍不在范围内，主控为桌面端；通用压测包见 [agent-deployment.md](../deployment/agent-deployment.md)。

---

## 目录

**第一部分 设计篇**

1. 背景、需求与目标
2. 总体架构
3. 协议设计
4. relay 设计
5. 主控设计
6. 客户端设计
7. 安全架构
8. 非功能设计
9. 失败模式与恢复
10. 风险与决策

**第二部分 实施篇**

11. 代码结构与模块设计
12. 数据模型与迁移
13. 接口与命令清单
14. UI/UX 设计
15. 实施计划
16. 测试与验收
17. 运维手册

**第三部分 附录**

A. 控制协议消息目录
B. 错误码
C. relay 配置参考
D. 数据库 DDL
E. 默认限额
F. 状态机
G. 现有代码映射
H. 术语

---

# 第一部分 设计篇

## 1. 背景、需求与目标

### 1.1 现状

AstroMan 已有完整的局域网分布式压测：主节点接受从节点反向连接，按能力/平均/权重分配并发，加密下发环境变量与池切片，每秒采样合并，产出 JSON / HTML / 经典 HTML / Excel 报告。

当前实现的硬边界：

| # | 边界 | 位置 |
| --- | --- | --- |
| 1 | 主控 accept 拒绝非私网来源 | `services/cluster/server/mod.rs` accept 循环 |
| 2 | 从端拒绝公网 IP 与 `wss://` | `services/cluster/client.rs::parse_master_addr` |
| 3 | 发现与邀请只收私网，且要求邀请方已在在线列表 | `discovery.rs`、`presence.rs` |
| 4 | 传输为明文 `ws://` | `protocol.rs` |
| 5 | 主控强绑 Tauri `AppHandle`，无 Linux 无头形态 | `server/mod.rs`、`lib.rs` |
| 6 | 断链即终止任务 | 失联清理逻辑 |

### 1.2 需求理解

- 客户端安装软件、打开"允许被邀请"并持有组织授权后，可被该组织的主控发现、邀请，借用其算力。
- 主控能看到在线设备池与每台从机的调度状态，能批量邀请、重试、剔除、中止。
- relay 可自带、可切换：这次服务器 A，下次服务器 B；主控与从机自己去同一个 relay 注册。
- relay 部署要简单：Python 标准库，零第三方依赖。
- 压测计划经 relay 下发，采样与报告汇总到主控；relay 不保存报告。
- 企业级：公网加密、组织隔离、逐台同意、目标白名单、限额、审计、熔断、可运维。
- 网络环境混合：部分施压机有公网，部分在 NAT 后；不依赖具体地点。

### 1.3 目标与非目标

**目标**

1. 公网任意位置的 agent 可在组织内被邀请并参与压测。
2. 主控具备完整的调度可见性：设备池、任务节点、时间线、诊断。
3. relay 自带可切换，控制面与数据隧道分离。
4. 报告、采样、池数据只在主控落库。
5. 全链路 TLS；逐任务同意；组织隔离；可审计、可限额、可熔断。
6. relay 单文件即可部署，1 核 1G 支撑目标规模。

**非目标**

- 不做开放设备池（陌生人机器任意可调）。
- 不做账号体系与云端 SaaS。
- 不代理压测流量（agent 直连目标）。
- 不做跨网段 UDP 自动发现。
- 本期不做多 relay 自动容灾与 Linux 无头主控。

### 1.4 成功标准与 SLO

| 维度 | 指标 | 目标 |
| --- | --- | --- |
| 功能 | 组织内 agent 邀请、同意、施压、报告合并 | 100% 通过验收用例 |
| 完整性 | 15 秒内网络抖动恢复后的采样丢失率 | < 0.1% |
| 性能 | 邀请送达 P95（同地域） | < 500ms |
| 性能 | 隧道建立 P95 | < 1s |
| 性能 | 采样端到端延迟 P95 | < 300ms |
| 性能 | 16 节点 30 分钟任务报告合并 | < 2s |
| 容量 | 1 vCPU / 1GB relay | 100 在线 agent、10 并发任务、160 隧道 |
| 可用性 | relay 月度可用性 | 99.9% |
| 安全 | 公网明文控制流量 | 0 |
| 运维 | relay 部署到可用 | 单命令 + 配置文件 |

### 1.5 关键决策摘要

| 决策 | 结论 | 理由 |
| --- | --- | --- |
| 公网安全 | TLS 强制 | 公网明文不可接受 |
| 使用范围 | 组织/邀请制 | 可控、可审计，避免开放池滥用 |
| agent 登记 | 一次性登记票据 | 组织密钥不下发，泄露可吊销 |
| relay 归属 | 自带、可切换 | 用户自有服务器，避免厂商绑定 |
| relay 实现 | Python 标准库 | 零依赖、部署简单 |
| 控制面 | TLS + NDJSON | 不需要 WebSocket/HTTP 框架 |
| 隧道 | 原始 TLS 字节拼接 | 复用现有协议，relay 不解析业务 |
| 调度入口 | 主控 | relay 面板只读 + 熔断，避免双调度 |
| 主控参与施压 | 可配置 | 借算力场景可只调度 |
| 报告落点 | 主控 | relay 无报告数据，切换成本低 |
| WAN 重连宽限 | 15 秒可配 | 兼顾抖动恢复与任务终止 |
| 目标白名单 | 默认拒绝 | 防止被当跳板 |
| relay 域名/证书 | 固定域名 + 自签指纹 | 不依赖 ACME；切换时复制证书 |
| Linux 主控 | 后置 | 本期桌面端 |

---

## 2. 总体架构

### 2.1 角色与边界

| 角色 | 公网暴露 | 职责 | 不负责 |
| --- | --- | --- | --- |
| master | 否（可 NAT 后） | 调度、分配、下发、合并、报告 | 不转发他人流量 |
| agent | 否（可 NAT 后） | 接收任务、本机施压、采样回传 | 不保存报告、不访问他人数据 |
| relay | 是 | 组织、设备池、邀请、隧道、审计 | 不解析 EnvBundle、不落报告、不分发并发 |

### 2.2 部署拓扑

**拓扑 A：局域网直连（保留）**

```text
agent ── ws/私网 ──► master
```

**拓扑 B：公网经自带 relay（核心）**

```text
master ── TLS + NDJSON（控制）──┐
                               ├──► relay（443 / 8443 / 9443）
agent  ── TLS + NDJSON（控制）──┘
master ⇄ agent：relay 8443 字节拼接；内部仍是现有 WebSocket + JSON
```

**拓扑 C：主控有公网时直连（可选）**

```text
agent ── wss://master:17801 ──► master
```

**拓扑 D：多组织共用 relay**

- 同一 relay 可承载多个 org，按 `org_id` 隔离；资源按 org 限额。
- 同一任务内所有参与者必须连同一个 relay。

### 2.3 组件图

```text
┌──────────────────────── relay（Python） ────────────────────────┐
│ Control(443)  DeviceRegistry  InviteManager  Tunnel(8443)        │
│ Admin(9443)   OrgRegistry     AuditLog       Metrics/Health      │
│ SQLite: orgs / devices / jobs / invites / audit                  │
└──────────▲──────────────────────────────────────▲───────────────┘
           │ 控制 + 隧道                           │
┌──────────┴──────────┐                 ┌─────────┴───────────────┐
│ master（Rust 桌面端）│                 │ agent（Rust 桌面端）     │
│ RelayClient          │                 │ RelayClient             │
│ DispatchBoard        │                 │ Consent UI              │
│ ClusterMaster        │                 │ ClusterSlave + Engine   │
│ Merge/Report/SQLite  │                 │ Sample Buffer           │
└──────────────────────┘                 └─────────────────────────┘
```

### 2.4 端到端时序

**2.4.1 agent 登记**

```mermaid
sequenceDiagram
  participant O as Owner(master)
  participant R as relay
  participant A as agent
  O->>R: org.ticket.create(count)
  R-->>O: tickets[]
  O-->>A: 加入串(url + org + ticket)
  A->>R: agent.enroll(ticket, device)
  R-->>A: deviceToken
  A->>R: hello(role=agent, deviceToken)
  R-->>A: welcome
  loop 每 3 秒
    A->>R: agent.heartbeat
  end
```

**2.4.2 邀请、同意与隧道**

```mermaid
sequenceDiagram
  participant M as master
  participant R as relay
  participant A as agent
  M->>R: job.create(summary)
  R-->>M: jobToken
  M->>R: job.invite(jobId, deviceIds)
  R->>A: agent.events(invite)
  A-->>R: invite.respond(accept)
  R-->>M: master.events(accepted)
  R-->>M: job.tunnel.ticket(tunnelId, master)
  R-->>A: job.tunnel.ticket(tunnelId, agent)
  M->>R: 8443 handshake(role=master, ticket)
  A->>R: 8443 handshake(role=agent, ticket)
  R-->>M: splice
  R-->>A: splice
  M->>A: WS Hello / Prepare / Start
  A-->>M: Sample / Done
```

**2.4.3 断线重连**

```mermaid
sequenceDiagram
  participant M as master
  participant R as relay
  participant A as agent
  Note over M,A: 隧道断开
  M->>M: 标记 reconnecting，启动 15s 宽限
  A->>R: 重新握手（tunnel_ticket）
  R-->>M: tunnelOpened
  A->>M: Hello(resumeToken, lastElapsed)
  M-->>A: ResumeAck(fromElapsed)
  A-->>M: 补发 elapsed > fromElapsed 的采样
  M->>M: 去重、继续任务
```

### 2.5 数据主权与隐私边界

- 采样、Done、报告、池数据只在 master 落库。
- relay 只持有连接、设备元信息、邀请与隧道状态、审计。
- EnvBundle 端到端加密；relay 无法解密变量与池切片。
- relay 可见控制帧与采样内容（TLS 终结在 relay）；需要更强隐私时启用会话级 E2E。
- 可选会话级 E2E：复用 Hello/HelloAck 的 X25519 公钥，对后续帧加密，relay 仅转发。

### 2.6 目标可达性矩阵

| 目标位置 | 施压机要求 | 说明 |
| --- | --- | --- |
| 公网网站/小程序后端 | 出网、DNS 可解析、TLS 握手成功 | 处理代理、WAF、IP 白名单 |
| 内网网站/服务 | 在内网，或 VPN/专线/可达代理 | relay 不代理压测流量 |
| 主控参与施压 | 主控也能连目标 | 否则 `masterParticipates=false` |

公网目标检查项：DNS、端口、TLS/CA/mTLS、鉴权 Token、来源 IP 白名单、代理/WAF、地域。

小程序：压后端 API；微信登录态、签名、频率限制与合规需提前处理。

---

## 3. 协议设计

### 3.1 传输分层

| 通道 | 端口 | 协议 | 说明 |
| --- | --- | --- | --- |
| relay 控制面 | 443 | TLS + NDJSON | 一行一条 JSON |
| relay 隧道 | 8443 | TLS 原始字节 | 握手头后字节对拷 |
| master ⇄ agent | 隧道内 | WebSocket + JSON | 复用现有 `ClusterMessage` |
| relay 运维面板 | 9443 | HTTP(S) | 只读 + 熔断，`admin_token` |

### 3.2 控制协议

连接后先发 `hello`：

```json
{"type":"hello","v":1,"role":"master|agent","token":"<token>","orgId":"...","deviceId":"...","ts":1760000000000}
```

服务端回 `welcome`：

```json
{"type":"welcome","v":1,"relayId":"relay-xxxx","serverTime":1760000000000,"limits":{"maxNodesPerJob":64}}
```

请求/响应以 `reqId` 关联：

```json
{"type":"job.invite","reqId":"r-1","jobId":"j-1","deviceIds":["d1","d2"]}
{"type":"invite.result","reqId":"r-1","results":[{"deviceId":"d1","status":"pending"}]}
```

事件：

```json
{"type":"master.events","event":"tunnelOpened","jobId":"j-1","deviceId":"d1","tunnelId":"t-1"}
```

错误：

```json
{"type":"error","reqId":"r-1","code":"E_LIMIT","message":"...","retryable":false}
```

约束：

- 单行 ≤ 1MB；超限断开。
- 连接后 10 秒内完成 `hello`；TLS 握手 10 秒超时。
- 空闲 45 秒断开；agent 每 3 秒心跳。
- 单连接 ≤ 50 条控制消息/秒。
- 所有命令幂等：相同 `reqId` 重试返回首次结果（请求缓存 5 分钟）。

### 3.3 隧道握手与拼接

```text
ASTROMAN-RELAY/1
role: master|agent
tunnel: <tunnel_id>
ticket: <tunnel_ticket>
```

- `tunnel_ticket`：60 秒、一次性、绑定 `tunnel_id + role + device_id`。
- 双方 30 秒内到齐；ticket 过期/复用/角色不符直接拒绝并审计。
- 单方向缓冲 256KB，超限背压；持续 30 秒断开。
- relay 不解析隧道内容，不记录 payload。
- 任一侧关闭，另一侧立即关闭。

### 3.4 既有协议复用与扩展

复用：`Hello/HelloAck/TimeProbe/TimeAck/Prepare/PrepareAck/Preflight/Start/Sample/Done/Abort/Ping/Pong/Error`。

新增可选字段（`serde(default)`）：

| 结构 | 字段 | 说明 |
| --- | --- | --- |
| `HelloPayload` | `caps` | `relay / resume / secure_session` |
| `HelloPayload` | `resume_token` | 重连令牌 |
| `HelloPayload` | `last_elapsed_sec` | 最后收到的采样秒 |
| `HelloAckPayload` | `resume_token` | 任务级重连令牌 |
| `SamplePayload` | `seq` | 可选序号，缺省用 `elapsed_sec` 去重 |

- 当前 `PROTOCOL_VERSION = 4`（v2.0.2 起；池数据分块下发）；语义变更时提升并拒绝旧节点，主从必须同版本。
- 公网直连要求 `caps.tls`；relay 模式由 relay 侧 TLS 保证。

### 3.5 断线重连与补发

LAN：保持现状，心跳丢失 3 次判失联。

WAN：

1. master 检测隧道断开 → 节点 `reconnecting`，启动宽限（默认 15 秒）。
2. relay 保留 tunnel 30 秒；超时后 master 通过 `job.resume` 建新 tunnel。
3. agent 本地缓冲最近 60 秒采样。
4. 重连 `Hello` 带 `resume_token + last_elapsed_sec`；master 回 `ResumeAck(from_elapsed_sec)`。
5. agent 补发 `elapsed_sec > from` 的采样；master 去重。
6. 补发上限 120 秒；宽限超时标记 `lost`，报告标注不完整。

只影响 WAN；LAN 行为不变。

实现说明（v1.1.9）：

- relay 侧 `_schedule_resume` 每秒扫描隧道，发现已接通（`splicing`）的隧道消失且任务仍 open 时，延迟 0.8 秒自动 `_issue_tunnel(auto=True)`，每 `(任务, 设备)` 最多 3 次，并写审计 `tunnel.resumed`。
- 主控收到新票据自动重拨隧道（`spawn_master_bridge`），本机监听端口不变；agent 侧桥接循环保持本地端口，只替换上游 relay 连接。
- 从节点引擎独立运行，采样统一进 `SampleBus`（环形缓冲 900 秒）；断线时 `reconnecting`，20 秒窗口内每 800ms 重连一次，`Hello` 带 `resumeToken/lastElapsedSec`。
- 重连成功后按 `fromElapsedSec + 1` 起补发；缓冲不随发送删除，主控按 elapsed 去重，断线瞬间半途丢失的秒也会重新补上。
- 重连窗口内引擎结束、或超过 3 次自动续传仍失败，节点转 `lost`，报告标注不完整。

### 3.6 时钟对齐

- 沿用 5 轮 `TimeProbe/TimeAck`；RTT 含 relay，relay 就近部署。
- 默认阈值 200ms，WAN 可配 400ms；报告记录时钟质量。
- 超阈值采样丢弃并计入 `dropped_samples`。

### 3.7 背压与消息大小

- 控制行 ≤ 1MB；隧道消息沿用 8MB。
- master 侧采样队列有界（4096 条），超限丢弃并计数，避免内存无界增长。
- relay 隧道双向有界缓冲 256KB，超限背压。

### 3.8 兼容性矩阵

| master | agent | relay | 结果 |
| --- | --- | --- | --- |
| 旧 | 旧 | 不使用 | 局域网功能不变 |
| 新 | 旧 | 使用 | 旧 agent 无法进公网池，标记能力缺失 |
| 新 | 新 | 使用 | 全功能 |
| 新 | 新 | 不使用 | 局域网/直连，行为同旧版 |

---

## 4. relay 设计

### 4.1 进程与模块

```text
relay/
  __main__.py        # 入口：配置、监听、信号
  config.py          # JSON 配置校验
  protocol.py        # NDJSON 编解码、消息校验、错误码
  auth.py            # 组织派生、PBKDF2、token、ticket
  store.py           # SQLite：orgs/devices/jobs/invites/audit
  registry.py        # 在线连接、设备池、心跳 TTL、邀请状态机
  tunnel.py          # 8443 握手、配对、字节拼接、背压
  admin.py           # 9443 只读面板 + 熔断接口
  admin.html         # 内嵌静态页
  metrics.py         # 计数器与 /healthz、/api/metrics
  audit.py           # 审计写入与哈希链
  tests/             # unittest，零依赖
```

单进程 asyncio；SQLite 批量提交或放线程，避免阻塞事件循环。

### 4.2 配置

JSON 配置（Python 3.9+ 通用）：

```json
{
  "relayId": "relay-01",
  "listen": { "control": "0.0.0.0:443", "tunnel": "0.0.0.0:8443", "admin": "127.0.0.1:9443" },
  "tls": { "cert": "/app/astroman/relay.crt", "key": "/app/astroman/relay.key", "minVersion": "tls1.2" },
  "adminToken": "change-me-32-bytes",
  "dataDir": "/app/astroman/data",
  "limits": {
    "maxOnlineAgentsPerOrg": 200,
    "maxNodesPerJob": 64,
    "maxConcurrentJobsPerOrg": 20,
    "invitesPerMinutePerOrg": 60,
    "jobsPerDayPerOrg": 200,
    "tunnelPairTimeoutSec": 30,
    "tunnelIdleTimeoutSec": 45,
    "controlIdleTimeoutSec": 45,
    "maxLineBytes": 1048576,
    "tunnelBufferBytes": 262144,
    "enrollTicketTtlHours": 24,
    "tunnelTicketTtlSec": 60,
    "controlMessagesPerSec": 50
  }
}
```

启动时 `--check` 只校验配置与证书，不监听；便于部署前自检。

### 4.3 认证与组织

- 组织密钥：32B 随机，Base32 展示；只在 owner/主控侧保存。
- `org_id = HKDF(org_key,"org-id",16B)`；`org_auth = HKDF(org_key,"org-auth",32B)`。
- relay 存 `pbkdf2_hmac("sha256", org_auth, salt, 310000)`。
- 角色：`owner`（签发票据、轮换、吊销、熔断）、`dispatcher`（建任务、邀请）、`viewer`（只读）。**MVP 固定签发 `owner`，dispatcher/viewer 作为后续扩展。**
- 登记票据：32B、24h、单次或限定次数、绑定 org；可吊销。
- `master_token`：32B、12h、可续期，绑定角色。
- `device_token`：32B、30 天、可吊销，绑定 `org_id + device_id`。
- `tunnel_ticket`：60s、一次性、绑定 tunnel/role/device。
- 常量时间比较；失败按 IP+org 限速。

### 4.4 设备池与心跳

```text
Device {
  org_id, device_id, name, labels[], os, arch, cores, mem_gb, budget,
  host: { cpu_pct, mem_used_mb, net_kbps },
  state: idle|busy|offline, allow_invite, current_job_id,
  last_seen, conn_id, control_rtt_ms, version, caps
}
```

- 心跳 3 秒；10 秒未刷新移出池。
- 同 `device_id` 新连接顶替旧连接。
- 设备池只是"可调度候选"；真实调度状态在主控侧。

### 4.5 邀请状态机

```text
idle → invited → pending_user → accepted → tunnel → running → done/aborted
                    └─ rejected / timeout(120s) → idle
```

- 邀请载荷：job、目标、并发、时长、敏感池、过期时间、invite_token。
- 同设备同时仅一条待处理；每设备每小时上限。
- `job.close/abort` 取消该任务全部待处理邀请并通知 agent。
- 邀请尝试写审计。

### 4.6 隧道管理

- `tunnel_id` 128 位随机；两侧各一条连接。
- 配对成功签发两侧 `tunnel_ticket`。
- 校验 ticket、过期、角色、device_id。
- 记录建立/断开时间与字节数（不含内容）。
- 断开保留 30 秒供重连；`job.close` 主动关闭。

### 4.7 限额与限流

| 层级 | 默认 | 超限 |
| --- | --- | --- |
| 组织在线设备 | 200 | `E_LIMIT` |
| 组织并发任务 | 20 | 拒绝 |
| 单任务节点 | 64 | 拒绝 |
| 邀请频率 | 60/分钟/org | 拒绝并告警 |
| 设备被邀请 | 10/小时 | 拒绝并冷却 |
| 组织每日任务 | 200/天 | 拒绝 |
| 控制行 | 1MB | 断开 |
| 控制消息 | 50/秒/连接 | 限速 |
| 控制连接总数 | 1000 | 拒绝新连接 |
| 并发隧道 | 512 | 拒绝签发 |
| 控制空闲 | 45s | 断开 |
| 隧道配对 / 空闲 | 30s / 45s | 关闭 |
| 认证失败 | 10/分钟/IP | 429 或断开 |
| 主控断开宽限 | 90s | 自动关闭该组织 open 任务 |
| 登记票据 | 24h / 单次或限次 | 拒绝 |
| 隧道票据 | 60s / 单次 | 拒绝 |
| 目标白名单 | 由主控强制（默认拒绝） | 主控在 `job.create` 前拒绝未登记目标；relay 仅记录 target |

### 4.8 审计

- 事件：组织注册/轮换、票据生成/吊销、设备登记/离线、邀请/接受/拒绝/超时、隧道建立/断开、任务中止、吊销、熔断。
- 不记录：环境变量、池数据、报告正文、采样内容。
- 只追加；180 天可配；支持 JSONL 导出。
- 可选哈希链：每条审计记录包含前一条哈希，便于防篡改校验。

### 4.9 运维面板

| 页面 | 内容 | 操作 |
| --- | --- | --- |
| 概览 | relayId、版本、运行时长、组织/设备/隧道数、CPU/内存/带宽 | 无 |
| 组织 | 列表、设备数、任务数、最近活跃 | 吊销、轮换 |
| 设备 | 筛选、心跳、当前任务、标签 | 强制下线 |
| 任务/隧道 | 任务号、节点、状态、时长 | 中止 |
| 审计 | 时间/组织/设备筛选 | 导出 |

- 默认只读；破坏性操作二次确认。
- `admin_token` 鉴权，常量时间比较；建议绑定管理网或 SSH 隧道。
- 不做并发分配，调度统一在主控。

### 4.10 存储模型

见附录 D。

### 4.11 生命周期

- 启动：校验配置 → 打开 SQLite → 启动控制/隧道/面板 → 启动 TTL 清理。
- 优雅退出：停止新连接 → 广播 `relay.draining` → 等待 10 秒 → 关闭。
- 重启：连接失效，agent 自动重连；任务连续性依赖重连宽限。
- 崩溃恢复：relay 无报告数据；在线状态从零重建。

### 4.12 部署

- 系统：Debian 12 / Ubuntu 22.04+，Python 3.9+，零第三方依赖。
- 端口：443 控制、8443 隧道、9443 面板（默认仅本机）。
- 证书：**固定域名 + 自签证书 + 指纹固定（已确认）**；部署时用脚本生成证书（SAN 必须包含固定域名），relay 启动加载并输出指纹（**MVP 口径：证书 DER 的 SHA-256**；后续可升级为 SPKI），主控与 agent 首次确认后落库。不使用 ACME，避免依赖 80 端口与外部 CA。
- 生成示例：`openssl req -x509 -newkey rsa:2048 -nodes -days 365 -keyout relay.key -out relay.crt -subj "/CN=relay.example.com" -addext "subjectAltName=DNS:relay.example.com"`。
- 域名只用于 DNS 指向与证书 SAN；relay 切换服务器时，**把同一份证书与私钥复制到新服务器**，指纹保持不变，客户端无需重新信任。
- 启动参数 `--print-fingerprint` 输出指纹；`--check` 校验证书与私钥匹配。
- systemd：非 root、`Restart=always`、`LimitNOFILE=65535`、`NoNewPrivileges=true`、数据目录 `0700`。
- 部署口径（现行）：安装到 `/app/astroman`（数据 `data/`、备份 `backup/`），**不新建系统用户**，服务以执行 `sudo` 的登录用户运行，443 由 `AmbientCapabilities=CAP_NET_BIND_SERVICE` 授予；`--dir` / `--data-dir` / `ASTROMAN_RELAY_USER` 可自定义，安装脚本自动渲染 systemd 单元。详见 [relay-deployment.md](../deployment/relay-deployment.md)。
- 本机演练：`bash deploy/local-sim.sh up` 在 macOS（OrbStack）容器内真装一遍（Debian 12 + systemd），端口只发布到 `127.0.0.1`，用于上线前验证安装脚本与面板。
- Docker 可选：`python:3.12-slim` + 挂载配置/证书/数据。
- 部署前 `python3 -m relay --check` 自检。

### 4.13 运维接口

- `GET /healthz`：进程存活、SQLite 可写、监听正常。
- `GET /api/metrics`：JSON 计数器；`GET /metrics`：Prometheus 文本（`text/plain; version=0.0.4`，Bearer token）。
- 指标：连接数、在线 agent、活跃隧道、邀请结果计数、错误码计数、控制延迟、转发字节。

---

## 5. 主控设计

### 5.1 模块与传输抽象

新增 `services/cluster/relay/`：

- `control.rs`：TLS + NDJSON 客户端、请求缓存、重连、事件分发。
- `pool.rs`：设备池模型、轮询/推送、差量。
- `tunnel.rs`：8443 握手、拼接流、tunnel_ticket。
- `audit.rs`：调度事件与时间线落库。
- `mod.rs`：配置与导出。

`ClusterMaster` 增加 `Transport`：

- `Lan`：现有 `TcpListener`。
- `Relay`：不监听公网端口，等待 relay 事件接入拼接流。

`handle_connection(session, stream, peer)` 保持签名；relay 模式传入拼接流，peer 标记为 relay 并跳过私网闸门。

### 5.2 relay 控制客户端

- 控制通道与数据隧道独立：控制断开不影响已有隧道。
- 命令：`org.register`、`agents.list`、`job.create`、`job.invite`、`job.cancel_invites`、`job.resume`、`job.close`。
- 事件：邀请结果、隧道建立/断开、relay 状态、设备上下线。
- 重连：1s→30s 指数退避；重连后拉取设备池与任务状态；执行中任务继续。
- 请求带 `reqId` 与 10 秒超时；错误映射为可读提示。
- 请求缓存：相同 `reqId` 重试幂等。

### 5.3 任务创建与节点接入

- WAN 创建：校验组织、目标白名单、并发配额 → `job.create` → 记录 relayId。
- 隧道接入复用 `register_invite` / `register_request`；节点地址用 `device_id`。
- `masterParticipates`（默认 true）：
  - false 时主控只调度不施压；
  - 修改 `participants/caps/limits/prepare/merge/nodeScope`，跳过主控节点；
  - UI 明示"主控不参与施压"。
- 目标白名单在任务创建时快照，运行中修改不影响当前任务。

### 5.4 调度看板

#### 5.4.1 两个视图

- 设备池视图：组织内所有在线设备，不限于当前任务；来源 `agents.list` + 事件。
- 任务节点视图：本次任务每台从机的调度状态；来源 `ClusterMasterSnapshot`。

#### 5.4.2 状态模型

设备状态（relay）：`offline / idle / invited / consent_pending / busy`。

节点状态（主控）：`invited / accepted / tunnel / preparing / preflight / ready / running / reconnecting / done / lost / rejected`。

UI 使用统一颜色与文案；relay 状态不覆盖主控节点状态。

#### 5.4.3 设备池列

设备（名称/标签/系统/架构/版本）、能力（核数/内存/预算）、资源（CPU/内存/网络）、状态、链接（RTT/最近心跳/relayId）、任务（当前任务/允许邀请）、操作（邀请/详情/复制）。

#### 5.4.4 任务节点列

设备、调度状态、各阶段时间戳、分配并发、实时 QPS、成功率、本机 CPU/内存、重连次数、补发/丢弃采样、时钟质量、最近错误、操作（重发/撤销/剔除/中止）。

#### 5.4.5 从机时间线

`enrolled → invited → consent_pending → accepted → tunnel → preparing → preflight → ready → running → done`；失败点标原因；可导出 JSON。

#### 5.4.6 汇总与批量

顶部汇总：在线/可邀请/已邀请/已同意/已就绪/运行中/异常/离线。
筛选：状态、标签、系统、版本、任务、心跳。
批量：邀请、重发失败、撤销待处理、剔除节点、中止任务；逐行返回结果。

#### 5.4.7 健康卡与诊断

relay 连接状态、relayId、控制 RTT、在线设备、活跃隧道、错误率、最后事件；"看不到设备"检查清单；一键诊断（脱敏）。

#### 5.4.8 可见性边界

只展示元信息/状态/统计；不展示变量、池条目、报告正文；组织隔离；从机只看自己。

#### 5.4.9 刷新与性能

设备池 2 秒轮询 + 事件；任务节点每秒快照；按 `device_id` 差量更新；分页/虚拟滚动；快照版本号丢弃过期响应。

### 5.5 断线宽限与补发

- 节点新增 `reconnecting`，UI 显示剩余宽限。
- 宽限内保留节点与池切片；重连继续；超时 `lost`。
- 按 `elapsed_sec` 去重；agent 缓冲最近 900 秒，重连窗口 20 秒，超限/超窗才丢弃并标记不完整。
- LAN 宽限 0，行为不变。

### 5.6 主控仅调度模式

- `masterParticipates=false` 时：
  - 不参与并发分配与本地引擎；
  - 不做本地预检；
  - 报告 `nodeScope` 不含主控；
  - 快照与 UI 明示。
- 适用：外部主控调度内网 agent 压内网目标。

### 5.7 报告与审计

- 合并逻辑不变；元数据新增 `transport / relayId / resumeCount / droppedSamples / clockQuality`。
- 节点失联/重连/补发在报告与导出中标注。
- 主控审计：邀请、同意、隧道、重连、中止；写入 `cluster_audit`。

### 5.8 设置与策略

| 键 | 默认 | 说明 |
| --- | --- | --- |
| `cluster_relay_enabled` | false | 启用公网会合 |
| `cluster_relay_url` | 空 | relay 固定域名（如 `relay.example.com:443`） |
| `cluster_relay_org_key` | 空 | 组织密钥（密钥库） |
| `cluster_relay_cert_fingerprint` | 空 | 自签证书指纹，首次确认后固化 |
| `cluster_relay_role` | owner | master 角色 |
| `cluster_wan_reconnect_grace_sec` | 15 | WAN 宽限 |
| `cluster_target_allowlist` | 空 | WAN 目标白名单，空=拒绝 |
| `cluster_wan_clock_threshold_ms` | 200 | 时钟阈值 |
| `cluster_master_participates` | true | 主控是否施压 |
| `cluster_device_labels` | [] | 客户端设备标签 |

企业策略新增 `disable_wan_cluster`。

### 5.9 DB 迁移与任务日志

- DB 版本 +1：
  - `cluster_job_journal`：任务/节点状态、采样游标、更新时间；
  - `cluster_audit`：调度审计；
  - `cluster_trusted_relays`：relay 地址与证书指纹；
  - `cluster_relay_config`：可选，保存非密钥配置。
- 主控异常重启后可读取 journal 恢复或保留已收数据。

### 5.10 UI/UX 流程

- 集群页顶部：局域网发现 | 公网设备池 | 本次任务节点 | 报告。
- 空态：
  - relay 未连接 → 配置入口；
  - 组织未注册 → 输入组织密钥；
  - 无设备 → 生成登记票据；
  - 票据过期 → 重新生成。
- 错误态：TLS 指纹不匹配、认证失败、relay 不可达、目标被拒、配额超限，均给可操作建议。
- 交互：批量选择、邀请、重发、撤销、剔除、中止；破坏性操作二次确认。

---

## 6. 客户端设计

### 6.1 常驻模式

- 设置页"允许被邀请" + 加入串输入。
- 开启后建立 relay 控制长连接，不监听端口。
- 状态：idle / busy、组织、relayId、最近邀请。
- 休眠/断网恢复指数退避；运行中断线按 §3.5 处理。

### 6.2 登记票据与加入串

```text
astroman://relay?url=relay.example.com:443&org=<org_id>&ticket=<enrollment_ticket>
```

- 票据 32B、24h、单次或限次、绑定 org；可吊销。
- 首次粘贴 → `agent.enroll` 换 `device_token`，存密钥库。
- 后续用 `device_token` 上线；失效时重新获取票据。
- 同设备重复登记顶替旧连接并吊销旧 token。
- 批量：一次生成 N 张票据，逐台分发；可查看使用状态并回收。

### 6.3 同意弹窗

必须展示：组织、主控设备名、任务名、目标、并发、时长、是否含敏感池。

- 仅"本任务同意/拒绝"，无永久同意。
- 同意后建隧道；拒绝或 120 秒超时回 idle。
- 运行中可随时中止并通知主控。

### 6.4 执行与缓冲

- 复用现有引擎与 `Prepare/Start/Abort`。
- 每秒采样写本地环形缓冲（60 条）再发送；发送失败等待重连补发。
- 结束清空缓冲，仅留本机历史与峰值。
- 不落主控报告，不访问他人数据。

### 6.5 隐私边界

- EnvBundle 解密后的变量仅内存存在。
- 日志不打印变量、token、池数据。
- 关闭"允许被邀请"立即断开并撤销在线状态。

### 6.6 UI/UX

- 设置页：开关、加入串、状态卡、最近邀请、诊断复制。
- 同意弹窗：字段齐全、可中止、显示剩余时长。
- 错误提示：票据过期、TLS 失败、relay 不可达、组织不匹配。

---

## 7. 安全架构

### 7.1 威胁模型（STRIDE）

| 威胁 | 场景 | 控制 |
| --- | --- | --- |
| Spoofing | 伪造 master/agent | 组织认证、token、ticket、设备号绑定 |
| Tampering | 篡改控制帧 | TLS；可选会话 E2E；审计哈希链 |
| Repudiation | 否认发起压测 | 审计 + 同意记录 |
| Information disclosure | 窃听变量/采样 | TLS；EnvBundle；可选 E2E |
| Denial of service | 慢速攻击/消息洪水 | 超时、限速、连接上限、背压 |
| Elevation of privilege | viewer 越权邀请 | 角色鉴权、最小权限 |

### 7.2 身份与认证

- 组织密钥不下发；agent 用一次性票据登记。
- master_token 绑定角色；device_token 绑定 org+device。
- 邀请令牌一次性 120s；隧道票据一次性 60s。
- 全部 32B 随机；常量时间比较；失败限速。

### 7.3 授权与同意

- 组织隔离；角色最小权限。
- 逐任务同意，展示目标/并发/时长/敏感池。
- 目标白名单：精确域名、`*.` 后缀、IP、CIDR、端口；默认拒绝；变更审计。
- 可选目标归属验证：DNS TXT 或文件校验，开放到不可信组织时启用。
- 运行中可中止；吊销立即断开。

### 7.4 传输安全

- TLS 1.2+（优先 1.3），禁用弱套件，握手 10 秒超时。
- 自签证书固定指纹（**MVP 为证书 DER 的 SHA-256**，后续可升级 SPKI）；固定域名用于 DNS 与证书 SAN。
- 切换服务器时复制同一证书与私钥，指纹保持不变；证书轮换先发布新指纹再切换。
- 运维面板使用自签证书时，建议通过 SSH 隧道访问，不直接暴露公网。
- 控制连接限制行大小、速率、空闲时间。

### 7.5 数据保护

- EnvBundle 端到端加密；relay 不可解密。
- 可选会话级 E2E；relay 仅转发。
- relay 不持久化采样/报告；审计不含敏感内容。
- 主控 SQLite 备份与导出沿用现有策略。

### 7.6 滥用防护

- 三级限额；异常检测：同目标短时大量邀请、拒绝率异常、设备频繁换组织。
- 熔断：org.kill、device.revoke、目标黑名单。
- 使用条款与审计证据；禁止未授权压测。

### 7.7 审计与合规

- 覆盖组织、票据、设备、邀请、隧道、任务、中止、吊销。
- 保留 180 天可配；支持导出；可选哈希链防篡改。
- 同意记录包含目标、并发、时长、时间、设备。

### 7.8 供应链与漏洞管理

- relay 仅 Python 标准库。
- Rust 执行 `cargo audit`；发布附 SBOM 与校验和。
- 灰度升级；保留回滚版本。

### 7.9 事件响应

- relay 一键熔断组织/设备。
- 主控一键中止任务并保留现场。
- 导出审计与日志，定位邀请链与目标。

### 7.10 安全测试清单

- 认证绕过、token 重放、ticket 复用、越权邀请、跨组织访问。
- 超大行、慢速握手、连接耗尽、JSON 解析 DoS。
- TLS 降级、证书指纹变化、自签轮换。
- 目标白名单绕过（大小写、尾点、重定向、DNS rebinding）。
- 日志与诊断包泄露密钥。

---

## 8. 非功能设计

### 8.1 容量模型

| 项 | 公式/经验值 |
| --- | --- |
| 文件描述符 | agent 数 + 2×隧道数 + 管理连接 |
| 控制带宽 | agent 数 × 0.2KB/s |
| 采样带宽 | 活跃节点数 × 3-5KB/s |
| 内存 | agent 数 × 20KB + 隧道缓冲（按需） |
| CPU | TLS 握手为主；1 vCPU ≈ 200 握手/秒 |

规模示例：

- 16 节点任务：约 80KB/s，1Mbps 足够。
- 100 在线 agent + 160 隧道：约 5Mbps，建议 10Mbps；CPU < 30%，内存 < 300MB。
- 1 vCPU / 1GB：满足上述规模；`LimitNOFILE=65535`。

### 8.2 性能目标

- 邀请送达 P95 < 500ms（同地域）。
- 隧道建立 P95 < 1s。
- 采样端到端 P95 < 300ms。
- relay 重启后重连 P95 < 10s。
- 16 节点 30 分钟报告合并 < 2s。

### 8.3 可用性与容灾

- MVP 单 relay；计划维护 drain。
- 主控是聚合单点：任务期间保持运行；`cluster_job_journal` 支持恢复。
- relay 重启：15 秒宽限 + 补发；超时标记不完整。
- 运行中 relay 故障切换尽力而为：DNS 切备用（备用机复制同一证书私钥，指纹不变），主控与 agent 重连重建隧道；报告标注缺失段。
- 计划内跨 relay 切换只在任务间。
- 主控 SQLite WAL + 定期备份。

### 8.4 可观测性

**日志字段**：`ts, level, event, relayId, orgId, deviceId, jobId, tunnelId, reqId, code, durationMs, msg`；不含密钥与变量。

**指标**：

- `relay_connections_active`
- `relay_agents_online{org}`
- `relay_tunnels_active`
- `relay_invites_total{result}`
- `relay_errors_total{code}`
- `relay_control_latency_ms`
- `relay_bytes_forwarded_total`
- `cluster_nodes{state}`
- `cluster_samples_dropped_total`
- `cluster_resume_total`
- `cluster_job_duration_seconds`

**告警**：relay 不可用、认证失败突增、隧道失败率 >5%、在线 agent 掉线 >50%、邀请拒绝率异常、审计写入失败。

### 8.5 数据保留与备份

- relay 审计 180 天；在线状态 10 秒 TTL。
- 主控报告按现有策略；备份含 SQLite 与配置。
- 密钥/token 只存哈希；主控密钥存密钥库。

### 8.6 兼容性

- 旧局域网集群不受影响；relay 需新版本客户端。
- 字段全部 `serde(default)`；旧节点按不支持处理。
- relay 控制协议 v1；不兼容明确拒绝并提示升级。

### 8.7 成本模型

- relay：1C1G 云主机 + 10Mbps + 固定域名（必需，用于证书 SAN 与 DNS 切换）。
- 无额外数据库、无对象存储；报告在主控。
- 带宽只走控制面，成本可预测。

---

## 9. 失败模式与恢复

| 故障 | 检测 | 影响 | 自动恢复 | 人工处理 | 数据影响 |
| --- | --- | --- | --- | --- | --- |
| master 崩溃 | 进程退出 | 调度与聚合中断 | 重启读 journal | 检查任务是否续跑 | 已落库采样保留；可能缺段 |
| relay 崩溃 | 心跳/连接断开 | 隧道全断 | agent/master 重连 | 用 DNS 切备用 | 15s 内可补发；超时缺段 |
| agent 崩溃 | 心跳超时 | 该节点停止施压 | 重连恢复 | 重发邀请或剔除 | 缓冲内可补发 |
| 网络分区 | 心跳丢失 | 节点 reconnecting | 宽限内重连 | 超时剔除 | 超过 120s 补发丢失 |
| 控制通道断开 | 心跳 | 设备池不可刷新 | 指数退避重连 | 无 | 已建隧道不受影响 |
| 隧道断开 | 读写错误 | 节点中断 | 30s 内重入或新 tunnel | 重发邀请 | 缓冲补发 |
| 时钟偏移 | 探测不确定度 | 采样丢弃 | 无 | 调大阈值/换 relay | 丢弃计数 |
| 磁盘满 | 写入失败 | 审计/报告失败 | 告警 | 清理/扩容 | 报告可能不完整 |
| 证书过期 | 握手失败 | 全量不可连 | 无（自签需提前轮换） | 发布新指纹后切换 | 无 |
| token 过期 | 认证失败 | 单设备离线 | 重新登记 | 重新签发票据 | 无 |
| SQLite 锁 | 写入延迟 | 审计/状态滞后 | 批量提交/重试 | 检查长事务 | 无 |
| relay CPU 过载 | 指标 | 握手/转发延迟 | 限流 | 扩容/迁移 | 采样延迟 |
| DNS 故障 | 解析失败 | 无法连接 | 本地缓存 | 修 DNS | 无 |
| 目标不可达 | 预检失败 | 任务无法启动 | 无 | 修网络/换节点 | 无 |
| WAF 拦截 | 大量 4xx/5xx | 压测结果失真 | 无 | 加白/调整 | 报告体现 |

---

## 10. 风险与决策

### 10.1 风险登记册

| ID | 风险 | 概率 | 影响 | 触发信号 | 缓解 |
| --- | --- | --- | --- | --- | --- |
| R1 | 组织密钥泄露 | 中 | 高 | 异常邀请、异地登录 | 票据、轮换、吊销、白名单、限额、审计 |
| R2 | 被当 DDoS 跳板 | 中 | 高 | 同目标大量邀请、投诉 | 目标白名单/归属验证、配额、熔断、条款 |
| R3 | 主控单点 | 高 | 高 | 任务期间退出/休眠 | 保持运行、journal、已收数据落库 |
| R4 | relay 单点 | 中 | 中 | relay 宕机 | 宽限补发、DNS 冷备、drain |
| R5 | 调度看板滞后 | 中 | 中 | UI 状态与心跳不一致 | 事件+轮询、版本号、健康卡 |
| R6 | relay 可见采样 | 中 | 中 | 合规要求 | 可选会话 E2E、最小化日志 |
| R7 | 协议双实现漂移 | 中 | 中 | Python/Rust 字段不一致 | 协议冻结、共享测试向量、联调 |
| R8 | Python 性能上限 | 低 | 低 | CPU/延迟上升 | 限流、按协议换 Rust |
| R9 | 域名备案/合规 | 中 | 中 | 云厂商提示 | 部署前确认；自签证书不豁免域名备案；可选境外节点或非 Web 端口 |
| R10 | 节点上限 | 中 | 中 | 用户需要更多节点 | 已从 16 提升到 64（协议 v4）；更大规模需评估主控与合并扩容 |

### 10.2 已定决策

| 决策 | 结论 |
| --- | --- |
| 公网安全 | TLS 强制 |
| 使用范围 | 组织/邀请制 |
| 同意 | 逐台弹窗，可中止 |
| relay | 自带可切换，同任务同 relay |
| relay 实现 | Python 标准库 |
| 控制面 | TLS + NDJSON |
| 隧道 | 原始 TLS 拼接 |
| 调度入口 | 主控；面板只读 |
| 可见性 | 设备池 + 任务节点 + 时间线 + 诊断 |
| 登记 | 一次性票据，组织密钥不下发 |
| 角色 | owner / dispatcher / viewer |
| 主控施压 | 可配置 |
| 报告落点 | 主控 |
| WAN 重连宽限 | 15 秒（可配） |
| 目标白名单 | 默认拒绝未登记目标 |
| relay 域名 | 固定域名 + DNS 切换 |
| relay 证书 | 自签 + 指纹固定（MVP：证书 DER SHA-256） |
| Linux 无头主控 | 后置，本期不做 |

### 10.3 决策确认记录

| 决策 | 结论 | 状态 |
| --- | --- | --- |
| WAN 重连宽限 | 15 秒（`cluster_wan_reconnect_grace_sec`） | 已确认 |
| WAN 目标白名单 | 默认拒绝未登记目标，需显式添加 | 已确认 |
| relay 域名 | 固定域名 + DNS 切换；新服务器复制同一证书私钥 | 已确认 |
| relay 证书 | 自签 + `SHA-256(SPKI)` 指纹固定，不使用 ACME | 已确认 |
| Linux 无头主控 | 本期不做，桌面主控（Windows/macOS） | 已确认 |

---

# 第二部分 实施篇

## 11. 代码结构与模块设计

### 11.1 仓库结构

```text
relay/                          # 新增，Python 标准库
  __main__.py
  config.py protocol.py auth.py store.py registry.py
  tunnel.py admin.py audit.py metrics.py admin.html
  tests/
tools/
  relay_probe.py                # 测试客户端
src-tauri/src/services/cluster/
  relay/
    mod.rs control.rs pool.rs tunnel.rs audit.rs
  server/mod.rs                 # Transport、create_relay、状态
  client.rs                     # relay 连接、resume、缓冲
  protocol.rs                   # caps、resume、seq
src-tauri/src/commands/cluster.rs
src/views/Cluster.vue
src/components/cluster/DispatchBoard.vue
src/components/cluster/NodeTimeline.vue
src/components/cluster/InviteModalHost.vue
src/types/cluster.ts
src/api/index.ts
```

### 11.2 Rust 模块设计

**关键类型**

```rust
enum Transport { Lan, Relay }

struct RelayConfig { url: String, org_id: String, role: String, tls: TlsConfig }

struct PoolDevice {
    device_id: String, name: String, labels: Vec<String>,
    os: String, arch: String, cores: u32, mem_gb: f64, budget: u32,
    host: Option<HostSummary>, state: String, allow_invite: bool,
    current_job_id: Option<String>, last_seen_ms: i64, rtt_ms: Option<u32>,
}

struct NodeDispatch {
    state: DispatchState,
    invited_at: Option<i64>, accepted_at: Option<i64>, tunnel_at: Option<i64>,
    ready_at: Option<i64>, resume_count: u32, dropped_samples: u64,
    last_error: Option<ClusterError>,
}
```

**模块职责**

| 模块 | 职责 |
| --- | --- |
| `relay::control` | TLS 连接、NDJSON 编解码、请求缓存、事件分发、重连 |
| `relay::pool` | 设备池快照、差量、筛选 |
| `relay::tunnel` | 8443 握手、拼接流、ticket |
| `relay::audit` | 调度事件落库、时间线查询 |
| `server::mod` | `create_relay`、`Transport`、`reconnecting`、`masterParticipates` |
| `client` | `connect_relay`、resume、采样缓冲 |

**并发与背压**

- tokio task：控制读、控制写、隧道读、隧道写、采样合并。
- 有界通道：采样 4096；控制事件 1024；超限计数并丢弃。
- 取消：`CancellationToken` 统一关闭。

**错误类型**

```rust
enum ClusterErrorKind {
    Auth, Version, Limit, TargetDenied, Tunnel, Timeout, Network, Internal,
}
```

映射到前端文案与重试建议。

### 11.3 Python 模块设计

| 类 | 职责 |
| --- | --- |
| `RelayServer` | 启动/停止、监听、任务编排 |
| `ControlServer` | TLS 接入、hello、消息分发 |
| `OrgRegistry` | 组织、角色、token 校验 |
| `DeviceRegistry` | 在线连接、设备池、心跳 TTL |
| `InviteManager` | 邀请状态机、取消、超时 |
| `TunnelManager` | 配对、ticket、拼接、背压 |
| `AdminServer` | 静态页、只读 API、熔断 |
| `Store` | SQLite 访问、批量写 |
| `AuditLog` | 审计写入、哈希链 |
| `Metrics` | 计数器、healthz |

**连接处理**

- 每连接一个读任务 + 有界写队列；写超时断开。
- 读：首行 hello（10 秒），之后按行解析；单行 1MB。
- 心跳：更新 `last_seen`，10 秒 TTL。
- 关闭：注销连接、取消邀请、关闭隧道。

### 11.4 协议防漂移

- `protocol/vectors/*.json`：每个消息的请求/响应样例。
- Python unittest 与 Rust 单测共同读取，校验字段与错误码。
- CI 中任一失败即阻断合并。

## 12. 数据模型与迁移

### 12.1 relay DDL

见附录 D。

### 12.2 主控迁移

| 表 | 用途 |
| --- | --- |
| `cluster_job_journal` | 任务/节点状态、采样游标、更新时间 |
| `cluster_audit` | 调度审计 |
| `cluster_trusted_relays` | relay 地址、证书指纹 |
| `cluster_relay_config` | 非密钥配置（可选） |

迁移规则：版本 +1；旧库自动升级；新字段有默认值；失败回滚。

### 12.3 数据保留

- relay 审计 180 天；邀请 7 天；任务 30 天（可配）。
- 主控报告按现有策略；journal 随任务清理。

## 13. 接口与命令清单

### 13.1 Tauri 命令（已实现）

| 命令 | 说明 |
| --- | --- |
| `cluster_relay_connect` / `cluster_relay_auto_connect` | 用组织密钥（或已保存配置）连接 relay |
| `cluster_relay_disconnect` | 断开并清理控制连接 |
| `cluster_relay_ticket_create` / `cluster_relay_ticket_list` / `cluster_relay_ticket_revoke` | 登记票据管理 |
| `cluster_relay_pool_list` | 设备池 + 在线状态 + 资源快照 |
| `cluster_relay_job_create` / `cluster_relay_job_invite` / `cluster_relay_job_cancel_invites` / `cluster_relay_job_close` | 公网任务创建、批量邀请（含逐台重发）、撤销待处理、关闭任务 |
| `cluster_relay_agent_connect` / `cluster_relay_agent_auto_connect` / `cluster_relay_agent_disconnect` | 施压机接入（加入串/设备令牌） |
| `cluster_relay_agent_invite_respond` | 施压机同意 / 拒绝邀请 |
| `cluster_master_create` / `cluster_master_prepare` / `cluster_invite_send` | 主控会话与局域网邀请（复用） |

从机时间线与诊断不需要单独命令：`ClusterMasterSnapshot.nodes[].events` 已带最多 24 条节点事件，`relay_id` / `clock_quality` / `incomplete` 等字段直接用于诊断复制与报表元数据；「重发」由 `cluster_relay_job_invite` 对单设备再次下发完成，「剔除」不单独提供（失联/离开节点自动退出统计与报告）。

### 13.2 TS API

`src/api/index.ts` 增加对应 `invoke` 封装；`src/types/cluster.ts` 增加 `PoolDevice`、`NodeDispatch`、`InviteResult`、`NodeEvent`、`ClusterSampleFrame`。

### 13.3 relay 管理接口

`GET /api/overview`、`/api/orgs`、`/api/devices`、`/api/jobs`、`/api/audit`、`/api/metrics`、`/api/history`、`/api/invites`、`/api/tunnel-stats`、`/api/tickets`、`/metrics`、`/healthz`；`POST /api/jobs/{id}/kill`、`/api/orgs/{id}/revoke`、`/api/devices/{id}/offline`、`/api/tickets/{id}/revoke`。

## 14. UI/UX 设计

### 14.1 主控集群页

```text
[局域网发现] [公网设备池] [本次任务节点] [报告]
──────────────────────────────────────────────
顶部：relay 状态卡 | 组织 | 在线/邀请/就绪/异常 汇总
中间：表格（筛选、分页、批量选择）
右侧/抽屉：设备详情、时间线、诊断
底部：批量操作栏（邀请选中、撤销待处理、关闭公网任务）
```

### 14.2 状态与颜色

- 绿：idle / ready / running / done
- 蓝：invited / accepted / tunnel / preparing
- 黄：consent_pending / reconnecting
- 红：rejected / lost / error
- 灰：offline

### 14.3 空态与错误态

| 场景 | 展示 | 操作 |
| --- | --- | --- |
| relay 未配置 | 引导配置 | 打开设置 |
| 连接失败 | 错误码 + 排查 | 重试、复制诊断 |
| 组织未注册 | 输入组织密钥 | 注册 |
| 无票据 | 生成票据 | 批量生成 |
| 无设备 | 检查清单 | 刷新 |
| 目标被拒 | 白名单入口 | 添加目标（owner） |

### 14.4 从机同意弹窗

标题：`组织「X」邀请本机参与压测`
字段：主控、任务、目标、并发、预计时长、敏感池
按钮：`本任务允许` / `拒绝` / `运行中中止`

### 14.5 relay 面板

左侧导航：概览 / 组织 / 设备 / 任务 / 审计。只读标识明显；破坏性操作需输入组织名确认。

## 15. 实施计划

### 15.1 阶段与依赖

```text
P0 协议冻结
  └─ P1 TLS 基础
       ├─ P2 relay 骨架
       │    └─ P3 邀请/同意/隧道
       │         ├─ P4 稳定性与治理
       │         └─ P4b 调度看板完善
       └─ P5 运维加固与发布
```

### 15.2 任务清单

**P0 协议冻结**

- 控制消息、隧道握手、resume、错误码、限额、测试向量。
- 产出：`protocol/vectors/*.json`、协议文档。

**P1 TLS 基础**

- Rust：rustls 客户端/服务端抽象、系统根证书、自签指纹固定。
- 控制面 NDJSON 编解码、错误映射、请求缓存。
- 验收：本地 TLS 回环互通；证书不匹配拒绝。

**P2 relay 骨架**

- Python：组织注册、票据、设备登记、心跳、在线池、`agents.list`、SQLite、审计、只读面板。
- 主控：relay 配置、连接状态、设备池只读列表。
- 验收：测试客户端完成票据→上线→列表；面板可见；主控能看到设备池。

**P3 邀请、同意、隧道**

- Python：`job.create`、`job.invite`、`job.cancel_invites`、`invite.respond`、`job.tunnel.ticket`、8443 拼接。
- Rust：批量邀请、同意弹窗、隧道接入、任务节点视图、时间线。
- 验收：两台不同 NAT 网络完成 2 节点压测；看板逐台可见。

**P4 稳定性与治理**

- 重连宽限、缓冲补发、`reconnecting`、job journal、主控仅调度模式。
- 限额、审计、熔断、面板任务页。
- 验收：relay 重启/断网 10 秒继续；采样丢失 <0.1%。

**P5 运维加固与发布**

- systemd/Docker、自签证书与指纹轮换、DNS 切换演练、密钥轮换、备份恢复、告警、灰度。
- 全量回归、安全测试、性能基线、发布说明。

### 15.3 文件级任务

| 阶段 | 文件 | 任务 |
| --- | --- | --- |
| P1 | `src-tauri/Cargo.toml` | 增加 TLS 依赖 |
| P1 | `services/cluster/relay/control.rs` | NDJSON 客户端 |
| P1 | `services/cluster/protocol.rs` | caps/resume/seq |
| P2 | `relay/*.py` | 组织/票据/设备/池/面板 |
| P2 | `commands/cluster.rs` | relay 连接、票据、池 |
| P2 | `src/views/Cluster.vue` | 设备池只读 |
| P3 | `services/cluster/relay/tunnel.rs` | 8443 接入 |
| P3 | `server/mod.rs` | create_relay、状态 |
| P3 | `client.rs` | connect_relay、缓冲 |
| P3 | `src/views/Cluster.vue`、`components/cluster/RelayPool.vue`、`RelayAgent.vue`、`InviteModalHost.vue` | 设备池、节点视图、时间线抽屉、施压机接入与邀请弹窗 |
| P4 | `state.rs` | journal/audit 迁移 |
| P4 | `server/mod.rs` | masterParticipates、reconnecting |
| P5 | `relay/`、`deploy/`、`.github/` | 打包、Docker、systemd、安全扫描、部署文档与运维 skill |

### 15.4 特性开关与灰度

- `cluster_relay_enabled`：主控是否启用。
- `cluster.agent.enabled`：客户端是否允许被邀请。
- `disable_wan_cluster`：企业策略禁止。
- 灰度：内部组织 → 单组织 → 全量；每阶段观察错误率、采样丢失、CPU。

### 15.5 发布与回滚

- 发布：relay 独立升级，主控/客户端按版本发布。
- 回滚：关闭开关回局域网；relay 回退旧版本；数据库迁移保留向后兼容。

### 15.6 Definition of Done

- 代码通过 fmt/clippy/test/audit；Python unittest 通过。
- 协议测试向量双向通过。
- 验收用例全部通过。
- 文档、配置模板、运维手册更新。
- 灰度观察无 P0/P1 缺陷。

## 16. 测试与验收

### 16.1 测试矩阵

| 层级 | 内容 |
| --- | --- |
| 单元 | 组织派生、PBKDF2、token/ticket、限流、状态机、NDJSON、隧道配对、去重 |
| 集成 | relay + 测试 agent（50/100 台）、邀请突发、隧道吞吐、断线重连 |
| 端到端 | 桌面主控 + agent 经 relay 完成 2/10/16 节点任务 |
| 安全 | 认证绕过、重放、超大行、慢速攻击、TLS 降级、越权、白名单绕过 |
| 混沌 | relay 重启、网络分区 5/10/20s、时钟偏移、证书过期、磁盘满 |
| 性能 | 16 节点 30 分钟；100 在线；160 隧道；CPU/内存/带宽 |
| 回归 | 单机压测、局域网集群、报告口径、导出格式 |

### 16.2 测试环境

- 本地：relay 自签证书 + 127.0.0.1。
- 集成：1 台云 relay + 2 台不同 NAT 的 agent。
- 性能：1C1G relay + 100 个模拟 agent（Python）。

### 16.3 验收清单

| 项 | 状态 | 证据 / 说明 |
| --- | --- | --- |
| 组织内任意位置 agent 可被邀请，逐台确认 | 代码完成 | `job_invite` 逐设备下发 + 同意弹窗；多机实网演练待做 |
| 公网控制面全 TLS | 完成 | 控制面固定 TLS，证书不匹配拒绝；本机模拟用自签证书 |
| 自签指纹固定；DNS 切换后指纹不变 | 代码完成 | 指纹固定 + 切换只换 A 记录；DNS 演练待做 |
| 未授权 token/ticket 无法注册、邀请、建隧道 | 完成 | `relay/tests` 覆盖伪造票据、越权取票、设备不匹配 |
| 目标白名单生效 | 完成 | `cluster/target.rs` 6 例单测 + 创建任务前校验，默认拒绝 |
| 16 节点报告口径正确 | 代码完成 | 合并口径单测通过；16 台实机待验收 |
| 看板显示每台从机全链路状态与时间线 | 完成 | `ClusterSnapshot.nodes[].events` + 时间线抽屉 + 重连倒计时 |
| `masterParticipates=false` 时主控无流量 | 完成 | 单测覆盖合并过滤与仅调度就绪判定 |
| 登记票据一次性，组织密钥不出现在客户端与日志 | 完成 | 票据单次使用 + `relay-ctl info` 默认掩码 + 日志脱敏测试 |
| relay 重启/断网 10 秒内恢复，丢失 <0.1% | 代码完成 | 宽限 15s + 自动续签票据 + 本地缓冲补发 + elapsed 去重，单测覆盖；真实断网演练待做 |
| 限额、审计、熔断生效 | 完成 | 限额（连接/隧道/邀请/每日任务/认证失败）、审计落库与组织熔断均有单测 |
| 1C1G 达到容量目标 | 待验收 | 需按 §16.2 压测环境实测 100 在线 / 160 隧道 |
| 旧版局域网行为不变 | 完成 | 局域网仍走原会话路径，Rust 全量 573 例通过 |

> 标记「代码完成 / 待验收」的项依赖真实多机与容量环境，按 §16.2 在发布前补齐；本地与 CI 可覆盖的项已附证据。

### 16.4 CI/CD

- Python：`python3 -m compileall relay`、`python3 -m unittest discover relay/tests`。
- Rust：`cargo fmt --check`、`cargo clippy -- -D warnings`、`cargo test`、`cargo audit`。
- 协议向量：Python/Rust 双向校验。
- 打包：relay tar.gz + Docker；校验和；SBOM。

## 17. 运维手册

### 17.1 部署

**一键安装（推荐）**

```bash
# 全新服务器（零参数自动探测公网 IP，输出完整交付块）
curl -fsSL https://raw.githubusercontent.com/Wayward-GOU/AstroMan/main/deploy/bootstrap-relay.sh \
  | sudo bash -s -- --open-firewall
# 仓库已在服务器
sudo bash deploy/install-relay.sh --domain relay.example.com
# 日常运维
sudo bash deploy/relay-ctl.sh status|logs|backup|restore <包> --yes|upgrade
sudo bash deploy/relay-ctl.sh handoff      # 面板、组织密钥、指纹、加入串
```

脚本准备目录（默认 `/app/astroman`，不新建系统用户）、生成 `relay.json` 与自签证书、安装 systemd 并启动，最后打印指纹与加入串；可选 `--open-firewall`、`--force`、`--no-start`。本机演练用 `bash deploy/local-sim.sh up`（OrbStack）。

**手工部署**

1. 安装 Python 3.9+。
2. 放置 `relay/`、`relay.json`、证书与私钥。
3. `python3 -m relay --check` 自检；`--print-fingerprint` 记录指纹。
4. systemd 启动；开放 443/8443；9443 仅管理网。
5. 面板确认 relayId 与在线数，并把指纹分发给主控与 agent。

### 17.2 升级与回滚

- drain：停止新连接、通知客户端、等待任务结束。
- 升级：替换代码/二进制 → 重启 → 观察重连与错误率。
- 回滚：恢复上一版本；无报告数据迁移。

### 17.3 证书与密钥轮换

- 自签证书：先生成新证书并发布 `SHA-256(SPKI)` 指纹，客户端信任后再切换；切换服务器优先复制原证书私钥，保持指纹不变。
- 不使用 ACME；证书到期前 30 天告警，轮换按上述流程执行。
- `org_auth` 轮换保留 `org_id`，device_token 可继续用。
- 更换组织密钥生成新 `org_id`，需重新登记。
- 设备 token 吊销后重新登记。

### 17.4 吊销与熔断

- 设备：`device.revoke` 立即断开。
- 组织：`org.kill` 断开全部并禁止新连接。
- 目标：黑名单，邀请与任务创建拒绝。

### 17.5 备份与恢复

- relay：备份 SQLite 与配置；默认数据在 `/app/astroman/data`，备份写 `/app/astroman/backup`；`relay-ctl backup` 在线热备并校验，`relay-ctl restore <包> --yes` 冷恢复，恢复后在线连接重建。
- 主控：备份 SQLite 与密钥库；报告可导出。

### 17.6 监控与告警

- 指标见 §8.4；告警阈值见同节。
- 每日检查：在线数、错误率、审计写入、磁盘。

### 17.7 故障排查

| 现象 | 排查 |
| --- | --- |
| 设备池为空 | relay 地址、组织、票据、TLS、agent 开关 |
| 邀请被拒 | 同意策略、busy、邀请频率 |
| 卡在 tunnel | ticket 过期/复用、双端未到齐、relay 时间 |
| 报告缺段 | 宽限/补发超限、时钟阈值 |
| 主控重启丢任务 | journal 是否写入、系统休眠 |
| 面板打不开 | 9443、admin_token、IP 白名单 |

### 17.8 应急响应

1. 熔断组织或设备。
2. 中止任务并保留报告现场。
3. 导出审计、日志、诊断包。
4. 复盘邀请链、目标、时间线。

---

# 第三部分 附录

## 附录 A 控制协议消息目录

| 消息 | 方向 | 关键字段 |
| --- | --- | --- |
| `hello` | 双向 | v, role, token, orgId, deviceId, ts |
| `welcome` | relay→客户端 | v, relayId, serverTime, limits |
| `org.register` | master→relay | orgId, orgAuth, masterName |
| `org.registered` | relay→master | masterToken, role, expiresAt |
| `org.ticket.create` | master→relay | count, ttlSec, maxUses |
| `org.ticket.created` | relay→master | tickets[] |
| `org.ticket.list` | master→relay | 无 |
| `org.ticket.list.result` | relay→master | tickets[]（不含明文） |
| `org.ticket.revoke` | master→relay | ticketId |
| `org.ticket.revoked` | relay→master | orgId, ticketId |
| `org.rotate` | master→relay | orgId, newOrgAuth |
| `org.rotated` | relay→master | orgId, reRegister |
| `device.revoke` | master→relay | deviceId |
| `device.revoked` | relay→master | orgId, deviceId |
| `org.kill` | master/面板→relay | orgId |
| `org.killed` | relay→master | orgId |
| `agent.enroll` | agent→relay | orgId, ticket, device |
| `agent.enrolled` | relay→agent | deviceToken, expiresAt |
| `agent.heartbeat` | agent→relay | state, allowInvite, capacity, host |
| `agent.heartbeat.ack` | relay→agent | ts |
| `agents.list` | master→relay | filter |
| `agents.list.result` | relay→master | devices[] |
| `job.create` | master→relay | summary |
| `job.created` | relay→master | jobToken, expiresAt |
| `job.invite` | master→relay | jobId, deviceIds[] |
| `invite.result` | relay→master | results[] |
| `agent.events` | relay→agent | invite / inviteCancelled / relayDraining |
| `invite.respond` | agent→relay | inviteId, accept |
| `invite.responded` | relay→agent | tunnelId |
| `job.tunnel.ticket` | relay→master/agent | tunnelId, role, ticket, expiresAt |
| `master.events` | relay→master | inviteResult, tunnelOpened, tunnelClosed, tunnelResumed |
| `job.cancel_invites` | master→relay | jobId |
| `job.invites.cancelled` | relay→master | jobId, cancelled |
| `job.resume` | master→relay | jobId, deviceId（兼容 nodeId） |
| `job.close` | master→relay | jobId |
| `job.closed` | relay→master | jobId |
| `org.rotate` | master→relay | orgId, newOrgAuth |
| `device.revoke` | master→relay | deviceId |
| `org.kill` | master/面板→relay | orgId |
| `relay.draining` | relay→客户端 | drainAt, reason |
| `error` | relay→客户端 | code, message, retryable |

## 附录 B 错误码

| 码 | 含义 | 可重试 | 用户动作 |
| --- | --- | --- | --- |
| `E_AUTH` | 认证失败 | 否 | 检查 token/票据 |
| `E_ORG_DISABLED` | 组织被吊销 | 否 | 联系 owner |
| `E_LIMIT` | 超限 | 否 | 调整配额/等待 |
| `E_NOT_FOUND` | 资源不存在 | 否 | 刷新状态 |
| `E_BUSY` | 设备忙碌 | 是 | 稍后重试 |
| `E_VERSION` | 版本不兼容 | 否 | 升级 |
| `E_TARGET_DENIED` | 目标未授权 | 否 | 添加白名单 |
| `E_INVITE_EXPIRED` | 邀请过期 | 是 | 重发邀请 |
| `E_TUNNEL_TICKET` | 隧道票据无效 | 是 | 重新配对 |
| `E_TIMEOUT` | 超时 | 是 | 重试 |
| `E_INTERNAL` | 内部错误 | 是 | 查看日志 |
| `E_PROTOCOL` | 协议帧错误 | 否 | 检查版本与握手格式 |

## 附录 C relay 配置参考

见 §4.2 与 `relay/config.py` 注释。

## 附录 D 数据库 DDL

```sql
CREATE TABLE IF NOT EXISTS orgs (
  org_id TEXT PRIMARY KEY,
  auth_hash BLOB NOT NULL,
  salt BLOB NOT NULL,
  master_name TEXT,
  status TEXT NOT NULL DEFAULT 'active',
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS devices (
  org_id TEXT NOT NULL,
  device_id TEXT NOT NULL,
  token_hash BLOB NOT NULL,
  name TEXT, labels TEXT,
  os TEXT, arch TEXT,
  cores INTEGER, mem_gb REAL, budget INTEGER,
  status TEXT NOT NULL DEFAULT 'active',
  created_at INTEGER NOT NULL,
  last_seen INTEGER,
  PRIMARY KEY (org_id, device_id)
);

CREATE TABLE IF NOT EXISTS enroll_tickets (
  ticket_id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL,
  ticket_hash BLOB NOT NULL,
  max_uses INTEGER NOT NULL DEFAULT 1,
  used INTEGER NOT NULL DEFAULT 0,
  expires_at INTEGER NOT NULL,
  revoked INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS jobs (
  job_id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL,
  job_token_hash BLOB NOT NULL,
  summary_json TEXT,
  status TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  closed_at INTEGER
);

CREATE TABLE IF NOT EXISTS invites (
  invite_id TEXT PRIMARY KEY,
  job_id TEXT NOT NULL,
  org_id TEXT NOT NULL,
  device_id TEXT NOT NULL,
  status TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL,
  responded_at INTEGER
);

CREATE TABLE IF NOT EXISTS audit (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  at INTEGER NOT NULL,
  org_id TEXT,
  device_id TEXT,
  job_id TEXT,
  kind TEXT NOT NULL,
  detail_json TEXT,
  prev_hash TEXT,
  hash TEXT
);
```

## 附录 E 默认限额

见 §4.7。

## 附录 F 状态机

**设备**：`offline ⇄ idle ⇄ invited ⇄ consent_pending → busy → idle`

**节点**：`invited → accepted → tunnel → preparing → preflight → ready → running → done`；异常分支 `rejected / lost / reconnecting`。

**隧道**：`pending → paired → splicing → closed`；断开后 `reserved(30s) → closed`。

## 附录 G 现有代码映射

| 现有能力 | 复用 | 改动 |
| --- | --- | --- |
| 会话状态机 | 直接复用 | 增加 reconnecting |
| 并发分配 | 直接复用 | masterParticipates |
| EnvBundle | 直接复用 | 无 |
| 池切片 | 直接复用 | 无 |
| 采样/Done | 直接复用 | 去重、补发、背压 |
| 合并/报告 | 直接复用 | 传输/重连元数据 |
| 局域网发现/邀请 | 保留 | 不改 |
| 主控 Tauri 绑定 | 本期保留 | 后续无头化 |
| CLI | 本期不接集群 | 后续 cluster 命令 |

## 附录 H 术语

| 术语 | 含义 |
| --- | --- |
| org | 由组织密钥标识的一组 master/agent |
| org_key / org_auth | 组织密钥 / 派生认证值 |
| enrollment ticket | 一次性登记票据 |
| tunnel_ticket | 一次性隧道票据 |
| relay | 公网会合服务 |
| splice | relay 对两条 TLS 流的字节拼接 |
| EnvBundle | 环境变量/池切片加密包 |
| pool slice | 池分片 |
| dispatch board | 主控调度看板 |
