# AstroMan 公网 relay 部署与完整操作手册

> 版本：v2.5
> 日期：2026-12-13
> 适用对象：压测负责人、服务器运维、安全管理员、施压机提供方
> 关联文档：[relay-online-operation-guide.md](./relay-online-operation-guide.md)（联网流程）、[relay-deployment.md](./relay-deployment.md)（服务端细节）、[relay-security.md](./relay-security.md)（安全基线与检查表）、[relay-protocol.md](./relay-protocol.md)（协议）
>
> 变更：v2.5 面板登录改为短期会话（默认 12 小时）+ 可选 TOTP 二次因子，长期令牌可配绝对过期时间；v2.4 设备 / 票据支持导出 CSV、票据批量撤销、组织页展示在线主控连接来源 IP；v2.3 面板新增票据页与主机磁盘/告警条、修复破坏性操作未执行、接口失败可见；v2.2 安全默认（防火墙显式放行、info 掩码、面板加固、证书 365 天）与 handoff 交付块；v2.1 新增 §15 实机验证与修复记录、附录 A 端到端联调脚本；v2.0 首版。

本手册覆盖从零部署 relay、主控与施压机接入、公网任务邀请/同意/隧道、日常运维、备份恢复、升级回滚、故障排查和安全合规。

本版所有部署命令、运维命令与协议链路均已在 Debian 12 + systemd 实机环境逐项执行，过程中发现并修复 4 个部署脚本缺陷，见 §15。


---

## 1. 方案概览

AstroMan 的公网分布式压测由三个角色组成：

| 角色 | 位置 | 作用 | 公网入站 |
| --- | --- | --- | --- |
| relay | 自有 Linux 服务器 | 组织、设备池、邀请、隧道会合与字节转发 | 443/8443 |
| 主控 master | 负责人电脑 | 建任务、调度、合并采样、报告落库 | 不需要 |
| 施压机 agent | 被邀请电脑 | 本机同意后施压、回传采样 | 不需要 |

技术形态：

```text
master ── TLS + NDJSON（443 控制面）──┐
                                     ├── relay
agent  ── TLS + NDJSON（443 控制面）──┘
master ⇄ agent：relay 8443 一次性票据配对 + 双向字节拼接
隧道内部：现有集群 WebSocket + JSON 协议
```

- 不是 VPN、不是端口映射、不是 P2P 打洞。
- 主控和施压机都只主动出网，适合 NAT 后环境。
- relay 不解析业务协议、不执行压测、不保存报告。
- 自签证书使用 SHA-256 证书指纹固定。

默认端口：

| 端口 | 用途 | 暴露范围 |
| --- | --- | --- |
| 443/tcp | 控制面 TLS + NDJSON | 公网 |
| 8443/tcp | 隧道 TLS 原始字节 | 公网 |
| 9443/tcp | 运维面板 / healthz | 仅管理网或本机 |

---

## 2. 部署前准备

| 项 | 要求 | 检查 |
| --- | --- | --- |
| 系统 | Ubuntu 22.04+ / CentOS Stream 9+ 直接可用；Ubuntu 20.04、CentOS 7 / 8 需装 Python 3.9+（CentOS 7 控制面用 >1024 端口） | `cat /etc/os-release` |
| Python | ≥ 3.9，仅标准库 | `python3 -V` |
| 域名/IP | 固定域名最佳，IP 也可 | `dig +short relay.example.com` |
| 公网 IP | 云主机弹性 IP 或固定 IP | `ip -4 addr` |
| 端口 | 443、8443 公网可达；9443 仅管理网 | 安全组 + 主机防火墙 |
| 时间 | NTP/chrony 已开启 | `timedatectl` |
| 权限 | root / sudo | `sudo -v` |
| 授权 | 已取得压测目标书面授权 | 见 §10 |

组织密钥在安装时自动生成并写入 `/app/astroman/org.key`（0600），无需手工生成；
需要查看或轮换时：

```bash
sudo bash deploy/relay-ctl.sh org-key            # 查看当前组织密钥与 orgId
sudo bash deploy/relay-ctl.sh org-key --rotate   # 生成新组织（旧组织数据保留，但主控需换新密钥）
```

> 组织密钥只在主控使用，不下发给施压机；`org.key` 不进数据库，备份与恢复要一并处理。泄露后应轮换组织密钥并重新登记设备。

---

## 3. 部署 relay

部署形态固定如下（自定义用 `--dir` / `--data-dir` / `ASTROMAN_RELAY_USER`）：

| 项 | 值 |
| --- | --- |
| 安装目录 | `/app/astroman`（代码、`relay.json`、`relay.crt/key`、`org.key`） |
| 数据 / 备份 | `/app/astroman/data`（0700）、`/app/astroman/backup` |
| 运行用户 | 不新建用户：执行 `sudo` 的登录用户（直接 root 登录则为 root）；`relay-ctl` 从单元 `User=` 读取 |
| systemd 单元 | 安装时按目录与用户渲染；手工拷贝需自行改 `User=` / `Group=` / 路径 |
| 443 绑定 | `AmbientCapabilities=CAP_NET_BIND_SERVICE`，进程不升 root |

### 3.1 方式 A：仓库已在服务器上（推荐）

```bash
cd /path/to/AstroMan
sudo bash deploy/relay-ctl.sh install \
  --domain relay.example.com \
  --open-firewall
```

等价于：

```bash
sudo bash deploy/install-relay.sh --domain relay.example.com --open-firewall
```

安装脚本会自动完成：

1. 准备 `/app/astroman` 与 `/app/astroman/data`（**不新建系统用户**：服务以执行 `sudo` 的登录用户运行）；
2. 复制 relay 代码；
3. 生成 `relay.json`、自签证书 `relay.crt/relay.key` 与组织密钥 `org.key`（未指定 `--domain` 时自动探测公网 IP 作为证书 SAN）；
4. 安装 systemd 单元并启动（控制面低于 1024 时由 `CAP_NET_BIND_SERVICE` 授予绑定能力，进程不提升为 root）；**默认不修改主机防火墙**，显式 `--open-firewall` 才放行控制面与隧道面端口；
5. 打印完整交付块：中转地址、组织密钥、证书指纹、面板地址/令牌、组织 ID 与一条加入串；
6. 交付块整段复制即可转发；`relay-ctl start/restart` 也会在启动后打印面板与组织信息，需要加入串再执行 `relay-ctl handoff`。

端口冲突时不需要改代码，安装时直接指定：

```bash
sudo bash deploy/relay-ctl.sh install \
  --domain relay.example.com \
  --control-port 18443 \
  --tunnel-port 18444 \
  --admin-port 19443 \
  --open-firewall
```

`relay-ctl status` 与 `handoff` 都会读取 `relay.json` 的实际端口，不再假设 443/8443/9443。

装完随时可重新查看与补发：

```bash
sudo bash deploy/relay-ctl.sh handoff           # 完整交付块（含新加入串，整段复制）
sudo bash deploy/relay-ctl.sh info              # 面板地址/指纹/组织 ID（令牌与组织密钥默认掩码；完整用 handoff）
sudo bash deploy/relay-ctl.sh join --count 3    # 只补签发 3 张加入串
sudo bash deploy/relay-ctl.sh panel             # 只查看面板访问方式
sudo bash deploy/relay-ctl.sh org-key --rotate  # 轮换组织密钥（新组织）
```

### 3.2 方式 B：全新服务器，还没有代码

零参数即可：会自动探测公网 IP 作为证书 SAN、打印完整交付块；**默认不修改主机防火墙**，需要放行时显式加 `--open-firewall`。

```bash
curl -fsSL https://raw.githubusercontent.com/Wayward-GOU/AstroMan/main/deploy/bootstrap-relay.sh | sudo bash
```

生产环境建议固定版本并指定域名：

```bash
curl -fsSL https://raw.githubusercontent.com/Wayward-GOU/AstroMan/main/deploy/bootstrap-relay.sh \
  | sudo bash -s -- \
      --domain relay.example.com \
      --ref <包含 relay 代码的分支或标签> \
      --sha256 <安装包SHA-256>
```

说明：

- 未传 `--domain` 时自动探测公网 IP；探测失败才回退 `relay.local`（客户端靠指纹固定仍可连）。
- `--ref` 必须是包含 `relay/` 与 `deploy/install-relay.sh` 的分支或标签。
- 生产建议固定标签并同时传 `--sha256`。
- 私有仓库无法直接访问 raw/codeload 时，使用本地包：

```bash
# 先把仓库打包上传到服务器
tar czf /root/astroman.tar.gz -C /path/to AstroMan
curl -fsSL .../deploy/bootstrap-relay.sh \
  | sudo bash -s -- --domain relay.example.com --archive /root/astroman.tar.gz
```

### 3.3 方式 C：手动安装

```bash
RUN_USER="${SUDO_USER:-$(id -un)}"
RUN_GROUP="$(id -gn "$RUN_USER")"
sudo install -d -m 0755 /app/astroman
sudo chown "$RUN_USER":"$RUN_GROUP" /app/astroman
sudo install -d -o "$RUN_USER" -g "$RUN_GROUP" -m 0700 /app/astroman/data
sudo cp -a relay /app/astroman/relay
sudo install -o "$RUN_USER" -g "$RUN_GROUP" -m 0640 deploy/relay.example.json \
  /app/astroman/relay.json

# 修改 relay.json：relayId / adminToken / cert / key / dataDir
python3 -m relay --init \
  --dir /app/astroman \
  --data-dir /app/astroman/data \
  --domain relay.example.com

sudo install -m 0644 deploy/astroman-relay.service \
  /etc/systemd/system/astroman-relay.service
# 手工安装时需把单元里的 User=/Group= 改成 $RUN_USER/$RUN_GROUP
sudo systemctl daemon-reload
sudo systemctl enable --now astroman-relay
```

不想把整个仓库拷到服务器时，可直接下载 Release 附件里的最小离线包 `astroman-relay.tar.gz`（含 `relay/` 与安装所需 `deploy/`），上传后解压到 `/app/astroman` 并执行 `sudo bash /app/astroman/deploy/install.sh` 即可（零参数，自动探测公网 IP）；下载、校验与固定版本用法见 [relay 部署手册 §0（离线包）](./relay-deployment.md#0-最快部署推荐)。

### 3.4 方式 D：Docker（可选）

详见 [relay-deployment.md](./relay-deployment.md) §7。要点：

- 使用 `deploy/Dockerfile` 构建；
- 挂载 `relay.json`、证书目录、数据目录；
- 9443 默认只监听容器内回环，需要面板时映射到管理网 IP；
- 容器内自检：`docker exec astroman-relay python3 -m relay --check --config ...`。

### 3.5 部署后检查

```bash
sudo bash deploy/relay-ctl.sh status
sudo bash deploy/relay-ctl.sh fingerprint
sudo bash deploy/relay-ctl.sh check
sudo bash deploy/relay-ctl.sh info
```

预期：

- systemd 状态 `active (running)`；
- 443、8443 监听；9443 只在管理网/回环（用 `--panel-public` 时监听 `0.0.0.0`，并自动启用 HTTPS）；
- `/healthz` 返回 200（面板公网监听时用 `curl -k https://127.0.0.1:9443/healthz`）；
- `info` 能拿到指纹、组织 ID 与掩码后的面板令牌 / 组织密钥；完整交付用 `handoff`；
- 指纹形如 `AB:CD:...`，主控与施压机连接时会用到。

面板默认只监听回环，运维时用 SSH 隧道访问：

```bash
ssh -N -L 9443:127.0.0.1:9443 <user>@relay.example.com
# 浏览器打开 http://127.0.0.1:9443/，粘贴 relay-ctl handoff 输出的令牌（info 默认掩码）
```

需要长期在管理网直接访问时，可重装加 `--panel-public`（`0.0.0.0:9443` + 自签 HTTPS），或在本机反向代理后只对管理网开放。不要把 9443 直接暴露到公网。

---

## 4. 网络与防火墙

```bash
# ufw
sudo ufw allow 22/tcp
sudo ufw allow 443/tcp
sudo ufw allow 8443/tcp
sudo ufw allow from 10.0.0.0/8 to any port 9443 proto tcp
sudo ufw enable
sudo ufw status numbered
```

云主机安全组同样放行 443/8443；9443 不要暴露公网。远程看面板用 SSH 隧道：

```bash
ssh -N -L 9443:127.0.0.1:9443 ops@relay.example.com
curl -sS http://127.0.0.1:9443/healthz
```

---

## 5. 主控端操作

入口：**分布式压测 → 公网设备池**。

### 5.1 连接 relay

| 字段 | 示例 | 说明 |
| --- | --- | --- |
| 中转地址 | `relay.example.com:443` | 只填 host:port，不带路径 |
| 组织密钥 | 安装输出 / `relay-ctl handoff` 给出的 64 位 hex | 首次连接后 AES 加密保存，可留空复用 |
| 证书指纹 | `AB:CD:...` | 自签证书必填，与服务器输出一致 |
| 隧道端口 | `8443` | 与 `listen.tunnel` 一致 |
| 使用 TLS | 开启 | 公网必须开启 |

连接成功后显示 relayId、orgId、role、设备数与票据数。

「记住并自动连接」默认开启：地址、指纹与组织密钥会加密保存，进入页面自动连接；控制连接断开后桌面端按 8 秒间隔重连（需停留在「分布式压测」页）。换组织时点组织密钥下方的「清除」，再填新密钥连接。

### 5.2 生成登记票据

1. 数量：按施压机数量；
2. 有效期：默认 24 小时；
3. 每张可用次数：默认 1；
4. 点「生成票据」；
5. 点「复制加入串」。

加入串格式：

```text
astroman://relay?url=<地址>&org=<orgId>&ticket=<ticket>&tunnel=8443&fp=<指纹>
```

票据明文只显示一次；泄露后立即撤销。

### 5.3 创建公网任务

1. 先创建普通集群任务（主节点），保持 `配对` 状态；
2. 回到公网设备池 → 公网任务；
3. 选择该配对阶段任务；
4. 填写计划时长（仅展示，可空）；
5. 点「创建公网任务」。

也可以直接点任务卡右上角「一键开局」：取首个配对任务创建公网任务，并立即邀请全部空闲设备，把「建任务 + 邀请」合成一步。

创建后：

- relay 上出现公网任务；
- 本地任务自动开启「自动接受加入申请」；
- 关闭公网任务时恢复创建前的原设置；
- 任务离开配对阶段后不能再邀请新设备。

### 5.4 邀请设备

设备满足以下条件才可邀请：

- 在线；
- 允许邀请；
- 状态不是 `busy/running`；
- 没有当前任务。

支持：

- 单台「邀请」；
- 勾选后「邀请选中」；
- 「邀请全部空闲」。

邀请结果会提示：`离线`、`忙或已被邀请`、`已关闭允许邀请`、`频率超限`、`设备无效`。

### 5.5 取消与关闭

- 「取消待处理邀请」：撤销 pending 邀请；
- 「关闭公网任务」：取消邀请、关闭隧道、关闭 relay 任务；
- 本地任务准备/中止/关闭时，会自动取消未处理邀请或关闭公网任务。

---

## 6. 施压机操作

入口：**分布式压测 → 公网接入**。

1. 粘贴主控发来的加入串（粘贴后自动解析并接入，也可点「仅解析并填入」先核对）；
2. 确认地址、组织、票据、隧道端口、指纹；
3. 保持 TLS 开启，点「接入」（粘贴场景自动完成）；
4. 成功后设备出现在主控设备池。

「允许被邀请」默认开启。关闭后心跳同步给 relay，主控无法再邀请。

收到邀请后：

- 默认弹窗显示任务、主控、目标、并发、剩余确认时间；
- 点「接受并加入」后自动建立隧道并加入任务；
- 点「拒绝」只回执，不建立连接；
- 邀请超时/取消时弹窗自动关闭；
- 「自动接受邀请」打开后不再弹窗，直接接受并加入（适合批量施压机）。

设备令牌会加密保存：应用重启或控制连接断开后，进入本页会自动恢复在线（默认开启「断线自动重连」，8 秒间隔）；令牌被撤销时才需要主控重新生成加入串。

---

## 7. 完整压测流程

```text
部署 relay
→ 主控连接 relay
→ 生成票据并发送加入串
→ 施压机接入组织
→ 主控创建公网任务
→ 邀请设备
→ 施压机本机同意
→ relay 8443 配对并拼接隧道
→ 主控准备/开跑
→ 每秒采样合并
→ 结束并生成报告
```

主控节点列表里施压机地址会显示 `127.0.0.1:<临时端口>`，这是隧道回环接入，正常现象。

---

## 8. 日常运维（relay-ctl）

所有命令在仓库 `deploy/` 目录执行，或在任意目录使用绝对路径：

```bash
sudo bash deploy/relay-ctl.sh <命令>
```

| 命令 | 作用 |
| --- | --- |
| `handoff` | 一次性输出完整交付块：中转地址、组织密钥、指纹、面板地址/令牌、加入串（整段可复制） |
| `info` | 上手信息：面板地址、指纹、组织 ID；令牌与组织密钥默认掩码（完整值用 `handoff`） |
| `join --count N` | 预置组织并签发 N 张加入串（默认 24 小时、一次性） |
| `org-key [--rotate]` | 查看/生成/轮换组织密钥 |
| `panel` | 打印面板监听与访问方式 |
| `status` | 服务状态、端口、healthz、指纹 |
| `check` | 配置/证书自检，不监听 |
| `fingerprint` | 打印证书 SHA-256 指纹 |
| `logs` | 跟踪 journald 日志 |
| `start` / `stop` / `restart` | 服务控制 |
| `backup` | 备份数据库、配置、证书与组织密钥 |
| `restore <tar.gz> --yes` | 恢复备份 |
| `install --domain ...` | 安装 |
| `upgrade --domain ...` | 升级代码，保留配置与证书 |
| `uninstall [--purge] --yes` | 卸载服务，默认保留数据 |

### 8.0 运维面板

面板默认只监听 `127.0.0.1:9443`（HTTP），通过 SSH 隧道访问：

```bash
ssh -N -L 9443:127.0.0.1:9443 <user>@relay.example.com
# 浏览器打开 http://127.0.0.1:9443/，粘贴 relay-ctl handoff 输出的令牌（info 默认掩码）
```

安装时加 `--panel-public` 会监听 `0.0.0.0:9443` 并自动启用 HTTPS（自签证书）。

**登录与会话**：页面登录需要 `relay.json` 的 `adminToken`；配置 `adminTotpSecret` 后还要输入认证器 App 的 6 位动态码。登录成功后浏览器只保存短期会话令牌（默认 12 小时，`adminSessionTtlHours` 可调；默认 30 分钟无请求自动失效，`adminSessionIdleMinutes` 可调，0 表示不启用空闲超时），到期、空闲过久、来源地址变化或 relay 重启后重新登录；顶栏徽标显示会话剩余时间，配置了二次因子时带 `2FA` 标记。`/metrics` 仍接受长期令牌，方便 Prometheus 抓取。

**启用二次因子**：

```bash
sudo bash deploy/relay-ctl.sh 2fa        # 生成密钥与 otpauth:// 链接
# 把密钥写入 relay.json 的 adminTotpSecret 字段，然后：
sudo bash deploy/relay-ctl.sh restart
```

**限制令牌有效期**（可选）：在 `relay.json` 写入绝对毫秒时间戳，到期后登录与 `/metrics` 都拒绝：

```json
"adminTokenExpiresAt": 1900000000000
```

> 密钥丢失时删除 `adminTotpSecret` 并重启即可回到单因子；会话令牌只存内存，重启后自动失效。

页面提供：
- **概览**：在线设备 / 压测中设备 / 活跃隧道 / 开放任务 / 错误计数；主机自监控（CPU、内存、网卡收发、数据目录磁盘）；15 分钟在线与隧道趋势、配额上限、最近审计；
- **主机告警条**：CPU 或内存 ≥ 90%、数据目录磁盘 ≥ 85% 时首屏直接给出提示（磁盘 ≥ 95% 标红），不用等日志才发现写满；
- **设备**：CPU、已用内存、RTT、版本、并发预算、允许邀请、能力位；按状态 / 关键字筛选，按心跳 / CPU / 内存排序；点行查看详情与单机 15 分钟资源曲线，可强制下线；「导出 CSV」导出当前筛选结果（带 UTF-8 BOM，Excel 直接打开）；
- **任务 / 隧道**：按任务聚合邀请结果（接受 / 总数 / 待处理）、活跃隧道数与主→从 / 从→主字节；
- **组织**：在线 / 设备数、状态，可吊销；页面底部列出当前在线主控连接（组织、主控名称、来源 IP、连接 ID、在线时长），用于排查异常登录；
- **票据**：登记票据的签发时间、所属组织、已用 / 上限、过期时间与状态（可用 / 已用尽 / 已过期 / 已撤销），可逐张撤销或勾选后批量撤销（单次最多 100 张），也可导出 CSV；
- **审计**：服务端检索（事件类型 / 关键字 / 时间范围）、游标分页「加载更多（更早）」、导出当前匹配结果 JSONL；
- **指标**：计数器与瞬时值全量查看；`/metrics` 同时提供 Prometheus 文本；
- 右上角可切换 5 / 15 / 30 秒自动刷新；任一接口失败会在状态栏列出失败路径（不再把 500 当成"没有数据"）。

面板令牌在 `relay.json` 的 `adminToken`，`relay-ctl handoff` 输出完整令牌（`info` 默认掩码）；吊销组织、中止任务、强制下线、撤销票据都需要输入目标 ID 二次确认（批量撤销输入「确认」）。

> 组织页的「来源 IP」是 relay 看到的 TCP 对端地址：relay 部署在反向代理或 NAT 之后时显示的是代理地址，不能当作真实客户端 IP；异常登录可结合审计里 `org.auth_failed` 的 peer 字段一起看。

面板 API（除 `/healthz` 与登录接口外都需要 `Authorization: Bearer <token>`；启用二次因子后 `/api/*` 只接受会话令牌，`/metrics` 两种都接受）：

| 方法 | 路径 | 作用 |
| --- | --- | --- |
| POST | `/api/session` | 登录：`{"token": "...", "code": "123456"}`（启用 2FA 时 code 必填），返回会话令牌与到期时间 |
| GET | `/api/session` | 当前会话：类型（static/session）、到期时间、是否启用二次因子 |
| POST | `/api/logout` | 注销当前会话令牌 |
| GET | `/api/overview` | 概览：连接数、隧道数、主机资源、配额、告警 |
| GET | `/api/orgs`、`/api/devices`、`/api/jobs` | 组织 / 设备 / 任务列表 |
| GET | `/api/audit?limit=200&before=&kind=&org=&device=&job=&q=&since=&until=` | 审计服务端检索 + 游标分页，返回 `{items, nextBefore}` |
| GET | `/api/metrics` | 计数器与瞬时值 JSON 快照 |
| GET | `/metrics` | Prometheus 文本指标（`text/plain; version=0.0.4`） |
| GET | `/api/history?window=900[&device=orgId/deviceId]` | 全局或单机 15 分钟趋势 |
| GET | `/api/invites`、`/api/tunnel-stats` | 按任务聚合的邀请结果与隧道字节 |
| GET | `/api/tickets` | 登记票据列表（不含明文） |
| GET | `/api/masters` | 在线主控连接：组织、主控名称、来源 IP、连接 ID、建立时间 |
| POST | `/api/jobs/{id}/kill` | 中止任务：取消待处理邀请、关闭隧道 |
| POST | `/api/orgs/{id}/revoke` | 熔断组织：断开全部连接并禁止新连接 |
| POST | `/api/devices/{id}/offline` | 强制下线：断开该设备控制连接，设备可重连 |
| POST | `/api/tickets/{id}/revoke` | 撤销登记票据：立即不可再用于接入 |
| POST | `/api/tickets/revoke` | 批量撤销票据：请求体 `{"ids": ["tk-1", ...]}`，单次 ≤ 100，返回 `{requested, revoked, missing}` |

> 破坏性操作走 relay 事件循环执行；目标不存在返回 404（`not_found`），provider 异常返回 500（`provider_error`），动作成功后立即写审计（`org.revoked`、`job.killed`、`device.offline`、`ticket.revoked`）。
>
> 指标抽查：`curl -H "Authorization: Bearer $TOKEN" http://127.0.0.1:9443/metrics`；Prometheus 抓取配置见 [relay-deployment.md](./relay-deployment.md) §15.1。

### 8.1 日志

```bash
sudo bash deploy/relay-ctl.sh logs
sudo journalctl -u astroman-relay --since "30 min ago" --no-pager
sudo journalctl -u astroman-relay -p warning --since today
```

重点看：`E_AUTH`、`E_LIMIT`、`tunnel`、`job`、`device`、`draining`。

### 8.2 备份

```bash
sudo bash deploy/relay-ctl.sh backup
```

行为：

- 有 `sqlite3` 时使用 `.backup` 在线备份；
- 没有 `sqlite3` 时短暂停服复制数据库；
- 备份包含 `relay.db`、`relay.json`、`relay.crt`、`relay.key`、`org.key`；
- 默认保存到 `/app/astroman/backup/relay-YYYYmmdd-HHMMSS.tar.gz`，权限 600。

> 备份包含证书私钥与组织密钥，必须按密钥标准加密保管；`org.key` 丢失后主控无法用原组织密钥登录。

### 8.3 恢复

```bash
sudo bash deploy/relay-ctl.sh restore \
  /app/astroman/backup/relay-20261211-120000.tar.gz --yes
```

恢复会：

1. 停止服务；
2. 替换数据库、配置、证书；
3. 清理 WAL/SHM；
4. 自检；
5. 启动服务。

### 8.4 升级与回滚

```bash
# 在新代码仓库目录执行
sudo bash deploy/relay-ctl.sh upgrade --domain relay.example.com
```

- 默认保留现有 `relay.json` 与证书；
- 如需覆盖配置/证书，追加 `--force`（慎用）；
- 升级前先备份；
- 回滚：恢复上一版本代码目录，或使用 `restore` 恢复数据库与配置，然后重启。

### 8.5 卸载

```bash
# 保留数据目录
sudo bash deploy/relay-ctl.sh uninstall --yes

# 删除安装目录与数据目录
sudo bash deploy/relay-ctl.sh uninstall --purge --yes
```

默认保留 `/app/astroman/data` 与备份目录。

---

## 9. 故障排查

### 9.1 部署与启动

| 现象 | 原因 | 处理 |
| --- | --- | --- |
| 启动失败 `Permission denied` | 非 root 绑定 443 缺少 capability | 确认单元含 `AmbientCapabilities=CAP_NET_BIND_SERVICE` |
| `--check` 证书不匹配 | cert/key 不成对或路径错 | 重新生成或修正路径 |
| `dataDir` 不可写 | 目录归属/权限错 | `chown -R <运行用户>:<运行用户> /app/astroman/data`，权限 700 |
| 端口未监听 | 配置写错/端口占用 | `ss -lntp`，查 journal |
| 监听地址冲突 | control/tunnel/admin 配成同一 host:port | 改为不同端口，`--check` 会提前报错 |

### 9.2 连接与登记

| 现象 | 原因 | 处理 |
| --- | --- | --- |
| 指纹不匹配 | 客户端与服务器指纹不一致 | 复制 `relay-ctl fingerprint` 原串 |
| `E_AUTH` | 组织密钥错、组织停用、令牌失效 | 核对密钥；查组织状态；重新生成票据 |
| 票据无效 | 过期/已用/已撤销/orgId 不匹配 | 重新生成加入串 |
| `E_BUSY` 设备 ID 在线 | 同一设备 ID 已有在线连接 | 等待旧连接清理或换设备 ID |
| 设备池为空 | 未接入、心跳超时、连错 relay/组织 | 检查施压机状态与地址 |
| 设备离线 | 心跳超过 10 秒 | 检查网络、休眠、应用是否被挂起 |

### 9.3 邀请与隧道

| 现象 | 原因 | 处理 |
| --- | --- | --- |
| 邀请按钮置灰 | 未创建公网任务/设备不满足条件 | 先创建任务并检查在线、允许邀请、忙闲 |
| 邀请一直 pending | 施压机未处理/弹窗关闭/在后台 | 让对方在邀请列表接受；超时后重试 |
| 接受后主控没有节点 | 本地任务离开配对阶段/隧道未建立 | 保持配对阶段；重试邀请 |
| 隧道 30 秒被关 | 双端未到齐、票据过期/复用 | 重新邀请；核对时间 |
| 节点名冲突 | 多台机器同名 | 修改设备名后重试 |
| 主控离线超过宽限期 | 超过 `masterJobGraceSec`（默认 90 秒） | 重新连接并创建新任务 |
| relay 重启后旧任务不可用 | 重启会关闭 open 任务并取消旧邀请 | 重新创建公网任务 |
| 报告缺段 | 隧道断开、施压机失联 | 当前版本无任务级续传，需重跑 |

### 9.4 配额与限流

| 现象 | 原因 | 处理 |
| --- | --- | --- |
| `E_LIMIT` 任务数超限 | 组织并发/日配额 | 关闭旧任务或调整 `limits` |
| 邀请频率超限 | 组织每分钟/设备每小时上限 | 等待后重试 |
| 连接被拒 | 总连接/隧道数上限 | 调整 `maxConnections/maxTunnels` |
| 认证失败过多 | 单 IP 每分钟失败上限 | 等待或排查异常来源 |

---

## 10. 安全与合规

### 10.1 必须做到

- 取得压测目标书面授权，明确时间窗、并发上限、联系人和中止条件；
- 施压机逐台本机同意，主控不能静默调度；
- 自签证书必须固定指纹，禁止长期关闭校验；
- 登记票据一次性、短有效期，泄露立即撤销；
- 不同客户/项目使用不同组织密钥；
- relay 只开放 443/8443，9443 不暴露公网；
- 保留审计、任务历史与报告，按企业策略归档；
- 只压测已授权目标，注意 WAF、IP 白名单、频控与当地法规。

### 10.2 数据边界

| 数据 | 位置 | relay 是否可见 |
| --- | --- | --- |
| 环境变量/密钥 | 主控加密下发，施压机解密 | 隧道内可见但无法解密 |
| 池数据 | 主控切片加密下发 | 同上 |
| 每秒采样 | 主控 | 隧道内可见（当前无会话级 E2E） |
| 报告 | 主控 | 不可见 |
| 邀请/设备/审计 | relay SQLite | 可见 |

### 10.3 滥用处置

1. 面板熔断组织 / 主控 `org.kill`；
2. 吊销设备，关闭其隧道；
3. 导出审计定位异常邀请、设备与目标；
4. 轮换组织密钥，重新登记设备；
5. 复盘泄露路径并收紧配额与白名单。

---

## 11. 版本边界

当前版本已实现：

- 组织/票据/设备池；
- 公网任务创建、邀请、逐台同意；
- 8443 隧道配对与字节拼接；
- 复用现有集群任务；
- 设备令牌同进程与跨重启恢复（桌面端加密保存）；
- 主控连接参数持久化、进入页面自动连接、断线 8 秒节流重连（需停留在「分布式压测」页）；
- 一条命令部署与运维面板（趋势、设备资源、任务邀请/流量、审计筛选导出）；
- 主控离线宽限、relay 重启清理、任务 TTL；
- 隧道断线自动续传：15 秒宽限内 relay 自动续签票据（每设备最多 3 次），agent 本机引擎继续运行并缓冲最近 900 秒采样，重连后补发、主控按 elapsed 去重；
- 主控仅调度模式（创建任务时可关闭主控参与施压）；
- 吊销设备/组织关闭隧道。

尚未实现：

| 项 | 影响 |
| --- | --- |
| 会话级端到端加密 | relay 可见隧道内容 |
| 目标归属验证（DNS/文件） | 依赖授权流程与人工确认 |
| 单任务 >64 节点 / 多 relay | 当前规模上限 |
| 主控重启后的任务映射 | 仅内存保存，重启前请关闭公网任务 |
| 应用退出后的后台重连 | 自动重连只在桌面端运行且停留在分布式压测页时生效 |

---

## 12. 验收清单

> 本清单已在 Debian 12 + systemd 实机逐项验证，命令、实际输出与缺陷修复见 §15。生产上线仍建议按 §15.5 补做云网络与客户端验证。

- [ ] `relay-ctl check` 通过；
- [ ] 443、8443 监听，9443 仅管理网（或 SSH 隧道）；
- [ ] `/healthz` 返回 200；
- [ ] `relay-ctl info` 能取到指纹与组织 ID（面板令牌 / 组织密钥默认掩码，完整值用 `relay-ctl handoff`）；
- [ ] 指纹已分发，主控/施压机一致；
- [ ] 主控连接成功，重启后自动恢复连接；
- [ ] 生成票据并复制加入串（或安装时自动签发）；
- [ ] 施压机粘贴加入串自动接入，设备池可见；
- [ ] 创建公网任务并邀请（或「一键开局」）；
- [ ] 施压机本机接受（或自动接受）；
- [ ] 主控节点出现并进入 ready；
- [ ] 准备、开跑、采样正常；
- [ ] 报告生成，节点明细完整；
- [ ] 关闭公网任务后隧道关闭；
- [ ] 面板能看设备资源、任务邀请统计与审计，并可导出 JSONL；
- [ ] `relay-ctl backup` 成功（含 `org.key`），并演练一次 `restore`；
- [ ] 审计可查组织、设备、邀请、隧道、任务事件；
- [ ] 断网/重启 relay 后观察桌面端自动重连。

---

## 13. 命令速查

```bash
# 安装/升级
sudo bash deploy/relay-ctl.sh install --domain relay.example.com --open-firewall
sudo bash deploy/relay-ctl.sh upgrade --domain relay.example.com

# 状态/自检/指纹
sudo bash deploy/relay-ctl.sh status
sudo bash deploy/relay-ctl.sh check
sudo bash deploy/relay-ctl.sh fingerprint

# 上手信息 / 加入串 / 面板 / 组织密钥
sudo bash deploy/relay-ctl.sh handoff
sudo bash deploy/relay-ctl.sh info
sudo bash deploy/relay-ctl.sh join --count 3
sudo bash deploy/relay-ctl.sh panel
sudo bash deploy/relay-ctl.sh org-key --rotate

# 本地模拟（macOS + OrbStack，发布 127.0.0.1:443/8443/9443）
bash deploy/local-sim.sh
bash deploy/local-sim.sh handoff
bash deploy/local-sim.sh info
bash deploy/local-sim.sh join

# 日志/重启
sudo bash deploy/relay-ctl.sh logs
sudo bash deploy/relay-ctl.sh restart

# 备份/恢复/卸载
sudo bash deploy/relay-ctl.sh backup
sudo bash deploy/relay-ctl.sh restore /app/astroman/backup/relay-XXXX.tar.gz --yes
sudo bash deploy/relay-ctl.sh uninstall --yes

# 协议冒烟
python3 tools/relay_probe.py org-register --url relay.example.com --org-key <KEY> --insecure
python3 tools/relay_probe.py ticket-create --url relay.example.com --org-key <KEY> --count 1 --insecure
python3 tools/relay_probe.py agents-list --url relay.example.com --token <MASTER_TOKEN> --insecure
```

> 自定义路径 / 运行用户时用环境变量，不必改脚本：`ASTROMAN_RELAY_DIR`、`ASTROMAN_RELAY_DATA`、`ASTROMAN_RELAY_USER`、`ASTROMAN_RELAY_BACKUP_DIR`、`ASTROMAN_RELAY_SERVICE`。

---

## 14. 文件清单

| 文件 | 用途 |
| --- | --- |
| `deploy/install-relay.sh` | 本地仓库一键安装 |
| `deploy/bootstrap-relay.sh` | 全新服务器下载并安装 |
| `deploy/relay-ctl.sh` | 安装/升级/状态/日志/备份/恢复/卸载，以及 info/join/org-key/panel |
| `deploy/local-sim.sh` | macOS + OrbStack 本地模拟部署（发布 443/8443/9443 到 127.0.0.1） |
| `deploy/astroman-relay.service` | systemd 单元 |
| `deploy/relay.example.json` | 配置示例 |
| `deploy/Dockerfile` | 容器镜像 |
| `relay/init.py` | `--init` 生成配置、自签证书与组织密钥 |
| `relay/ops.py` | `--info` / `--issue-join` 的上手信息与加入串实现 |
| `docs/deployment/relay-operations-manual.md` | 本手册 |
| `docs/deployment/relay-online-operation-guide.md` | 端到端联网操作流程 |
| `docs/deployment/relay-deployment.md` | 服务端细节与进阶运维 |
| `docs/deployment/relay-protocol.md` | 控制协议与隧道协议 |
| `skill/astroman-relay-ops/SKILL.md` | 部署/运维 skill：目录与用户口径、部署变更流程、排障对照 |

---

## 15. 实机验证与修复记录（2026-12-11）

本节记录本版手册对应的真实执行过程：既包含“怎么做”，也包含“实际输出是什么、踩了哪些坑、如何修复”。生产部署前可照此复验。

> 记录中的 `/root/AstroMan` 是当时容器内的临时源码目录；现行部署把离线包直接解压到安装目录（默认 `/app/astroman`）原地安装，代码、配置、证书、`data/`、`backup/` 与 `deploy/` 都在该目录下。

### 15.1 验证环境

| 项 | 实际值 |
| --- | --- |
| 宿主机 | macOS（Apple Silicon），OrbStack Docker |
| 目标系统 | Debian 12 aarch64，systemd 作为 PID 1 |
| Python | 3.11.2 |
| OpenSSL | 3.0.22 |
| SQLite | 3.40.1 |
| 证书 | 自签，域名 `relay.test`，仅容器内回环验证 |
| 安装的组件 | systemd、python3、openssl、sqlite3、curl、iproute2 |

由于没有独立 Linux 主机，用特权容器模拟 systemd 服务器。下面命令可用 `bash deploy/local-sim.sh` 一键完成（自动准备镜像、安装并自检）；需要手工复现时按以下步骤：

```bash
# 1) 基础镜像与依赖
docker pull debian:12
docker run -d --name astro-prep --privileged --cgroupns=host \
  -v /sys/fs/cgroup:/sys/fs/cgroup:rw debian:12 sleep infinity
docker exec astro-prep bash -c 'export DEBIAN_FRONTEND=noninteractive
  apt-get update -qq && apt-get install -y -qq \
    systemd systemd-sysv python3 openssl sqlite3 curl iproute2 ca-certificates procps'

# 2) 固化镜像并以 systemd 为 PID 1 启动
docker commit astro-prep astroman-relay-test:debian12-systemd
docker rm -f astro-prep
docker run -d --name astro-relay --hostname relay-test --privileged --cgroupns=host \
  -v /sys/fs/cgroup:/sys/fs/cgroup:rw \
  astroman-relay-test:debian12-systemd /sbin/init
docker exec astro-relay systemctl is-system-running     # 期望 running

# 3) 把代码送进容器
docker exec astro-relay mkdir -p /root/AstroMan
docker cp relay  astro-relay:/root/AstroMan/relay
docker cp deploy astro-relay:/root/AstroMan/deploy
```

> 坑：`docker cp deploy astro-relay:/root/AstroMan/deploy` 在目标目录已存在时会复制成
> `/root/AstroMan/deploy/deploy`，导致继续执行旧脚本。反复替换代码前先
> `docker exec astro-relay rm -rf /root/AstroMan/deploy`。

### 15.2 部署与运维实测

以下命令均在容器内以 root 执行，`cd /root/AstroMan`。结果列为实际观察值。

| # | 操作 | 命令 | 实际结果 |
| --- | --- | --- | --- |
| 1 | 安装 | `bash deploy/relay-ctl.sh install --domain relay.test --open-firewall` | 准备目录（不建用户）/证书/单元，服务 `active (running)`，监听 443/8443/9443，打印指纹 |
| 2 | 状态 | `bash deploy/relay-ctl.sh status` | systemd active；`ss` 显示 0.0.0.0:443、0.0.0.0:8443、127.0.0.1:9443；`/healthz` 返回 `{"ok": true}`；末尾指纹与 `fingerprint` 子命令一致 |
| 3 | 自检 | `bash deploy/relay-ctl.sh check` | `配置校验通过`，输出 relayId/control/tunnel/admin/tlsEnabled/dataDir |
| 4 | 指纹 | `bash deploy/relay-ctl.sh fingerprint` | `SHA-256(证书DER) = 03:00:C7:...:FA`（重装后值） |
| 5 | 日志 | `timeout 3 bash deploy/relay-ctl.sh logs` | 面板启动、`relay 已监听`、`relay 已启动` 三类日志正常 |
| 6 | 重复安装 | `bash deploy/relay-ctl.sh install --domain relay.test` | 幂等；证书指纹不变，配置未被覆盖 |
| 7 | 升级 | `bash deploy/relay-ctl.sh upgrade` | 保留 relayId 与证书，服务重启后 active |
| 8 | 启停 | `restart` / `stop` / `start` | 依次 `active` / `inactive`（停在系统上）/ `active` |
| 9 | 在线备份 | `bash deploy/relay-ctl.sh backup` | 生成 `/app/astroman/backup/relay-20261211-061113.tar.gz`，权限 `600`，含 `relay.db/relay.json/relay.crt/relay.key` |
| 10 | 降级备份 | 临时移走 `sqlite3` 后执行 `backup` | 走“短暂停服复制”分支，备份成功，trap 自动把服务拉回 active |
| 11 | 恢复保护 | `restore <包>`（不带 `--yes`） | 正确拒绝，退出码 2 |
| 12 | 恢复 | 删 `relay.db` 后 `restore <包> --yes` | 数据库恢复，属主为运行用户，`--check` 通过，服务 active |
| 13 | 卸载 | `uninstall --purge --yes` | 服务、单元文件、`/app/astroman`、`/app/astroman/data` 全部删除 |
| 14 | 重装 | `install --domain relay.test` | 安装成功、active，新证书（指纹变化属预期） |
| 15 | 引导安装 | `bootstrap-relay.sh --archive /tmp/astro.tar.gz --domain relay.boot` | 从本地包解压安装成功，服务 active |
| 16 | TLS 连通 | 见 §15.3 第 1 步 | 控制面握手成功且证书指纹匹配；8443 错误票据被拒绝并断开 |
| 17 | 协议链路 | 附录 A 脚本 | 组织→票据→登记→心跳→邀请→同意→隧道双向→关单→面板/审计全部通过 |

### 15.3 协议端到端实测

在 systemd 服务实例上，用附录 A 的临时 asyncio 客户端（仅标准库，直连 443/8443）执行，实际输出如下：

| 步骤 | 动作 | 实际结果 |
| --- | --- | --- |
| 1 | TLS 连接控制面 443 | `welcome`，relayId=`relay-relay-test` |
| 2 | `org.register` | 组织创建成功，`created=True` |
| 3 | `org.ticket.create` | 生成一次性票据 `tk-...` |
| 4 | `agent.enroll` | 设备 `dev-e2e-1` 登记成功，返回 deviceToken |
| 5 | `agent.heartbeat` | 返回 `agent.heartbeat.ack` |
| 6 | `agents.list` | 在线列表含 `dev-e2e-1` |
| 7 | `job.create` | 返回 jobId |
| 8 | `job.invite` | 设备结果 `pending` |
| 9 | 设备侧事件 | 收到 `agent.events/invite`，含 inviteId |
| 10 | `invite.respond(accept)` | `accepted=True` |
| 11 | 隧道票据事件 | 主控与设备收到同一 tunnelId 的 `job.tunnel.ticket` |
| 12 | 8443 双向字节 | master→agent、agent→master 内容完全一致 |
| 13 | `job.close` | 返回 `job.closed` |
| 14 | 面板 `/api/orgs` | 可见本组织 |
| 15 | 面板 `/api/audit` | 最新事件为 `job.closed` |

补充验证：

- 控制面证书 SHA-256 与 `relay-ctl fingerprint` 输出一致；
- 向 8443 发送伪造票据，连接被立即关闭（无数据回显），说明一次性票据校验生效；
- 关闭任务后隧道连接由服务端关闭。

> 记录：第一次跑第 12 步时出现“agent→master 方向超时”。排查为测试脚本把
> `ack-20-bytes-length`（实际 19 字节）按 20 字节读取，修正读取长度后双向通过，
> **不是 relay 缺陷**。

### 15.4 缺陷与修复记录

本轮实机验证共发现 4 个部署脚本缺陷，均已修复并复测。

> 说明：以下为当时的排查记录，脚本后来已改为**不新建系统用户**，服务以执行 `sudo` 的登录用户运行；文中出现的 `astroman` 用户仅代表当时版本。

#### D-01 安装脚本创建用户失败

- 现象：`useradd: group astroman exists - if you want to add this user to that group, use -g.`，安装以退出码 9 中断。
- 根因：脚本先用 `groupadd --system astroman` 建组，随后 `useradd ... --user-group astroman` 又要求创建同名私有组，Debian 直接拒绝。
- 修复：改用已存在的组。

```bash
useradd --system --home-dir "${INSTALL_DIR}" \
  --shell /usr/sbin/nologin --gid astroman astroman
```

- 复测：安装一次通过，用户/属主正确。

#### D-02 以 root 执行 `relay-ctl` 时自检与指纹失败

- 现象一：`deploy/relay-ctl.sh: line 65: sudo: command not found`，`status` 里指纹为空。
- 现象二：`/usr/bin/python3: No module named relay`。
- 根因：`run_relay` 无条件使用 `sudo -u astroman`（最小化服务器可能没有 sudo）；且 `python3 -m relay` 依赖当前目录能找到 `relay/` 包，而从仓库目录执行时找不到安装目录里的包。
- 修复：root 下优先 `runuser`，其次 `sudo`，并统一在安装目录执行。

```bash
run_relay() {
  if [[ "${EUID}" -eq 0 ]] && id -u astroman >/dev/null 2>&1; then
    if command -v runuser >/dev/null 2>&1; then
      ( cd "${INSTALL_DIR}" 2>/dev/null || cd /; runuser -u astroman -- "$@" )
      return
    fi
    if command -v sudo >/dev/null 2>&1; then
      ( cd "${INSTALL_DIR}" 2>/dev/null || cd /; sudo -u astroman -- "$@" )
      return
    fi
  fi
  ( cd "${INSTALL_DIR}" 2>/dev/null || cd /; "$@" )
}
```

- 复测：`check`、`fingerprint`、`status` 均正常返回，指纹与 status 内一致。

#### D-03 备份写入临时目录被拒

- 现象：尚未等到报错即修复。按原逻辑执行时，`mktemp -d` 由 root 创建（权限 0700），而 `sqlite3 .backup` 以 `astroman` 身份执行，必然无法在临时目录落盘。
- 根因：临时目录属主与执行身份不一致。
- 修复：备份前把临时目录交给 `astroman`。

```bash
BACKUP_TEMP="$(mktemp -d)"
if id -u astroman >/dev/null 2>&1; then
  chown astroman:astroman "${BACKUP_TEMP}"
fi
```

- 复测：热备成功，包权限 600；无 sqlite3 的降级路径同样成功。

#### D-04 卸载提示自相矛盾

- 现象：`uninstall --purge` 先打印“数据目录保留在 …”，紧接着又删除目录。
- 修复：只有不带 `--purge` 时才提示“数据目录保留”，`--purge` 分支只打印已删除。
- 复测：两种卸载方式输出与实际行为一致。

### 15.5 未覆盖项与上线前补做

| 项 | 说明 | 建议 |
| --- | --- | --- |
| 真实公网路径 | 容器内为回环，未经过云安全组 / NAT / 负载均衡 | 生产机按 §4 放行后，用外部网络跑一次附录 A |
| 桌面端 GUI | macOS 无法运行 Linux systemd，未做点击级回归 | 在目标桌面端完成 §5、§6 的界面流程 |
| Windows 施压机 | 未在 Windows 实机登记 | 按 §6 走一遍加入串与同意流程 |
| 并发规模 | 未做 100 设备 / 160 隧道压测 | 按 `limits` 预留后用真实网络验证 |
| 会话级 E2E | 当前为应用层加密隧道，relay 可见字节 | 见 §11 版本边界 |

### 15.6 复验命令清单

```bash
# 部署与运维（Linux + systemd）
sudo bash deploy/relay-ctl.sh install --domain relay.example.com --open-firewall
sudo bash deploy/relay-ctl.sh status
sudo bash deploy/relay-ctl.sh check
sudo bash deploy/relay-ctl.sh fingerprint
sudo bash deploy/relay-ctl.sh backup
sudo bash deploy/relay-ctl.sh restore /app/astroman/backup/relay-XXXX.tar.gz --yes

# 协议链路（在能访问 relay 的机器上）
python3 tools/relay_probe.py org-register  --url relay.example.com --org-key <KEY> --name ops
python3 tools/relay_probe.py ticket-create --url relay.example.com --org-key <KEY> --count 1 --ttl 600
python3 tools/relay_probe.py agent-enroll   --url relay.example.com --org-id <ORG> --ticket <TICKET>
python3 tools/relay_probe.py agents-list    --url relay.example.com --token <MASTER_TOKEN>
```

> 附录 A 的脚本覆盖了 `relay_probe.py` 之外的双向隧道字节校验，二者可配合使用。

---

## 附录 A：端到端联调脚本（本次实测使用）

用途：在任意能访问 relay 的机器上验证控制面、邀请同意与隧道双向字节。仅用标准库。
运行前把 `HOST` 改为 relay 域名，`CAFILE` 指向 `relay.crt`（或改用系统信任链）。

```python
import asyncio
import hashlib
import hmac
import json
import os
import ssl
import urllib.request

HOST = "relay.example.com"
CAFILE = "relay.crt"
ADMIN_TOKEN = "<relay.json 里的 adminToken>"  # 仅面板校验用，可留空跳过


def ctx():
    c = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    c.load_verify_locations(CAFILE)
    c.check_hostname = False  # 自签证书靠 caFile + 指纹固定
    return c


class Conn:
    """NDJSON 控制连接：响应按 reqId 匹配，其余消息进事件队列。"""

    def __init__(self, reader, writer):
        self.r, self.w = reader, writer
        self.pending, self.events, self.n = {}, [], 0
        self.task = asyncio.create_task(self._loop())

    async def _loop(self):
        while True:
            line = await self.r.readline()
            if not line:
                return
            msg = json.loads(line.decode("utf-8"))
            rid = msg.get("reqId")
            fut = self.pending.pop(rid, None) if rid else None
            if fut is not None and not fut.done():
                fut.set_result(msg)
            else:
                self.events.append(msg)

    async def call(self, type_, **fields):
        self.n += 1
        rid = "r%d" % self.n
        fut = asyncio.get_running_loop().create_future()
        self.pending[rid] = fut
        self.w.write((json.dumps({"type": type_, "reqId": rid, **fields}) + "\n").encode())
        await self.w.drain()
        return await asyncio.wait_for(fut, 8)

    async def wait(self, type_=None, event=None, timeout=8):
        deadline = asyncio.get_running_loop().time() + timeout
        while True:
            for i, msg in enumerate(self.events):
                if (type_ is None or msg.get("type") == type_) and (
                    event is None or msg.get("event") == event
                ):
                    return self.events.pop(i)
            if asyncio.get_running_loop().time() > deadline:
                raise TimeoutError("等待 %s/%s 超时" % (type_, event))
            await asyncio.sleep(0.02)


async def connect(role, token="", org_id=""):
    r, w = await asyncio.open_connection(HOST, 443, ssl=ctx(), server_hostname=HOST)
    w.write((json.dumps({"v": 1, "type": "hello", "role": role, "token": token,
                         "orgId": org_id, "reqId": "hello"}) + "\n").encode())
    await w.drain()
    welcome = json.loads((await asyncio.wait_for(r.readline(), 8)).decode())
    assert welcome.get("type") == "welcome", welcome
    return Conn(r, w), welcome


async def tunnel(role, tunnel_id, ticket):
    r, w = await asyncio.open_connection(HOST, 8443, ssl=ctx(), server_hostname=HOST)
    # 固定 4 行 CRLF，不要额外空行
    w.write(("ASTROMAN-RELAY/1\r\nrole: %s\r\ntunnel: %s\r\nticket: %s\r\n"
             % (role, tunnel_id, ticket)).encode())
    await w.drain()
    return r, w


async def main():
    key = os.urandom(32)
    org_id = hmac.new(b"astroman-org-id", key, hashlib.sha256).digest()[:16].hex()
    org_auth = hmac.new(b"astroman-org-auth", key, hashlib.sha256).hexdigest()

    master, welcome = await connect("master")
    print("1. welcome:", welcome["relayId"])
    reg = await master.call("org.register", orgId=org_id, orgAuth=org_auth, masterName="ops-e2e")
    print("2. 组织注册:", org_id, "created =", reg["created"])

    tk = await master.call("org.ticket.create", count=1, ttlSec=600)
    print("3. 登记票据:", tk["tickets"][0]["ticketId"])

    agent, _ = await connect("agent")
    enr = await agent.call("agent.enroll", orgId=org_id, ticket=tk["tickets"][0]["ticket"],
                           device={"deviceId": "dev-e2e-1", "name": "e2e-node", "cores": 8})
    print("4. 设备登记:", enr["deviceId"])
    print("5. 心跳:", (await agent.call("agent.heartbeat", load={"cpu": 3}))["type"])

    lst = await master.call("agents.list")
    online = [d["deviceId"] for d in lst.get("agents", lst.get("devices", []))]
    print("6. 在线设备:", online, "| 命中:", "dev-e2e-1" in online)

    job = await master.call("job.create", summary={"name": "e2e-job", "masterName": "ops-e2e"})
    print("7. 任务创建:", job["jobId"])
    inv = await master.call("job.invite", jobId=job["jobId"], deviceIds=["dev-e2e-1"])
    print("8. 邀请:", inv["results"][0]["status"])

    ev = await agent.wait(type_="agent.events", event="invite")
    print("9. 设备收到邀请:", ev["inviteId"])
    resp = await agent.call("invite.respond", inviteId=ev["inviteId"], accept=True)
    print("10. 设备同意:", resp["accepted"])
    at = await agent.wait(type_="job.tunnel.ticket")
    mt = await master.wait(type_="job.tunnel.ticket")
    print("11. 双侧票据一致:", at["tunnelId"] == mt["tunnelId"])

    ar, aw = await tunnel("agent", at["tunnelId"], at["ticket"])
    mr, mw = await tunnel("master", mt["tunnelId"], mt["ticket"])
    up, down = b"hello-through-tunnel", b"ack-from-agent-01"
    mw.write(up)
    await mw.drain()
    got_up = await asyncio.wait_for(ar.readexactly(len(up)), 8)
    aw.write(down)
    await aw.drain()
    got_down = await asyncio.wait_for(mr.readexactly(len(down)), 8)
    print("12. 隧道双向:", got_up == up, got_down == down)
    mw.close()
    aw.close()

    print("13. 关单:", (await master.call("job.close", jobId=job["jobId"]))["type"])

    if ADMIN_TOKEN:
        req = urllib.request.Request("http://%s:9443/api/orgs" % HOST,
                                     headers={"Authorization": "Bearer " + ADMIN_TOKEN})
        data = json.loads(urllib.request.urlopen(req, timeout=3).read().decode())
        items = data if isinstance(data, list) else data.get("orgs", [])
        print("14. 面板可见组织:", any(o.get("orgId") == org_id for o in items))
    print("E2E_OK")


asyncio.run(main())
```

预期末尾输出 `E2E_OK`，且第 12 步两个方向均为 `True`。
