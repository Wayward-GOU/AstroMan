# 分布式压测跨网调度与 Linux 调度端技术方案

> 注：完整的企业级合并方案已整理到 [distributed-relay-enterprise-plan.md](./distributed-relay-enterprise-plan.md)；本文保留为分阶段讨论稿与决策记录。

> 状态：讨论稿 / 决策记录（后续方案已实施，见下方现状说明）
> 范围：`src-tauri/src/services/cluster/*`、`src-tauri/src/commands/cluster.rs`、`src-tauri/src/cli.rs`、`.github/workflows/release.yml`
> 安全底线：**跨网链路必须 wss 加密**（已确认）

> 现状（2026-12）：跨网调度已通过自建 relay 落地（TLS 控制面 + 隧道，见 [distributed-relay-enterprise-plan.md](./distributed-relay-enterprise-plan.md)），未采用本文的 wss 直连方案；通用压测包 `astroman-agent` 已支持局域网直连 / 配对码 / relay；主从协议当前为 v4、单任务上限 64（见 [load-testing.md](../guides/load-testing.md)）。Linux 无头主控（`astroman-cli cluster serve`）与自动化 CLI 调度仍未实现，主控仍为桌面端。本文其余内容按原样保留作决策记录。

---

## 0. 结论摘要

1. **跨网调度的协议模型成立**：主控只负责配对、下发、采样合并与报告，施压流量由从节点直连被测目标，控制面只有心跳和每秒一帧采样，带宽不是瓶颈。
2. **当前不可行的原因不是架构，而是三道显式拦截 + 明文传输 + 主控无头化缺失**：
   - 从端地址解析拒绝公网 IP 和 `wss://`；
   - 主控 accept 拒绝非私网来源；
   - 局域网发现只收私网报文；
   - 传输是明文 `ws://`；
   - 主控强绑 Tauri `AppHandle`，没有 Linux 无头形态。
3. **推荐演进顺序**：wss（P1.1）→ 公网接入闸门（P1.2）→ 批量 IP 邀请（P1.5）→ Linux 无头主控（P2.1）→ CLI 化（P2.2）→ 中继 + 常驻 Agent（P2.3）。
4. **混合网络采用双通道**：有公网/端口映射的机器走"主控批量拨号邀请"，NAT 后的机器走"worker 主动回连 + 加入票据"；两条通道共用同一套逐台确认弹窗、令牌校验与报告汇总口径。
5. **公网借算力采用组织/邀请制**：客户端持组织密钥出站连 relay 注册为可邀请设备，主控在在线设备池里批量邀请，逐台弹窗同意；relay 只转发控制面，压测流量仍直连目标（§8/§9）。
6. **今天不写代码就能验证**：用 WireGuard/OpenVPN 组 `10.x` 虚拟内网，现有私网校验全部通过（附录 A）。注意 Tailscale 的 `100.64/10` 不被 `is_private()` 认可，会失败。

---

## 1. 目标与边界

### 1.1 目标

- 主控可部署在 Linux 服务器（无桌面、无人值守），7×24 等待任务。
- 已安装并运行 AstroMan 的机器，在用户**明确同意**后可被主控调度参与压测。
- 跨公网可用，链路加密，证书可校验。
- 报告合并、池切片、变量下发等现有能力在跨网场景下保持同一口径。

### 1.2 非目标

- 不做云端 SaaS，不上传报告与密钥。
- 被测流量不经过中继，中继只转发控制面。
- 不做长期静默授权（同意机制见 §9，建议每任务确认）。
- 不在本期解决跨网段自动发现（UDP 广播天然不跨路由）。

---

## 2. 现状盘点与改造点

| 能力 | 现状 | 代码位置 | 跨网差距 |
| --- | --- | --- | --- |
| 传输 | WebSocket + JSON 明文 `ws://` | `protocol.rs:1-5` | 需 wss + 证书校验 |
| 从端地址解析 | 拒绝公网 IP、拒绝 `wss://`、不允许路径 | `client.rs:87-125` | 需支持 `wss://`、域名、路径（中继） |
| 主控 accept | 非私网来源直接断开 | `server/mod.rs:3561-3582` | 需改为策略闸门 |
| 局域网发现 | UDP 17802，仅私网 | `discovery.rs:49-55,303-312` | 跨网不可用，WAN 用显式地址/中继 |
| 在场发现/邀请 | UDP/TCP 17803，仅私网，绑 `AppHandle` | `presence.rs:1-11,237` | WAN Agent 需重做或旁路 |
| 邀请发起 | 单台、仅私网、要求对方已在发现列表 | `presence.rs:1063-1186` | 需批量、WAN、TLS 邀请通道 |
| 会话宿主解耦 | `ClusterApp` trait 已抽象事件与状态 | `host.rs:14-23` | `try_state()` 返回 `tauri::State`，无头不可用 |
| 无头初始化 | `AppState::headless_at` 已存在并被 CLI 使用 | `state.rs:668-680`、`cli.rs:308` | 可复用 |
| 主控建任务 | `ClusterMaster::create_with(pool, Arc<dyn ClusterApp>, payload)` | `server/mod.rs:583-593` | 入口已就绪，缺无头 Host |
| CLI | 无任何 cluster 子命令 | `cli.rs:207-220` | 需新增 |
| 发布矩阵 | 仅 Windows / macOS | `release.yml:24-40` | 需 Linux 产物 |
| 策略 | `ensure_lan` 拦截 `0.0.0.0` | `policy.rs:140-148`、`commands/cluster.rs:39` | 需区分 LAN / WAN 策略 |
| 断线处理 | 断链即标记失联并终止任务 | `server/mod.rs` 失联清理逻辑 | 跨网抖动会误杀，需 WAN 宽限策略（§5.5） |
| 时钟对齐 | 半 RTT > 200ms 丢弃采样 | `protocol.rs:101` | 国内可接受，跨国需放宽或单独口径 |
| 节点上限 | 单任务 16 节点 | `protocol.rs:110` | 跨网可保持，扩容另评估 |

---

## 3. 安全模型

### 3.1 威胁模型

- 公网扫描与暴力配对：端口暴露后被持续探测。
- 中间人：明文 ws 下配对码、会话协商公钥可被截获替换。
- 未授权接入：攻击者伪装从节点或伪造主控。
- 能力滥用：软件被当作分布式压测/攻击跳板。

### 3.2 wss 落地（底线）

- 使用 **rustls**，复用 `hyper-rustls 0.27` 已带入的 `rustls 0.23`，避免第二套 TLS 栈（`Cargo.toml:77-80` 已明确要求复用）。
- 主控证书两种模式：
  - **自签 + 指纹固定（默认，适配纯 IP 部署）**：首次生成，私钥存数据目录 `cluster_tls/master.key`（0600），公钥指纹 = `SHA-256(SPKI)`；主控 UI 与 CLI 展示指纹，从端首次连接确认后落库固化。
  - **域名 + ACME（可选，适合有域名的服务器）**：从端走系统根证书校验，无需指纹。
- TLS 握手在 WebSocket 之前完成：
  - 服务端：`TcpStream` → `tokio-rustls::TlsAcceptor::accept` → `tokio_tungstenite::accept_async_with_config`。
  - 客户端：`TcpStream` → `TlsConnector::connect`（自定义 `ServerCertVerifier` 做指纹比对）→ `client_async`/`connect_async_tls_with_config`。
  - feature 名称与 `Connector` 变体以 `tokio-tungstenite 0.30` 实际清单为准，落地时先做编译验证。
- EnvBundle 的 X25519 + HKDF + AES-256-GCM 保留（`env_bundle.rs`），作为 TLS 之外的纵深防御；不因上 TLS 而删除。

### 3.3 安全项优先级

| 安全项 | 优先级 | 说明 |
| --- | --- | --- |
| wss 加密 | **底线，已确认** | 公网一律拒绝明文 ws；仅回环开发地址允许明文 |
| 证书/指纹校验 | 底线配套 | 自签必须固定指纹，不接受"跳过校验"长期开关 |
| 每次开跑确认 | **已确认（逐台弹窗）** | 被调度端看到目标、并发、时长后确认；不做统一静默授权 |
| 目标白名单 | 建议（强烈） | 只允许压登记过的域名/IP，抑制被当跳板 |
| 设备证书/长期令牌 | 建议 | 审批后签发，重连不再依赖配对码 |
| 连接与握手限流 | 建议 | 全局并发连接上限 + 单 IP 频率限制，防握手耗尽 |

> 已按你的选择把底线锁定为 wss。其余四项不阻塞 P1，但在开放公网前建议至少完成"每次开跑确认 + 目标白名单"，否则滥用风险由部署者承担。

### 3.4 企业策略

- 现有 `Policy::disable_lan_services` 只覆盖局域网服务，新增 `disable_wan_cluster`（默认不禁用），由 `policy.json` 控制。
- `cluster_master_create` 当前调用 `ensure_lan(Some("0.0.0.0"))`，改为：
  - 仅私网监听：`ensure_lan`；
  - 允许公网：`ensure_wan`（新增）。

---

## 4. 总体架构

### 4.1 三种接入形态

| 形态 | 拓扑 | 适用 | 改动量 | 风险 |
| --- | --- | --- | --- | --- |
| A 直连 | 从端出站连主控 `wss://主控:17801` | 主控有公网 IP / 端口映射 / 云主机 | 小 | 主控端口暴露，需限流 |
| B 中继 | 主控与从端都出站连中继，中继按 tunnelId 转发 | 家庭宽带、办公网、无公网 IP | 大 | 中继需鉴权与限流 |
| C 虚拟内网 | WireGuard/OpenVPN 组 `10.x` | 内网团队、临时验证 | 零代码 | 需用户会组网 |

推荐：**A 先落地**（Linux 调度端 + wss），**B 作为普及方案**（P2.3），**C 写进文档作为零代码验证手段**。

混合环境（部分机器可被拨通、部分在 NAT 后）采用双通道：

- 通道 A：主控批量输入可达地址，逐个拨号邀请（§6.5）；
- 通道 B：不可达机器由 worker 主动回连主控，填写 `wss://` 地址 + 一次性加入票据；
- 两条通道最终都落到同一个 `Hello → 同意/审批 → Prepare → Sample → Done` 流程，报告汇总口径完全一致。

### 4.2 组件关系（形态 A）

```
┌──────────────── Linux 调度端 astroman-cli cluster serve ────────────────┐
│ AppState::headless(SQLite)  ClusterMaster  wss listener 0.0.0.0:17801   │
│ HeadlessHost(事件→stdout/JSON)   证书+指纹   任务/报告落库               │
└───────────────────────────────▲────────────────────────────────────────┘
                                │ wss（控制面：Hello/Prepare/Start/Sample/Done）
        ┌───────────────────────┼────────────────────────┐
        │                       │                        │
┌───────┴────────┐     ┌────────┴───────┐       ┌────────┴───────┐
│ Windows 桌面端 │     │ macOS 桌面端   │       │ Linux Agent     │
│ 本机压测引擎   │     │ 本机压测引擎   │       │ 本机压测引擎    │
└───────┬────────┘     └────────┬───────┘       └────────┬───────┘
        └───────────── 直连被测目标（压测流量不经调度端）──────────────┘
```

---

## 5. 传输与协议改造

### 5.1 主控监听

文件：`services/cluster/server/mod.rs`

1. `bind_cluster_listener` 保持绑定 `0.0.0.0`，端口策略不变（17801 → 17811..17860 → 临时端口）。
2. `accept_loop` 的 `is_private(peer.ip())` 改为 `allow_peer(peer.ip(), &settings)`：
   - 私网/回环：始终允许；
   - 公网：要求 `settings.cluster_wan_enabled == true`，否则维持现状丢弃；
   - 无论哪种来源，连接后先做 TLS 握手（WAN 模式强制），再升级 WebSocket。
3. 新增连接闸门：全局并发握手上限（建议 128）、单 IP 每秒新连接上限（建议 10），超限直接断开，避免握手耗尽 CPU。
4. 记录 TLS 握手失败原因到日志与快照（仅诊断信息，不含证书内容）。

### 5.2 从端连接

文件：`services/cluster/client.rs`

1. `parse_master_addr`：
   - 支持 `wss://host[:port][/path]`，裸 `host:port` 在 WAN 开关开启时按 `wss://` 处理；
   - `ws://` 仅允许回环地址（开发自测），其余拒绝；
   - 公网 IP/域名仅在 `cluster_wan_enabled` 时放行；
   - 返回结构增加 `tls: bool`、`fingerprint: Option<String>`、`path`。
2. `connect_with` 按 `tls` 分支选择连接器；自签模式注入固定指纹校验器。
3. 连接失败错误码细分：`E_TLS_HANDSHAKE`、`E_CERT_MISMATCH`、`E_WAN_DISABLED`、`E_PAIR_REJECTED`，便于 UI 给出可操作提示。

### 5.3 证书与信任存储

新增表（DB 版本 +1）：

```sql
CREATE TABLE IF NOT EXISTS cluster_trusted_masters (
  addr        TEXT PRIMARY KEY,   -- host:port 或中继 tunnelId
  fingerprint TEXT NOT NULL,      -- SHA-256(SPKI) hex
  added_at    INTEGER NOT NULL,
  last_seen   INTEGER
);
```

- 从端首次连接：展示主控名称与指纹，用户确认后写入；指纹变化时拒绝连接并提示"主控证书已变更"。
- 主控侧新增设置项（`state.rs` settings，serde default 保证旧配置兼容）：
  - `cluster_wan_enabled: bool`（默认 false）
  - `cluster_tls_mode: "self_signed" | "acme" | "off"`（`off` 仅回环开发可用）
  - `cluster_public_host: Option<String>`（对外展示地址，解决 `local_addresses()` 只返回私网的问题）

### 5.4 协议版本与兼容

- **暂不提升 `PROTOCOL_VERSION`**（当前 3）：TLS 是传输层能力，不改消息语义。
- `Hello`/`HelloAck` 增加可选能力位（`#[serde(default)]`，旧节点缺省 false）：
  - `tls: bool`、`wan: bool`、`relay: bool`、`agent: bool`。
- 主控规则：
  - 公网来源的连接若未走 TLS，直接拒绝；
  - 混合版本时，旧从节点只能在私网使用，快照标注"旧版节点不支持跨网"。
- 若后续改动 `Prepare` 语义（如中继切片），再提升版本并按现有逻辑拒绝不兼容节点。

### 5.5 断线重连（跨网必须，需你确认）

- 现状：v1.1.9 为满足"断链即终止"的约束，从节点断开后主控立即标记 `lost` 并终止任务。
- 跨网公网抖动会导致任务被误杀，建议：
  - **WAN 模式**：断开后标记 `reconnecting`，给 15 秒宽限期（可配），从端指数退避重连并用原 `token` 重入；超时才终止。
  - **LAN 模式**：保持现有 fail-fast 行为不变。
- 这是一处与 v1.1.9 既有约束的差异，需要你确认后再实现。

---

## 6. 公网接入闸门

1. 默认关闭：`cluster_wan_enabled=false` 时，所有公网来源与公网地址解析保持拒绝。
2. 开启路径：设置页显式开关 + 风险说明 + 二次确认；企业策略可一刀切禁用。
3. 主控创建任务时若监听 `0.0.0.0` 且开启 WAN：
   - 提示当前公网地址、端口、证书指纹；
   - 提供"仅允许这些来源 IP"输入框（建议，可留空表示不限）。
4. 目标白名单（建议）：任务创建时校验被测 URL 域名/IP 是否在登记列表内。

---

## 6.5 批量 IP 邀请（P1.5）

> 目标：主控在配对阶段一次输入多台机器地址，逐台发起邀请；每台仍在自己的机器上弹窗确认。

### 6.5.1 主控侧

- 新命令：

```text
cluster_master_invite_batch(job_id: i64, addresses: Vec<String>) -> BatchInviteReport
```

- 地址格式 `IP[:port][#备注]`，端口默认 17803；沿用现有"必须是 IP、不接受主机名"的约束，IPv6 用 `[addr]:port`。
- 并发与超时：每批 8 个并发拨号，单台连接超时 3 秒、等待应答 5 秒（沿用 `send_invite` 现有常量），总耗时随地址数线性增长。
- 结果按行返回：

| 状态 | 含义 |
| --- | --- |
| `pending` | 已送达，对方正在弹窗确认 |
| `rejected` | 对方拒绝（未开启邀请 / 正在压测 / 策略拒绝） |
| `timeout` | 已拨通但未在 5 秒内应答 |
| `unreachable` | 连接失败（网络不可达、端口未开） |
| `duplicate` | 该地址已在待处理邀请中，不重复弹窗 |
| `invalid` | 格式不合法或不在允许网段 |

- 允许重复点击；已在待处理的地址返回 `duplicate`，不会触发第二次弹窗。
- 批量拨号本身是"用户显式输入的地址"，不做网段扫描；结果留痕到任务日志，避免被当作扫描器。

### 6.5.2 worker 侧

- 保持现有 `handle_invite` 流程，默认 `cluster_invite_policy=ask`，逐台弹窗。
- 弹窗补齐知情信息：主控名称与证书指纹、任务名、被测目标、预计并发、预计时长、是否包含敏感池。`InviteRequest` 增加 `target`、`durationSec`、`hasSecrets` 字段（旧版本节点按 `serde(default)` 忽略）。
- 跨网模式下，把"邀请方必须出现在在线设备列表"替换为"邀请报文令牌有效 + 用户确认"；令牌仍绑定任务、设备号与来源 IP（现有 `consume_invite_token` 已校验），安全性不降。
- 每 IP 5 分钟 3 次的邀请限流保留，批量邀请不额外放宽。
- 用户拒绝后，`send_invite` 立即回收令牌并返回 `rejected`，该地址可在同一批次里重试。

### 6.5.3 WAN 校验放开（与 P1.2 同批）

- `send_invite` 允许非私网地址（仅 `cluster_wan_enabled` 开启时）；
- `handle_invite` 允许非私网来源（仅 WAN 模式）；
- 邀请通道由明文 TCP 升级为 TLS，复用 P1.1 的证书与指纹；
- 回连地址不再从 TCP 来源 IP 推导，改用主控显式 `cluster_public_host` + 端口；NAT 场景改走通道 B，不依赖该推导。

### 6.5.4 NAT 兜底（通道 B：加入票据）

- 主控生成"加入票据"，内容：`wss://host:port` + 证书指纹 + 一次性配对码（复用现有 `pair_code` 与审批流程），支持复制与二维码。
- worker 粘贴票据 → 确认目标/并发/时长 → 反向连接 → 主控审批（或已开启的 `auto_accept`）。
- 票据一次性、5 分钟过期，与配对码现有 TTL 一致，不引入新的长期凭证。
- 批量场景下，主控可一次生成多张票据（每台一张），逐张分发；票据与设备号/来源 IP 的绑定在 Hello 时校验。

### 6.5.5 验收

- 混合清单（3 台同网段 + 1 台公网 + 1 台 NAT）一次性发起邀请，结果表逐行可见；
- NAT 机器通过加入票据接入；
- 最终 5 台全部进入同一份合并报告；
- 任一台被拒或超时，不影响其余机器继续加入。

---

## 7. Linux 无头调度端

### 7.1 宿主解耦重构

文件：`services/cluster/host.rs` 及所有调用点。

- 现状 `fn try_state(&self) -> Option<tauri::State<'_, AppState>>` 无法在无 Tauri 环境实现。
- 改为对象安全的状态访问：

```rust
pub trait ClusterApp: Send + Sync + 'static {
    fn emit_master(&self, snapshot: ClusterMasterSnapshot);
    fn emit_sample_frame(&self, frame: ClusterSampleFrame);
    fn emit_slave(&self, snapshot: ClusterSlaveSnapshot);
    fn with_state(&self, f: &mut dyn FnMut(&AppState));
}
```

- `AppHandle` 实现：内部 `try_state::<AppState>()` 后调用闭包。
- 新增 `HeadlessHost { state: Arc<AppState>, events: EventSink }`：
  - `EventSink` 支持 `stdout`（JSON Lines）或内存环形缓冲，供 CLI `--follow` 读取。
- 需同步改造的调用点：
  - `server/mod.rs:623-627, 2621, 3127, 3208`
  - `client.rs:725, 1004-1012, 1952`
- `presence.rs` 与 `discovery.rs` 在无头端**不启动**（它们依赖 `AppHandle` 与私网广播），WAN 用显式地址/中继。

### 7.2 运行时与生命周期

- CLI 使用 `AppState::headless_at(data_dir, config_dir, db_path)`（`state.rs:679`），与现有 `cli.rs:308` 一致。
- `ClusterMaster::create_with(pool, Arc<dyn ClusterApp>, payload)` 已可直接调用（`server/mod.rs:583-593`）。
- `tauri::async_runtime::block_on` 在 CLI 已使用（`cli.rs:680,1419`），但 `spawn` 依赖全局运行时；启动时显式 `tauri::async_runtime::set(tokio::runtime::Handle::current())`，避免无窗口环境下未初始化。
- 退出信号（SIGINT/SIGTERM）→ `ClusterMaster::close` → 释放监听端口（v1.1.9 已实现端口回收）。

### 7.3 CLI 命令设计

新增于 `cli.rs` 的 dispatch（现有 `cli.rs:207-220` 之后）：

```text
astroman-cli cluster serve   [--listen 0.0.0.0:17801] [--data-dir DIR]
                             [--wan] [--tls self-signed|acme|off]
                             [--cert FILE --key FILE] [--public-host HOST]
astroman-cli cluster fingerprint [--data-dir DIR]
astroman-cli cluster job create  --plan <id|json> --concurrent N [--port P]
                                 [--pair-ttl SEC] [--json]
astroman-cli cluster job list|status|approve|prepare|launch|abort|close
astroman-cli cluster job wait    --id ID [--timeout SEC]
astroman-cli cluster report export --job ID --format html|excel|json --out FILE
astroman-cli cluster agent   --master wss://HOST:17801 --fingerprint HEX
                             [--pair-code CODE] [--name NAME] [--allow-target ...]
```

- `cluster serve` 先只做 CLI 控制，不做 HTTP 管理面；后续需要再补本地 `127.0.0.1` 管理端口 + Bearer Token。
- 所有命令支持 `--json`，便于脚本与 Agent 调用。

### 7.4 部署

- systemd 单元示例（文档内提供）：
  - `ExecStart=/app/astroman/astroman-cli cluster serve --data-dir /app/astroman/data --wan`
  - `Restart=on-failure`、`NoNewPrivileges=true`、数据目录 `0700`。
- Docker：基于 `debian:bookworm-slim`，只拷 `astroman-cli` 与 CA 证书，挂载数据卷；不需要 WebKit。
- 日志：stdout + 文件轮转由 systemd/journald 负责，不额外引日志框架。

### 7.5 发布流水线

- `.github/workflows/release.yml` 增加 `ubuntu-latest` 任务，产出：
  - `astroman-cli-linux-x86_64`（以及后续 aarch64）
  - `astroman-cli-linux-x86_64.tar.gz`（含 systemd 单元与 LICENSE）
  - `Dockerfile` + 多架构镜像（可选）
- 注意：`astroman` lib 依赖 `tauri`，Linux 构建需要 `libwebkit2gtk-4.1-dev`、`libsoup-3.0-dev` 等系统依赖，即使 `astroman-cli` 运行时不初始化 WebView。CI 需安装这些包；后续若要把 Linux 依赖降到最低，再把 cluster 核抽成独立 crate（本期不做）。

---

## 8. 公网会合/中继与组织模型（P2.3）

> 目标：任意位置的客户端，只要安装软件、打开"允许被邀请"并持有组织密钥，就能被该组织的主控发现、邀请、借用算力；压测流量仍从客户端直连被测目标。

### 8.1 角色

- **relay**：公网服务，负责组织注册、设备池、邀请路由、隧道拼接、限额与审计；不解析业务数据。
- **master**：现有桌面端（后续 CLI），持组织密钥注册组织、查询设备池、批量邀请、汇总报告。
- **agent**：桌面端"允许被邀请"模式，出站连 relay，逐任务同意后参与施压。

### 8.2 组织密钥与信任

- 主控生成 32 字节随机组织密钥（Base32 展示，可复制/二维码）。
- 派生：
  - `org_id = HKDF(org_key, "org-id", 16B)`，公开标识；
  - `org_auth = HKDF(org_key, "org-auth", 32B)`，向 relay 证明成员身份。
- relay 只保存 `org_auth` 的口令哈希（PBKDF2-HMAC-SHA256），不保存组织密钥；主控首次注册、agent 首次登记都通过 TLS 提交 `org_auth`，之后使用 relay 签发的 `master_token` / `device_token` 长连接。
- 密钥轮换：主控重新生成并更新 relay，旧 token 全部失效，agent 需重新输入新密钥。
- 吊销：relay 支持按组织/设备吊销，立即断开对应长连接。

### 8.3 relay 接口（MVP，TLS + NDJSON）

> 控制面不使用 HTTPS REST / WebSocket，改为 TLS TCP 上"一行一条 JSON"；这样 relay 用 Python 标准库即可实现，也便于命令式测试。

- 控制连接（443/tcp，TLS + NDJSON）：
  - `org.register`（org_id、org_auth、master_name）→ `org.registered`（master_token）
  - `agent.enroll`（org_id、org_auth、设备信息）→ `agent.enrolled`（device_token）
  - `agents.list`（master_token）→ `agents.list.result`（在线设备池）
  - `job.create`（master_token、计划摘要）→ `job.created`（job_token）
  - `job.invite`（job_id、device_ids[]）→ `invite.result`（逐台结果）
  - `invite.respond`（device_token、invite_id、accept）→ `invite.responded`（tunnel_id）
  - `org.rotate`、`device.revoke`、`org.kill`
- 长连接（复用同一控制端口）：
  - agent 连接后每 3 秒发 `agent.heartbeat`（state / allow_invite / capacity），relay 回 `agent.events`（邀请）；
  - 主控连接后接收 `master.events`（邀请结果、tunnel 建立/断开）。
- 运维面板（9443/tcp，HTTP/HTTPS + `admin_token`）：
  - `GET /api/overview`、`/api/orgs`、`/api/devices`、`/api/jobs`
  - `POST /api/jobs/{id}/kill`、`/api/orgs/{id}/revoke`
- 所有连接要求 TLS；token 放在首行 JSON 的 `token` 字段。

### 8.4 设备池

- 内存表（MVP）+ SQLite 持久化组织/设备/任务：
  - `org_id, device_id, name, os, arch, cores, mem_gb, budget, state(idle/busy), allow_invite, last_seen, conn_id`
- 心跳 3 秒，10 秒 TTL；离线即从池中移除。
- 设备号沿用本地 `cluster_device_id`；一个设备同一时间只保留一条在线连接。

### 8.5 邀请与同意状态机

- `idle → invited → pending_user → accepted → tunnel → running → done/aborted`
- relay 只转发邀请与结果；目标、并发、时长、是否含敏感池由主控放进邀请载荷。
- agent 弹窗展示上述信息与组织名称；拒绝或 120 秒超时回到 `idle`。
- 同一设备同时只允许一条待处理邀请；每设备每小时邀请次数设上限。

### 8.6 隧道拼接（复用现有协议）

- 主控创建任务后向 relay 注册 `job_token`，并保持 `/master/stream`。
- agent 接受后 relay 分配 `tunnel_id`，通知双方。
- 双方各自向 relay 建立 **TLS TCP** 连接，发送握手头：

```text
ASTROMAN-RELAY 1
role: master|agent
tunnel: <tunnel_id>
token: <master_token|device_token>
```

- relay 校验后把两条流按字节拼接，之后不再解析。
- 主控在拼接流上执行现有 `handle_connection`（视为一个从节点接入）；agent 在拼接流上执行现有 `connect_with` 的协议循环。
- 节点地址展示使用 relay 侧的 `device_id`，不依赖来源 IP；relay 模式跳过私网来源闸门。
- 协议层（Hello / Prepare / Start / Sample / Done）零改动；EnvBundle 仍端到端加密，relay 无法解密。
- 控制面带宽：心跳 + 每秒采样，单节点约几 KB/s，10 台量级可忽略。

### 8.7 限额、审计与熔断

- 组织级：在线设备上限、单任务节点上限（沿用 16，可配）、并发邀请上限、每日任务数。
- 设备级：并发 VU 上限（用上报预算）、单任务时长、每日被邀请次数。
- 目标级：组织维护目标白名单（域名/IP），超并发或超时长直接拒绝。
- 审计：relay 记录组织/设备/邀请/tunnel 生命周期，不记录环境变量、池数据与报告正文；主控侧保留完整任务审计。
- 熔断：`/org/kill` 立即断开该组织全部连接；设备被吊销后拒绝重连。

### 8.8 自带 relay（BYO）与切换

- **relay 地址是配置项**，不内置任何厂商；主控与 agent 都指向同一个 relay URL 即可。
- **组织身份与 relay 解耦**：`org_key` 决定"谁和谁是一组"，relay 只是会合点。换 relay 不需要换组织密钥，报告仍汇总到主控。
- 每个 relay 实例维护自己的在线连接与设备池；**同一任务期间所有参与者必须连同一个 relay**，否则互相不可见。
- 切换流程：
  1. 在新服务器启动 `astroman-relay`（Docker 或二进制），配置域名与证书；
  2. 主控新增/切换 relay 配置（URL + 组织密钥），自动完成组织注册；
  3. agent 更新加入串（relay URL + 组织令牌），重连后在新 relay 上线；
  4. 只允许在两个任务之间切换；运行中切换会断隧道。
- **推荐固定域名方案**：用 `relay.example.com` 这种稳定域名指向当前 relay，切换时只改 DNS 或负载均衡，主控与 agent 配置完全不用改；证书用 ACME DNS-01 签发。
- relay 状态边界：
  - 在线连接、设备池、邀请与 tunnel 状态都在内存；
  - 组织与设备授权可落 SQLite，也可做成"临时 relay"——启动后由主控重新注册，不依赖历史数据；
  - relay 不保存任何采样、报告、环境变量与池数据。
- 重启与切换影响：relay 重启会断开所有隧道；配合 §5.5 的重连宽限，agent 在宽限内重连可继续任务，否则按现有策略终止。
- 可信度：自建 relay 的安全由使用者负责；若 relay 服务器不完全可信，启用整条会话的 X25519 端到端加密（复用 `Hello` 已交换的公钥），relay 只能转发、不能解密。
- 多 relay（可选，MVP 不做）：组织维护 relay 列表，主控同时注册多个，agent 任选其一，用于容灾。

### 8.9 可视化面

分两层，职责不重叠：

**主控侧「在线设备池」（调度入口）**

- 集群页新增"公网设备池"标签，与现有局域网发现列表并列。
- 列表字段：设备名、操作系统 / 架构、核数与内存、并发预算、状态（空闲 / 忙碌 / 离线）、是否允许邀请、最近心跳、所属组织、最近一次被邀请记录。
- 支持按状态 / 关键字筛选、多选、批量邀请；邀请结果逐行显示（待确认 / 拒绝 / 超时 / 重复）。
- 顶部显示 relay 连接状态、relay 标识与组织名称；连错 relay 时给出明确提示，避免"设备池为空"误导。
- 数据来源：`agents.list` 首屏 + 主控长连接推送，页面按 1-2 秒节拍刷新。
- 只展示元信息，不展示任何环境变量、池数据或历史报告内容。

**relay 侧运维面板（查看与熔断）**

- 概览：relay 版本、运行时长、组织数、在线设备数、活跃隧道数、CPU / 内存、控制面带宽。
- 组织：组织列表、设备数、任务数、最近活跃；支持吊销组织与轮换密钥。
- 设备：按组织 / 状态筛选，查看最近心跳、当前任务、强制下线。
- 任务与隧道：任务号、组织、参与节点、状态、时长；支持中止任务。
- 审计：邀请、接受、隧道建立 / 断开、吊销记录，不记录报告正文与环境变量。
- 默认只读，吊销 / 中止等破坏性操作需二次确认；不做按任务的并发分配，调度仍由主控负责。

**部署与安全**

- 面板作为 relay 二进制的内嵌静态页（`include_str!` 或 rust-embed），不额外引入前端构建链；数据用轮询或 SSE。
- 独立端口或独立路径，必须 `admin_token` 鉴权；建议绑定管理网或 IP 白名单，日常通过 SSH 隧道访问，不直接暴露在公网。
- agent / master 的业务端点与面板端点分离，避免管理面被业务流量拖垮。
- relay 换服务器时面板随二进制一起迁移，配置只有 `admin_token` 和数据目录。

**分阶段**

- P2.3.1 先做主控侧设备池（只读列表 + 连接状态）。
- P2.3.2 补批量邀请与结果表。
- P2.3.4 加 relay 运维面板的概览 / 组织 / 设备 / 任务四页与熔断操作。
- 多组织管理与更细的权限（只读账号、审计导出）放到后续版本。

---

## 9. 常驻 Agent 与邀请同意（P2.3）

### 9.1 Agent 模式

- 设置页新增"允许被邀请"开关，开启后后台维持到 relay 的出站连接，不监听任何端口。
- 展示本机状态（idle / busy）、组织名称、最近一次被邀请记录。
- 关闭开关立即断开并撤销 `device_token` 的在线状态。
- 电脑休眠或断网恢复后自动重连（指数退避），不影响当前任务；运行中断线按现有策略处理并上报。

### 9.2 同意弹窗

- 必展示：组织名称、主控设备名、任务名、被测目标、并发、预计时长、是否包含敏感池。
- 提供"本任务允许 / 拒绝"，不做永久同意；任务运行中可随时中止。
- 连续拒绝或超时不影响后续邀请，但会计入设备冷却时间。

### 9.3 与局域网邀请的关系

- 局域网 `presence.rs` 流程保留；公网邀请走 relay，两者共用"邀请 → 同意 → 令牌 → 隧道"状态机与前端弹窗组件。
- 同一时刻只允许一个任务占用本机压测引擎；`busy` 时邀请直接返回 busy。

### 9.4 数据与隐私

- relay 只看到设备元信息、邀请元信息与加密后的控制帧；环境变量、Token 池、报告正文均不可见。
- agent 本地不落任何主控报告，任务结束只保留本机历史与峰值。

---

## 10. 数据与迁移

- DB 版本 +1：
  - `cluster_trusted_masters`；
  - `cluster_agents`（设备证书/令牌，若做双向认证）。
- settings 新增字段全部带 serde 默认值，旧配置读取不报错。
- 旧报告、旧任务记录不需要回填；`nodeScope`、`interfaceSamplesComplete` 等既有口径不变。

---

## 11. 风险清单

| 风险 | 影响 | 对策 |
| --- | --- | --- |
| 被当作 DDoS 跳板 | 法律与声誉风险 | 每次确认 + 目标白名单 + 并发/时长上限 + 审计日志 |
| 批量拨号被当作端口扫描 | 声誉风险、被网络封禁 | 只拨用户显式输入的地址，并发 8、超时 3 秒，结果留痕 |
| 组织密钥泄露 | 他人冒用组织借用算力 | 密钥轮换、设备吊销、目标白名单、组织级限额与熔断 |
| 公网握手扫描 | CPU 与连接耗尽 | TLS 前置限流、全局连接上限、IP 频率限制 |
| 跨国时钟抖动 | 半 RTT > 200ms 丢采样 | WAN 模式放宽阈值或单独标注漂移 |
| 16 节点上限 | 大规模场景受限 | 先保持，扩容需评估主控 SQLite 与 CPU |
| 证书轮换/指纹变化 | 从端拒绝连接 | 主控显式"轮换并重新分发指纹"流程 |
| IPv6 | 地址解析与校验遗漏 | `parse_master_addr` 已支持 `[v6]:port`，WAN 放行需同步测试 |
| Linux 构建依赖 | CI 失败 | 安装 webkit2gtk 等系统包；长期拆分 crate |
| 断线重连与 v1.1.9 约束冲突 | 行为不一致 | 按 LAN/WAN 分模式，见 §5.5，需确认 |

---

## 12. 分阶段任务清单

### P1.1 wss 加密

- 依赖：`rustls 0.23`、`tokio-rustls`、`rustls-pemfile`、`rcgen`、`x509-parser`（SPKI 指纹）。
- 改动：
  - `server/mod.rs`：TLS acceptor + 握手日志 + 连接闸门；
  - `client.rs`：`parse_master_addr` 支持 `wss`、TLS 连接器与指纹校验；
  - `Cargo.toml`：`tokio-tungstenite` feature 切换为 rustls 系。
- 测试：
  - 单测：`parse_master_addr` 的 wss/公网/路径用例；指纹不匹配拒绝。
  - 验收 harness：`acceptance.rs` 增加自签 wss 主从跑通。
- 验收：局域网强制 wss 可用；明文仅在回环允许。

### P1.2 公网接入闸门

- 改动：settings 三项、`policy.rs` 的 `ensure_wan`、`accept_loop` 的 `allow_peer`、创建任务的公网提示。
- 测试：`cluster_wan_enabled=false` 时公网地址解析与连接均拒绝；开启后可用。
- 验收：默认安全，开启需二次确认，策略可禁用。

### P1.5 批量 IP 邀请

- 改动：
  - `commands/cluster.rs` 新增 `cluster_master_invite_batch`；
  - `presence.rs` 放开 WAN 校验、邀请通道 TLS 化、`InviteRequest` 补知情字段；
  - 前端配对页增加批量输入框与逐行结果表；
  - 主控设置项补充 `cluster_public_host` 与加入票据生成入口。
- 测试：批量解析与并发拨号单测；`pending / rejected / timeout / unreachable / duplicate / invalid` 六类结果；NAT 加入票据端到端。
- 验收：混合环境一次性邀请成功，每台均有确认弹窗，报告汇总完整。

### P2.1 无头宿主

- 改动：`host.rs` trait 改为 `with_state`，新增 `HeadlessHost`；更新 9 处调用点；CLI 启动时设置运行时。
- 测试：`cargo test` 全量 + 现有 `acceptance.rs` 不回归；新增"无 Tauri 环境启动主控"测试。
- 验收：`AppState::headless_at` 启动主控并完成一台从节点压测。

### P2.2 CLI 化

- 改动：`cli.rs` 新增 `cluster *` 命令；`--json` 输出；systemd/Docker 文档。
- 测试：CLI 端到端脚本（serve → create → approve → launch → report export）。
- 验收：Linux 服务器上无桌面环境跑完整任务。

### P2.3 会合服务 + 常驻 Agent（组织/邀请制）

- P2.3.1 relay 骨架（Python 标准库）：组织注册、设备登记、心跳与在线池、吊销与轮换；TLS + NDJSON；relay 地址可配置（BYO）。
- P2.3.2 邀请与同意：批量邀请路由、弹窗载荷（目标 / 并发 / 时长 / 敏感池）、120 秒超时。
- P2.3.3 隧道拼接：TLS TCP 握手头、双端拼接、主控复用 `handle_connection`、agent 复用连接循环。
- P2.3.4 限额与审计：组织 / 设备 / 目标三级限额、审计表、`/org/kill` 熔断。
- P2.3.5 部署与发布：relay 的 Docker / systemd、配置样例、健康检查与指标。
- P2.3.6 relay 切换：稳定域名方案、主控 relay 配置切换、agent 加入串更新、切换后重连验证。
- P2.3.7 可视化：主控侧在线设备池（列表 / 筛选 / 批量邀请结果）；relay 运维面板（概览 / 组织 / 设备 / 任务 / 审计 + 熔断），`admin_token` 鉴权与访问限制。
- 测试：3 台不同 NAT 网络经公网 relay 完成一次 3 节点压测；密钥轮换与吊销生效；第 17 个节点被拒；relay 抓包无明文环境变量。
- 验收：组织内任意位置客户端可被邀请；每台弹窗同意；报告完整汇总到主控。

---

## 13. 测试计划

- 单元测试：地址解析、策略闸门、指纹校验、`with_state` 改造。
- 验收 harness：扩展 `services/cluster/acceptance.rs`，覆盖 TLS、公网开关、断线宽限。
- 双进程端到端：`astroman-cli cluster serve` + 桌面端从节点（本机不同端口）。
- 安全：`cargo audit`；TLS 配置扫描；限流压测。
- 回归：现有 16 节点合并、池切片、报告口径用例全部保持通过。

---

## 附录 A：零代码跨网验证（WireGuard）

1. 主控机器与从节点机器各装 WireGuard，组 `10.10.0.0/24`，主控 `10.10.0.1`，从端 `10.10.0.2`。
2. 主控桌面端创建集群任务，监听 `0.0.0.0:17801`。
3. 从端填写 `10.10.0.1:17801`（私网地址，现有校验通过）。
4. 验证点：配对、下发、预检、施压、报告合并。
5. 注意事项：
   - Tailscale 的 `100.64/10` 不被 `is_private()` 识别，不能用；
   - 明文 ws 在 WireGuard 隧道内，链路已加密；
   - 时钟对齐阈值 200ms，跨国链路需观察采样是否被丢弃。

## 附录 B：待确认决策点

已确认：

- 跨网安全底线为 wss 加密；
- 目标环境为混合网络（部分公网 / 部分 NAT）；
- 被调度端逐台弹窗确认，不做统一静默授权；
- 公网借算力采用组织/邀请制，不做开放设备池；
- relay 支持自带与切换（同一任务内所有参与者必须连同一个 relay）；
- relay 运维面板只读 + 熔断，设备选择、邀请与并发分配统一在主控完成；
- relay 采用 Python 标准库实现（零第三方依赖，TLS + NDJSON 控制面）。

仍待确认：

1. WAN 模式是否引入 15 秒断线宽限与重连（与 v1.1.9"断链即终止"约束存在差异）。
2. 目标白名单是否在 P1 同步做（逐台确认已确定要做）。
3. Linux 调度端首期是否只做 CLI（不做 HTTP 管理面）。
4. relay 是否采用"固定域名 + DNS 切换"（推荐）还是每次更新加入串。
5. 证书默认自签+指纹，还是优先域名+ACME。

---

## 附录 C：relay 部署环境要求

### C.1 操作系统与架构

- **推荐**：Debian 12 / Ubuntu 22.04 / 24.04，x86_64；ARM64 可选（树莓派、ARM 云主机也能跑）。
- **依赖**：relay 编译为静态二进制（musl）时**零运行时依赖**，Alpine、精简 Debian 都能直接运行；动态链接版本仅需 glibc 2.28+。
- **不需要**：Node.js、Java、WebView、数据库服务；SQLite 以库形式内嵌。

### C.2 最低配置

| 项目 | 建议 | 说明 |
| --- | --- | --- |
| CPU | 1 核 | 只做 TLS 终结与帧转发，不做压测 |
| 内存 | 512MB ~ 1GB | 每条在线连接占用很小；几十到上百台设备足够 |
| 磁盘 | 5GB | 二进制几十 MB，其余给 SQLite、日志与系统 |
| 带宽 | 1Mbps 起 | 单节点控制面约几 KB/s；压测流量不经过 relay |

单任务 16 节点、组织内几十台设备的规模，1 核 1G 完全够用。

### C.3 网络与端口

| 端口 | 用途 | 暴露范围 |
| --- | --- | --- |
| 443/tcp | 控制面（TLS + NDJSON） | 对公网开放 |
| 8443/tcp | 隧道拼接（TLS 原始流） | 对公网开放 |
| 9443/tcp | 运维面板（HTTP/HTTPS） | 只对管理 IP / SSH 隧道开放 |
| 80/tcp | 仅 ACME HTTP-01 证书签发时需要 | 可临时开放，或用 DNS-01 免开 |

- 公网 IPv4 必需；纯 IPv6 环境也可以，但要确认主控和客户端网络支持。
- 如果套 Cloudflare，**wss 可以走代理，但 8443 的原始 TLS 隧道不能走 HTTP 代理**，需要单独用 DNS-only 的域名或在防火墙直连。
- 不需要 UDP。

### C.4 域名与证书

- 强烈建议固定域名（如 `relay.example.com`），换服务器只改 DNS。
- 证书两种方式：
  - **ACME 自动签发**（Let's Encrypt，HTTP-01 或 DNS-01），需域名；
  - **自签 + 指纹固定**，无域名可用，主控与 agent 首次确认指纹。
- 证书续期由 relay 自己完成或交给 Caddy/nginx，注意续期后客户端不能因指纹变化被拒（自签模式要支持指纹轮换流程）。

### C.5 运行方式

- **systemd**：`Restart=always`、`LimitNOFILE=65535`、`NoNewPrivileges=true`、`ProtectSystem=strict`，数据目录单独授权。
- **Docker**：多阶段构建静态二进制，最终镜像可用 `debian:bookworm-slim` 或 distroless，映射 443 / 8443 / 9443，挂载数据卷。
- 配置项：监听地址、域名/证书路径、`admin_token`、组织与设备上限、日志级别、数据目录。
- 健康检查：`GET /healthz`；指标可选 `GET /metrics`。

### C.6 运维注意

- 服务器时间用 NTP/chrony 校准（令牌有效期、审计时间依赖它；压测时钟对齐由主控与从机自己完成）。
- relay 重启会断开所有隧道；要保证任务不中断，依赖 §5.5 的重连宽限与 agent 补发。
- 升级方式：替换二进制并重启，agent 与主控自动重连。
- 日志只记录组织/设备/邀请/隧道生命周期，不记录环境变量、池数据与报告正文。
- 建议单独建一个非 root 账号运行，数据目录 `0700`。

---

## 附录 D：Python 标准库 relay 方案（已确认）

> 已确认：relay 采用 Python 标准库实现，零第三方依赖；控制面为 TLS + NDJSON，隧道为原始字节拼接。

### D.1 结论

可行，且可以做到**只用 Python 标准库、零第三方依赖**。部署只需要：系统自带的 Python 3.9+ + 一个 `relay.py` + 证书文件 + systemd 单元，不需要 pip、venv、Docker、Rust 工具链。

### D.2 为什么不需要 WebSocket 库

现有设计里 relay 对数据隧道只做**原始字节拼接**，不解析 WebSocket；控制面是我们自己的客户端（主控 / agent），也不需要浏览器兼容。因此控制面改用：

```text
TLS TCP + 换行分隔 JSON（NDJSON）
```

一条连接先发一行握手头，之后一行一条消息。这样 Python 侧只需要 `asyncio` + `ssl` + `json`，不依赖 `aiohttp` / `websockets`。

### D.3 组件映射

| 能力 | Python 标准库实现 |
| --- | --- |
| 控制面 TLS 服务 | `asyncio.start_server(..., ssl=ctx)` |
| 隧道拼接 | 两个 `StreamReader/StreamWriter` 用 `read/write` 对拷 |
| 组织鉴权 | `hmac` + `hashlib.pbkdf2_hmac`（替代 argon2，避免第三方包） |
| 设备池 / 组织 / 审计 | `sqlite3`（也可以全内存，临时 relay） |
| 运维面板 | `http.server.ThreadingHTTPServer` + `ssl`，静态 HTML + JSON 接口 |
| 令牌 | `secrets.token_urlsafe` |

### D.4 部署步骤（目标形态）

```bash
# 1. 放置文件（Debian/Ubuntu 通常自带 python3）
/app/astroman/relay.py
/app/astroman/relay.toml
/app/astroman/relay.crt
/app/astroman/relay.key

# 2. 自签证书（没有域名时）
openssl req -x509 -newkey rsa:2048 -nodes -days 365 \
  -keyout relay.key -out relay.crt -subj "/CN=relay.local"

# 3. systemd
systemctl enable --now astroman-relay
```

Docker 方式同样简单：基础镜像 `python:3.12-slim`，`CMD ["python3", "/app/relay.py"]`，不需要 pip install。

### D.5 性能边界

- asyncio 单进程处理几十到几百条长连接没有问题；控制面每秒只有心跳和采样帧。
- 隧道拼接是内存拷贝，CPU 开销远低于 TLS 加解密本身。
- 必须全程用异步 IO，禁止在事件循环里做阻塞调用；SQLite 写入放到线程或批量提交。
- 单任务 16 节点、组织内几十台设备的规模，1 核 1G 足够。

### D.6 代价与约束

- 协议、鉴权、限额逻辑需要在 Python 再实现一份；建议把组织鉴权、令牌、限额写成纯函数并配单元测试，避免与 Rust 端口径漂移。
- 证书签发交给外部 `certbot`（需要域名）或自签；Python 标准库不做 ACME。
- 运维面板保持只读 + 熔断，不做调度，避免两套调度逻辑。
- 如果以后要支持上千设备或更复杂的多租户，再考虑换成 Rust 实现；协议保持不变即可平滑替换。

### D.7 怎么选

| 你更在意 | 建议 |
| --- | --- |
| 部署步骤最少、机器上什么都不想装 | Rust 静态二进制（单文件，无运行时） |
| 团队熟 Python、想直接看和改 relay 逻辑 | Python 标准库 relay（无 pip 依赖） |
| 想要环境隔离、一条命令起服务 | Docker + 任意一种实现 |
