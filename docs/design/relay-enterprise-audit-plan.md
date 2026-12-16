# AstroMan relay 企业级验收审计与整改方案

> 版本：v1.0
> 日期：2026-12-11
> 范围：P2 relay 服务端 + 部署脚本 + P3 Rust 控制客户端 + 公网设备池 UI + 文档/CI
> 结论：**未发现遗留 P0/P1 阻断项**；审计过程中发现并修复 5 个真实缺陷。剩余事项属于 P4 功能范围、Linux 实机验收或法务合规，不是当前代码缺陷。

---

## 1. 审计目标与方法

目标：确认当前交付达到"可部署、可运行、可排障、可审计"的企业级基线，而不是只通过单元测试。

方法：

1. 全量自动化检查（Python / Rust / 前端 / 脚本 / 依赖）。
2. 关键路径代码审阅：认证、限流、连接生命周期、隧道票据、断线清理、UI 轮询、安装脚本。
3. 真实 TLS 联调：Rust 客户端连接 Python relay，验证证书指纹、组织注册、设备池。
4. 文档与实现一致性核对。
5. 问题分级：P0 阻断、P1 高、P2 中、P3 低。

---

## 2. 自动化检查结果

| 检查 | 命令 | 结果 |
| --- | --- | --- |
| Python 编译 | `python3 -m compileall -q relay tools` | 通过 |
| Python 测试 | `python3 -m unittest discover -s relay/tests` | **186 passed** |
| Shell 语法 | `bash -n deploy/install-relay.sh deploy/bootstrap-relay.sh` | 通过 |
| Rust 格式 | `cargo fmt --check --all` | 通过 |
| Rust Clippy | `cargo clippy --lib --all-targets -- -D warnings` | 通过 |
| Rust 测试 | `cargo test --lib` | **575 passed，12 ignored**（P4 新增任务映射、隧道桥接、邀请/票据、令牌重连；ignored 含真实 TLS 控制面与端到端隧道联调） |
| 依赖审计 | `cargo audit` | 通过；6 个 allowed warning（unmaintained 传递依赖），无未处理漏洞 |
| 前端类型 | `npx vue-tsc --noEmit` | 通过 |
| 前端构建 | `npm run build` | 通过（仅既有大 chunk 提示） |
| UI 门禁 | `npm run ui:check` | 通过；硬编码在基线内，24 套主题对比度达标 |
| Release 安全 | `npm run security:check` | 通过；未开 devtools，CSP 完整 |
| 配置示例 | `python3 -m json.tool deploy/relay.example.json` | 通过 |
| 密钥泄露扫描 | 搜索私钥头 | 未发现 |
| 真实 TLS 联调 | Rust `connects_to_real_relay_over_tls` | 通过（指纹校验 + 组织注册 + 设备池） |

环境说明：本机为 macOS，无 systemd；安装脚本只做了语法检查，`--init` 已在本地实际生成配置/证书并通过 `--check`。Linux 实机安装仍需在 staging 执行一次。

---

## 3. 发现与修复

### 3.1 已修复（P0 / P1）

| ID | 级别 | 问题 | 影响 | 修复 |
| --- | --- | --- | --- | --- |
| F-01 | P0 | Python 3.12 `ssl.PEM_cert_to_DER_cert` 返回 DER 字节，旧指纹代码二次 base64 解码 | TLS 模式 relay 启动失败，`--print-fingerprint` 报 `Incorrect padding` | `relay/config.py` 兼容 bytes/str 两种返回 |
| F-02 | P0 | Rust 指纹比对未归一化（带冒号 vs 不带冒号） | 正确指纹也被拒绝，P3 无法连接真实 relay | `relay/tls.rs` 两侧统一归一化后比较 |
| F-03 | P1 | Rust 控制面读循环先无界读取再检查长度 | 恶意 relay 可发超长行导致内存耗尽 | 改为 8KB 分块读取，单行上限 1MB，超限断开 |
| F-04 | P1 | Rust 断线时挂起请求不立即失败 | 调用方白等 10 秒，状态不一致 | 连接结束时 drain pending 并回传错误 |
| F-05 | P1 | `org.rotate` 后当前 master 连接保留权限 | 旧连接可继续下发任务，轮换不彻底 | 增加 `requires_reregister`，轮换后强制重新 `org.register` |
| F-06 | P1 | relay 无全局连接/隧道上限 | 大量连接可拖垮进程 | 新增 `maxConnections`、`maxTunnels`，超限拒绝 |
| F-07 | P1 | relay 无认证失败限速 | 可暴力枚举组织密钥/票据 | 新增单 IP 每分钟认证失败上限，超限返回 `E_LIMIT` |
| F-08 | P1 | 前端轮询可能重入 | 慢 relay 下请求堆积 | `pollTick` 增加 in-flight 保护 |
| F-09 | P2 | 自定义目录时 systemd 单元路径不匹配 | 特定环境安装失败 | 安装时按实际目录与运行用户 sed 生成 unit（不再新建系统用户） |
| F-10 | P2 | 文档统计/分支说明不一致 | 用户按文档执行会 404 | 修正 probe 子命令数；补充未推送分支的本地包方案 |

### 3.2 验证新增

| 测试 | 覆盖 |
| --- | --- |
| `test_rotate_requires_reregister` | 轮换后旧连接被拒，新 auth 重新注册恢复 |
| `test_auth_failure_rate_limit` | 连续错误认证返回 `E_LIMIT` |
| `test_init_creates_config_and_cert` | `--init` 生成配置/证书/指纹 |
| `test_init_is_idempotent_without_force` | 重复初始化不覆盖配置 |
| Rust 真实 TLS 联调 | 自签指纹、组织注册、设备池 |

### 3.3 P4 联调与场景测试新增修复

| ID | 级别 | 问题 | 影响 | 修复 |
| --- | --- | --- | --- | --- |
| F-11 | P0 | Rust 隧道握手多发一个空行 | relay 在字段齐备后结束读取，空行被拼进隧道，破坏 WebSocket 握手 | 主控/agent 统一改为固定 4 行 CRLF、无空行；真实 TLS 端到端隧道验证 |
| F-12 | P1 | agent 令牌重连用 `ping` 判断成功 | `ping` 不校验身份，失效令牌会被误判为已登录 | 改为发送需要 agent 身份的 `agent.heartbeat` 验证 |
| F-13 | P1 | 已吊销设备可用新票据重新登记 | 吊销形同虚设，且失败登记会浪费票据 | 登记前检查设备状态；校验通过后才消费票据 |
| F-14 | P1 | 主控崩溃/relay 重启遗留 open 任务 | 占满组织并发配额，后续无法创建任务 | relay 重启关闭旧任务；主控离线宽限期回收；任务 TTL 与创建前回收 |
| F-15 | P1 | 停用组织仍可用旧令牌上线；吊销设备/组织不关闭隧道 | 已停用组织/设备可继续传输数据 | hello 校验组织状态；吊销设备/组织/任务时关闭关联隧道 |
| F-16 | P2 | 监听地址冲突、非法 limits 启动时报错难懂 | 运维排障成本高 | 配置校验提前拦截重复地址与非法限额 |
| F-17 | P2 | 邀请过期后 agent 弹窗不关闭；主控无邀请结果提示 | 用户误以为仍可接受 | 状态事件同步关闭弹窗；主控收到接受/拒绝/超时事件提示 |
| F-18 | P2 | 控制面重连会重置“允许邀请”与进行中任务状态 | 心跳误报空闲，可能再次被邀请 | 重连保留 activeJob/activeTunnel 与允许邀请开关 |

验证方式：真实 TLS 控制面联调、真实 TLS 端到端隧道联调、Rust/前端/Python 全量自动化与针对性回归用例。

### 3.4 P4.3 看板可信度第一批（本轮）

| 项 | 改动 | 验证 |
| --- | --- | --- |
| 报告标注传输方式 | `ClusterReportMeta` 新增 `transport / relayId / clockQuality`；公网任务在备注中写 `本次任务经公网 relay 中转（relayId=…）` | `relay_transport_is_recorded_in_report_meta` |
| 时钟质量结论 | 按最差从节点不确定度给出 good / warn / poor / unknown | `clock_quality_follows_worst_slave_uncertainty` |
| 节点调度时间线 | 节点记录接入、下发配置、预检、就绪、开跑、首条采样、结束、失联、中止、拒绝；最多保留 24 条并按状态去重 | `node_events_dedupe_repeat_and_keep_recent_window` |
| 看板入口 | 主节点页展示「公网 · relayId」标识，新增「时间线」抽屉与「复制诊断」按钮 | `vue-tsc`、484 前端单测通过 |
| 一键诊断包 | 新增 `cluster_diagnostics`：任务、节点、时间线与 relay 状态（不含组织密钥/令牌） | 命令编译 + clippy |

口径说明：`droppedSamples` 统计时钟超差、采样队列丢弃与 agent 本地缓冲溢出（断线超过 900 秒）；重连失败导致的缺段通过失联节点与 `incomplete` 标注体现。

### 3.5 P4.4 治理与 P5 工程护栏（本轮）

| 项 | 改动 | 验证 |
| --- | --- | --- |
| 目标白名单（默认拒绝） | `services/cluster/target.rs`：精确域名 / `*.` 后缀 / IP / IPv4 CIDR / 可选端口；白名单为空或未命中直接拒绝创建公网任务；设备池页可编辑并保存 | 6 个目标匹配单测 |
| 主控仅调度模式 | `masterParticipates=false`：不初始化本地引擎、不占并发、不进报告节点；快照与报告标注「仅调度」 | `master_only_scheduling_settles_without_master_done` |
| 主控侧调度审计 | 新增 `cluster_audit` 表：任务创建/准备/开跑/中止/关闭、relay 任务、邀请、白名单变更、信任变更 | `cluster_audit_list` + 写入点 |
| 信任 relay | 首次连接固化证书指纹（去冒号大写归一化），后续不一致直接拒绝；支持显式重置 | `fingerprint_normalization_ignores_separators_and_case` |
| 任务 journal | `cluster_job_journal` 保存任务状态与节点游标（收到采样数、最后采样时刻）；启动标记 `interrupted` | 写入 `persist_journal`，doctor 诊断包含 journal |
| 协议测试向量 | `protocol/vectors/control.json`：9 条控制消息、11 个错误码、隧道握手样例；Python 与 Rust 共读 | 两侧各 3 个向量测试 |
| relay 主机自监控 | `relay/hoststats.py` 读 `/proc` 计算 CPU/内存/网卡速率，概览新增三张卡 | 3 个 hoststats 单测 |
| 公网断线宽限 | relay 任务断线先进入 `reconnecting`（默认 15 秒，可配），到期未回才转 `lost`；节点表显示倒计时；采样按 elapsed 去重 | `reconnecting` 状态 + 宽限逻辑；局域网 grace=0 行为不变 |
| 引擎级采样补发 | agent 断线时本机引擎继续跑，采样进本地环形缓冲（900 秒）；relay 监测到隧道断开后自动续签票据（每 `(任务, 设备)` 最多 3 次），主控收到票据自动重拨，从节点带 `resumeToken + lastElapsedSec` 重连，主控回 `fromElapsedSec`，从节点补发缺口、主控按 elapsed 去重 | `run_session_resumable` + `SampleBus`；relay `_schedule_resume`；LAN 不受影响 |

口径说明：宽限期内网络恢复可继续同一任务，断线期间的采样由 agent 本机缓冲补发；超过 3 次自动续传或 20 秒重连窗口后仍失败才判 `lost`，缺段会在报告备注与节点时间线中体现。

---

## 4. 剩余事项（非当前缺陷）

以下属于 P4/P5 功能范围、实机验收或法务事项，不应被理解为"代码有问题"。

| ID | 级别 | 事项 | 处理阶段 |
| --- | --- | --- | --- |
| R-01 | P2 | Linux 实机 systemd 安装未在本机执行 | P4 发布前 staging 验收 |
| R-02 | P2 | 邀请、同意弹窗、隧道拼接 | **已完成（P4）**：主控创建公网任务/邀请、agent 同意弹窗、8443 隧道拼接、复用现有集群任务 |
| R-03 | P2 | 自动重连、采样补发、任务 journal | **已完成**：控制面 8 秒自动重连、设备令牌跨重启恢复、15 秒宽限与 `reconnecting` 状态、任务 journal，以及引擎级采样补发（relay 自动续签票据 → 主控自动重拨 → 带 `resumeToken` 重连 → 本地缓冲补发 + 主控按 elapsed 去重） |
| R-04 | P2 | 目标归属验证（DNS TXT / 文件）、AUP、授权记录 | P5 + 法务；目标白名单（默认拒绝）已完成 |
| R-05 | P2 | relay 可见控制面与采样（可选会话级 E2E 未实现） | P5 |
| R-06 | P3 | 单任务节点上限 | **已从 16 提升到 64**（主从协议 v4；relay `limits.maxNodesPerJob` 可配），更大规模后续评估 |
| R-07 | P3 | 单 relay、Python 单进程 | 规模增长后按协议换 Rust/多实例 |
| R-08 | P3 | `cargo audit` 6 个 unmaintained 传递依赖 | 持续跟踪上游 |
| R-09 | P3 | 本机无 shellcheck，安装脚本仅 `bash -n` | CI 增加 shellcheck |
| R-10 | P3 | 分支未推送，fresh server one-liner 暂不可用 | 合并/打 tag 后启用 |
| R-11 | P1 | 目标白名单（默认拒绝） | **已完成（P4.4）**：创建公网任务前校验，未命中原样拒绝 |
| R-12 | P2 | 主控侧 `cluster_audit` / `cluster_trusted_relays` | **已完成（P4.4）**：审计落库并提供查询命令；信任指纹首次固化、变更拒绝、可重置 |
| R-13 | P2 | 协议测试向量 | **已完成（P5）**：`protocol/vectors/control.json`，Python/Rust 双侧校验 |
| R-14 | P3 | relay 主机自监控 | **已完成（P5）**：`/proc` 采样 CPU/内存/网卡，概览展示 |

---

## 5. 企业级验收门槛

### Gate A：代码与自动化（已通过）

- [x] Python 186 测试通过
- [x] Rust 575 测试通过、12 ignored（含真实 TLS 控制面与端到端隧道手动用例）
- [x] Clippy `-D warnings`、fmt 通过
- [x] 前端 484 单元测试通过、`vue-tsc`、生产构建通过
- [x] UI 门禁、release 安全断言通过
- [x] 安装脚本语法、`--init` 自检通过
- [x] 无密钥泄露

### Gate B：Linux 实机（待执行）

- [ ] Debian 12 / Ubuntu 22.04 上执行 `install-relay.sh`，服务成功启动
- [ ] 443/8443 公网可达，9443 不可从公网访问
- [ ] 自签指纹与主控端填写一致
- [ ] `systemctl restart` 后 agent 能重连（P4 自动重连上线后）
- [ ] 备份恢复演练一次

### Gate C：安全与合规（待执行）

- [ ] 目标归属验证与授权记录上线
- [ ] AUP / 使用条款 / 滥用举报入口
- [ ] 域名备案与部署地合规确认
- [ ] 法务审阅《压测授权书》模板

### Gate D：P4 功能

- [x] 邀请 → 同意 → 隧道 → 任务跑通（代码闭环；Linux 实机需按 Gate B 演练一次）
- [x] 断线 15 秒宽限 + 引擎级采样补发（见 R-03）
- [x] 主控仅调度模式（`masterParticipates=false`）
- [x] 报告标注传输方式、relayId 与时钟质量
- [x] 节点调度时间线 + 一键诊断包
- [x] 目标白名单（默认拒绝，见 R-11）
- [x] 主控侧调度审计与信任 relay 指纹固定
- [x] 任务 journal 与协议测试向量
- [x] 设备池「邀请」按钮启用
- [x] agent「公网接入」与同意弹窗
- [x] 完整联网操作说明书：[relay-online-operation-guide.md](../deployment/relay-online-operation-guide.md)

---

## 6. 整改与推进顺序

1. ~~**P4.1 邀请与同意**~~：已完成（`job.create` → `job.invite` → 弹窗 → `invite.respond`）。
2. ~~**P4.2 隧道接入**~~：已完成（Rust 侧 8443 拼接流、复用 `handle_connection`）。
3. ~~**P4.3 稳定性**~~：已完成控制面重连、设备令牌恢复、15 秒宽限、任务 journal 与引擎级采样补发（R-03）。
4. ~~**P4.4 治理**~~：目标白名单（默认拒绝）、主控调度审计、信任 relay 指纹固定已完成；AUP、授权记录与目标归属验证转法务/后续。
5. **P5.1 Linux 实机验收**：systemd、防火墙、DNS 切换、备份恢复。
6. **P5.2 发布**：合并/打 tag，启用 fresh server one-liner；更新 CHANGELOG。

---

## 7. 审计结论

- 当前代码**没有遗留 P0/P1 阻断项**；P4 邀请/同意/隧道主链路与 P4.3/P4.4/P5 治理项已完成。
- 设计文档中的功能项已全部落地，仅剩法务类事项（R-04/R-05，AUP 与会话级 E2E）与运营责任。
- 距离"可对外企业使用"还差：Linux 实机验收（Gate B）与法务合规（Gate C）。
- 建议每个 Gate 完成后保留证据（命令输出、截图、审计记录），作为企业验收材料。
