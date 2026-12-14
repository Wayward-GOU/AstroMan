# AstroMan v2.0.1 发布说明

> 发布日期：2026-12-14
> 版本主题：公网 relay 运维面板企业化、面板会话与二次因子、分布式节点身份与追溯、relay 自定义端口与 CentOS 兼容

v2.0.1 是 v2.0.0 的维护版本，不改变压测协议（主从仍为 v3）与桌面端运行方式。本版把公网 relay 的运维面板补到「可长期托管」的程度，给分布式压测补上节点身份与追溯，并让 relay 部署适配自定义端口与 CentOS 7；数据库升到 v27，旧任务、旧报告与旧节点保持可读。

## 一、公网 relay 运维面板

- **Prometheus 文本指标**：新增 `GET /metrics`（`text/plain; version=0.0.4`），指标名里的 `.` 转 `_`、同名只声明一次 `TYPE`、非数字值跳过，附 `relay_uptime_seconds`；`scrape_config` 示例见 [部署文档](relay-deployment.md) §15.1。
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

- **三个端口可配**：`deploy/install-relay.sh` 新增 `--control-port` / `--tunnel-port` / `--admin-port`（默认 443 / 8443 / 9443），三项互斥校验、范围 1..65535；`--init` 生成的 `publicUrl` 跟随控制面端口，面板默认仅监听回环。
- **加入串跟随实际端口**：`handoff` / `join` 未显式传 `--tunnel-port` 时读取 `relay.json` 的 `listen.tunnel`，避免自定义端口后加入串仍指向 8443；`astroman://relay?...&tunnel=<port>` 客户端已支持。
- **运维脚本读配置**：`relay-ctl status` 从 `relay.json` 解析控制面 / 隧道面 / 面板端口做 `ss` 监听检查与 `http|https` 健康检查，不再写死默认值；`relay-ctl` 解析软链与脚本目录，`--dir /srv/astroman` 这类自定义安装目录也能用。
- **Python 解释器可控**：安装器支持 `PYTHON_BIN` 指定 3.9+ 解释器，检查版本后把实际路径写进 systemd 单元与 `${INSTALL_DIR}/.python`，修复 CentOS 7 自带 Python 3.6 导致的启动失败。
- **OpenSSL 兼容**：证书生成改用临时 OpenSSL 配置文件写 `[v3_req] / [alt_names]`，不再依赖 `-addext`，兼容 CentOS 7 的 OpenSSL 1.0.2；IP 用 `IP.1`、域名用 `DNS.1`。
- **安装产物齐全**：`bootstrap` 安装同样复制 `deploy/` 并在安装目录生成 `relay-ctl.sh`、软链 `/usr/local/bin/relay-ctl`，`relay-ctl upgrade` 不再依赖原始离线包。
- **文档与离线包**：README 的 relay 安装方式改为「本地下载离线包 → 上传服务器 → 解压安装」，明确没有域名直接用公网 IP；离线包纳入五篇 relay 文档，服务器无外网也能查操作说明。

## 三、面板登录：短期会话 + TOTP 二次因子

- **会话令牌**：`POST /api/session` 用 `adminToken` 换取会话令牌，默认 12 小时（`adminSessionTtlHours` 可调 1..168）；只存内存与 SHA-256，relay 重启即失效；`POST /api/logout` 注销，`GET /api/session` 查看类型、到期时间与是否启用二次因子。
- **TOTP**：新增 `relay/totp.py`（RFC 6238，±1 个 30 秒窗口、同一步动态码防重放）；`python3 -m relay --gen-2fa` 或 `sudo bash deploy/relay-ctl.sh 2fa` 生成密钥与 `otpauth://` 链接，写入 `relay.json` 的 `adminTotpSecret` 后重启生效。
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
- [压测文档](load-testing.md) 补节点身份说明与「集群排障对照表」；[开发文档](development.md) 补 relay 门禁命令与当前测试数量。
- `skill/astroman-relay-ops` 新增面板登录 / 会话 / 2FA / 票据 / CSV / 指标运维口径，并补自定义端口、`PYTHON_BIN` 与 CentOS 注意事项；`astroman-backend` 补 NodeFacts 与 DB v27；`astroman-frontend` 补节点详情与令牌约定；`astroman-dashboard` 的 FAQ 更新为 32 条。
- CI 的 relay job 覆盖编译检查、190 项单测、部署脚本语法与探针可执行；发布流水线新增发布前校验（tag 与版本号一致、relay 编译与单测），避免不一致的 tag 触发发布。
- 首页 FAQ 新增「没有公网 IP / 跨城市怎么压测」，引导第 6 步补公网 relay 中转。

## 六、升级须知

### 桌面端

直接覆盖安装即可。数据库启动自动迁移到 v27，旧任务、旧报告、旧计划与旧节点不受影响；主从协议仍为 v3，主从节点需同版本。

### relay 服务端

- 用新离线包执行 `sudo bash deploy/relay-ctl.sh upgrade`，或替换 `relay/` 目录后 `sudo systemctl restart astroman-relay`；`relay.json`、证书、`org.key` 与数据目录保持不变。
- 新增配置项（`adminTokenExpiresAt`、`adminTotpSecret`、`adminSessionTtlHours`）都可选，不配置时行为与 v2.0.0 一致。
- 自定义端口只在 v2.0.1 及之后的安装器支持；升级已有部署时请沿用原端口（或显式传 `--control-port / --tunnel-port / --admin-port`），否则加入串会指向旧端口。
- relay 重启后会话令牌全部失效，需要重新登录；启用二次因子的部署请提前把 `otpauth://` 链接交付给运维。
- 回滚：`sudo bash deploy/relay-ctl.sh restore <备份包> --yes` 还原数据，再换回旧版 `relay/` 代码并启动；数据库迁移由启动流程自动完成，不要手工改表。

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
