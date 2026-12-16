# AstroMan v2.0.0 发布说明

> 发布日期：2026-12-11
> 版本主题：公网分布式压测（relay 服务端 + 运维面板）、公网集群治理、一条命令部署、Windows 抓包对齐 macOS

v2.0.0 是 AstroMan 的第二个大版本，核心变化是把分布式压测从「同一局域网」扩到「任意网络」：局域网内发现与配对仍然可用，跨网段 / 跨机房则经自建 relay 中转。relay 是独立 Python 服务（运行期只用标准库），桌面端只负责连接。同时本版把 relay 的部署收敛为一条命令、补上公网场景必需的治理能力，并把 Windows 抓包、CI 门禁与发版资产补齐。

## 一、公网 relay 服务端（新增）

relay 是新增的独立服务端（仓库 `../../relay`），部署在自己的 Linux 服务器上，桌面端通过 TLS 连过去中转压测流量。

- **纯标准库**：Python ≥ 3.9，无需 Node / Rust、无需构建，`python3 -m relay` 即启动；代码、`relay.json`、证书与 `org.key` 都放在安装目录，状态落 SQLite。
- **控制面**：TLS + 组织密钥认证，13 条业务命令（`org.register`、`org.ticket.create|list|revoke`、`agent.enroll`、`agents.list`、`job.create|invite|cancel_invites|resume|close`、`invite.respond`、`agent.heartbeat`）与 `ping`；字段、错误码与握手样例见 [relay 控制与隧道协议](../deployment/relay-protocol.md) 与 `../../relay/CONTRACT.md`。
- **隧道**：主控与施压机各自连到 relay，按票据配对后双向转发字节；票据带 TTL 与续签、配对看门狗，`drain` 用于升级时先停新连接、等存量隧道退出。
- **设备与邀请**：接入需组织密钥签发的 enroll 票据（默认 24 小时），邀请逐条签发并落库；单组织默认每分钟最多 60 条邀请，配额与 TTL 可在 `relay.json` 调整。
- **桌面端公网接入**：新增「公网接入 / 公网设备池」页面与 relay 客户端（`../../src-tauri/src/services/cluster/relay`），填地址、证书指纹与组织密钥即可把局域网集群扩到跨网段。

## 二、运维面板与一键部署

- **一条命令装完**：`bootstrap-relay.sh` 零参数即自动探测公网 IP 作为证书 SAN、生成组织密钥与面板令牌，结束输出完整交付块并签发 1 张 24 小时加入串；**安全默认不修改主机防火墙**，需要放行时显式加 `--open-firewall`；`--panel-public`、`--no-join` 按需开启。
- **`relay-ctl` 补齐运维动作**：`info|join|org-key|panel` 查面板地址/令牌/指纹/组织密钥/组织 ID、补签发加入串、轮换组织密钥；`handoff` 一次性输出完整交付块，`start/restart` 也会打印面板与组织信息。
- **本机演练**：`local-sim.sh` 在 macOS（OrbStack）起 systemd 容器，443/8443/9443 发布到 `127.0.0.1`，与生产同一套安装脚本与单元文件，装完即可用桌面端直连。
- **运维面板重做**：概览新增在线设备 / 隧道 15 分钟趋势与配额、错误计数；设备页补齐 CPU / 内存 / RTT / 版本 / 允许邀请 / 能力位，支持筛选排序与详情抽屉（含单机资源曲线）；任务页按任务聚合邀请结果与隧道双向字节；新增指标页；审计支持事件 / 关键字筛选、条数切换与 JSONL 导出，自动刷新可选 5/15/30 秒。
- **服务端接口**：新增 5 秒环形采样与 `/api/history`、`/api/invites`、`/api/tunnel-stats`，设备接口不再丢失心跳里的资源字段。
- **界面**：公网设备池与公网接入页重排，连接、任务、票据、接入表单统一网格与控件高度，补三步引导、元信息标签与响应式折行。

## 三、公网集群治理

公网环境不再默认可信，本版补上四层约束：

- **目标白名单（默认拒绝）**：公网任务必须先登记允许压测的域名 / `*.` 后缀 / IP / IPv4 CIDR / 端口；白名单为空时一律拒绝，避免 relay 被当成压测跳板。
- **主控仅调度**：创建任务时可关闭「本机参与施压」，主控只做调度与合并，不占并发、不进报告节点。
- **调度审计与信任 relay**：主控新增 `cluster_audit`，记录任务创建 / 准备 / 开跑 / 中止 / 关闭、邀请、白名单与信任变更；首次连接固化 relay 证书指纹，指纹变化直接拒绝并提供「重置信任」。
- **任务 journal**：新增 `cluster_job_journal` 保存任务状态与节点游标，异常退出后启动标记 `interrupted`，仍可核对已收到多少采样。

### 断线不再毁掉报告

- **15 秒宽限**：relay 任务节点断线先进入「重连中」并显示倒计时（默认 15 秒，可配），到期未回才判失联；局域网行为不变。
- **引擎级采样补发**：断线期间施压机本机引擎继续运行，采样进本地环形缓冲（900 秒）；relay 检测到隧道断开后自动续签票据（每设备最多 3 次），主控收到票据自动重拨，从节点带 `resumeToken` 重连并补发缺口，主控按 elapsed 秒去重，报告不再缺段。

### 报告与诊断

- 集群报告新增 `transport` / `relayId` / `clockQuality` 三个元数据，公网任务在报告备注写明「经公网 relay 中转（relayId=…）」，事后可与局域网任务区分。
- 时钟质量按最差从节点的不确定度给出 good / warn / poor / unknown，与排障口径一致。
- 节点新增调度时间线：接入、下发配置、目标预检、就绪、开跑、首条采样、结束、失联、中止、拒绝，最多 24 条。
- 主节点页新增「时间线」抽屉与「复制诊断」：诊断包包含任务、节点、时间线与 relay 状态，脱敏后可直接贴给排障人员；公网任务标题旁显示「公网 · relayId」。
- 面板概览新增主机 CPU、内存、网卡速率三张卡（Linux 读 `/proc`，其他平台显示 —）。

### 协议一致性

- 新增 `../../protocol/vectors/control.json`：Python 与 Rust 共读同一份字段、错误码与握手样例，任一侧漂移即测试失败。

## 四、加入流程简化

- 主控连接参数（地址、指纹、组织密钥）加密持久化，进入页面自动连接，断线后 8 秒节流重连；组织密钥可一键清除。
- 公网任务卡新增「一键开局」：用首个配对任务创建公网任务并立即邀请全部空闲设备。
- 施压机粘贴 `astroman://` 加入串后自动解析并接入；设备令牌加密保存，应用重启或断线后自动恢复在线。
- 施压机新增「自动接受邀请」与「断线自动重连」开关：自动接受默认关闭以保留逐台确认，批量施压机可一键开启。

## 五、平台支持（Windows / macOS）

- **Windows 抓包对齐 macOS**：自动捕获在 Windows 上补上 PAC 按域名分流——写当前用户 `AutoConfigURL` 并临时关闭 WPAD 自动检测与全局代理，只把模型接口域名指向本机，停止 / 退出后按备份还原原 PAC 与代理设置；此前 Windows 只能退化为全局代理。
- **CI 补 macOS 门禁**：新增 macOS 的 Rust job（clippy + `cargo test --lib`，含 universal sidecar 准备），macOS 专属代码不再只在打 tag 发版时才编译。
- 两个平台的安装包矩阵不变：macOS universal dmg、Windows x64 / x86（标准、离线、便携）。

## 六、部署口径变更（2026-12-11）

relay 的 Linux 部署口径统一如下，脚本、systemd 单元与文档同时落地：

| 项 | 旧口径（历史） | 现行口径 |
| --- | --- | --- |
| 安装目录 | `/opt/astroman-relay` | `/app/astroman` |
| 数据 / 备份 | `/var/lib/astroman-relay`、`/var/backups/astroman-relay` | `/app/astroman/data`（0700）、`/app/astroman/backup` |
| 运行用户 | 安装脚本创建系统用户 `astroman` | **不新建用户**：执行 `sudo` 的登录用户（直接 root 登录则为 root） |
| 443 绑定 | 由单元能力授予 | `AmbientCapabilities=CAP_NET_BIND_SERVICE`，进程不升 root |
| 自定义 | 需手工改单元 | `--dir` / `--data-dir` / `ASTROMAN_RELAY_USER`，安装脚本自动渲染单元 |

- 影响面：`install-relay.sh`、`relay-ctl.sh`、`bootstrap-relay.sh`、`local-sim.sh`、`astroman-relay.service`、`Dockerfile`、`relay.example.json` 全部对齐；`relay-ctl` 的运行用户改为从单元 `User=` 读取。
- 迁移：本版为 relay 首次对外发布，**无需迁移**；旧路径与 `astroman` 用户只可能出现在部署 / 运维文档的历史排障记录里，均标注「当时版本」。
- 本机验证：`bash deploy/local-sim.sh up` 在 OrbStack 实装成功，日志可见安装目录 `/app/astroman`、数据目录 `/app/astroman/data`，`systemctl status astroman-relay` 为 active，`https://127.0.0.1:9443/healthz` 返回 `{"ok": true}`。

## 七、发版流水线与离线包

- **Release 附带最小离线包**：每次发版在附件生成 `astroman-relay.tar.gz`（固定链接始终指向最新版，含 `../../relay` 与安装所需的 `deploy/`）与 `astroman-relay-<版本号>.tar.gz`、两份 SHA-256；内网 / 私有仓库可直接下载安装（见 [relay 部署手册](../deployment/relay-deployment.md#0-最快部署推荐)）。
- **一个压缩包、一条命令**：上传、解压到 `/app/astroman`、`sudo bash /app/astroman/deploy/install.sh` 即完成安装并打印面板/令牌/指纹/组织密钥/加入串；卸载为 `sudo bash /app/astroman/deploy/uninstall.sh --yes`（`--keep-data` 保留数据）。装完代码、配置、证书、`org.key`、`data/`、`backup/`、`../../deploy` 全在 `/app/astroman`。
- **CI 结构校验**：relay job 用与 `release.yml` 相同的文件清单先打一遍包，并要求 `install.sh` / `uninstall.sh` / 单元 / `relay-ctl.sh` 齐全，`../../deploy` 改名或漏文件在 CI 就会失败。
- **macOS 构建门禁**：新增 macOS Rust job（clippy + 单测），macOS 专属代码在日常提交即可被检出。

## 兼容与升级

- 数据库版本升到 **v26**：新增 `cluster_audit`、`cluster_trusted_relays`、`cluster_job_journal` 三张表，启动自动创建，旧库无需手工处理；旧报告、旧计划、旧数据池保持可读。
- 主从协议为 **v3**：主从节点必须同版本；局域网行为与 v1.1.9 一致，公网链路为本版新增。
- 桌面端安装包覆盖安装保留全部数据；回退旧版前请先备份，旧版本无法打开更高版本的数据库。
- relay 为独立服务，与桌面端版本解耦：协议向量保证双侧一致，升级 relay 时用 `relay-ctl upgrade`（内部走 drain）。

## 验证

- Rust：`cargo check --lib`、`cargo test --lib`（573 例通过）、`cargo clippy --lib --all-targets -- -D warnings`、`cargo fmt --check --all`、`cargo audit`。
- 前端：`npm run test`（484 例通过）、`npx vue-tsc --noEmit`、`npm run build`、`npm run ui:check`。
- relay：`python3 -m unittest discover -s relay/tests`（139 例通过）；`local-sim.sh up` 实装到 `/app/astroman` 后实测 443/8443/9443 发布、面板 HTTPS 与接口。
- Windows 专属分支（`AutoConfigURL` PAC 接管与还原）本机无法交叉编译（`aws-lc-sys` 需要 Windows SDK），由 `ci.yml` 的 Windows job 编译并跑单测，兼容性矩阵第 8 项留作真机回归。
- 离线包：本地按 CI 同一份清单打包 25 个条目、约 84 KB（已剔除 `../../relay/tests`），解压后 `bash -n` 与 `compileall` 通过，`python3 -m relay --help` 可独立运行。

## 已知边界

- relay 只中转 TCP 控制面与隧道流量，不做 VPN；跨网段压测仍需双方能访问 relay 的 443 / 8443。
- 公网自动重连只在桌面端运行且停留在「分布式压测」页时生效（8 秒节流），应用退出后不会后台重连。
- 运维面板的趋势数据是服务端内存里的 15 分钟环形缓冲，不落库，relay 重启后从零积累。
- 目标白名单按域名 / IP / 端口匹配，不做请求内容级审计。
- 压测引擎仍为 HTTP / HTTPS，gRPC 与 WebSocket 压测尚未提供。
