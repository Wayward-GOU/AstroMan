# relay 安全基线与运维检查表

> 适用范围：公网 relay 服务端、桌面端「公网设备池 / 公网接入」、本机 OrbStack 模拟部署。
> 相关文档：[relay 部署与运维](relay-deployment.md)、[relay 完整操作手册](relay-operations-manual.md)、[公网联网操作说明](relay-online-operation-guide.md)。
> 最近审计：2026-12-11（按最小改动原则完成一轮默认值加固，见 §4）。

## 1. 安全默认值

| 项 | 默认行为 | 为什么 |
| --- | --- | --- |
| 主机防火墙 | **不自动修改**；需要放行时显式 `--open-firewall` | 避免安装脚本在不知情的情况下改变服务器网络暴露面；企业变更需走审批 |
| 云安全组 | 不处理，只提示 | 脚本无法跨云厂商修改安全组；必须由运维在控制台确认 |
| 面板监听 | `127.0.0.1:9443`，走 SSH 隧道 | 面板含组织、设备、审计数据，不对公网直接暴露 |
| 面板 HTTPS | `--panel-public` 或非回环监听时自动启用（自签证书） | 避免公网明文传输 Bearer token |
| 面板认证 | Bearer token，常量时间比较；单 IP 60 秒内失败 10 次返回 429 | 防止在线暴力尝试 |
| 面板会话 | 登录（token + 可选 TOTP）换默认 12 小时会话令牌，只存内存与 SHA-256；到期 / 重启即失效；默认 30 分钟无请求自动失效（`adminSessionIdleMinutes`，0 关闭）；会话绑定签发时的来源地址，令牌被复制到其他主机需重新登录 | 缩短浏览器凭据的有效窗口 |
| 面板二次因子 | 可选 TOTP（`adminTotpSecret`），±1 个 30 秒窗口，同一步动态码只能用一次 | 令牌泄露时仍需第二把钥匙 |
| 面板响应头 | CSP、`X-Frame-Options: DENY`、`Referrer-Policy: no-referrer`、`nosniff`、`no-store` | 降低 XSS / 点击劫持 / 缓存泄露风险 |
| 面板请求体 | 除批量撤销票据（`{"ids": [...]}`，单次 ≤ 100）外不需要请求体；超过 64 KB 返回 413 | 避免恶意大包占内存 |
| 证书有效期 | 365 天，含 SAN / keyUsage / serverAuth / CA:TRUE | 缩短私钥泄露影响窗口；到期前按 §3.3 轮换 |
| 组织密钥 | 安装时生成，`org.key` 0600；不在数据库中 | 泄露即等于组织身份泄露，必须单独保管 |
| 终端输出 | `relay-ctl info` 默认掩码；`handoff` 才输出明文密钥与加入串 | 避免令牌出现在日常日志 / 终端历史里 |
| 模拟容器 | 仅发布到 `127.0.0.1`；容器使用 privileged + systemd | 仅用于本机演练，不能放在承载生产服务的宿主机上 |
| 施压机自动接受邀请 | 默认关闭 | 保留「本机逐台确认」的同意边界；批量机器可显式打开 |

## 2. 企业部署检查表

### 2.1 网络与暴露面

- [ ] 只放行控制面与隧道面端口（默认 443/8443）；面板端口（默认 9443）仅管理网或 SSH 隧道。
- [ ] 自定义端口时同步云安全组与主机防火墙；控制面改用大于 1024 的端口后，可从单元删除 `CAP_NET_BIND_SERVICE`。
- [ ] 云安全组与主机防火墙同时配置，且来源限制到实际施压机 / 管理网网段。
- [ ] 不使用 `--panel-public` 时，确认 9443 未对公网监听：`ss -lntp | grep 9443`。
- [ ] 域名已完成备案 / 合规确认；未备案时评估非 443 端口或境外节点。
- [ ] 关闭服务器休眠：`systemctl mask sleep.target suspend.target`。

### 2.2 身份与密钥

- [ ] `relay.json`、`relay.key`、`org.key` 权限 0600，属主为运行用户（执行 `sudo` 的登录用户）。
- [ ] 组织密钥只存在主控与 relay 的 `org.key`，不写聊天、工单、截图。
- [ ] 面板令牌默认掩码查看；确需明文时用 `relay-ctl handoff`，并只走可信渠道转发。
- [ ] 加入串按机器数量签发，一次性、24 小时；泄露立即在面板「票据」页或 `org.ticket.revoke` 撤销（撤销后该票据不可再登记）。
- [ ] 人员离职 / 项目结束：吊销设备、轮换组织密钥、必要时熔断组织。
- [ ] 主控组织密钥与施压机设备令牌在桌面端 AES 加密保存，不手工复制到明文配置。
- [ ] 公网目标白名单按任务登记（默认拒绝）：`公网设备池 → 目标白名单`，只写必要域名/IP 与端口；不要长期保留 `*`。
- [ ] 主控首次连接 relay 会固化证书指纹；指纹变化会直接拒绝连接，确认证书轮换后再点「重置信任」。

### 2.3 TLS 与证书

- [ ] `tls.enabled=true`，`minVersion` 不低于 `tls1.2`。
- [ ] 客户端填写 `relay-ctl info` 输出的证书指纹；不要长期关闭校验。
- [ ] 证书到期前 30 天轮换：先生成新证书 → 分发新指纹 → 维护窗口替换 → 冒烟验证。
- [ ] 切换服务器时复制同一份证书与私钥，保持指纹不变。

### 2.4 面板

- [ ] 通过 SSH 隧道访问：`ssh -N -L 9443:127.0.0.1:9443 <user>@<relay-host>`。
- [ ] 面板令牌不写进 URL、不截图、不贴在公开群；关闭浏览器后 sessionStorage 自动清除。
- [ ] 面板登录用短期会话（默认 12 小时）；生产环境建议启用 TOTP：`sudo bash deploy/relay-ctl.sh 2fa` → 写入 `adminTotpSecret` → restart；启用后 `/api/*` 只接受会话令牌，长期令牌仅用于 `/metrics`。
- [ ] 长期令牌设置绝对过期时间（`adminTokenExpiresAt`），到期前轮换 `adminToken` 并重启；`relay-ctl info` 会显示令牌有效期与二次因子状态。
- [ ] 吊销组织 / 中止任务 / 强制下线 / 撤销票据均需输入目标 ID，确认操作人后再执行；动作会写审计（`org.revoked` 等）。批量撤销（单次 ≤ 100 张）同样先确认，逐张写 `ticket.revoked`（`detail.batch=true`）。
- [ ] 组织页「在线主控连接」可核对组织、主控名称、来源 IP 与连接建立时间；来源 IP 是 relay 看到的 TCP 对端地址（反向代理 / NAT 后为代理地址），异常登录结合审计 `org.auth_failed` 的 peer 字段一起看。
- [ ] 关注概览首屏告警条：CPU / 内存 ≥ 90%、数据目录磁盘 ≥ 85% 时先处理主机资源，再排查网络与客户端。
- [ ] 定期导出审计 JSONL 归档；发现异常先熔断组织，再定位设备与目标。
- [ ] `/metrics` 与面板共用 Bearer token，只给监控系统抓取；抓取配置里的 `credentials` 按密钥管理，不入公开仓库。
- [ ] 主控侧同样留痕：`cluster_audit` 记录任务创建/准备/开跑/中止/关闭、邀请、白名单与信任变更；排障与追责以这两侧审计交叉核对。

### 2.5 运行与数据

- [ ] relay 以执行 `sudo` 的登录用户运行（直接 root 登录则为 root；`User=` 由安装脚本写入），systemd 单元保留 `ProtectSystem`、`NoNewPrivileges`、`CAP_NET_BIND_SERVICE` 等加固。
- [ ] 数据目录独立磁盘，容量与保留期满足审计要求（建议 ≥ 180 天）。
- [ ] 备份使用 `relay-ctl backup`，包含 `relay.db`、`relay.json`、证书与 `org.key`；备份包 600 并按密钥标准加密保管。
- [ ] 恢复演练至少一次：`relay-ctl restore <tar.gz> --yes`，恢复后确认主控可连接。
- [ ] 升级前备份、`relay-ctl check`、维护窗口内重启；保留上一个版本目录便于回滚。
- [ ] 退役 / 卸载：先吊销全部设备并轮换组织密钥，再 `relay-ctl uninstall --purge --yes`；删除数据目录与备份中的 `org.key`、证书私钥，按密钥销毁流程留痕。

### 2.6 供应链与发布

- [ ] 引导安装固定 `--ref` 标签，生产追加 `--sha256` 校验安装包。
- [ ] CI 保持 `cargo audit`、`npm audit`、`cargo test`、前端测试与构建门禁。
- [ ] relay 仅依赖 Python 标准库；Docker 镜像非 root 运行，不把私钥打进镜像层。
- [ ] 发布包与安装脚本的变更走代码评审，不在服务器上手改脚本后长期运行。

## 3. 常见操作

### 3.1 只放行必要端口

```bash
# 显式让安装脚本放行
sudo bash deploy/install-relay.sh --domain relay.example.com --open-firewall
# 或安装后手工放行
sudo ufw allow 443/tcp && sudo ufw allow 8443/tcp
sudo firewall-cmd --permanent --add-port=443/tcp --add-port=8443/tcp && sudo firewall-cmd --reload
```

### 3.2 查看安全状态

```bash
sudo bash deploy/relay-ctl.sh status      # 端口、healthz、指纹
sudo bash deploy/relay-ctl.sh info        # 面板/组织信息（默认掩码）
sudo ss -lntp | grep -E ':(443|8443|9443)\b'
stat -c '%a %U:%G %n' /app/astroman/relay.json /app/astroman/*.key
```

### 3.3 证书轮换（自签 + 指纹固定）

1. 生成新证书（SAN 不变），计算新指纹；
2. 先把新指纹分发给主控与全部施压机；
3. 维护窗口内替换 `relay.crt/relay.key`，`relay-ctl check` 后重启；
4. 用一台设备接入冒烟，确认无 `E_TLS` / 指纹错误；
5. 旧证书保留一个周期用于回滚。

### 3.4 事件处置

1. 面板或 `org.kill` 熔断组织，断开全部连接；
2. 吊销可疑设备、撤销未使用票据；
3. 导出审计，定位邀请、设备、目标与时间窗；
4. 轮换组织密钥（`relay-ctl org-key --rotate`），重新分发加入串；
5. 复盘泄露路径，收紧配额、来源网段与面板暴露方式。

### 3.5 目标白名单与信任 relay

```text
公网设备池 → 目标白名单：每行一条，保存时逐条校验
  example.com          任意端口
  *.api.example.com    任意子域（不含根域）
  203.0.113.10         单个 IP
  10.0.0.0/8           IPv4 CIDR
  pay.example.com:8443 限定端口
  *                    放开全部（仅演练，不建议）
```

- 白名单为空时**所有公网任务都会被拒绝**，这是默认值，不是故障；
- 规则只影响主控创建公网任务，relay 不做拦截，因此按组织收紧即可；
- 主控首次连接 relay 后固化证书指纹；后续指纹不一致会拒绝连接并提示先「重置信任」；
- 审计可用 `cluster_audit_list` 查询，白名单与信任变更都会留痕。

## 4. 本次安全审计与加固记录

| 编号 | 级别 | 问题 | 处理 |
| --- | --- | --- | --- |
| SEC-01 | 中 | 安装脚本默认自动修改主机防火墙，企业变更不可预期 | 改为显式 `--open-firewall`；未放行时打印 ufw / firewalld / 安全组提示 |
| SEC-02 | 中 | 面板缺少 CSP / 防嵌套 / Referrer 等响应头 | 统一加 CSP、`X-Frame-Options: DENY`、`no-referrer`、`nosniff`、`no-store` |
| SEC-03 | 中 | 面板 Bearer token 可被在线暴力尝试 | 单 IP 60 秒 10 次失败后 429，并记录告警日志（不记录 token） |
| SEC-04 | 低 | POST 请求体 Content-Length 无上限 | 超过 64 KB 直接 413，不读取大包 |
| SEC-05 | 中 | 自签证书默认 10 年，私钥泄露影响窗口过长 | 默认改为 365 天，补 keyUsage / serverAuth / CA:TRUE |
| SEC-06 | 低 | `relay-ctl info` 直接打印组织密钥明文 | 默认掩码；完整交付改用 `handoff` 并显式提示敏感信息 |
| SEC-07 | 低 | OrbStack 模拟容器以 privileged 运行，文档未提示 | 输出与文档明确「仅本机模拟，勿用于生产宿主机」 |
| SEC-08 | 信息 | relay 在 TLS 终止后可见隧道字节 | 属于当前架构边界，文档持续标注；需要更强隔离时在业务侧做应用层加密 |
| SEC-09 | 高 | 公网任务没有目标白名单，可能被当压测跳板 | 新增默认拒绝白名单（域名/后缀/IP/CIDR/端口），创建任务前强制校验 |
| SEC-10 | 中 | 主控未记录 relay 证书指纹变化，换证书静默接受 | 首次信任固化指纹（归一化比较），变化直接拒绝，需显式重置 |
| SEC-11 | 中 | 主控侧没有调度审计，邀请与任务操作无法追责 | 新增 `cluster_audit`，覆盖任务、邀请、白名单与信任变更 |
| SEC-12 | 低 | 主控异常退出后无法核对节点收到多少采样 | 新增 `cluster_job_journal` 保存节点游标，启动标记 `interrupted` |
| SEC-13 | 高 | 面板长期 Bearer token 没有过期，也没有二次因子 | 登录换短期会话（默认 12 小时，内存存储）；可选 TOTP 二次因子与 `adminTokenExpiresAt` 绝对过期；启用 2FA 后长期令牌只保留 `/metrics` 用途 |

## 5. 已知边界（不要误认为已防护）

- relay 是 TLS 终止点，隧道字节对 relay 可见；当前没有会话级端到端加密。
- 目标归属只依赖白名单与授权流程，没有 DNS TXT / 文件校验；`*` 规则等于放弃这层保护。
- 面板会话只存在 relay 内存里，relay 重启后需要重新登录（这是有意的：会话不落盘）；长期 `adminToken` 用于登录与 Prometheus 抓取，启用 2FA 后它不能直接访问面板 API。
- 自签证书 + 指纹固定需要人工分发；轮换必须协调主控与施压机，并显式重置信任。
- 自动重连只在桌面端运行且停留在「分布式压测」页时生效；公网断线有 15 秒宽限，断线期间 agent 本机引擎继续运行、采样进本地缓冲（900 秒），重连后自动补发并按 elapsed 去重；超过宽限或 3 次自动续传仍失败才判失联。
- 单任务 64 节点、单 relay；更大规模需要单独评估容量与隔离。

## 6. 文档索引

| 文档 | 内容 |
| --- | --- |
| [relay-deployment.md](relay-deployment.md) | 服务端部署、端口、证书、备份、Docker、排障 |
| [relay-operations-manual.md](relay-operations-manual.md) | 完整运维手册、面板、验收、实机验证记录 |
| [relay-online-operation-guide.md](relay-online-operation-guide.md) | 主控 / 施压机端到端联网流程、故障排查 |
| [relay-protocol.md](relay-protocol.md) | 控制面与隧道协议 |
| [enterprise.md](enterprise.md) | 桌面端企业部署、策略与渠道 |
| [faq.md](../getting-started/faq.md) | 面板、加入串、自动连接的常见问题 |
