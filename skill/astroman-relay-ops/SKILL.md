---
name: astroman-relay-ops
description: AstroMan 公网 relay 的部署与运维：Linux 一键安装到 /app/astroman、systemd 单元与运行用户、面板/组织密钥/加入串交付、面板会话与 TOTP 二次因子、票据撤销与 CSV 导出、Prometheus 指标、relay-ctl 日常操作、OrbStack 本机模拟、以及部署改动必须同步的文档与验证。需要部署/升级/排障 relay，或改动 deploy 脚本与部署文档时使用。触发词：部署 relay、公网中转、relay 运维、/app/astroman、bootstrap-relay、install-relay、relay-ctl、local-sim、OrbStack、systemd、443、8443、9443、加入串、证书指纹、组织密钥、面板登录、TOTP、2FA、/metrics、审计检索。
---

# relay 部署与运维

relay 是独立 Python 服务（只用标准库），提供控制面（默认 443）、隧道（默认 8443）、运维面板（默认 9443），三个端口都可在安装时自定义。桌面端「分布式压测 → 公网设备池 / 公网接入」连它。

## 目录与运行用户（唯一口径）

| 项 | 值 |
|---|---|
| 安装目录 | `/app/astroman`（代码 + `relay.json` + 证书 + `org.key`） |
| 数据目录 | `/app/astroman/data`（SQLite 与审计，`0700`） |
| 备份目录 | `/app/astroman/backup` |
| systemd 单元 | `/etc/systemd/system/astroman-relay.service` |
| 运行用户 | **不新建用户**：`ASTROMAN_RELAY_USER` → `SUDO_USER` → 当前用户；直接 root 登录则为 root |
| 低于 1024 的端口绑定 | 单元内 `AmbientCapabilities=CAP_NET_BIND_SERVICE`，进程本身不升 root；改用高位端口后可删掉该能力 |

- 单元由安装脚本 `sed` 渲染：先替换 `/app/astroman/data`，再替换 `/app/astroman`，最后替换 `User=` / `Group=` 两行。**模板里必须保留这三类默认值**，否则自定义 `--dir` / `--data-dir` / 用户会失效。
- 加固：`ProtectSystem=strict` + `ReadWritePaths=/app/astroman/data` + `NoNewPrivileges`；`PYTHONDONTWRITEBYTECODE=1`（安装目录只读，不能写 `__pycache__`）。
- 防火墙默认**不改**：只有显式 `--open-firewall` 才放行控制面与隧道面端口（默认 443/8443）；面板默认只给管理网。
- 历史文档里若出现 `/opt/astroman-relay`、`/var/lib/astroman-relay` 或 `astroman` 用户，只可能是「历史排障记录」，现行部署不再使用。

## 部署

```bash
# 全新服务器（零参数：自动探测公网 IP 作为证书 SAN，输出完整交付块）
curl -fsSL https://raw.githubusercontent.com/Wayward-GOU/AstroMan/main/deploy/bootstrap-relay.sh \
  | sudo bash -s -- --open-firewall

# 已有仓库
sudo bash deploy/install-relay.sh --domain relay.example.com
```

常用参数：`--dir`、`--data-dir`（默认 `<安装目录>/data`）、`--domain`、`--control-port`、`--tunnel-port`、`--admin-port`、`--force`、`--open-firewall`、`--panel-public`、`--no-join`、`--no-start`；换运行用户用 `sudo env ASTROMAN_RELAY_USER=<已有用户> bash deploy/install-relay.sh ...`。

443/8443 被 nginx 等占用时不要让 relay 去抢端口，直接换一段专用端口；加入串会带端口，客户端不用改：

```bash
sudo bash deploy/install-relay.sh --domain relay.example.com \
  --control-port 18443 --tunnel-port 18444 --admin-port 19443 --open-firewall
```

CentOS 7 / 8、conda、pyenv 等系统 `python3` 不是 3.9+ 时，用 `PYTHON_BIN` 指定解释器；安装脚本会把实际路径写进 systemd 单元和 `/app/astroman/.python`，后续 `relay-ctl` 自动沿用：

```bash
sudo env PYTHON_BIN=/usr/local/bin/python3 bash deploy/install-relay.sh --domain relay.example.com
```

安装脚本做的四件事：准备目录并归属运行用户 → 复制 `relay/` → `python3 -m relay --init` 生成 `relay.json` / 自签证书 / `org.key` → 渲染并启动 systemd，最后打印交付块（含 1 张 24 小时加入串）。

## OrbStack 本机模拟（macOS，不买服务器先跑通）

```bash
bash deploy/local-sim.sh            # 建容器 + 真装一遍 + 输出交付块
bash deploy/local-sim.sh status     # 状态 / 端口 / healthz / 指纹
bash deploy/local-sim.sh handoff|info|join|shell|clean
```

- 容器 `astro-relay-sim`（Debian 12 + systemd，`privileged`），443/8443/9443 只发布到 `127.0.0.1`；容器内以 root 安装，所以日志显示「运行用户：root」，与生产「登录用户」不同属正常。
- 装完可直接 `curl -ks https://127.0.0.1:9443/healthz` 验证；加入串里的地址是 `127.0.0.1:443`，只能本机用。
- 模拟容器仅用于演练，**不要**把 `privileged + systemd` 的方式搬到生产机。

## 交付物与凭证

| 命令 | 输出 | 说明 |
|---|---|---|
| `relay-ctl handoff` | 中转地址、组织密钥、组织 ID、指纹、面板地址/令牌、加入串 | 安装结束时自动打印；含明文密钥，只走可信渠道 |
| `relay-ctl info` | 面板地址/令牌（默认掩码）、组织密钥（掩码）、组织 ID | 日常查看 |
| `relay-ctl join --count 3 --ttl-hours 24` | 追加加入串 | 一次一机一票 |
| `relay-ctl panel` / `fingerprint` | 面板访问方式 / SHA-256 指纹 | 客户端填指纹用 |
| `relay-ctl org-key --rotate` | 新组织密钥 | 旧组织保留，主控需重连 |

主控填「中转地址 + 组织密钥（或指纹）」，施压机粘贴 `astroman://` 加入串；施压机不需要组织密钥。

## 面板（9443）登录与会话

| 项 | 口径 |
|---|---|
| 登录 | `POST /api/session`：`adminToken`（配置 `adminTotpSecret` 时再加 6 位 TOTP 动态码）换会话令牌，默认 12 小时（`adminSessionTtlHours` 1..168） |
| 会话存储 | 只在内存、只存 SHA-256，relay 重启即失效；`POST /api/logout` 主动注销 |
| 二次因子 | `sudo bash deploy/relay-ctl.sh 2fa` 生成密钥与 `otpauth://` 链接 → 写入 `relay.json` 的 `adminTotpSecret` → restart；启用后 `/api/*` 只接受会话令牌 |
| 长期令牌 | `adminTokenExpiresAt`（毫秒时间戳）可设绝对过期；启用 2FA 后长期令牌只保留 `/metrics` 抓取用途 |
| 401 语义 | `unauthorized` / `token_expired` / `session_required` / `session_expired`，前端据此回登录页 |
| 防爆破 | 单 IP 60 秒 10 次认证失败即 429；失败记录最多保留 512 个 IP |

`relay-ctl info` 显示令牌有效期与 2FA 状态（令牌默认掩码），完整交付用 `relay-ctl handoff`。

## 面板功能与运维入口

| 页面 / 接口 | 能做什么 |
|---|---|
| 概览 `GET /api/overview` | 在线设备 / 隧道趋势、配额与错误计数、relay 主机 CPU / 内存 / 网卡、数据目录磁盘占用与 ≥90% / ≥85% 告警 |
| 设备 / 任务 | 设备 CPU / 内存 / RTT / 版本 / 允许邀请与详情曲线；任务按邀请结果与隧道双向字节聚合；可强制下线、中止任务 |
| 组织 `GET /api/orgs`、`GET /api/masters` | 组织配额与状态；在线主控连接及来源 IP（反向代理 / NAT 后为代理地址）；吊销组织 |
| 票据 `GET /api/tickets` | 登记票据已用 / 上限、过期时间与状态；逐张 `POST /api/tickets/{id}/revoke` 或批量 `POST /api/tickets/revoke`（去重、≤100 张）；设备 / 票据可导出 CSV（UTF-8 BOM、防公式注入） |
| 审计 `GET /api/audit` | 服务端检索 `limit/before/kind/org/device/job/q/since/until`，返回 `{items,nextBefore}`；支持 JSONL 导出 |
| 指标 `GET /api/metrics` / `GET /metrics` | JSON 计数器快照 / Prometheus 文本（`text/plain; version=0.0.4`），均需 Bearer token |

- 面板默认只监听 `127.0.0.1:9443`，远程用 SSH 隧道；`--panel-public` 才监听 `0.0.0.0`（容器映射必须用它）。
- 任一接口失败会在状态栏列出失败路径，不再把 500 当成「没有数据」。
- 破坏性操作由面板线程通过 `run_coroutine_threadsafe` 投递回 relay 事件循环执行，成功后写审计，目标不存在返回 404。

## 日常运维

```bash
bash deploy/relay-ctl.sh status|logs|backup|restore <包> --yes|upgrade|uninstall [--purge] --yes
```

- 备份默认写 `/app/astroman/backup`，`relay-ctl` 的运行用户优先读单元里的 `User=`，其次 `SUDO_USER`。
- 升级：替换 `relay/` 后 `restart`；配置变更先 `python3 -m relay --check --config relay.json`。
- 面板只监听回环时用 SSH 隧道访问；`--panel-public` 才监听 `0.0.0.0:9443`（容器映射必须用它）。

## 排障对照

| 现象 | 原因 | 处理 |
|---|---|---|
| `status=217/USER` 或单元启动失败 | `User=` 指向不存在的用户（手工拷贝单元没改） | 用安装脚本生成单元，或手改 `User=/Group=` |
| `dataDir 不可写` / SQLite 报只读 | 目录归属不对，或 `ReadWritePaths` 未覆盖 | `chown -R <运行用户>:<运行用户> /app/astroman/data` |
| 443 报 `Permission denied` | 单元缺 `CAP_NET_BIND_SERVICE`，或容器 sysctl 限制 | 保留 `AmbientCapabilities`；容器加 `--cap-add=NET_BIND_SERVICE` |
| 面板打不开 | 默认只监听 `127.0.0.1` | SSH 隧道；容器内用 `--panel-public` |
| 本机加入串连不上 | OrbStack 的加入串是 `127.0.0.1` | 只能本机测试；跨机需用公网 IP/域名重签 |
| 客户端证书不受信任 | 自签证书 | 浏览器继续访问；客户端填 SHA-256 指纹 |
| `ExecStartPre` 失败 | 配置/证书不对 | `sudo relay-ctl check`（按 `.python` 的解释器执行）看具体项 |
| 服务启动即 exit 1，journal 报 `Address already in use` | 443/8443 被 nginx、面板类软件占用 | 停掉占用进程，或安装时用 `--control-port/--tunnel-port` 换端口 |
| 安装提示需要 Python 3.9+（CentOS 7 自带 3.6） | 系统 `python3` 太旧 | 先装 3.9+，再用 `PYTHON_BIN=/usr/local/bin/python3` 重装 |
| 加入串端口与实际监听不一致 | 旧版本 `publicUrl` / 隧道端口写死 | 升级到含端口修复的版本；临时手改 `relay.json` 的 `publicUrl` 并用 `handoff --tunnel-port` |

## 部署相关变更流程（必须同步）

改 `deploy/` 或部署形态时，按顺序落地并验证：

1. 脚本：`install-relay.sh`、`relay-ctl.sh`、`bootstrap-relay.sh`、`local-sim.sh`、`astroman-relay.service`、`Dockerfile`、`relay.example.json`。
2. 文档：`README.md`（方式 A/C/D）、`docs/deployment/relay-deployment.md`、`docs/deployment/relay-online-operation-guide.md`、`docs/deployment/relay-operations-manual.md`、`docs/getting-started/quick-start.md`、`docs/deployment/relay-security.md`（权限边界）。
3. 记录：`CHANGELOG.md` 与当前版本 `docs/release-vX.Y.Z.md` 增加条目；本 skill 与 `skill/README.md` 索引同步。
4. 验证：
   ```bash
   bash -n deploy/install-relay.sh deploy/relay-ctl.sh deploy/bootstrap-relay.sh deploy/local-sim.sh
   bash deploy/install-relay.sh --help
   # 渲染校验：自定义目录/用户后单元三处都正确
   sed -e "s#/app/astroman/data#/tmp/x/data#g" -e "s#/app/astroman#/tmp/x#g" \
       -e "s#^User=astroman\$#User=nobody#" deploy/astroman-relay.service | grep -E "^(User|WorkingDirectory|ReadWritePaths)"
   python3 -m unittest discover -s relay/tests
   bash deploy/local-sim.sh up && curl -ks https://127.0.0.1:9443/healthz
   ```
5. 约束：不新建系统用户；防火墙默认不改；`handoff` 含明文密钥，不写进日志/仓库；面板默认回环。

## 文档索引

- 部署参数与证书、Docker、备份恢复：[relay-deployment.md](../../docs/deployment/relay-deployment.md)
- 联网全流程（用户指导书）：[relay-online-operation-guide.md](../../docs/deployment/relay-online-operation-guide.md)
- 日常运维与排障（操作手册）：[relay-operations-manual.md](../../docs/deployment/relay-operations-manual.md)
- 协议与安全边界：[relay-protocol.md](../../docs/deployment/relay-protocol.md)、[relay-security.md](../../docs/deployment/relay-security.md)
