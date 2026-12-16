# AstroMan v2.0.1 发布说明

> 发布日期：2026-12-14（重发）
> 版本主题：分布式压测与公网 relay 的企业级加固、面板会话与二次因子、分布式节点身份与追溯、relay 自定义端口与 CentOS 兼容

v2.0.1 是 v2.0.0 的维护版本，不改变压测协议（主从仍为 v3）与桌面端运行方式。本版把公网 relay 的运维面板补到「可长期托管」的程度，给分布式压测补上节点身份与追溯，并让 relay 部署适配自定义端口与 CentOS 7；数据库升到 v27，旧任务、旧报告与旧节点保持可读。

## 本次重发（v2.0.1 修包）

> 同一 tag 的第二次构建：下面只列本次构建相对初版的改动，初版能力见后续章节，全部保留。

### 分布式压测（局域网）

- **自动开始看门狗**：从节点全部配对就绪后自动下发配置，全部回执就绪后自动开跑，界面显示倒计时；配对阶段有新设备对齐会重新计时；计划绑定了参数 / Token 池时自动停手并提示人工确认。
- **主节点仅调度**：`master_participates=false` 时主节点不跑本地引擎、不占并发、不进报告节点，任务结算也不等它。
- **运行期采样上界**：单节点最多保留 3600 条，超出后把最旧的两秒合并为一条（总量、直方图不丢，分辨率逐级降低），合并落库后回落到 300 条诊断窗口；长任务的采样内存因此有明确上界。
- **准备在途预算**：大池加密切片按「已下发未回执」的字节预算（256MB）串行化下发，收到 `PrepareAck` 释放名额，`SETUP_TIMEOUT` 兜底，避免 64 节点同时解大池把主节点内存打满。
- **快照 `seq`**：每次快照自增，前端据此丢弃迟到的旧快照，长任务下不再因 1s 轮询与事件并发而整页重绘。
- **连接与心跳**：集群端口按 `MAX_NODES + 16` 限制并发连接（许可随连接生命周期持有）；心跳按 `(org_id, device_id)` 定位，同名设备不再互相覆盖状态。
- **`done` 帧预算**：按 7MB 预算裁剪，顺序为错误样例（保留 20 条）→ URL 统计 → 池统计，避免超限被断开导致整份报告被标为「不完整」。
- **采集一致性**：断线重连后按秒去重不重复计入；终态、资源峰值、采集健康度与调度时间线走同一条更新链路。

### 公网分布式压测（relay）

- **断线重连**：主节点签发 `resumeToken` 并维护连接代数（epoch），旧连接迟到的断开通知被忽略，不会把已重连节点标回失联；公网任务断线先进入宽限期（`wanGraceSec`，默认取设置里的 `cluster_wan_reconnect_grace_sec`），到期才判失联；重连次数与去重起点记录在节点详情。
- **隧道可靠性**：配对看门狗回收只挂一侧的半开隧道；写缓冲前置判定 + `drain` 超时，对端零窗口时按硬上限回收而不是永久挂住；曾接通的隧道断开后自动续签票据（每任务每设备最多 3 次），未接通则向主控回报失败原因，避免主控一直干等。
- **生命周期级联**：任务关闭 / 过期 / 熔断、设备吊销都会同步关闭相关隧道；已吊销设备用新票据也无法重新登记。
- **邀请一致性**：接受邀请后票据发放失败（多见于隧道配额打满）时，邀请回滚为待响应并释放设备；主控只在票据签发成功后才收到「已接受」，不再出现「已接受但没有隧道」的卡死。
- **安全与限速**：匿名建组织按来源限速；PBKDF2（建组织与 `org.rotate`）全部移入线程池，轮换口令不再阻塞事件循环；单连接 50 条/秒、认证失败 10 次/分钟、超长行与畸形 JSON 有明确错误码且不崩；心跳表、认证失败表、来源限速表按分钟淘汰。
- **存储**：写连接 `busy_timeout`；面板审计检索走独立只读连接，关键词 LIKE 全表扫描不再抢写锁；任务 30 天 / 邀请 7 天 / 审计 90 天分层清理，保留窗口内审计哈希链逐条可校验。

### relay 运维面板

- **会话空闲上限**：`adminSessionIdleMinutes`（默认 30 分钟，0 表示关闭），会话与登录来源 IP 绑定，来源变化需重新登录；失败登录表按来源淘汰，避免冒充来源撑大内存。
- **连接加固**：面板单连接 30s socket 超时，keep-alive 空转连接与慢速请求不再长期占用 handler 线程。
- **修复**：面板任务页始终为空——任务管理器的同名属性覆盖了 `/api/jobs` 的 provider 方法。

### 桌面端数据与报告

- **报告级联清理**：报告与请求历史同口径按 `retentionDays` 清理，设置页文案与实际行为一致。
- **启动整理**：按空闲页阈值（约 8MB）自动 VACUUM，删除大量报告后库文件真正缩小。

### 文档与测试

- relay 部署 / 运维 / 联网 / 安全 / 协议五篇文档与 `relay.example.json` 同步会话空闲、连接上限、邀请回滚与容量建议。
- 回归基线：Rust lib 573 项、relay Python 200 项（3 skipped）、前端 vitest 484 项；新增会话空闲与来源绑定、邀请回滚、面板任务列表等回归用例。



## 一、公网 relay 运维面板

- **Prometheus 文本指标**：新增 `GET /metrics`（`text/plain; version=0.0.4`），指标名里的 `.` 转 `_`、同名只声明一次 `TYPE`、非数字值跳过，附 `relay_uptime_seconds`；`scrape_config` 示例见 [部署文档](../deployment/relay-deployment.md) §15.1。
- **审计服务端检索**：`GET /api/audit` 支持 `limit / before / kind / org / device / job / q / since / until`，返回 `{items, nextBefore}` 游标；面板新增事件筛选、「加载更多（更早）」与「检索」，搜索覆盖全量历史而不是已加载的一页；旧 provider 返回数组时前端自动兼容。
- **票据页与批量撤销**：列出各组织登记票据（已用 / 上限、过期时间、可用 / 已用尽 / 已过期 / 已撤销），支持逐张撤销与勾选（含全选）批量撤销；批量接口 `POST /api/tickets/revoke`（`{"ids": [...]}`，去重、单次 ≤ 100），逐张写 `ticket.revoked` 审计，返回 `{requested, revoked, missing}`。
- **在线主控来源**：组织页新增「在线主控连接」表，展示组织、主控名称、来源 IP、连接 ID 与在线时长（`GET /api/masters`）；来源 IP 是 relay 看到的 TCP 对端地址，反向代理 / NAT 后为代理地址。
- **磁盘与主机告警**：概览新增数据目录磁盘占用，CPU / 内存 ≥ 90%、磁盘 ≥ 85% 首屏告警（≥ 95% 标红）；`/api/overview` 新增 `alerts` 与 `host.diskUsedMb / diskTotalMb / diskUsedPct`。
- **CSV 导出**：设备页、票据页可导出当前筛选结果，带 UTF-8 BOM（Excel 打开中文不乱码），单元格统一转义并防公式注入。
- **可观测性补全**：任一接口失败会在状态栏列出失败路径，不再把 500 当成「没有数据」；面板支持 HEAD，`/healthz` 可直接用作探针。

### 修复

- **破坏性操作失效**：吊销组织 / 中止任务 / 强制下线此前同步调用 `async def`，协程从未执行却返回 200；现通过 `run_coroutine_threadsafe` 调度回 relay 事件循环，成功后写审计，目标不存在返回 404。
- **并发读取崩溃**：`DeviceRegistry` 的字典操作统一加锁，面板线程读快照与事件循环线程注册 / 注销并发时不再偶发 `RuntimeError`。
- **搜索框失焦**：设备 / 审计搜索框每输入一个字符就失焦，重绘后恢复焦点与光标位置。
- **限速内存上限**：认证失败记录按来源 IP 设 512 个上限，避免被随机来源撑大内存。

## 二、relay 部署：自定义端口与 CentOS 兼容

- **三个端口可配**：`../../deploy/install-relay.sh` 新增 `--control-port` / `--tunnel-port` / `--admin-port`（默认 443 / 8443 / 9443），三项互斥校验、范围 1..65535；`--init` 生成的 `publicUrl` 跟随控制面端口，面板默认仅监听回环。
- **加入串跟随实际端口**：`handoff` / `join` 未显式传 `--tunnel-port` 时读取 `relay.json` 的 `listen.tunnel`，避免自定义端口后加入串仍指向 8443；`astroman://relay?...&tunnel=<port>` 客户端已支持。
- **运维脚本读配置**：`relay-ctl status` 从 `relay.json` 解析控制面 / 隧道面 / 面板端口做 `ss` 监听检查与 `http|https` 健康检查，不再写死默认值；`relay-ctl` 解析软链与脚本目录，`--dir /srv/astroman` 这类自定义安装目录也能用。
- **Python 解释器可控**：安装器支持 `PYTHON_BIN` 指定 3.9+ 解释器，检查版本后把实际路径写进 systemd 单元与 `${INSTALL_DIR}/.python`，修复 CentOS 7 自带 Python 3.6 导致的启动失败。
- **OpenSSL 兼容**：证书生成改用临时 OpenSSL 配置文件写 `[v3_req] / [alt_names]`，不再依赖 `-addext`，兼容 CentOS 7 的 OpenSSL 1.0.2；IP 用 `IP.1`、域名用 `DNS.1`。
- **安装产物齐全**：`bootstrap` 安装同样复制 `../../deploy` 并在安装目录生成 `relay-ctl.sh`、软链 `/usr/local/bin/relay-ctl`，`relay-ctl upgrade` 不再依赖原始离线包。
- **文档与离线包**：README 的 relay 安装方式改为「本地下载离线包 → 上传服务器 → 解压安装」，明确没有域名直接用公网 IP；离线包纳入五篇 relay 文档，服务器无外网也能查操作说明。

## 三、面板登录：短期会话 + TOTP 二次因子

- **会话令牌**：`POST /api/session` 用 `adminToken` 换取会话令牌，默认 12 小时（`adminSessionTtlHours` 可调 1..168）；只存内存与 SHA-256，relay 重启即失效；`POST /api/logout` 注销，`GET /api/session` 查看类型、到期时间与是否启用二次因子。
- **TOTP**：新增 `../../relay/totp.py`（RFC 6238，±1 个 30 秒窗口、同一步动态码防重放）；`python3 -m relay --gen-2fa` 或 `sudo bash deploy/relay-ctl.sh 2fa` 生成密钥与 `otpauth://` 链接，写入 `relay.json` 的 `adminTotpSecret` 后重启生效。
- **两层凭据**：启用二次因子后，`/api/*` 只接受会话令牌，长期 `adminToken` 仅保留 `/metrics` 抓取用途，避免拿到 token 就绕过动态码。
- **令牌过期**：`adminTokenExpiresAt`（毫秒时间戳）设置长期令牌绝对过期，到期后登录与 `/metrics` 都返回 401 `token_expired`。
- **错误语义**：401 区分 `unauthorized` / `token_expired` / `session_required` / `session_expired`，面板据此提示并自动回到登录页；过期会话保留 5 分钟宽限，避免并发请求把「过期」误报成「无效」。
- **运维可见**：`relay-ctl info` 显示令牌有效期与二次因子状态（令牌默认掩码），`handoff` 标注是否启用 2FA。

## 四、分布式压测节点身份与追溯

- **节点身份上报**：从节点加入时上报 `NodeFacts`：主机名、操作系统与版本、CPU 架构、AstroMan 版本、非回环 IP、设备指纹、文件句柄上限与并发预算；主节点在握手应答里回传自身名称与配置，从节点页面显示「我连的是谁」。旧节点缺省不报，界面显示「未上报」，不做推断，新旧节点仍可混跑。
- **节点详情抽屉**：卡片整卡与表格节点名都可点开，集中展示身份信息、算力与分配、运行资源、链路与时钟、采集健康与调度时间线；设备指纹 / 内网 IP 点击可复制。
- **链路可见**：节点卡片与表格新增「系统 / 版本」「链路」两列；公网节点不再显示 `127.0.0.1`，改显真实内网 IP，并标记「公网 · relayId」。
- **报告与导出同口径**：历史任务节点表、报告页、HTML / Excel 导出与一键诊断包都补「系统 / 版本」「链路」；HTML 集群区块补「传输方式」「时钟质量」，公网任务在报告头标注 relay 与 relayId，旧报告统一显示「未上报」。
- **数据库 v27**：`cluster_workers` 新增 `device_id / facts_json / transport / relay_id`，启动自动补列；旧任务、旧报告与旧节点保持可读。
- **航仔同步**：集群节点摘要补「系统 / 版本 / 内网 IP / 设备指纹 / 链路」，可直接回答节点系统与公网中转问题。

## 五、文档、Skill 与流水线

- relay 四篇文档同步面板会话、二次因子、票据、指标、审计检索与升级回滚，并补充「端口规划」、自定义端口安装示例与 Ubuntu / CentOS 两套环境要求；联网指导新增「升级与回滚 relay」，安全基线新增退役 / 卸载的密钥销毁检查项。
- [压测文档](../guides/load-testing.md) 补节点身份说明与「集群排障对照表」；[开发文档](../development/development.md) 补 relay 门禁命令与当前测试数量。
- `../../skill/astroman-relay-ops` 新增面板登录 / 会话 / 2FA / 票据 / CSV / 指标运维口径，并补自定义端口、`PYTHON_BIN` 与 CentOS 注意事项；`astroman-backend` 补 NodeFacts 与 DB v27；`astroman-frontend` 补节点详情与令牌约定；`astroman-dashboard` 的 FAQ 更新为 32 条。
- CI 的 relay job 覆盖编译检查、190 项单测、部署脚本语法与探针可执行；发布流水线新增发布前校验（tag 与版本号一致、relay 编译与单测），避免不一致的 tag 触发发布。
- 首页 FAQ 新增「没有公网 IP / 跨城市怎么压测」，引导第 6 步补公网 relay 中转。

## 六、升级须知

### 桌面端

直接覆盖安装即可。数据库启动自动迁移到 v27，旧任务、旧报告、旧计划与旧节点不受影响；主从协议仍为 v3，主从节点需同版本。

### relay 服务端

- 用新离线包执行 `sudo bash deploy/relay-ctl.sh upgrade`，或替换 `../../relay` 目录后 `sudo systemctl restart astroman-relay`；`relay.json`、证书、`org.key` 与数据目录保持不变。
- 新增配置项（`adminTokenExpiresAt`、`adminTotpSecret`、`adminSessionTtlHours`）都可选，不配置时行为与 v2.0.0 一致。
- 自定义端口只在 v2.0.1 及之后的安装器支持；升级已有部署时请沿用原端口（或显式传 `--control-port / --tunnel-port / --admin-port`），否则加入串会指向旧端口。
- relay 重启后会话令牌全部失效，需要重新登录；启用二次因子的部署请提前把 `otpauth://` 链接交付给运维。
- 回滚：`sudo bash deploy/relay-ctl.sh restore <备份包> --yes` 还原数据，再换回旧版 `../../relay` 代码并启动；数据库迁移由启动流程自动完成，不要手工改表。

## 七、验证结果

| 项目 | 结果 |
|---|---|
| relay 编译检查 `npm run relay:check` | 通过 |
| relay 单测 `npm run relay:test` | 190 项通过 |
| 前端单测 `npm test` | 484 项通过（46 个文件） |
| 前端类型检查 `npx vue-tsc --noEmit` | 通过 |
| 生产构建 `npm run build` | 通过 |
| 样式门禁 `npm run ui:check` | 通过（硬编码样式未增长，24 套主题对比度达标） |
| 安全断言 `npm run security:check` | 通过 |
| 部署脚本语法 `bash -n deploy/*.sh` | 通过 |
| Rust 格式 / Clippy / 单测 | 通过 / 通过 / 575 项通过（12 ignored） |
| Playwright（smoke / cluster / report / enterprise） | 13 项通过 |
| 真实 relay 进程冒烟 | 登录、会话、overview / tickets / masters / audit、CSV、logout 与 401 均符合预期 |
| 自定义端口冒烟 | 18443 / 18444 / 19443 初始化、`relay-ctl` 端口识别与健康检查、证书 SAN（IP / DNS）均符合预期 |

## 八、已知限制

- 面板会话只存内存，relay 多实例部署不共享会话；暂未接入外部 IdP / OIDC。
- 二次因子为单一 TOTP 密钥，没有恢复码；忘记动态码时删除 `adminTotpSecret` 重启即可回到单因子。
- 指标为 pull 模式，暂不提供 pushgateway。
- CentOS 7 的 systemd 219 不支持 `AmbientCapabilities`，控制面需使用 >1024 端口（如 `--control-port 18443`）；安装脚本的 systemd 安装 / 启动需在 Ubuntu 与 CentOS 实机最终确认。
- 视觉回归基线只在 Windows 生成，其他平台跳过。
- Linux 桌面端仍未提供，relay 服务端与桌面端安装包分开分发。
