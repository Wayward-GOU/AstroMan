# AstroMan 通用压测包（astroman-agent）技术设计方案

> 版本：v1.0（方案已落地，随 v2.0.2 交付）
> 日期：2026-12-15
> 设计基线：AstroMan v2.0.1 / 主从协议 v3 / relay 控制协议 v1
> 当前实现：AstroMan v2.0.2 / 主从协议 v4 / relay 控制协议 v1（池数据分块下发、单节点切片 16 MB）；现行使用说明以 [agent-deployment.md](../deployment/agent-deployment.md) 为准
> 关联文档：[load-testing.md](../guides/load-testing.md)、[relay-deployment.md](../deployment/relay-deployment.md)、[relay-security.md](../deployment/relay-security.md)、[relay-online-operation-guide.md](../deployment/relay-online-operation-guide.md)、[relay-protocol.md](../deployment/relay-protocol.md)

---

## 1. 背景与目标

### 1.1 现状与问题

- 当前分布式压测的施压端必须是已安装的桌面客户端（Windows / macOS），依赖 GUI 与桌面会话；Linux 服务器、容器无法直接作为施压节点。
- 每台施压机需要下载安装完整客户端、打开页面、手工粘贴加入串或配对；无人值守服务器操作成本高。
- 现有在线发现 / 邀请 / relay 通道 / 采样合并等能力完整，但绑定在桌面端进程内，无法独立分发。
- 局域网/内网场景不一定需要 relay；此前设计把 relay 作为默认前提，与实际网络条件不符。

### 1.2 设计目标

1. **通用包无界面运行**：不安装完整客户端，下载便携包或容器启动即可作为施压节点；Linux（x86_64，后续 arm64）、Docker、Windows、macOS 均支持，手机端后续接入。
2. **直连优先、relay 可选**：同一局域网 / 可路由内网默认直连主控，不部署 relay；仅公网或两端不可达时使用 relay（公网或内网自建均可）。
3. **即启即入池**：启动后自动完成身份生成与在线广播/登记，主控「在线设备 / 公网设备池」直接可见，等待下发计划。
4. **设备信息完整、编号可查**：统一采集硬件与网络信息，生成稳定设备指纹与人类可读节点编号 `AST-XXXXXX`，主控、历史、报告、导出全链路展示，可搜索复制。
5. **全自动生命周期**：一行命令安装、配置、注册服务、启动、自检；提供 `start / stop / restart / status / logs / uninstall` 简化命令；Linux systemd 与 Docker 的启停语义完整。
6. **桌面端同样作为节点**：Windows/macOS 已安装的 AstroMan 客户端可以显式开启“共享本机作为施压节点”，在同一设备池中与通用包混用。
7. **复用现有核心**：主从协议、压测引擎、并发分配、EnvBundle 加密、池切片、采样合并、报告、目标白名单全部沿用；通用包只补“接入 + 待命 + 执行 + 回传”。

### 1.3 非目标

- 不改变主控的压测计划、并发分配算法、报告口径与数据库结构（除必要可选字段）。
- 不替换桌面端、不改变现有局域网与公网 relay 用户流程的兼容性。
- 不承诺 iOS 长时间后台常驻施压（仅前台有限能力，见 §11.5）。
- 不支持“无任何接入凭据，裸包启动即被任意主控调度”。

### 1.4 核心结论

- 语言：**Rust**。与现有压测引擎、集群协议同源，产出单二进制；安装/运维脚本用 Shell（后续 PowerShell），relay 继续 Python 标准库。
- 分发服务器与 relay 解耦：纯局域网/内网场景只需要任意静态下载点（HTTP 服务器 / 共享目录 / 离线包），不需要 relay。
- 传输层抽象为 `DirectTransport`（默认）与 `RelayTransport`（可选），二者最终复用同一个 `ClusterSlave` 与主从协议。

---

## 2. 总体架构

### 2.1 逻辑分层

```
┌────────────────────────────── 外壳层 ──────────────────────────────┐
│ Linux: astroman-agent + systemd   Docker: 容器入口 + healthcheck    │
│ Windows / macOS: 桌面客户端（可选托盘/服务）                         │
│ Android / iOS: 原生 App 内嵌核心（后续阶段）                         │
└──────────────────────────────────┬──────────────────────────────────┘
                                   │
┌──────────────────── 核心层（不依赖 tauri / GUI / SQLite）───────────┐
│ astroman-agent        通用包入口、CLI、配置/令牌、无头 Host 与接入编排 │
│ astroman-cluster      集群从节点、presence 无头实现、relay 客户端    │
│ astroman-engine       预检、引擎、池运行期、HTTP 客户端、采样回调    │
│ astroman-proto        主从协议、共享模型、EnvBundle 结构、编号与工具  │
└──────────────────────────────────┬──────────────────────────────────┘
                                   │
┌──────────────────────────── 可选服务端 ─────────────────────────────┐
│ 主控桌面端（调度/合并/报告）     relay（仅公网/跨网段，Python）       │
│ 静态分发站（任意 HTTP/离线介质，可与 relay 独立部署）                 │
└─────────────────────────────────────────────────────────────────────┘
```

### 2.2 Cargo Workspace 与 crate 职责

在 `src-tauri/Cargo.toml` 内增加 workspace 成员（保持 `src-tauri/target` 路径不变）：

```toml
[workspace]
members = [
  ".",
  "crates/astroman-proto",
  "crates/astroman-engine",
  "crates/astroman-cluster",
  "crates/astroman-agent",
]
```

| crate | 职责 | 从现有代码迁移/抽取 |
| --- | --- | --- |
| `astroman-proto` | 共享数据模型、集群协议结构、节点身份与编号算法、加入串解析、工具函数、SQLite 结构与密钥存储 | `models.rs`、`util.rs`、`services/cluster/protocol.rs`、`db/`、`secret.rs`、`logging.rs`、`services/pool.rs` |
| `astroman-engine` | `PreparedStress`、`EngineOptions`、`EngineOutcome`、`run_engine`、预检、池运行期、HTTP 客户端构建、并发预算与任务注册表、配置结构 | `commands/stress.rs` 引擎段、`commands/http.rs` / `cookie.rs` / `capacity.rs` 中运行时函数、`state.rs` 中配置与预算结构 |
| `astroman-cluster` | `ClusterSlave`、`ClusterMaster`、`ClusterState` / `ClusterApp` 宿主 trait、在线发现与邀请、relay 控制面与 agent 传输、TLS 指纹校验、EnvBundle 加解密、目标白名单、报告合并与审计 | `services/cluster/` 全部（desktop 通过 `pub use` 兼容导出） |
| `astroman-agent` | 通用包二进制入口、CLI、配置与令牌存储、轻量无头状态（实现 `EngineHost` / `ClusterState` / `ClusterApp`）、局域网与 relay 编排、管理命令 | 新增（原 `src-tauri/src/agent/`） |
| `src-tauri`（桌面端） | 保留 `AppState`、SQLite、Tauri 命令、主控 server、UI；实现桌面宿主适配；对旧模块路径做 `pub use` 兼容导出 | 现有代码保留外壳，内部委托核心 crate |

依赖约束：

- 核心 crate 禁止依赖 `tauri`、`AppState`、`AppHandle`；数据层通过 `astroman_proto::DbPool` 共享（不反向依赖桌面端）。
- 核心 crate 统一使用 `tokio::spawn`，不使用 `tauri::async_runtime`。
- CI 中执行 `ldd astroman-agent` 断言不链接 GTK / WebKit 等桌面图形库。
- 旧代码路径通过 `pub use` 保持兼容，例如 `src-tauri/src/services/cluster/protocol.rs` 可改为重导出 `astroman_proto::protocol::*`，降低一次性改动面。

### 2.3 构建与产物矩阵

| 产物 | 构建命令（规划） | 说明 |
| --- | --- | --- |
| Linux x86_64 通用包 | `cargo build -p astroman-agent --release --target x86_64-unknown-linux-gnu` | 优先做静态或最小依赖构建，覆盖无 OpenSSL/无 GUI 库的服务器 |
| Linux arm64 通用包 | 后续 | 同源交叉/原生构建 |
| Windows 通用包 | 后续 | 单 exe + 可选服务/托盘 |
| macOS 通用包 | 后续 | 单二进制 + launchd |
| Docker 镜像 | `docker build -f deploy/agent/Dockerfile` | 基于同一二进制 |
| 桌面客户端 | 现有 `tauri build` 流程 | Windows/macOS 不变，通过核心 crate 复用能力 |
| relay 离线包 | 现有流程 | 不因本方案改变 |

---

## 3. 传输层设计

### 3.1 传输模式抽象

```rust
pub enum TransportMode {
    Direct(DirectEndpoint),  // 默认：局域网 / 可路由内网
    Relay(RelayEndpoint),    // 可选：公网 / 跨网段（公网或内网 relay）
    Auto,                    // 后续阶段：局域网优先，回退 relay
}
```

- 所有模式最终都构造 `ClusterSlaveConnectPayload` 并进入同一个 `ClusterSlave` 会话，主从协议消息不变。
- 主控侧不区分施压端是通用包还是桌面端；报告中的 `transport` 字段区分 `lan` / `relay`，节点 `runtime` 区分 `desktop` / `headless`。

### 3.2 DirectTransport（默认，不需要 relay）

覆盖三种接入方式，全部复用现有局域网代码与协议。

#### 方式 A：局域网在线池（常驻待命）

- 适用：闲置服务器 / 电脑与主控同网段，或同广播域。
- 行为：Agent 常驻运行 `LanPresence`：
  - 每 3 秒向 UDP 17803 多播 `239.255.77.89` 与各网卡广播 `PeerBeacon`（不含令牌、变量）；
  - 监听 TCP 17803，接收主控 `InviteRequest`（`InviteRequest` 含 `requestId / masterDeviceId / masterName / masterAddr / jobName / expectedConcurrency / expiresAt / token`）；
  - 邀请令牌 32 字节随机、一次性、绑定任务/设备号/来源 IP、120 秒过期；每 IP 5 分钟最多 3 次；同设备同时仅保留 1 条待处理邀请（现有规则不变）；
  - 接受策略：默认自动接受（`policy.autoAccept=true`）；如需人工确认，将 `policy.autoAccept` 设为 `false` 或启动时设置 `ASTROMAN_AGENT_MANUAL_ACCEPT=1`（待处理邀请记入状态与日志，`astroman-agent accept <inviteId>` 或本地管理 Socket 确认）；
  - 接受后用邀请携带的 `masterAddr` 与 `invite_token` 以 `joinMode=invite` 直连主控 `ws://<master>/`，不经过 relay，也没有隧道层。
- 主控侧：现有「集群 → 在线设备」列表直接显示通用包节点（增加节点编号、系统、运行形态等字段），邀请后等待接受，后续调度不变。

#### 方式 B：局域网任务加入（一次性）

- 适用：临时找一台机器加入某次任务，不常驻。
- 主控创建任务后展示 `IP:端口`（默认 17801，自动避让至 17860）与 6 位配对码（默认 5 分钟、单次）。
- 终端执行：`astroman-agent join --master 192.168.1.10:17801 --code 123456`。
- 也支持审批模式 `--request`（`joinMode=request`），主控待接受列表确认；`--name` 指定展示名。
- Agent 主动出站连接主控，终端不需要开放入站端口；主控所在机器需放行 TCP 17801～17860。

#### 方式 C：可路由内网直连

- 与方式 B 相同，只是地址为主控内网可达 IP/VPN 地址；不要求 UDP 广播可达。
- 当终端与主控跨 VLAN 但路由可通且防火墙放行 17801 时可用，无需 relay。

### 3.3 RelayTransport（仅公网 / 跨网段）

- 适用：主控与施压端之间无直连路由、公网 NAT、跨机房/跨城；或内网自建 relay 解决跨 VLAN 不可达。
- 接入流程（复用现有 `relay/agent.rs` 与 `cluster/relay/`）：
  1. 主控连接 relay（地址、隧道端口、证书 SHA-256 指纹、组织密钥）→ 生成一次性登记票据/加入串；
  2. Agent 使用加入串或 `--relay-url/--tunnel-port/--fingerprint/--org/--ticket` 调 `agent.enroll` 登记，领取设备令牌（0600 保存）；
  3. Agent 每 3 秒 `agent.heartbeat`，主控在设备池 `agents.list` 看到在线设备；
  4. 主控 `job.create` → `job.invite` → Agent `invite.respond(accept)` → relay 下发一次性隧道票据 → Agent 建立本地回环监听 + 自动隧道桥接 → 复用 `ClusterSlave` 加入任务；
  5. 断线宽限、`resumeToken`、采样补发、最多 3 次自动续传沿用 v2.0.1 现有实现。
- 内网 relay：把 relay 部署在内网可达服务器，使用内网 IP/域名 + 自签证书指纹；不依赖互联网。分发站可用内网静态镜像或离线包。

### 3.4 网络场景选择表

| 场景 | 推荐模式 | 是否需要 relay | 网络条件 |
| --- | --- | --- | --- |
| 同网段 / 同广播域 | Direct（在线池或任务加入） | 否 | 终端出站到主控 17801；在线池需 UDP/TCP 17803 |
| 内网可路由（VLAN/专线/VPN） | Direct（任务加入，手动填主控地址） | 否 | TCP 到主控 17801 可达 |
| 跨网段不可达 / 公网 | Relay | 是（公网或内网部署） | 双方出站访问 relay 控制面与隧道面 |
| 隔离网且跨网段 | Relay（内网部署） | 是（内网） | 内网 relay 双方可达 |
| 只允许 443 出站的网络 | Relay + 单端口复用（后续） | 是 | 二期规划 relay 控制面 + 隧道同端口复用 |

### 3.5 一次性任务码模式（阶段 C）

面向临时机器 / 云主机 / 借用设备“跑完即走”：

- relay 新增：
  - 表 `job_codes(job_id, org_id, code_hash, expires_at, max_uses, used_count, status, created_at)`；
  - 控制命令 `job.code.create`（master）→ 返回短码与过期时间（默认 TTL 30 分钟、单次使用、可撤销）；`job.code.revoke`；
  - 控制命令 `agent.claimJob`（未登记 agent，携带短码 + 设备信息）→ 原子校验并消耗短码 → 创建设备记录（`ephemeral=1`）并签发设备令牌 → 创建已接受邀请 → 走现有 `_issue_tunnel` 推送票据 → 通知主控（复用 `invite.responded` 事件路径）→ 后续 Prepare/Start/Sample/Done 不变；
  - 任务关闭 / 过期 / 中止、组织熔断、设备吊销时级联清理 ephemeral 设备记录并写审计（`job.code.created` / `job.code.revoked` / `job.code.claimed`）。
- Agent：`astroman-agent join --task <短码>`，自动登记、自动接受本任务邀请、任务结束进程退出；不写常驻服务。
- 主控 UI：公网任务创建后「生成任务码」，弹出复制命令与倒计时、撤销按钮。

---

## 4. 设备身份、编号与信息采集

### 4.1 标识定义

| 标识 | 字段 | 生成方式 | 用途 |
| --- | --- | --- | --- |
| 安装实例设备号 | `device_id`（协议现有 `Hello.deviceId` / `AgentDevice.deviceId`；`NodeFacts.machineId` 暂保持现有语义） | 桌面端沿用数据目录 `cluster_device_id`（兼容已保存设备令牌）；通用包使用 `hardware_id` | 协议绑定、邀请令牌校验、历史关联 |
| 硬件指纹 | `hardwareId`（新增可选字段） | 硬件信息稳定哈希（见 §4.2） | 同机去重、编号派生、跨重装稳定识别 |
| 节点编号 | `nodeNo`（新增可选字段） | 由 `hardwareId` 确定性派生 `AST-XXXXXX`（见 §4.3） | 人类可读编号，界面展示、搜索、复制、报告/排障引用 |

- 保留 `--name` 自定义节点名与 `--labels` 标签（如 `pool=lab1`、`room=203`），主控支持按编号、名称、IP、主机名、标签搜索。
- 桌面端不替换现有 `device_id`，避免导致已保存 relay 设备令牌与 relays 的 device 绑定失效；新编号体系通过新增字段向后兼容。

### 4.2 硬件指纹采集规则

| 平台 | 来源（按优先级） | 回退 |
| --- | --- | --- |
| Linux | `/etc/machine-id` + DMI `product_uuid` + 排序后的物理网卡 MAC | 主机名 + 网卡 MAC |
| Windows | 注册表 `HKLM\SOFTWARE\Microsoft\Cryptography\MachineGuid` + 物理网卡 MAC | 主机名 + 网卡 MAC |
| macOS | `IOPlatformUUID` + 物理网卡 MAC | 主机名 + 网卡 MAC |
| 容器 | `ASTROMAN_DEVICE_ID` 环境变量；或挂载宿主的 `/etc/machine-id` | 容器内生成的持久卷文件（`/var/lib/astroman-agent/device-id`） |

- 采集失败不得阻塞启动：回退规则保证可用；同时在该字段为空时界面显示“未上报”。
- 容器默认不要把随机容器 ID 作为稳定身份（重建即变）；容器 ID 仅作为 `container.containerId` 信息上报。

### 4.3 节点编号生成规则

- `nodeNo = "AST-" + CrockfordBase32(SHA-256(hardwareId) 的前若干字节，取 6 位)`；字母表 `0123456789ABCDEFGHJKMNPQRSTVWXYZ`（去除易混字符 I/L/O/U）。
- 6 位容量约 10 亿，池内碰撞概率可忽略；若主控发现相同 `nodeNo` 但 `hardwareId` 不同，则在展示时追加 `#2` 并在诊断中记录冲突。
- 可纯函数实现于 `astroman-proto`（`node_no_from_hardware_id`），前后端/主控/导出统一调用，不新增数据库列。

### 4.4 同机重复实例处理

- 桌面端与通用包装在同一台机器时 `hardwareId` 相同：主控设备池（relay `agents.list` / 本地在线设备列表 / 历史）按 `hardwareId` 识别重复：
  - 在线时只允许一个实例可被调度，另一个标记“重复实例”并给出提示；
  - 不合并并发额度，避免同一台机被分配两份预算。
- 桌面端 `device_id` 与通用包 `device_id` 不同属正常（兼容旧令牌），去重以 `hardwareId` 为准。

### 4.5 设备信息采集清单（向后兼容新增）

在 `NodeFacts`、`PeerBeacon`、`AgentDevice` 及 relay 设备登记中增加可选字段（Rust 侧 `#[serde(default)]`，Python 侧 `.get()`）：

| 分类 | 字段 | 说明 |
| --- | --- | --- |
| 身份 | `deviceId` / `machineId`（现有）、`hardwareId`、`nodeNo`、`alias`、`labels`、`runtime`（`desktop`/`headless`）、`trustLevel`（`owned`/`borrowed`） | 现有字段保持语义 |
| 网络 | `interfaces: [{ name, ip, prefix, mac, up }]`、`primaryIp`、`gateway`、`ips`（保留现有字符串列表） | 采集全部非回环 IPv4/IPv6；macOS/Windows/Linux 统一实现 |
| 系统 | `hostName`、`os`、`osVersion`、`kernelVersion`、`arch`、`cpuBrand`、`cores`、`memGb`（现有字段补齐） | 复用 `sysinfo` 与现有 netinfo 模块 |
| 运行形态 | `appVersion`、`protocolVersion`、`serviceManager`（`systemd`/`launchd`/`windows-service`/`docker`/`none`）、`capabilities`（如 `lan-presence`、`direct`、`relay`、`secure-enroll`）、`installedAt` | 通用包与桌面端都上报 |
| 调度能力 | `budget`（现有）、`maxConcurrency`、`allowInvite`、`autoAccept` | `budget` 为当前允许的最大并发（受上限/空闲策略约束） |
| 容器 | `container: { engine, containerId? }` | `engine`：`docker` / `kubernetes` / 空；非容器为空 |

### 4.6 展示与搜索

1. **安装摘要**：脚本结束时打印节点编号、主机名、IP、系统/架构、核数/内存/预算、服务状态与常用命令。
2. **本机状态**：`astroman-agent status` / `--json`（含上述字段与邀请、任务状态）。
3. **主控界面**：
   - 在线设备 / 设备池：节点编号首列（可复制）、名称、IP、系统/架构、预算、运行形态、标签；支持按编号/IP/名称/标签搜索；重复实例可见；
   - 节点详情抽屉：身份、网络接口、系统、算力/预算、运行形态、容器、时钟/链路、时间线；
   - 历史任务、报告页、HTML/Excel 导出、一键诊断包同步展示节点编号、IP 列表、系统/运行形态（旧数据缺失显示“未上报”）。
4. **协议与存储**：`NodeFacts` 存于 `cluster_workers.facts_json`（现有列），无需新增桌面端表结构。

---

## 5. 通用包（`astroman-agent`）运行架构

### 5.1 目录与模块

```text
src-tauri/crates/astroman-agent/src/
├─ main.rs          入口：解析子命令
├─ cli.rs           参数解析、帮助、退出码
├─ config.rs        agent.json 加载/保存/校验、加入串解析
├─ token.rs         设备令牌读写（0600 / 环境变量）
├─ daemon.rs        AgentSupervisor：接入、待命、邀请策略、任务编排、重连
├─ transport/
│   ├─ mod.rs       TransportMode 选择
│   ├─ direct.rs    LAN 在线池 / 任务加入直连
│   └─ relay.rs     复用 astroman-cluster relay 适配
├─ admin.rs         本地管理 Socket（JSON 行协议）
├─ status.rs        状态快照（供 status / --json / healthcheck）
├─ idle.rs          空闲设备策略（充电/空闲/时段/并发上限）
└─ logging.rs       结构化日志（stderr/journald；容器 stdout）
```

### 5.2 状态机

```text
unconfigured → enrolling → idle（online，allowInvite 按策略）
                                   ↕ reconnecting（控制面断开自动退避重试）
idle → invited(pending) → joining → preparing → ready → running → done → idle
任何状态 → paused（allowInvite=false，不接新任务；运行中可按配置中止）
任何状态 → error / revoked
一次性任务码：start → claimJob → joining → … → done → 退出
```

关键行为：

- 同一 Agent 进程同时只执行一个任务；收到新邀请且正忙时按现有约定拒绝或标记忙。
- 停止（`stop` / SIGTERM）：向主控/relay 发送中止或离开语义，等待引擎收尾，最长 15 秒后强制退出；Docker `docker stop --time 15` 与 systemd `TimeoutStopSec=15` 一致。
- 网络断开：控制面按现有 8 秒退避重连；任务运行中由现有 relay 隧道续传/宽限期与采样补发逻辑处理；直连模式下断线按主控现有失联逻辑处理（节点标 `lost`，当前不重分配并发）。
- 吊销/踢出：收到拒绝或鉴权失败即断开，并在 `status` 中记录原因；`uninstall --purge` 清理服务、配置、令牌、本地状态。

### 5.3 配置文件

默认路径 `/etc/astroman-agent/agent.json`（目录与文件 0600，root 或指定运行用户）：

```json
{
  "mode": "daemon",
  "transport": "lan",
  "lan": {
    "presencePort": 17803,
    "autoAccept": true,
    "discoverable": true
  },
  "relay": {
    "url": "",
    "tunnelPort": 8443,
    "fingerprint": "",
    "orgId": "",
    "tls": true
  },
  "device": {
    "name": "web-01",
    "labels": ["pool=default"],
    "trustLevel": "owned",
    "maxConcurrency": 2000
  },
  "policy": {
    "idleOnly": false,
    "requireCharging": false,
    "wifiOnly": false,
    "allowedHours": null
  },
  "tokenFile": "/etc/astroman-agent/agent.token",
  "dataDir": "/var/lib/astroman-agent",
  "logLevel": "info"
}
```

- `transport`: `lan`（默认，含在线池与任务加入）/ `relay`。
- LAN 模式不需要任何主控地址：常驻后由主控通过 17803 发现并邀请；任务加入模式由命令行参数提供 `--master` 与 `--code`，不写入长期配置（或写入 `lan.lastMaster` 便于排查）。
- 设备令牌与配置分离；容器可通过 `ASTROMAN_AGENT_TOKEN` 注入，令牌文件 0600 校验，日志不打印令牌。

### 5.4 CLI 命令

| 命令 | 说明 | 关键参数 |
| --- | --- | --- |
| `run --config <path>` | 常驻前台运行（systemd / Docker 入口） | `--lan` 强制 LAN 模式；`--master/--code` 一次性任务加入 |
| `enroll` | 向 relay 登记并保存令牌、写入配置 | `--relay-url`、`--tunnel-port`、`--fingerprint`、`--org`、`--ticket` 或 `--join-string`、`--name`、`--labels`、`--auto-accept`、`--max-concurrency`、`--trust` |
| `join` | 一次性加入 | `--master IP:port --code 123456`（LAN）或 `--request`；`--task <短码>`（relay 任务码）；`--name` |
| `invites` / `accept <id>` / `reject <id>` | 待处理邀请列表与人工确认 | `--json` |
| `pause` / `resume` | 暂停/恢复接受邀请 | — |
| `start` / `stop` / `restart` | 委托系统服务管理器启停（Linux systemd、后续 launchd/Windows 服务）；无服务安装时提示 | — |
| `status [--json] [/ --quiet]` | 查看节点状态；`health` 返回进程/连接健康退出码（Docker HEALTHCHECK 用） | — |
| `logs [-f] [--lines N]` | 查看系统服务日志（Linux journalctl），Docker 用 `docker logs` | — |
| `check` | 校验配置与网络（端口占用、指纹、配置语法） | — |
| `uninstall [--purge]` | 注销并移除服务、二进制（`--purge` 清配置/令牌/状态） | — |

### 5.5 本地管理通道

- Linux/macOS：`/run/astroman-agent.sock`（或 `$XDG_RUNTIME_DIR`，0600），JSON 行协议；仅本机同用户可连。
- Windows 后续使用命名管道。
- 命令：`status`、`invites`、`accept`、`reject`、`pause`、`resume`、`quit`。CLI 的 `invites/accept/pause/status` 优先走该 Socket，服务未运行时读取配置文件给出未运行提示。

### 5.6 空闲设备策略（`idle.rs`）

- 周期 5 秒评估：电量/是否充电（笔记本）、CPU 空闲度、用户活动/空闲时间、网络类型（Wi-Fi/有线/移动）、允许时段、温度/限频（可用时）。
- 结果 `Availability { allow_invite: bool, budget_cap: u32 }`：
  - `allow_invite=false` 时同步心跳/广播字段，主控不会邀请该节点；
  - `budget` 上报取 `min(本机预算, maxConcurrency, budget_cap)`，防止被分配超出设备当前能力的并发。
- 调度器/服务器模式默认始终可用，策略关闭；桌面端（Windows/macOS）与手机端默认启用更保守策略。
- 设备主人可随时暂停并中止当前任务；当前协议不支持运行中动态重分配并发，被收回的节点按现有失联处理并在报告标注不完整。

### 5.7 日志与诊断

- 结构化日志行：时间、级别、模块、`jobId`、`inviteId`、`deviceNo`、消息；禁止输出令牌、环境变量明文、数据池内容。
- `status --json` 字段：状态机状态、传输模式、节点编号/IP/系统/预算、relay 连接状态、当前任务、待处理邀请、最近错误、版本、运行时间。
- 主控调度时间线与一键诊断包已记录节点事件（下发/预检/开跑/失联/中止）；通用包节点的事件来源与桌面端一致，新增 `runtime=headless`、`nodeNo` 展示。

---

## 6. 桌面端（Windows / macOS）作为节点接入

### 6.1 角色与开关

- 桌面端既是主控，也可以作为被调度节点；新增显式总开关「允许本机作为施压节点」：
  - 打开后启动/复用 `LanPresence` 广播在线设备，或按已保存的 relay 参数连接公网设备池；
  - 关闭后停止接受邀请，若正在运行则通知主控并收尾；节点立即下线。
- 复用现有：
  - 局域网 17803 在线设备发现、邀请弹窗、配对码加入；
  - 公网「公网设备池 / 公网接入」连接、加入串、自动重连、设备令牌加密保存；
  - 设置项 `invite_policy`（ask/auto/off）映射为 `autoAccept` 语义，保持现有文案与行为。
- 新增：
  - 任务码输入框 / `astroman://task?...` 深链（阶段 C）；
  - 共享开关、托盘/菜单栏状态（节点编号、当前状态、暂停被调度、结束当前任务）；
  - 可选“开机自启并后台驻留”（不是默认，避免打扰个人设备）。

### 6.2 身份与去重

- 桌面端 `device_id` 不变；增加 `hardwareId` 与 `nodeNo` 上报（采集逻辑与通用包共用同一 `DeviceFacts` 模块）。
- 主控/relay 按 `hardwareId` 识别同机重复实例，见 §4.4；桌面端界面显示自己的节点编号，便于与主控列表核对。

### 6.3 界面改动点

- `src/views/Cluster.vue`：
  - 新增「本机共享节点」卡片：开关、节点编号、在线状态、允许邀请策略、当前任务、停止本机共享；
  - 在线设备/设备池表格增加：节点编号（可复制）、运行形态、系统/架构、IP、标签、搜索；
  - 节点详情抽屉同步新增字段；重复实例提示；
  - 公网任务弹窗新增「生成任务码」与复制命令。
- 托盘菜单：显示共享状态与编号，提供暂停/恢复、打开集群页、退出。
- 注意：所有样式使用项目统一 `--fm-*` 变量，不硬编码颜色（项目样式门禁）。

---

## 7. 核心解耦与宿主抽象

### 7.1 现有耦合点

| 位置 | 现状 | 目标 |
| --- | --- | --- |
| `services/cluster/host.rs` | `ClusterApp::try_state() -> tauri::State<AppState>`；`emit_*` | 拆为 `AgentHost`（事件/状态）与 `StressContext`（运行能力） |
| `services/cluster/client.rs` | `connect(pool, app: AppHandle, payload)`；`run_slave` 用 `tauri::async_runtime::spawn`；`prepare_local` 用 `&AppState` + `DbPool` | `connect_with(host: Arc<dyn AgentHost>, payload)`；核心用 `tokio::spawn`；准备流程只依赖 `&dyn StressContext` |
| `services/cluster/relay/agent.rs` | `connect/accept_and_join` 持 `Option<tauri::AppHandle>` 与 `DbPool`；事件用 `Emitter` | 接收 `Arc<dyn AgentHost>`；事件通过 host 输出 |
| `commands/stress.rs` | 引擎与 Tauri 命令、`AppState`、SQLite 同处一个文件 | 引擎部分抽出到 `astroman-engine`，准备入口改吃 `&dyn StressContext` |
| `presence.rs` | 全局 `OnceLock` 静态状态 + `AppHandle` + 线程 | 抽为实例化 `LanPresence`，事件/查询通过 host；桌面端保持原有事件名与行为 |

### 7.2 `StressContext`（替代 `&AppState`）

```rust
pub trait StressContext: Send + Sync {
    fn os_env_allow(&self) -> String;
    fn stress_limits(&self) -> (u32, u32);
    fn budget(&self) -> ConcurrencyBudget;
    fn is_capacity_running(&self) -> bool;
    fn latest_capacity(&self) -> Option<CapacityResult>;
    fn http_client(
        &self,
        insecure: bool,
        timeout_ms: u64,
        follow_redirects: bool,
        proxy: Option<&str>,
    ) -> Result<reqwest::Client, String>;
    /// 本机环境解析：桌面端查 SQLite；通用包无本机项目库，返回空并标明无环境
    fn local_env(&self, name: Option<&str>) -> Result<LocalEnvVars, String>;
    /// 池运行期：有 poolSlices 时用主控切片；无切片且存在绑定时返回明确错误
    fn pool_runtime(
        &self,
        config: &StressConfig,
        relay: Option<Arc<dyn PoolRefreshRelay>>,
    ) -> Result<Option<Arc<PoolRuntime>>, String>;
    /// 同主机其他任务（桌面端同目标冲突检查）；通用包返回空
    fn same_host_others(&self, target_key: &str) -> Vec<String>;
}
```

- 桌面实现 `AppStateContext<'a>(&'a AppState)`：行为与当前完全一致。
- 通用包实现 `HeadlessContext`：`os_env_allow` 默认空、`stress_limits` 由 `maxConcurrency` 推导、`budget` 为 `min(本机预算, maxConcurrency)`、`local_env` 返回空、`pool_runtime` 仅允许使用主控下发的加密切片、`same_host_others` 为空。
- 迁移时先以包装层运行现有测试，确认桌面端所有场景行为回归为零。

### 7.3 `AgentHost`

```rust
pub trait AgentHost: Send + Sync + 'static {
    fn emit_slave(&self, snapshot: ClusterSlaveSnapshot);
    fn emit_relay_event(&self, event: serde_json::Value);
    fn context(&self) -> Arc<dyn StressContext>;
    /// 可选：任务/邀请状态变更回调（通用包写日志/管理 Socket；桌面端发 Tauri 事件）
    fn on_agent_event(&self, event: AgentEvent);
}
```

- 桌面端 `impl AgentHost for AppHandle`：`emit_slave` → 原 `cluster:slave` 事件；`emit_relay_event` → 原 `cluster:relay-agent` / `cluster:relay-invite` 事件；`context()` 返回 `AppStateContext`。
- 通用包 `impl AgentHost`：更新状态快照、写结构化日志、广播给管理 Socket。

### 7.4 `ClusterSlave` / `RelayAgentClient` 接口调整

- `ClusterSlave::connect_with(host: Arc<dyn AgentHost>, payload)`：不再接收 `DbPool`；桌面端历史落库改由 host 可选钩子实现（`on_slave_history`）。
- `RelayAgentClient::connect(host, payload, device)`、`accept_and_join(host, slave, invite_id, node_name)`：移除 `AppHandle` / `DbPool` 参数。
- 核心 crate 内部替换 `tauri::async_runtime::spawn` 为 `tokio::spawn`；桌面端 Tauri runtime 本身基于 Tokio，保持兼容。
- LAN presence 抽成 `LanPresence::new(host)`，提供 `start(config)`、`stop()`、`status()`、`list_peers()`、`respond(request_id, accept)`；桌面端现有 Tauri 命令改为薄包装调用它，事件名与数据结构保持不变。

### 7.5 迁移兼容策略

- 桌面端旧模块路径保留：`services/cluster/protocol.rs` 等改为 `pub use astroman_proto::...`；`commands/stress.rs` 命令函数保留，内部调用抽取后的引擎函数。
- 分步提交：先建 crate 与重导出，再逐个迁移 `protocol → cluster → engine`，每一步 `cargo test --lib`、`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check --all`、前端 `vitest` 与构建保持通过。

---

## 8. 协议与 relay/主控扩展

### 8.1 集群协议扩展（设计期 v3：仅新增可选字段，不升版本）

- `HelloPayload`、`HelloAckPayload`、`NodeFacts`、`PeerBeacon`、`DiscoveredPeer`、relay `AgentDevice` 增加：`hardwareId`、`nodeNo`、`runtime`、`trustLevel`、`interfaces`、`gateway`、`cpuBrand`、`container`、`serviceManager`、`capabilities`、`maxConcurrency`、`autoAccept` 等（均为可选字段，旧端缺省为空/默认值）。
- 旧桌面端升级后自动上报新字段；新主控对旧节点显示“未上报”，不报错、不阻塞调度。
- 现有 `HelloPayload` 的 `nodeFacts / poolColumns / poolCrypto / clockRecheck / urlStats` 等能力位保持不变。

> 现状（2026-12）：当前主从协议为 v4，主从必须同版本（旧节点在 Hello 阶段被拒绝）；上面“旧端缺省、继续可调度”为设计期 v3 的语义。通用包与桌面端请同版本部署。

### 8.2 relay 控制协议（v1 内新增命令）

| 消息 | 发起方 | 请求字段 | 响应/事件 |
| --- | --- | --- | --- |
| `job.code.create` | master | `reqId, jobId, ttlSec?, maxUses?` | `job.code.created`: `{jobId, code, expiresAt, maxUses}` |
| `job.code.revoke` | master | `reqId, jobId, code?` | `job.code.revoked` |
| `agent.claimJob` | agent（未登记） | `reqId, code, orgId?, device:{deviceId,name,labels,os,arch,cores,memGb,budget,version,caps,runtime,trustLevel,hardwareId,nodeNo}` | `agent.claimed`: `{orgId, deviceId, deviceToken}`；随后按现有 `job.tunnel.ticket` 事件推送隧道票据，并向主控发 `invite.responded` |

- 复用现有错误码：`E_AUTH`（无效/已用/过期）、`E_LIMIT`（超限）、`E_NOT_FOUND`（任务不存在）、`E_INVITE_EXPIRED`、`E_BUSY`；错误信息明确区分“已过期 / 已使用 / 已撤销”。
- 短码只存哈希（SHA-256），日志与面板不明文展示；`agent.claimJob` 按来源 IP 限速并纳入现有认证失败计数。
- `agent.enroll` 现有参数中设备对象扩展新字段（`runtime/trustLevel/hardwareId/nodeNo/...`），写入设备记录（新增列或 `extras_json`，带迁移默认值）。
- relay 设备表迁移（SQLite `ALTER TABLE ... ADD COLUMN` 幂等）：
  - `devices.runtime TEXT DEFAULT 'desktop'`
  - `devices.trust_level TEXT DEFAULT 'owned'`
  - `devices.hardware_id TEXT`
  - `devices.node_no TEXT`
  - `devices.ephemeral INTEGER DEFAULT 0`
  - 新增 `job_codes` 表（见 §3.5）。
- 会话/隧道/邀请/审计/指标现有逻辑不变；清理任务补充清理过期 `job_codes` 与 ephemeral 设备。

### 8.3 主控侧改动

- `RelayClient` 新增 `job_task_code_create / job_task_code_revoke`；Tauri 命令与前端 API 增加对应方法；事件处理增加 `job.code.*`。
- 传输直连（`DirectTransport`）不经过 relay；主控已有局域网配对、在线设备邀请、审批、时钟对齐与调度逻辑不改。
- 设备池/在线设备/节点详情/历史/报告/导出增加 `nodeNo`、`runtime`、`trustLevel`、`interfaces`、`container` 等展示。
- **借用设备敏感数据闸门**：主控在 `prepare` 组装前检查所有参与节点 `trustLevel`：
  - 若存在 `borrowed` 节点，且任务包含加密下发内容（环境变量/secret/Cookie/数据池切片非空），默认拒绝并返回错误码 `E_BORROWED_SENSITIVE`；
  - 任务配置新增可选开关 `allowBorrowedSensitive`（默认 false），前端需显式勾选并提示风险后才放行；
  - 目标白名单（默认拒绝）继续在主控创建公网任务前强制校验。

---

## 9. 分发、安装与启停

### 9.1 分发目录与清单

分发站与 relay 解耦；纯局域网/内网可放任意 HTTP 服务器或共享目录，公网可用独立域名/CDN，内网可用离线包。目录结构约定：

```text
/agent-dist/
├─ manifest.json
├─ install.sh
├─ astroman-agent-<version>-linux-x86_64.tar.gz
├─ astroman-agent-<version>-linux-x86_64.tar.gz.sha256
└─ （后续：windows-x86_64.zip、macos-universal.tar.gz、android.apk）
```

`manifest.json` 示例：

```json
{
  "schema": 1,
  "latest": "2.1.0",
  "minSupported": "2.0.1",
  "platforms": {
    "linux-x86_64": {
      "file": "astroman-agent-2.1.0-linux-x86_64.tar.gz",
      "sha256": "<64 hex>",
      "size": 12345678
    }
  },
  "docker": {
    "image": "registry.example.com/astroman-agent:2.1.0",
    "digest": "sha256:<...>"
  }
}
```

### 9.2 一行安装脚本 `install.sh`

原则：一条命令全自动完成，不需要用户理解 systemd / Docker；参数不全才提示；重复执行幂等。

支持模式与参数：

| 参数 | 说明 |
| --- | --- |
| `--lan`（默认） | 安装并启动 LAN 在线池常驻服务；无需主控地址 |
| `--master <ip:port> --code <6位>` | LAN 任务加入（默认一次性前台运行或 `--service` 常驻等待下次任务） |
| `--request` | LAN 审批模式申请加入（配合 `--master`） |
| `--code '<astroman://relay?...>'` 或 `--relay-url/--tunnel-port/--fingerprint/--org/--ticket` | relay 常驻服务 |
| `--task <短码>` | relay 一次性任务码，跑完退出（阶段 C） |
| `--auto-accept` | 自动接受邀请（默认已开启，保留该参数用于兼容显式写法） |
| `--name <名称>`、`--labels a,b`、`--trust owned\|borrowed` | 设备身份信息 |
| `--max-concurrency <N>` | 并发硬上限 |
| `--version <版本>`、`--mirror <URL>`、`--offline <本地包>` | 版本固定、内网镜像、离线安装 |
| `--service` / `--no-service`、`--no-start`、`--open-firewall` | 是否注册并启动系统服务、是否自动放行端口 |

脚本流程：

1. 校验 root / sudo（系统服务模式）并识别 OS / 架构；
2. 解析参数与版本（从 manifest 或 `--version`）；
3. 下载 tar.gz 与 sha256，校验失败即退出并给出明确错误；支持本地离线文件；
4. 解压到 `/opt/astroman-agent/`，校验 `astroman-agent --version` 可执行；
5. 生成 `/etc/astroman-agent/agent.json`（不覆盖已有配置，除非 `--force`）；
6. 需要时调用 `astroman-agent enroll` 获取并保存令牌（relay 模式）；
7. 安装 `/etc/systemd/system/astroman-agent.service`（若系统使用 systemd），`systemctl daemon-reload && enable --now astroman-agent`；Docker 场景由容器策略管理；
8. 自检：调用 `astroman-agent health` 等待服务就绪；失败输出最近日志摘要；
9. 打印摘要块（见 §9.3），并提示主控侧查看位置与常用命令。

默认不自动修改主机防火墙；`--open-firewall` 才调用 `ufw/firewalld` 放行必要端口（LAN：UDP/TCP 17803；relay 模式按现有约定）。

### 9.3 安装摘要输出

```text
AstroMan 施压节点已接入
  节点编号：AST-7K2M9Q
  主机名  ：web-01   内网 IP：192.168.1.20（eth0）
  系统    ：Ubuntu 22.04 / x86_64   8 核 / 16 GB   并发预算 4096
  运行模式：局域网待命（无需 relay，已开启自动接受）
  服务状态：运行中，开机自启
  常用命令：astroman-agent stop | start | restart | status | logs | uninstall
  主控侧  ：打开「分布式压测 → 在线设备」即可看到，邀请后接入
```

### 9.4 systemd 单元

```ini
[Unit]
Description=AstroMan Load Agent
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
ExecStart=/opt/astroman-agent/astroman-agent run --config /etc/astroman-agent/agent.json
Restart=always
RestartSec=3
KillSignal=SIGTERM
TimeoutStopSec=15
RuntimeDirectory=astroman-agent
RuntimeDirectoryMode=0750
NoNewPrivileges=true
PrivateTmp=true

[Install]
WantedBy=multi-user.target
```

- 运行用户默认为执行安装的登录用户（与 relay 既有约定一致，不新建系统用户；`--user` 可指定已有用户）。
- 服务停止时触发优雅收尾；配置文件属主与权限 0600。
- `astroman-agent start|stop|restart|status|logs|uninstall` 统一封装 `systemctl`，用户不必记原生命令。

### 9.5 Docker 形态

- 镜像：`deploy/agent/Dockerfile`，基础 `debian:bookworm-slim` 或 `scratch`+必要 CA 证书；入口 `astroman-agent run`。
- 环境变量（与配置对应）：`ASTROMAN_MODE=run|join`、`ASTROMAN_TRANSPORT=lan|relay`、`ASTROMAN_LAN=1`、`ASTROMAN_AUTO_ACCEPT`、`ASTROMAN_NAME`、`ASTROMAN_LABELS`、`ASTROMAN_MAX_CONCURRENCY`、`ASTROMAN_TRUST`、`ASTROMAN_RELAY_URL`、`ASTROMAN_TUNNEL_PORT`、`ASTROMAN_FINGERPRINT`、`ASTROMAN_ORG_ID`、`ASTROMAN_TICKET`、`ASTROMAN_TASK_CODE`、`ASTROMAN_DEVICE_ID`；或挂载 `/etc/astroman-agent/agent.json`。
- 示例运行：

```bash
docker run -d --name astroman-agent \
  --restart unless-stopped \
  --network host \
  --stop-timeout 15 \
  -e ASTROMAN_LAN=1 -e ASTROMAN_AUTO_ACCEPT=1 -e ASTROMAN_NAME=web-01 \
  -v astroman-agent-data:/var/lib/astroman-agent \
  <镜像>
```

- 启停复用 `docker stop / start / restart / rm`；`SIGTERM` 转发为优雅收尾；`HEALTHCHECK CMD ["/opt/astroman-agent/astroman-agent","health"]`；日志到 stdout。
- `--network host`：LAN 在线池广播/邀请与真实内网 IP 采集需要；仅 relay 模式可不使用 host 网络；Docker Desktop（macOS/Windows）host 网络行为受限，LAN 模式优先在 Linux 主机或虚拟机中使用。
- 持久化：`device-id`、令牌放卷 `/var/lib/astroman-agent`，或显式传 `ASTROMAN_DEVICE_ID`、挂载宿主 `/etc/machine-id`，避免重建容器编号变化。
- 一次性任务码：`docker run --rm ... --task <code>`，任务结束容器退出。

### 9.6 Windows 安装与启停脚本设计（阶段 C）

#### 9.6.1 产物与安装形态

- 产物：`astroman-agent-<version>-windows-x86_64.zip`（内含 `astroman-agent.exe`）+ 静态站 `install.ps1`、`install.cmd`。
- 两种安装形态，脚本按权限自动选择或显式指定：

| 形态 | 触发条件 | 二进制目录 | 配置 / 令牌 / 数据 | 启动方式 |
| --- | --- | --- | --- | --- |
| 服务模式（默认，管理员） | 管理员 PowerShell / `-Service` | `%ProgramFiles%\AstroMan Agent\` | `%ProgramData%\AstroMan\Agent\{agent.json, agent.token, data, logs}\` | Windows 服务 `AstroManAgent`（SCM），开机自启，无需登录桌面 |
| 用户模式（无管理员） | `-UserMode` 或非管理员运行 | `%LOCALAPPDATA%\AstroMan\Agent\` | `%LOCALAPPDATA%\AstroMan\Agent\{agent.json, agent.token, data, logs}\` | 登录时计划任务 / 启动项拉起后台进程，托盘可选 |

- 桌面端 AstroMan（现有 NSIS 安装包）：作为节点使用「共享本机作为施压节点」开关，由桌面端内置托盘与本机守护逻辑管理，不需要再装通用包；可选「开机自启并后台驻留」（计划任务/启动项）默认关闭。
- 权限：服务模式目录 ACL 仅允许 `Administrators`、`SYSTEM` 与运行账户访问；用户模式仅当前用户；令牌优先用 DPAPI（服务模式 `LocalMachine`、用户模式 `CurrentUser`）加密落盘，日志不打印令牌。

#### 9.6.2 一行安装命令

提供两种等价入口（脚本不交互，参数不全才提示）：

```powershell
# PowerShell 入口
$u="https://get.example.com/agent/install.ps1"; $f="$env:TEMP\astroman-agent-install.ps1"; \
  Invoke-WebRequest $u -UseBasicParsing -OutFile $f; & $f -Lan -AutoAccept -Name "web-01"
```

```bat
:: CMD 包装入口（脚本内部执行 PowerShell，免去用户拼命令）
curl -fsSL https://get.example.com/agent/install.cmd -o %TEMP%\agent-install.cmd && %TEMP%\agent-install.cmd --lan --auto-accept --name web-01
```

`install.ps1` 参数（大小写不敏感，与 Linux 脚本语义一致）：

| 参数 | 说明 |
| --- | --- |
| `-Lan`（默认） | 局域网在线池常驻（17803 presence） |
| `-Master <ip:port> -Code <6位>` / `-Request` | 局域网任务加入 / 审批模式加入 |
| `-RelayUrl/-TunnelPort/-Fingerprint/-Org/-Ticket/-JoinString` | relay 常驻（阶段 C） |
| `-Task <短码>` | relay 一次性任务码，跑完退出 |
| `-AutoAccept` | 自动接受邀请（默认已开启，保留该参数用于兼容显式写法） |
| `-Name <名称>`、`-Labels a,b`、`-Trust owned / borrowed`、`-MaxConcurrency <N>` | 设备身份与资源约束 |
| `-Version <版本>`、`-Mirror <URL>`、`-Offline <zip 路径>` | 版本固定、内网镜像、离线安装 |
| `-UserMode`、`-NoService`、`-NoStart`、`-OpenFirewall`、`-Force`、`-Uninstall`、`-Purge` | 安装形态、启停、防火墙、覆盖配置、卸载 |

脚本流程：检测管理员权限与 CPU 架构（x64/arm64）→ 获取 manifest 或指定版本 → `Invoke-WebRequest` 下载 zip → `Get-FileHash -Algorithm SHA256` 校验（失败即退出）→ `Expand-Archive` 解压到安装目录 → 执行 `astroman-agent.exe --version` 验证 → 创建目录与 ACL、写 `agent.json`（不覆盖已有配置，除非 `-Force`）→ relay 模式执行 `enroll` → 注册 Windows 服务或登录计划任务 → 启动 → 调用 `astroman-agent.exe health` 自检 → 以 UTF-8 输出摘要块（与 §9.3 字段一致）。

#### 9.6.3 Windows 服务实现与启停命令

- 二进制新增服务入口：`astroman-agent.exe run --service --config <path>`，实现 SCM 服务分发器（Rust 侧使用 `windows-service` crate 或项目已依赖的 `windows-sys` 调 `StartServiceCtrlDispatcherW` / `ServiceMain` / `ServiceCtrlHandlerEx`）；普通前台运行为 `astroman-agent.exe run --config <path>`。
- 安装脚本注册（等价命令，脚本用 API/sc.exe 均可）：

```powershell
sc.exe create AstroManAgent binPath= "\"C:\Program Files\AstroMan Agent\astroman-agent.exe\" run --service --config \"C:\ProgramData\AstroMan\Agent\agent.json\"" start= auto DisplayName= "AstroMan Load Agent"
sc.exe description AstroManAgent "AstroMan 分布式压测施压节点"
sc.exe failure AstroManAgent reset= 86400 actions= restart/5000/restart/5000/restart/10000
sc.exe start AstroManAgent
```

- 优雅停止：收到 SCM `SERVICE_CONTROL_STOP` → 上报 `SERVICE_STOP_PENDING` → 通知任务执行器向上级发送中止/离开（与 Linux SIGTERM 语义一致）→ 等待收尾（最长 10 秒）→ 退出并上报 `SERVICE_STOPPED`。`SERVICE_CONTROL_SHUTDOWN` 同样处理；异常崩溃由 SCM 恢复策略 5 秒后重启。
- 用户模式无 SCM：`astroman-agent.exe stop/restart/status` 通过命名管道 `\\.\pipe\astroman-agent-user-<用户SID>`（ACL 仅当前用户）发送 `pause/resume/stop/status/quit`，与 Linux/macOS 的本地管理 Socket 对应；`start` 通过已注册的登录计划任务启动（`schtasks /Run /TN "AstroMan Agent"`）或分离进程拉起；日志写 `%LOCALAPPDATA%\AstroMan\Agent\logs\agent.log`，`astroman-agent logs` 读取尾部。
- 统一 CLI 映射：

| 命令 | 服务模式 | 用户模式 |
| --- | --- | --- |
| `astroman-agent start` | `OpenService/StartService`（等待 `RUNNING`，超时 20s） | `schtasks /Run` 或拉起后台进程 |
| `astroman-agent stop` | `ControlService(STOP)` 等待 `STOPPED`（超时 20s） | 命名管道发送 `quit`，等待进程退出 |
| `astroman-agent restart` | stop + start | 命名管道 stop，再计划任务启动 |
| `astroman-agent status [--json]` | SCM 状态 + 本机管理通道状态 | 命名管道状态 + PID/日志 |
| `astroman-agent logs [-f]` | 读取 `%ProgramData%\AstroMan\Agent\logs\agent.log`（并写 Windows 事件日志） | 读取用户目录日志 |
| `astroman-agent uninstall [--purge]` | stop → `sc.exe delete AstroManAgent` → 删除二进制/计划任务/本机配置（`--purge` 清令牌与数据） | 删除计划任务/启动项与用户目录（`--purge` 清令牌与数据） |

- 防火墙：`-OpenFirewall` 时执行等价规则（默认只提示、不修改系统防火墙）：

```powershell
New-NetFirewallRule -DisplayName "AstroMan Agent LAN" -Direction Inbound -Protocol TCP -LocalPort 17803 -Action Allow
New-NetFirewallRule -DisplayName "AstroMan Agent LAN UDP" -Direction Inbound -Protocol UDP -LocalPort 17803 -Action Allow
```

  未预置规则时首次监听 Windows 会弹出防火墙提示，用户在提示中允许亦可。卸载时仅删除由脚本创建的规则名，不触碰其他规则。

- 签名与分发：正式发布对 `astroman-agent.exe` 做 Authenticode 签名并带时间戳，降低 SmartScreen 拦截；manifest 中提供 sha256，脚本校验通过才执行；`install.cmd` 仅调用同一目录下载的 `install.ps1`，不内嵌长逻辑。

### 9.7 macOS 安装与启停脚本设计（阶段 C）

#### 9.7.1 产物与安装形态

- 产物：`astroman-agent-<version>-macos-universal.tar.gz`（`lipo` 合并 x86_64 + arm64，与桌面端 universal 构建方式一致）；发布前做 Developer ID 签名 + notarize；脚本用 `codesign --verify --deep --strict --verbose=2` 校验，未签名/校验失败给出明确警告或拒绝（`--allow-unsigned` 仅开发用）。
- 两种形态：

| 形态 | 触发条件 | 配置文件 / 令牌 / 数据 | 启动方式 |
| --- | --- | --- | --- |
| LaunchDaemon（默认，sudo） | root 运行 / `--service` | `/Library/Application Support/AstroManAgent/{agent.json, agent.token, data, logs}`；二进制 `/usr/local/bin/astroman-agent` | `/Library/LaunchDaemons/com.astroman.agent.plist`，开机启动、无需登录 |
| LaunchAgent（个人闲置 Mac，`--user`） | 非 root 运行 / `--user` | `~/Library/Application Support/AstroManAgent/...`；二进制放安装目录或 `~/.local/bin` | `~/Library/LaunchAgents/com.astroman.agent.plist`，登录后启动 |

- LaunchDaemon 运行用户：默认写入执行 `sudo` 的登录用户（不新建系统用户，沿用 relay 约定），`--user-name` 可指定已有用户；配置、令牌、日志属主为该用户且权限 0600/0700。LaunchAgent 以当前用户运行。
- 桌面端 AstroMan（现有 dmg 应用）：通过「共享本机作为施压节点」开关作为节点，菜单栏/托盘展示编号与状态；可选「登录时启动」（登录项/LaunchAgent）默认关闭；无需单独部署通用包。

#### 9.7.2 安装脚本

- 与 Linux 共用 `install.sh`，检测 `uname -s = Darwin` 后走 macOS 分支；参数与 §9.2 一致（`--lan / --master / --code / --request / --relay-url / --join-string / --task / --auto-accept / --name / --labels / --trust / --max-concurrency / --version / --mirror / --offline / --service / --user / --no-start / --open-firewall / --uninstall / --purge / --force`）。
- 流程：检测架构（`uname -m`，universal 包两架构通用）→ 下载 tar.gz → `shasum -a 256` 校验 → 解压到临时目录 → `codesign --verify` → 安装二进制到 `/usr/local/bin`（用户模式：`~/Library/Application Support/AstroManAgent/bin` 并提示 PATH）→ 写配置（0600）→ relay 模式执行 `enroll` → 安装 plist（`launchctl bootstrap system ...` 或 `launchctl bootstrap gui/$UID ...`）→ `astroman-agent health` 自检 → 打印摘要块。
- 防火墙：macOS 应用防火墙在首次监听入站（TCP/UDP 17803）时由系统弹窗允许；`--open-firewall` 可尝试 `socketfilterfw --add <binary>`，默认不修改系统设置，仅输出提示。
- 注意：通过浏览器下载的 tar.gz 可能带 `com.apple.quarantine`，脚本安装前可提示或校验签名后处理；`curl` 下载通常不带隔离属性；Apple Silicon 要求二进制至少 ad-hoc 签名。

#### 9.7.3 launchd 单元与启停命令

LaunchDaemon plist 模板（LaunchAgent 仅路径与 `UserName` 不同）：

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>com.astroman.agent</string>
  <key>ProgramArguments</key>
  <array>
    <string>/usr/local/bin/astroman-agent</string>
    <string>run</string>
    <string>--config</string>
    <string>/Library/Application Support/AstroManAgent/agent.json</string>
  </array>
  <key>UserName</key><string>__RUN_USER__</string>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key>
  <dict><key>SuccessfulExit</key><false/></dict>
  <key>ThrottleInterval</key><integer>5</integer>
  <key>ExitTimeOut</key><integer>15</integer>
  <key>ProcessType</key><string>Background</string>
  <key>StandardOutPath</key><string>/Library/Logs/AstroManAgent/agent.out.log</string>
  <key>StandardErrorPath</key><string>/Library/Logs/AstroManAgent/agent.err.log</string>
</dict>
</plist>
```

- `KeepAlive.SuccessfulExit=false`：异常退出自动拉起；`launchctl bootout` 主动停止不会被重启；`ExitTimeOut=15` 与 Linux/Windows 的优雅退出上限一致（SIGTERM 后 15 秒仍未退出则 SIGKILL）。
- 管理 Socket：daemon 模式使用 `/var/run/astroman-agent.sock`（LaunchDaemon，0600，属主为运行用户）或 `$TMPDIR/astroman-agent.sock`（LaunchAgent），`astroman-agent` CLI 通过它读取状态与执行 `invites/accept/pause/stop`。
- 统一 CLI 映射（现代 `launchctl bootstrap/bootout/kickstart` 优先，旧版本回退 `launchctl load/unload`）：

| 命令 | 行为 |
| --- | --- |
| `astroman-agent start` | `launchctl enable` + `launchctl bootstrap system /Library/LaunchDaemons/com.astroman.agent.plist`（已加载则 `kickstart -k`） |
| `astroman-agent stop` | `launchctl bootout system/com.astroman.agent`（发送 SIGTERM，等待进程退出；超时可 `kill` 兜底并提示） |
| `astroman-agent restart` | `stop` + `start`，或 `launchctl kickstart -k system/com.astroman.agent` |
| `astroman-agent status [--json]` | `launchctl print system/com.astroman.agent` 解析状态 + 管理 Socket 的 `status` |
| `astroman-agent logs [-f]` | 读取 `/Library/Logs/AstroManAgent/agent.out.log` / `agent.err.log`（用户模式读 `~/Library/Logs/AstroManAgent/`） |
| `astroman-agent uninstall [--purge]` | `bootout` → 删除 plist → 删除二进制与防火墙提示项 → 清理配置/数据（`--purge` 清令牌、日志、数据） |

- 用户模式（LaunchAgent）使用 `launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/com.astroman.agent.plist`、`launchctl bootout gui/$(id -u)/com.astroman.agent`，`astroman-agent` 自动检测当前上下文选择 `system` 或 `gui/<uid>`。

#### 9.7.4 移动端（阶段 D）

- Android 原生 App 内嵌 Rust 核心，前台服务 + 唤醒锁 + 常驻通知，扫码/深链接入（LAN 同 Wi-Fi 或 relay），自报低并发上限（如 5–20），仅 Wi-Fi 与充电时可被邀请；启动/停止由 App 内按钮与系统通知控制。
- iOS 前台 App 内嵌核心，仅短时有限能力（亮屏、低并发），不承诺后台常驻；生命周期跟随 App 前后台切换。详见 §11.5。

### 9.8 端口与防火墙清单（LAN 直连）

| 方向 | 端口/协议 | 用途 |
| --- | --- | --- |
| Agent 出站到主控 | TCP 17801–17860（默认 17801） | 集群 WebSocket 直连（任务加入/邀请接受后） |
| 同网段广播 | UDP 17803 | 在线设备在场广播（多播 239.255.77.89 + 广播） |
| 主控邀请 Agent | TCP 17803（Agent 入站） | 邀请监听；接受后 Agent 再出站连主控任务端口 |
| 主控入站 | TCP 17801–17860、UDP/TCP 17803 | 任务监听与在线发现 |

- JetBrains/云主机默认安全组需按上表放行；安装脚本负责检测并提示，不默认修改防火墙。
- 主控只监听私网/回环地址（沿用现有 `is_private` 约束）；在线发现只接受私网来源。

---

## 10. 安全设计

1. **接入授权**
   - LAN 在线池：邀请令牌一次性、绑定任务/设备号/来源 IP、120 秒过期、每 IP 限速；设备侧默认自动接受，可设 `policy.autoAccept=false` 或 `ASTROMAN_AGENT_MANUAL_ACCEPT=1` 改回人工确认；
   - LAN 任务加入：6 位配对码单次、5 分钟（可调 1 分钟–1 小时），审批模式；`joinMode=relay` 仅允许来自回环隧道的连接，已有防护保留；
   - Relay：登记票据一次性/可撤销/TTL；设备令牌加密保存于桌面端、文件 0600 保存于通用包；支持吊销与强制下线（级联关闭隧道并断开 Agent）；
   - 任务码：单次/短 TTL/可撤销/按来源限速，只存哈希，任务结束自动清理临时设备。
2. **传输安全**
   - relay 连接必须 TLS（非回环地址禁用明文）；自签证书必须提供 SHA-256 指纹（现有 `tls.rs` 强制）；主控首次信任固化指纹，变化即拒绝；
   - LAN 直连保持内网 WebSocket 明文（与现有一致），集群端口只接受私网/回环来源；Environment/Cookie/池仍用 X25519 + AES-GCM 加密下发；如需局域网加密传输列为后续项（wss）。
   - 架构边界：relay 是 TLS 终止点，可见隧道字节；敏感数据加密依赖业务侧 EnvBundle，文档持续标注（SEC-08）。
3. **借用设备与数据边界**
   - `trustLevel=borrowed` 节点默认禁止接收敏感环境变量/Cookie/数据池（主控强制校验 `E_BORROWED_SENSITIVE`）；
   - 设备上报信息只包含设备/系统/网络元数据，不采集环境变量、令牌、业务数据；采集清单在文档与界面可见。
4. **分发供应链**
   - 分发站必须 HTTPS 正规证书；manifest 提供 sha256；脚本校验失败即终止；支持 `--version` 固定版本、`--mirror` 内网镜像；后续阶段增加二进制签名校验（minisign/cosign）与自动升级最低版本门禁。
   - 脚本不静默修改主机防火墙，不执行远程脚本拼接，所有下载校验后再安装。
5. **权限与隔离**
   - Agent 以非特权运行用户运行（不创建系统用户；由安装参数指定已有用户或 sudo 登录用户）；systemd 加固项（`NoNewPrivileges`、`PrivateTmp`）；Docker 非 root 用户运行、只读根文件系统支持；
   - 安装/卸载路径固定且可审计；令牌与配置目录 0600；日志脱敏，不输出令牌/变量明文/池内容。
6. **资源防滥用**
   - `--max-concurrency` 为硬上限，上报预算取 min；主控并发分配仍在预算内校验；
   - 设备主人可随时暂停/中止；空闲策略在不可用时把 allowInvite 置 false；
   - 临时任务码与 ephemeral 设备在任务关闭/过期后回收，避免设备池残留。
7. **主控侧**
   - 页面、HTML/Excel 导出、AI 上下文继续不返回敏感发明文；目标白名单默认拒绝适用于公网任务；调度审计 `cluster_audit` 记录任务/邀请/白名单/信任变化，relay 侧审计记录 `device.enrolled / job.code.* / ticket.revoked` 等。

---

## 11. 平台与边界

### 11.1 Linux 服务器 / 虚拟机（一期）

- 单文件二进制 + systemd；支持 x86_64，后续 arm64；静态/最小运行库构建（必要时 musl 或 vendored TLS，CI 检查 `ldd`）。
- 全自动安装、启停、日志、卸载、开机自启、断线自动重连。

### 11.2 Docker（一期后段/二期）

- 同一二进制镜像；健康检查、信号优雅退出、重启策略、环境变量/挂载配置、卷持久化身份；LAN 模式建议 `--network host`；relay 模式无需 host 网络。
- 后续 K8s：Job（一次性任务码）与 Deployment/DaemonSet（常驻池），沿用同一镜像与环境变量约定。

### 11.3 Windows 客户端（桌面端已有 + 通用包后续）

- 现有桌面端安装包安装后即可作为节点（共享开关）；后续提供便携 exe 与 Windows 服务封装、PowerShell 安装脚本；注意代码签名与 SmartScreen 提示。
- 托盘展示节点编号与状态、暂停/结束/退出控制。

### 11.4 macOS 客户端

- 现有桌面端作为节点；后续通用包通过 launchd 常驻与菜单栏壳；电池/发热策略默认更保守。

### 11.5 手机端（后续阶段）

- Android 优先：原生 App 内嵌 Rust 核心，前台服务 + 唤醒锁 + 常驻通知，扫码/深链一键接入（LAN 同 Wi-Fi 或 relay），自报低并发上限（如 5–20），仅 Wi-Fi 与充电时可被邀请；
- iOS 限制：无长期后台执行通道，仅前台 App 短时有限能力（亮屏、低并发），不作为常驻生产能力承诺；上架需注意审核政策；
- 手机节点在报告与设备池单独标注运行形态/网络类型（移动网络 vs Wi-Fi），避免与服务器节点容量混算；后台不可用或切网络时按现有失联逻辑处理。

---

## 12. 兼容性与迁移

| 对象 | 兼容策略 |
| --- | --- |
| 主从协议 | 设计期为 v3（新增可选字段、旧节点可继续调度）；当前实现为 v4（池数据分块下发，主从必须同版本，旧从节点会被拒绝）。通用包与桌面端需同版本混用 |
| 桌面端 `device_id` / 已保存 relay 令牌 | 不替换；新增 `hardwareId` / `nodeNo` 并行，不破坏既有绑定 |
| Desktop SQLite | 无新表/新列要求；`NodeFacts` 新增字段落在 `cluster_workers.facts_json` |
| relay store | 幂等 `ALTER TABLE` 增加可选列与 `job_codes` 表；旧数据按默认值 `desktop` / `owned` 处理；`relay/CONTRACT.md` 同步 |
| 分发与离线包 | 新增 `agent-dist` 资产；现有 relay 离线包与桌面端发版流程不变；发版流水线额外产出 agent 包与 manifest |
| 版本门禁 | manifest `minSupported` + Agent 上报版本；主控/relay 发现低于最低版本给出提示并拒绝调度（阶段 C） |

---

## 13. 错误码与可观测性

新增/复用错误标识（CLI 与界面给出可读中文）：

| 错误标识 | 场景 |
| --- | --- |
| `E_BORROWED_SENSITIVE` | 借用设备节点参与含敏感环境变量/Cookie/池的任务且未显式授权 |
| `E_TASK_CODE_INVALID` / `E_TASK_CODE_EXPIRED` / `E_TASK_CODE_USED` | 任务码无效/过期/已使用 |
| `E_AGENT_CONFIG` | 配置缺失/格式错误/权限不安全 |
| `E_AGENT_ENROLL` | 登记失败（票据无效/设备已吊销/组织停用） |
| `E_AGENT_TLS` | relay 证书指纹不匹配或 TLS 握手失败 |
| `E_AGENT_PORT` | 端口占用/无权限（LAN 发现端口等） |
| `E_DUPLICATE_DEVICE` | 同 `hardwareId` 重复实例（提示，不分配并发） |

日志与状态：

- Agent 日志行含时间、级别、模块、`nodeNo`、`jobId`、`inviteId`，不打印令牌/变量值/池内容；
- `status --json` 结构固定，供脚本、Docker healthcheck、未来桌面托盘/移动壳读取；
- 主控节点时间线继续记录接入/下发配置/预检/就绪/开跑/首条采样/结束/失联/中止/拒绝；通用包事件与桌面端同构，新增 `runtime` 与 `nodeNo` 展示。

---

## 14. 测试与质量门禁

### 14.1 单元测试

- `astroman-proto`：加入串解析、节点编号派生（固定向量）、hardwareId 稳定性、协议字段序列化/反序列化向后兼容、EnvBundle 加解密；
- `astroman-engine`：迁移后现有引擎单测全部保留（含 TCP_NODELAY、采样、限流、报告口径）；
- `astroman-cluster`：`LanPresence` 广播/邀请/令牌校验、heartbeat/心跳失联、ClusterSlave 直连会话；
- `astroman-agent-core`：配置校验与 0600 权限、令牌保存、邀请策略（ask/auto/off）、状态机转换、管理 Socket 命令、空闲策略；
- `relay/tests`：`job.code.create/revoke`、`agent.claimJob`（过期/重复/超限/原子消耗）、ephemeral 清理、设备新增字段迁移与兼容。

### 14.2 集成/端到端

- 无 relay 局域网闭环：主控 + 通用包在同一本地网络（本机回环/虚拟网卡），`LanPresence` 广播被主控发现 → 邀请 → 接受（人工与自动两种策略）→ prepare → 预检 → 开跑 → 采样 → 报告；
- LAN 任务加入：主控生成配对码，`astroman-agent join --master --code` 直连成功；审批模式（`--request`）待接受流程正确；
- relay 闭环（沿用现有 e2e 测试基础）：enroll → 心跳在线 → 邀请 → 隧道 → 任务 → 报告；任务码一次性流程与清理；
- 混合节点：一台桌面端节点 + 一台通用包节点参与同一任务，报告/节点表/HTML/Excel 导出字段与采样正确；
- 进程生命周期：`stop` 后主控显示离线、运行中 stop 优雅收尾、`start` 恢复、重启机器后编号不变；Docker stop/start/restart/healthcheck；
- 分发脚本：`bash -n`、`--no-start` 安装、sha256 校验失败中断、离线包安装、systemd 单元校验；
- 最小容器冒烟：`ldd /opt/astroman-agent/astroman-agent` 无 GTK/WebKit 依赖；无 Python / 无 OpenSSL 的服务器环境可运行（按构建方案验证）。

### 14.3 质量门禁（沿用并扩展 CI）

- `cargo fmt --check --all`、`cargo clippy --all-targets -- -D warnings`、Rust 全量单测（现有基线 575 项须全绿）；
- 新增 `cargo build -p astroman-agent --release` 与 agent crate 测试；
- `npm test`（前端基线 484 项）、`npx vue-tsc --noEmit`、`npm run build`、`npm run ui:check`、`npm run security:check`；
- `python3 -m compileall relay tools`、`python3 -m unittest discover -s relay/tests`（现有 200 项）；
- `bash -n deploy/*.sh deploy/agent/*.sh`、Playwright 冒烟与回归（现有基线 13 项）；
- 发版流水线新增 agent 产物、sha256、manifest、离线包结构校验。

### 14.4 验收标准（阶段 B）

1. 同一局域网无 relay：全新 Linux 机器执行一行安装命令，60 秒内主控「在线设备」出现该节点，节点编号、主机名、IP、系统/架构、核数/内存/预算正确。
2. 主控邀请后，人工确认与 `--auto-accept` 两种路径都能完成 prepare → 预检 → 开跑 → 采样 → 报告；报告与导出展示节点编号与运行形态。
3. `astroman-agent stop` 后主控显示离线；`start` 恢复；机器重启自动上线且 `nodeNo` 不变；`uninstall --purge` 清理干净。
4. Docker：`docker stop/start/restart` 行为一致，HEALTHCHECK 正常，重建容器后身份不变（按配置）。
5. 桌面端 Windows/macOS：打开共享开关后能被同一主控发现并混跑；重复实例被识别；关闭共享后离线。
6. 全链路无 relay 进程；既有桌面端与 relay 回归测试全绿。

---

## 15. 实施计划

### 阶段 A：核心解耦与 crate 落地

- 建 `src-tauri/crates/` workspace 与四个核心 crate 骨架；迁移 `astroman-proto`（协议、env_bundle、target、join 解析、节点编号）；
- 抽象 `StressContext`、`AgentHost`；改 `ClusterSlave` / `RelayAgentClient` 接口，移除核心路径的 `tauri` / `AppState` / `DbPool`；
- 拆分 `LanPresence` 为实例化服务（桌面端保持原事件与行为）；
- 桌面端通过重导出保持兼容，全部既有测试与 clippy/fmt 通过。

### 阶段 B：Linux 通用包 + LAN 直连闭环 + 桌面端节点统一

- `astroman-agent` CLI/daemon/config/token/admin socket/status/logs；
- `DirectTransport`：LAN 在线池（17803 presence）与任务加入（`--master --code` / `--request`），人工确认与 `--auto-accept`；
- 设备身份（`hardwareId` / `nodeNo`）、完整设备信息采集与上报、主控界面/报告/导出展示与搜索复制；
- `install.sh` 全自动安装与 systemd 服务，`start/stop/restart/status/logs/uninstall`；
- 桌面端（Windows/macOS）共享节点开关、托盘控制、节点编号与在线列表接入、重复实例去重；
- 主控无 relay 验收测试、CI 构建与最小容器检查。

### 阶段 C：可选 relay、任务码、借用策略与多平台

- `RelayTransport` 接入同一 Agent；relay 协议扩展与存储迁移（task code、ephemeral 设备、设备新字段）；
- 主控任务码 UI、借用设备敏感数据闸门、标签池批量邀请；
- Docker 镜像/Compose/健康检查；Windows/macOS 通用包安装脚本与服务/托盘；内网镜像与离线安装；
- 自动升级与最低版本校验、证书/令牌轮换运维流程、文档与 skill 同步。

### 阶段 D：移动端与后续

- Android 原生 App 嵌入核心（前台服务、扫码接入、低并发预算、空闲策略）；iOS 前台有限能力；
- 单端口 443 复用（受限网络）、多 relay 冗余、运行中动态并发重分配评估；
- 移动端与混合池的监控、报告标识、测试与发布。

---

## 16. 风险与应对

| 风险 | 影响 | 应对 |
| --- | --- | --- |
| 核心 crate 抽取涉及大量代码移动 | 回归风险与工期 | 分步重导出迁移、每步全量测试门禁；先保持桌面端行为零变化 |
| Tauri 依赖泄漏到 Agent 二进制 | 服务器缺 GUI 库无法启动 | CI 断言 `ldd` 无 GTK/WebKit；必要时为 agent 单独选择 TLS/构建目标 |
| Linux 运行库（glibc/OpenSSL）版本差异 | 老服务器无法运行 | 优先静态/musl 或 vendored TLS 构建；文档声明支持的最低系统版本 |
| 局域网广播被交换机/防火墙拦截 | 在线池不可见 | 保留主控地址 + 配对码/邀请令牌兜底；文档提示放行 UDP/TCP 17803 |
| 借用闲置设备泄露敏感数据 | 账号/Token 泄露 | `borrowed` 默认禁止敏感下发；显式授权开关；主控强制拦截 |
| 同机桌面端与通用包重复节点 | 重复分配并发 | 按 `hardwareId` 去重并在界面提示 |
| 手机端后台限制导致任务中断 | 报告不完整 | 明确前台/低并发定位；空闲策略与自报预算；报告标注运行形态；失联按现有处理 |
| 恶意任务码/非法邀请 | 未授权调度设备 | 一次性/短 TTL/可撤销/限速/哈希存储/审计；设备侧默认自动加入但仅接受已发现在线设备邀请 |
| 分发站被篡改 | 恶意二进制 | HTTPS + sha256 + 后续签名；固定版本与离线校验；发布门禁校验资产 |
| 多平台维护成本 | 行为漂移 | 单一核心 crate 共享逻辑；桌面端与 Agent 共用测试与协议向量 |

---

## 17. 待确认默认项（如无异议按此实施）

1. 节点编号格式 `AST-XXXXXX`（Crockford Base32，6 位，由 `hardwareId` 派生）。
2. LAN 默认模式为在线池常驻；默认自动接受邀请（自动加入），可显式设为人工确认。
3. LAN 在线发现端口固定复用现有 UDP/TCP 17803；主控任务端口 17801–17860。
4. 设备身份兼容策略：保留桌面端 `device_id`，新增 `hardwareId` / `nodeNo`，不迁移旧令牌。
5. 借用设备敏感数据默认禁止，任务级显式授权才放行。
6. 安装默认安装为 systemd 服务、开机自启；Windows/macOS 桌面端共享开关默认关闭。
7. 阶段 B 先交付 Linux x86_64；Docker、Windows/macOS 通用包与任务码在阶段 C。
8. 文档与 skill 同步更新清单：`load-testing.md`、`faq.md`、`relay-deployment.md`（可选 relay 说明）、新增 `agent-deployment.md`、`skill/astroman-relay-ops`、`skill/astroman-backend`、`skill/astroman-dashboard`、`CHANGELOG.md`。

---

## 附录 A：CLI 退出码约定

| 退出码 | 含义 |
| --- | --- |
| 0 | 成功 |
| 1 | 通用运行错误 |
| 2 | 参数或配置错误（`E_AGENT_CONFIG`） |
| 3 | 接入/鉴权失败（`E_AGENT_ENROLL` / `E_AGENT_TLS`） |
| 4 | 网络或端口错误（`E_AGENT_PORT`） |
| 5 | 服务管理操作失败（systemd/docker） |

## 附录 B：协议扩展字段（复用现有结构）

- `NodeFacts` 新增可选字段：`hardwareId`、`nodeNo`、`runtime`、`trustLevel`、`interfaces`、`gateway`、`cpuBrand`、`kernelVersion`、`container`、`serviceManager`、`capabilities`、`maxConcurrency`、`autoAccept`、`installedAt`、`alias`、`labels`。
- `PeerBeacon` / `DiscoveredPeer` 新增可选字段：`hardwareId`、`nodeNo`、`runtime`、`trustLevel`、`systemSummary`（可选）、`maxConcurrency`；其余字段保持现有含义。
- `AgentDevice`（relay）新增可选字段：`runtime`、`trustLevel`、`hardwareId`、`nodeNo`、`interfaces`、`container` 等；relay 入库时做长度限制与白名单校验。

## 附录 C：`manifest.json` 与安装产物清单

- `manifest.json` 字段：`schema`、`latest`、`minSupported`、`platforms{<platform>:{file,sha256,size}}`、`docker{image,digest}`。
- 每个平台产物随附 `.sha256`；发布流水线校验包内包含 `astroman-agent` 可执行文件与版本号一致。
- 离线包目录结构与静态站一致，支持 `install.sh --offline <本地包>` 安装。
