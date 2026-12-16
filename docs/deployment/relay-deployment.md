# AstroMan relay 部署与运维手册

> 适用对象：企业运维 / 平台管理员。
> 相关文档：`docs/deployment/relay-operations-manual.md`（部署脚本与完整运维手册）、`docs/deployment/relay-online-operation-guide.md`（端到端联网操作流程）、`docs/deployment/relay-security.md`（安全基线与检查表）、`docs/design/distributed-relay-enterprise-plan.md`（设计与运维手册 §17）、`docs/deployment/relay-protocol.md`（协议）、`relay/CONTRACT.md`（实现契约）。
> 参考工具：`tools/relay_probe.py`（协议级冒烟与排障）。
> 验证状态：2026-12-11 已在 Debian 12 + systemd 实机完成安装、升级、备份恢复、卸载、bootstrap 与协议全链路验证，修复 4 个部署脚本缺陷，见 §20 与 `relay-operations-manual.md` §15。

## 0. 最快部署（推荐）

**全新服务器（还没有代码）**：一条命令下载并安装；零参数会自动探测公网 IP、放行端口并签发首张加入串：

```bash
curl -fsSL https://raw.githubusercontent.com/Wayward-GOU/AstroMan/main/deploy/bootstrap-relay.sh | sudo bash
```

没有域名可以直接用公网 IP：`--domain` 传 IP 即可；不传时脚本会尝试自动探测公网 IP，服务器访问不了外网时探测会失败，务必显式传 IP。证书是 IP SAN 自签证书，客户端按 SHA-256 指纹信任，不依赖域名。

生产建议固定版本（`--ref` 填包含 relay 代码的分支或标签）：

```bash
SERVER_IP=203.0.113.10   # 换成你的公网 IP
curl -fsSL https://raw.githubusercontent.com/Wayward-GOU/AstroMan/main/deploy/bootstrap-relay.sh \
  | sudo bash -s -- --domain "${SERVER_IP}" --ref develop-master-v2.0.2
```

**代码已经在服务器上**：

```bash
sudo bash deploy/install-relay.sh --domain "${SERVER_IP}"
# 443 被 nginx 占用时：追加 --control-port 18443 --tunnel-port 18444 --admin-port 19443
```

**内网 / 访问不了 GitHub（最小离线包）**：每次发版都会把最小离线包挂到 Release 附件，`astroman-relay.tar.gz` 固定指向最新版，锁版本用 `astroman-relay-<版本号>.tar.gz`。包内自带服务端代码、安装 / 卸载 / 运维脚本、systemd 单元与离线文档，**服务器本身不需要联网**。

本地下载并校验：

```bash
curl -fLO https://github.com/Wayward-GOU/AstroMan/releases/latest/download/astroman-relay.tar.gz
curl -fLO https://github.com/Wayward-GOU/AstroMan/releases/latest/download/astroman-relay.tar.gz.sha256
shasum -a 256 -c astroman-relay.tar.gz.sha256   # Linux 用 sha256sum -c
```

上传一个压缩包并解压即装（离线包最省事的用法），之后所有文件与运维操作都在 `/app/astroman`：

```bash
SERVER_IP=203.0.113.10   # 换成你的公网 IP
SSH_USER=ubuntu          # 换成服务器的登录用户
scp astroman-relay.tar.gz ${SSH_USER}@${SERVER_IP}:/tmp/
ssh ${SSH_USER}@${SERVER_IP} "sudo mkdir -p /app/astroman && \
  sudo tar xzf /tmp/astroman-relay.tar.gz -C /app/astroman && \
  sudo bash /app/astroman/deploy/install.sh --domain ${SERVER_IP}"
```

装完后 `/app/astroman` 包含 `relay/`（服务端代码）、`relay.json`、`relay.crt` / `relay.key`、`org.key`、`data/`（0700）、`backup/`、`deploy/`、`docs/`（离线文档）与 `relay-ctl.sh`；全机仅多出 systemd 单元 `/etc/systemd/system/astroman-relay.service` 与 `/usr/local/bin/relay-ctl` 软链（卸载自动清理）。

安装参数原样透传，例如改用自定义安装目录：

```bash
sudo bash /app/astroman/deploy/install.sh --domain relay.example.com --dir /srv/astroman
```

没有域名、只有 IP 时证书是 IP SAN 自签证书，客户端按 SHA-256 指纹信任；`--domain` 可传公网 IP，也可由脚本自动探测；服务器无法访问外网时自动探测会失败，请显式传 `--domain <公网IP>`。v2.0.0 及更早的离线包不支持 `--control-port / --tunnel-port / --admin-port`，需手工改 `/app/astroman/relay.json` 的 `listen` 与 `publicUrl` 后执行 `relay-ctl handoff --tunnel-port <隧道端口>`；升级已有部署时保持端口不变即可，`relay.json` 不会被覆盖。

内网 / 私有仓库自己打同一个离线包：

```bash
COPYFILE_DISABLE=1 tar czf astroman-relay.tar.gz \
  --exclude='__pycache__' --exclude='*.pyc' --exclude='relay/tests' \
  relay deploy/install.sh deploy/uninstall.sh deploy/install-relay.sh \
  deploy/astroman-relay.service deploy/relay-ctl.sh deploy/relay.example.json
```

`deploy/install.sh` 只是 `install-relay.sh` 的零参数封装：源码已解压在安装目录时自动跳过复制，参数照样可透传（`--domain`、`--dir`、`--control-port`、`--tunnel-port`、`--admin-port`、`--open-firewall`、`--panel-public`），装完会把 `relay-ctl` 放进 PATH。

**日常运维统一入口**（安装、升级、状态、日志、备份、恢复、卸载）：

```bash
sudo bash deploy/relay-ctl.sh install --domain relay.example.com --open-firewall
sudo bash deploy/relay-ctl.sh info          # 面板地址/指纹/组织 ID（令牌与组织密钥默认掩码；完整用 handoff）
sudo bash deploy/relay-ctl.sh join --count 3 # 签发 astroman:// 加入串
sudo bash deploy/relay-ctl.sh status
sudo bash deploy/relay-ctl.sh backup
```

完整手册见 [relay-operations-manual.md](./relay-operations-manual.md)。

两个脚本会自动完成：

1. 准备 `/app/astroman` 与 `/app/astroman/data`（**不新建系统用户**，服务以执行 `sudo` 的登录用户运行）；
2. 复制 relay 代码，生成 `relay.json`、自签证书与组织密钥 `org.key`；
3. 安装 systemd 单元并启动服务；
4. **默认不修改主机防火墙**；显式传 `--open-firewall` 才放行控制面与隧道面端口；
5. 打印完整交付块：面板地址/令牌、证书指纹、组织密钥、组织 ID；
6. 默认再签发 1 张 24 小时加入串，复制即可发给施压机（`--no-join` 可关闭）。

> 安全默认：安装脚本不会替你改 ufw / firewalld，也不会动云安全组。首次部署请按 §3 与 [relay 安全基线](relay-security.md) 显式放行必要端口，面板端口只给管理网。

可选参数：

| 参数 | 作用 |
| --- | --- |
| `--domain <域名/IP>` | 证书 SAN；不传时自动探测公网 IP，探测失败才用 `relay.local` |
| `--control-port <端口>` | 控制面监听端口，默认 `443`；加入串里的中转地址跟随它 |
| `--tunnel-port <端口>` | 隧道面监听端口，默认 `8443`；加入串里的 `tunnel` 跟随它 |
| `--admin-port <端口>` | 面板监听端口，默认 `9443`，只监听回环 |
| `--ref <分支/标签>` | 引导脚本下载的代码版本；生产建议固定标签 |
| `--sha256 <hex>` | 校验下载包，防止传输篡改 |
| `--open-firewall` / `--no-open-firewall` | 是否用 ufw / firewalld 放行控制面与隧道面端口；**默认不放行**，`--no-open-firewall` 仅用于兼容旧脚本 |
| `--panel-public` | 面板监听 `0.0.0.0:<admin-port>` 并启用 HTTPS；默认只监听回环 |
| `--no-join` | 安装结束不自动签发加入串 |
| `--force` | 覆盖已有 `relay.json` 与证书 |

### 端口规划（避免和 nginx / 面板类软件冲突）

relay 不要求固定使用 443/8443，三个端口都可以自定义；加入串里带端口，客户端不需要改配置。生产建议按机器规划一段专用端口：

| 用途 | 默认 | 建议 | 是否公网 |
| --- | --- | --- | --- |
| 控制面 | 443 | 18443 | 是 |
| 隧道面 | 8443 | 18444 | 是 |
| 运维面板 | 9443 | 19443 | 否，仅回环 |

- 优先选 **10000–30000**，避开 `32768–60999` 的 Linux 临时端口范围；
- 同一台机器上多套 relay 按 `+10` 顺延；
- 控制面改用大于 1024 的端口后，systemd 单元里的 `CAP_NET_BIND_SERVICE` 可以删除；
- 客户侧网络如果只允许 443 出站，仍应让 relay 独占 443，而不是换端口。

```bash
# 例：443 已被 nginx 占用，改用 18443/18444/19443
sudo bash deploy/install-relay.sh \
  --domain relay.example.com \
  --control-port 18443 \
  --tunnel-port 18444 \
  --admin-port 19443 \
  --open-firewall
```

装完后 `relay-ctl status` 会按 `relay.json` 里实际的三个端口做监听检查与健康检查，`relay-ctl handoff` 生成的加入串也会带上自定义端口。

> 升级已有安装时端口不会自动变化：安装脚本默认跳过已存在的 `relay.json`。要改端口请编辑 `relay.json` 的 `listen` 与 `publicUrl`，或加 `--force` 重新生成（会更换证书与令牌）。
| `--no-start` | 只安装不启动，便于排障 |
| `--dir` / `--data-dir` | 自定义安装/数据目录 |

> 私有仓库无法用上面的 raw / codeload 地址，请先把代码上传到服务器，再执行 `sudo bash deploy/install-relay.sh`。生产环境建议固定 `--ref` 到标签并配合 `--sha256`。
>
> 当前 relay 代码在 `develop-master-v2.0.2` 分支；如果该分支尚未推送到远端，上面的 `--ref` 会 404。此时可以先把仓库打包上传，再用 bootstrap 的本地包模式：
>
> ```bash
> curl -fsSL .../deploy/bootstrap-relay.sh | sudo bash -s -- --domain relay.example.com --archive /root/astroman.tar.gz
> ```
>
> 或者直接在仓库目录执行 `sudo bash deploy/install-relay.sh --domain relay.example.com`。

只想生成配置和证书、不安装服务：

```bash
python3 -m relay --init --dir /app/astroman \
  --data-dir /app/astroman/data --domain relay.example.com
```

> 安装后仍需确认云安全组放行 443/8443；9443 只给管理网。自签证书不豁免域名备案。

## 0.1 关键结论先读

- relay 是**公网会合服务**，只做 TLS 终止与字节转发，不保存采样与报告；调度与报告都在主控。
- 默认端口：**443 控制面、8443 隧道、9443 面板**（面板默认只监听 `127.0.0.1`）。
- 证书方案：**固定域名 + 自签证书 + 指纹固定**，不使用 ACME，不依赖 80 端口。
- **自签证书不豁免域名备案**。中国大陆云主机使用 443 对外提供服务，通常要求域名已完成 ICP 备案并与接入商一致；未备案时 443 可能被云厂商拦截或要求整改。部署前必须与云厂商/合规团队确认，必要时改用非 Web 端口、境外节点或已完成备案的域名。本文不构成合规承诺。
- 运行环境：Ubuntu 22.04+ / CentOS Stream 9+ 直接可用；Ubuntu 20.04、CentOS 7 / 8 需另装 Python 3.9+，且 CentOS 7 的控制面端口必须大于 1024；**零第三方依赖**。
- 规模目标：1 vCPU / 1 GB 目标承载约 100 在线 agent + 160 条隧道（**设计目标，尚未做容量压测**），出口带宽建议 ≥ 10 Mbps。

## 1. 前置条件

| 项 | 要求 | 检查命令 |
| --- | --- | --- |
| 操作系统 | Ubuntu 22.04+ / CentOS Stream 9+ 直接可用；Ubuntu 20.04、CentOS 7 / 8 需装 Python 3.9+（CentOS 7 systemd 219 不支持 `AmbientCapabilities`，控制面用 >1024 端口）；Rocky / Alma 按对应 CentOS 版本处理 | `cat /etc/os-release` |
| Python | ≥ 3.9，仅标准库；系统版本不够时用 `PYTHON_BIN` 指定 | `python3 -V` |
| OpenSSL | ≥ 1.0.2（CentOS 7 自带版本可用） | `openssl version` |
| 域名 / IP | **域名可选**；只有公网 IP 也能部署，证书用 IP SAN | `curl -4 ifconfig.me` |
| 公网 IP | 云主机弹性公网 IP 或固定 IP | `ip -4 addr` |
| 端口 | 控制面/隧道面可对外（默认 443/8443，可自定义）；面板默认 9443 仅管理网 | 见 §3 |
| 系统时钟 | 开启 NTP/chrony，偏差 < 1 秒 | `timedatectl` |
| 休眠 | 关闭系统休眠/挂起（会断长连接） | `systemctl mask sleep.target suspend.target` |
| 合规 | 使用 80/443 且绑定域名时确认备案；纯 IP + 自定义高位端口按云厂商政策执行 | 见 §0 |
| 数据目录 | 独立磁盘或足够空间（审计 180 天） | `df -h /app` |

目录规划：

```text
/app/astroman/             # 代码与配置（只读）+ relay.crt / relay.key
/app/astroman/data/        # 数据（SQLite/审计），0700，运行用户所有
/app/astroman/backup/      # relay-ctl backup 的备份包
/etc/systemd/system/astroman-relay.service
```

创建目录（不建用户，`sudo` 发起者即运行用户）：

```bash
RUN_USER="${SUDO_USER:-$(id -un)}"          # 直接 root 登录时就是 root
RUN_GROUP="$(id -gn "$RUN_USER")"
sudo install -d -m 0755 /app/astroman
sudo chown "$RUN_USER":"$RUN_GROUP" /app/astroman
sudo install -d -o "$RUN_USER" -g "$RUN_GROUP" -m 0700 /app/astroman/data
```

## 2. 域名、DNS 与切换

- 使用**固定域名**（如 `relay.example.com`）作为客户端唯一入口；IP 只出现在 DNS 记录里。
- 证书 SAN 必须包含该域名；relay 切换服务器时复制**同一份证书与私钥**，指纹不变，客户端无需重新信任。
- 建议 A 记录 TTL 60 秒，便于快速切换；变更前 24 小时先把 TTL 降下来。

计划内切换（活跃任务期间不要做，见 §10）：

```bash
# 1) 备机准备：同一份 relay.crt/relay.key、相同配置（relayId 可不同）、数据目录初始化
# 2) 备机自检并启动，确认本地健康
python3 -m relay --check --config /app/astroman/relay.json
sudo systemctl start astroman-relay

# 3) 切 DNS
#    在 DNS 服务商把 relay.example.com 的 A 记录改到备机公网 IP
dig +short relay.example.com

# 4) 客户端 1~2 个 TTL 周期内自动重连到新 IP；观察 15 分钟
# 5) 旧机进入 drain 后停止（见 §10），确认无连接后关机
```

回切同理；只要证书与私钥一致，客户端指纹校验始终通过。

## 3. 端口与防火墙

| 端口 | 协议 | 暴露范围 | 用途 |
| --- | --- | --- | --- |
| 443 | TCP/TLS | 公网 | 控制面 NDJSON |
| 8443 | TCP/TLS | 公网 | 隧道字节拼接 |
| 9443 | TCP/HTTP(S) | 仅管理网 / SSH 隧道 | 运维面板与 `/healthz` |

> 面板不直接暴露公网；需要远程访问时用 SSH 端口转发：
> `ssh -N -L 9443:127.0.0.1:9443 ops@relay.example.com`，然后本机访问 `http://127.0.0.1:9443/`。

以下以默认端口 443/8443/9443 为例；自定义端口时替换成 `relay.json` 里的实际值（`sudo relay-ctl status` 会显示）。

ufw（Ubuntu）：

```bash
sudo ufw default deny incoming
sudo ufw allow 22/tcp
sudo ufw allow 443/tcp
sudo ufw allow 8443/tcp
sudo ufw allow from 10.0.0.0/8 to any port 9443 proto tcp   # 管理网
sudo ufw enable && sudo ufw status numbered
```

firewalld（CentOS）：

```bash
sudo firewall-cmd --permanent --add-service=https
sudo firewall-cmd --permanent --add-port=8443/tcp
sudo firewall-cmd --permanent --add-rich-rule='rule family=ipv4 source address=10.0.0.0/8 port port=9443 protocol=tcp accept'
sudo firewall-cmd --reload
```

云主机还需在**安全组**放行同样的端口（安全组优先级高于主机防火墙，两边都要配）。

监听检查：

```bash
ss -lntp | grep -E ':(443|8443|9443)\b'
```

## 4. 自签证书生成

在 relay 服务器上执行（SAN 必须包含固定域名；如客户端可能用 IP 直连，可额外加 IP SAN）：

```bash
sudo -u "${SUDO_USER:-$(id -un)}" openssl req -x509 -newkey rsa:2048 -sha256 -nodes -days 365 \
  -keyout /app/astroman/relay.key \
  -out    /app/astroman/relay.crt \
  -subj   "/CN=relay.example.com" \
  -addext "subjectAltName=DNS:relay.example.com,DNS:relay.example.com.,IP:203.0.113.10" \
  -addext "keyUsage=critical,digitalSignature,keyEncipherment" \
  -addext "extendedKeyUsage=serverAuth" \
  -addext "basicConstraints=critical,CA:TRUE"

sudo chmod 600 /app/astroman/relay.key
sudo chmod 644 /app/astroman/relay.crt
sudo chown "$RUN_USER":"$RUN_GROUP" /app/astroman/relay.crt /app/astroman/relay.key
```

说明：

- 自签证书同时充当客户端信任锚，因此标记 `CA:TRUE`；该证书只用于本 relay，不用于签发其他证书。
- `basicConstraints=critical,CA:TRUE` 便于 `curl --cacert` 与部分 TLS 栈把它当信任锚。
- 有效期 365 天；到期前 30 天必须完成轮换（见 §12）。

校验证书内容：

```bash
openssl x509 -in /app/astroman/relay.crt -noout -subject -dates
openssl x509 -in /app/astroman/relay.crt -noout -text | grep -A1 "Subject Alternative Name"
openssl rsa -in /app/astroman/relay.key -check -noout     # 私钥完整性
# 证书与私钥是否匹配（两条命令输出应一致）
openssl x509 -in /app/astroman/relay.crt -noout -modulus | openssl sha256
openssl rsa  -in /app/astroman/relay.key  -noout -modulus | openssl sha256
```

## 5. 指纹获取与分发

启动或自检时执行：

```bash
python3 -m relay --config /app/astroman/relay.json --print-fingerprint
```

输出形如 `SHA-256(证书DER) = AB:CD:...`（大写、冒号分隔的十六进制），整串即配置项 `cluster_relay_cert_fingerprint` 的值。手动核对（与 relay 输出逐字一致）：

```bash
# MVP 口径：证书 DER 的 SHA-256，转成大写冒号分隔
python3 - <<'PY'
import base64, hashlib, ssl
pem = open('/app/astroman/relay.crt', encoding='ascii').read()
der = ssl.PEM_cert_to_DER_cert(pem)
if isinstance(der, str):  # Python < 3.10 返回 base64 字符串
    der = base64.b64decode(der)
digest = hashlib.sha256(der).hexdigest().upper()
print(':'.join(digest[i:i + 2] for i in range(0, len(digest), 2)))
PY

# 设计目标口径：SHA-256(SPKI)，用于将来切换时对照（输出为小写，需自行转成冒号格式）
openssl x509 -in /app/astroman/relay.crt -pubkey -noout \
  | openssl pkey -pubin -outform der | openssl dgst -sha256
```

> **口径说明（重要）**：设计文档写的是 `SHA-256(SPKI)`，但契约明确 MVP 使用“证书 DER 的 SHA-256”（Python 标准库无 SPKI 解析 API）。主控与 agent 必须按 MVP 口径比对；将来切换到 SPKI 需协议/配置版本升级并双读过渡。分发时请注明是哪种口径，避免两端算错。

分发方式：

1. 主控设置 `cluster_relay_cert_fingerprint`（首次连接确认后固化，写入 `cluster_trusted_relays`）。
2. agent 侧通过管理策略下发同一指纹（或随安装包内置）。
3. 指纹变更必须走“先分发新指纹 → 再切换证书”的顺序，否则客户端将拒绝连接（`E_TLS`/指纹不匹配）。

## 6. systemd 部署（推荐）

```bash
# 1) 放置代码与配置
sudo rsync -a --delete relay/ /app/astroman/relay/
sudo install -o "$RUN_USER" -g "$RUN_GROUP" -m 0640 deploy/relay.example.json /app/astroman/relay.json
sudo -u "${SUDO_USER:-$(id -un)}" editor /app/astroman/relay.json      # 改 relayId/adminToken/路径

# 2) 生成强 adminToken（≥32 字符）
python3 -c "import secrets;print(secrets.token_urlsafe(32))"

# 3) 自检：只校验配置与证书，不监听
python3 -m relay --check --config /app/astroman/relay.json

# 4) 安装单元并启动
sudo install -m 0644 deploy/astroman-relay.service /etc/systemd/system/astroman-relay.service
sudo systemctl daemon-reload
sudo systemctl enable --now astroman-relay

# 5) 观察
systemctl status astroman-relay --no-pager
journalctl -u astroman-relay -f
ss -lntp | grep -E ':(443|8443|9443)\b'
```

单元要点（`deploy/astroman-relay.service`）：

- 非 root 运行（`User=` 为执行 `sudo` 的登录用户，安装脚本自动写入），通过 `AmbientCapabilities=CAP_NET_BIND_SERVICE` 绑定 443。
- `Restart=always`、`RestartSec=3`；`LimitNOFILE=65535`。
- `ProtectSystem=strict` + `ReadWritePaths=/app/astroman/data`：系统目录只读，仅数据目录可写。
- `NoNewPrivileges=true`；`PrivateTmp`、`ProtectHome` 等加固。
- 启动前 `ExecStartPre=... --check` 自检；若所用版本尚未支持 `--check`，注释该行并改为发布前手工自检。
- 日志走 journald（`SyslogIdentifier=astroman-relay`）。

常用命令：

```bash
sudo systemctl restart astroman-relay
sudo systemctl stop astroman-relay          # 触发 SIGTERM → drain
journalctl -u astroman-relay --since "30 min ago" --no-pager
journalctl -u astroman-relay -o json-pretty | tail -50
```

## 7. Docker 部署（可选）

镜像见 `deploy/Dockerfile`（`python:3.12-slim`，非 root，uid/gid 10001）。

```bash
# 构建（仓库根目录）
docker build -f deploy/Dockerfile -t astroman-relay:1 .

# 准备宿主机目录
sudo install -d -o 10001 -g 10001 -m 0700 /app/astroman/data
sudo install -d -o 10001 -g 10001 -m 0755 /app/astroman/tls

# 配置里必须改成容器内路径：
#   "cert": "/etc/astroman-relay/tls/relay.crt"
#   "key":  "/etc/astroman-relay/tls/relay.key"
#   "dataDir": "/app/astroman/data"

docker run -d --name astroman-relay --restart unless-stopped \
  -p 443:443 -p 8443:8443 \
  -v /app/astroman/relay.json:/etc/astroman-relay/relay.json:ro \
  -v /app/astroman/tls:/etc/astroman-relay/tls:ro \
  -v /app/astroman/data:/app/astroman/data \
  --ulimit nofile=65535:65535 \
  astroman-relay:1

docker logs -f astroman-relay
```

注意：

- 9443 默认只监听容器内 `127.0.0.1`，宿主机无法直连；需要面板时把 `listen.admin` 改为 `0.0.0.0:9443` **并只映射到管理网 IP**：`-p 10.0.0.5:9443:9443`。
- Docker 默认 `net.ipv4.ip_unprivileged_port_start=0`，非 root 可绑定 443；若宿主机修改过该 sysctl，需 `--cap-add=NET_BIND_SERVICE` 或改用高位端口。
- 容器内自检：`docker exec astroman-relay python3 -m relay --check --config /etc/astroman-relay/relay.json`。
- 升级用新 tag 启动新容器并切换端口映射，保留旧容器便于回滚。

## 8. 配置说明

完整示例见 `deploy/relay.example.json`，字段定义见 `relay/CONTRACT.md` §2 与企业方案附录 C。

| 键 | 默认 | 说明 |
| --- | --- | --- |
| `relayId` | `relay-01` | relay 标识，写入日志与报告元数据；多 relay 必须唯一 |
| `listen.control` | `0.0.0.0:443` | 控制面监听地址 |
| `listen.tunnel` | `0.0.0.0:8443` | 隧道监听地址 |
| `listen.admin` | `127.0.0.1:9443` | 面板监听地址，默认仅本机 |
| `tls.enabled` | `true` | 生产必须为 `true`；`false` 时仅允许回环监听 |
| `tls.cert` / `tls.key` | 空 | 证书与私钥绝对路径，必须存在且匹配 |
| `tls.minVersion` | `tls1.2` | 最低 TLS 版本，禁止降到 1.0/1.1 |
| `adminToken` | 空 | 面板 Bearer token，≥16 字符，生产建议 32 字节随机 |
| `dataDir` | `/app/astroman/data` | SQLite 与审计目录，0700 |
| `publicUrl` | `<domain>:443` | 对外地址，`relay-ctl join` 生成加入串时使用；旧配置缺失时需传 `--url` |
| `limits.maxOnlineAgentsPerOrg` | 200 | 组织在线设备上限 |
| `limits.maxNodesPerJob` | 64 | 单任务节点上限 |
| `limits.maxConcurrentJobsPerOrg` | 20 | 组织并发任务上限 |
| `limits.invitesPerMinutePerOrg` | 60 | 组织邀请频率上限 |
| `limits.jobsPerDayPerOrg` | 200 | 组织日任务上限 |
| `limits.tunnelPairTimeoutSec` | 30 | 隧道配对超时 |
| `limits.tunnelIdleTimeoutSec` | 45 | 隧道空闲超时 |
| `limits.controlIdleTimeoutSec` | 45 | 控制连接空闲超时 |
| `limits.maxLineBytes` | 1048576 | 控制单行上限 |
| `limits.tunnelBufferBytes` | 262144 | 隧道单向缓冲上限 |
| `limits.enrollTicketTtlHours` | 24 | 登记票据默认有效期 |
| `limits.tunnelTicketTtlSec` | 60 | 隧道票据有效期 |
| `limits.controlMessagesPerSec` | 50 | 单连接控制消息速率 |
| `limits.maxConnections` | 1000 | 控制连接总数上限 |
| `limits.maxTunnels` | 512 | relay 活跃隧道总数上限 |
| `limits.maxAuthFailuresPerMinute` | 10 | 单 IP 每分钟认证失败上限 |
| `limits.masterJobGraceSec` | 90 | 主控全部离线后保留任务的宽限秒数，超时自动关闭该组织 open 任务 |

变更流程：改 `relay.json` → `--check` 自检 → 维护窗口内 `systemctl restart` → 观察重连与错误率。
`limits` 可在线调整的版本需以实际实现为准；MVP 一律重启生效。

安全要求：

- `relay.json` 含 `adminToken`，权限 `0640` 或 `0600`，属主 `astroman`。
- 私钥 `0600`；不得进入版本库、镜像层或日志。
- 面板只读 + 熔断，破坏性操作需二次确认；不要暴露公网。

## 9. 验证与冒烟

### 9.1 本机健康检查

面板默认以**明文 HTTP** 监听 `127.0.0.1:9443`（安装时加 `--panel-public` 则监听 `0.0.0.0:9443` 并自动启用 HTTPS），因此默认部署直接访问回环：

```bash
curl -sS http://127.0.0.1:9443/healthz

# 远程访问：SSH 隧道后在本机访问
ssh -N -L 9443:127.0.0.1:9443 ops@relay.example.com
curl -sS http://127.0.0.1:9443/healthz

# 面板 API 需要 Bearer token
curl -sS -H "Authorization: Bearer $ADMIN_TOKEN" \
     http://127.0.0.1:9443/api/overview | python3 -m json.tool
```

若部署时为面板注入了自签 TLS（`AdminServer(..., tls=ctx)`，需要自定义接线），则改用：

```bash
# 严格校验（推荐）
curl -sS --cacert /app/astroman/relay.crt \
     https://relay.example.com:9443/healthz

# 临时排查：跳过证书校验
curl -ksS https://relay.example.com:9443/healthz
```

控制面（443）是 NDJSON 而非 HTTP，不要用 curl 访问；用 openssl 检查 TLS：

```bash
openssl s_client -connect relay.example.com:443 -servername relay.example.com \
  -CAfile /app/astroman/relay.crt </dev/null
```

`/healthz` 免鉴权，应返回 200 且包含进程、SQLite 可写、监听状态。

### 9.2 协议级冒烟（推荐按顺序执行）

```bash
export R=https://relay.example.com
export KEY=<32B_BASE32_ORG_KEY>

# 1) 组织注册 → masterToken
python3 tools/relay_probe.py org-register --url $R --org-key $KEY --name master-01 --insecure

# 2) 生成 1 张 24h 登记票据
python3 tools/relay_probe.py ticket-create --url $R --org-key $KEY --count 1 --ttl 86400 --insecure

# 3) 设备登记 → deviceToken（org-id 用第 1 步输出）
python3 tools/relay_probe.py agent-enroll --url $R --org-id <ORG_ID> --ticket <TICKET> \
    --device-id dev-smoke --insecure

# 4) 心跳一次（验证握手；持续心跳请去掉 --once 并在独立终端常驻）
python3 tools/relay_probe.py agent-heartbeat --url $R --token <DEVICE_TOKEN> \
    --device-id dev-smoke --once --insecure

# 5) 保持心跳常驻后，设备池应出现在线设备（注意：--once 退出会使设备转 offline）
python3 tools/relay_probe.py agents-list --url $R --token <MASTER_TOKEN> --insecure

# 6) 建任务 → 邀请 → 接受 → 取隧道票据
python3 tools/relay_probe.py job-create --url $R --token <MASTER_TOKEN> --name smoke --insecure
python3 tools/relay_probe.py invite --url $R --token <MASTER_TOKEN> \
    --job-id <JOB_ID> --device-id dev-smoke --insecure
python3 tools/relay_probe.py respond --url $R --token <DEVICE_TOKEN> \
    --invite-id <INVITE_ID> --accept --insecure
python3 tools/relay_probe.py job-resume --url $R --token <MASTER_TOKEN> \
    --job-id <JOB_ID> --device-id dev-smoke --insecure
```

严格校验时把 `--insecure` 换成 `--cafile /app/astroman/relay.crt`。
`--json` 输出机器可读结果，便于接入 CI。

### 9.3 隧道 echo

隧道票据 60 秒有效、一次性，且 master 侧票据只能通过 `job.resume` 取得。探测工具用短连接，因此按下面的顺序并发执行：

```bash
# 终端 A：接受邀请并保持 20 秒，等待 job-resume 触发的新 agent 票据推送
python3 tools/relay_probe.py respond --url $R --token <DEVICE_TOKEN> \
    --invite-id <INVITE_ID> --accept --wait 20 --insecure
# 输出里会出现多条 job.tunnel.ticket，记下与 master 侧 tunnelId 相同的那条 agent ticket

# 终端 B：立即取 master 侧票据
python3 tools/relay_probe.py job-resume --url $R --token <MASTER_TOKEN> \
    --job-id <JOB_ID> --device-id dev-smoke --insecure
# 记下 tunnelId 与 ticket
```

拿到同一 `tunnelId` 的两侧票据后，在 60 秒内用两个终端做 echo：

```bash
# 终端 C（master 侧）
python3 tools/relay_probe.py tunnel-echo --url relay.example.com --tunnel <TUNNEL_ID> \
    --ticket <MASTER_TICKET> --role master --text "hello-from-master" --insecure

# 终端 D（agent 侧）
python3 tools/relay_probe.py tunnel-echo --url relay.example.com --tunnel <TUNNEL_ID> \
    --ticket <AGENT_TICKET> --role agent --text "hello-from-agent" --insecure
```

双方应分别打印 `sent/received` 字节数并看到对端文本。若只有一侧收到数据或超时，优先检查 `tunnelId` 是否一致、票据是否过期/已用、角色是否写反。

## 10. 升级、回滚与 drain

升级步骤：

1. 备份（§14）。
2. 维护窗口内对旧实例执行 drain（`systemctl stop` 触发 SIGTERM：停止新连接 → 广播 `relay.draining` → 等待 10 秒 → 退出）。
3. 替换 `/app/astroman/relay/`，`--check` 自检。
4. `systemctl start`，观察：
   ```bash
   journalctl -u astroman-relay -f
   ss -lntp | grep -E ':(443|8443)\b'
   ```
5. 用 §9.2 冒烟；观察 10 分钟内重连、错误率、隧道建立成功率。

回滚：

- relay 无报告数据迁移，回滚只需恢复上一版本代码目录并重启；配置向后兼容。
- 若新版本改了数据表结构，需用升级前备份的 SQLite 恢复（SQLite 不保证降级兼容）。
- 保留最近 2 个版本目录（如 `/app/astroman/releases/2026-12-01`），用软链接切换：

```bash
sudo ln -sfn /app/astroman/releases/2026-12-01 /app/astroman/current
# WorkingDirectory 相应改为 /app/astroman/current
```

drain 语义：

- 停止接受新控制连接与新隧道配对。
- 向在线客户端广播 `relay.draining`（含 `drainAt`、`reason`）。
- 已有任务尽力等待 10 秒；超时由客户端按 WAN 重连宽限（默认 15 秒）处理。
- 计划内跨 relay 切换只在任务之间进行，避免报告缺段。

## 11. 证书轮换

自签证书轮换会改变指纹，而客户端目前按单值指纹 pin，必须**协调更新**：

1. 提前 30 天告警（证书到期监控，见 §15）。
2. 生成新证书（同 §4，SAN 不变），先不要替换线上文件。
3. 计算新指纹并分发（格式：大写、冒号分隔）：
   ```bash
   # 复用 relay 自身口径：临时把 cert 指向新证书后打印
   python3 -m relay --config /tmp/relay-rotate.json --print-fingerprint

   # 或直接计算新证书（与 relay 输出逐字一致）
   python3 - <<'PY'
   import base64, hashlib, ssl
   pem = open('/app/astroman/new.crt', encoding='ascii').read()
   der = ssl.PEM_cert_to_DER_cert(pem)
if isinstance(der, str):  # Python < 3.10 返回 base64 字符串
    der = base64.b64decode(der)
digest = hashlib.sha256(der).hexdigest().upper()
   print(':'.join(digest[i:i + 2] for i in range(0, len(digest), 2)))
   PY
   ```
4. 先更新主控 `cluster_relay_cert_fingerprint` 与所有 agent 的信任配置（若版本支持“待信任指纹”列表，可双指纹过渡；MVP 单值，需要与切换同窗口完成）。
5. 维护窗口内替换 `relay.crt`/`relay.key`，`--check` 后重启。
6. 冒烟 §9.2，确认无 `E_TLS`/指纹错误。

切换服务器时优先**复制原证书与私钥**，指纹不变，可避免上述协调成本。

关键提醒：

- 不要同时更换域名与证书（DNS 与 SAN 双重变更，排障困难）。
- 证书与私钥必须成对替换；只换其一会导致 `--check` 失败。
- 轮换后旧证书不要立刻删除，保留一个周期用于回滚。

## 12. 密钥与凭证轮换

| 对象 | 轮换方式 | 影响 |
| --- | --- | --- |
| `adminToken` | 改 `relay.json` 并重启 | 面板旧 token 立即失效 |
| `masterToken` | 过期（12 小时）后重新 `org.register` | 主控自动续期/重连 |
| `deviceToken` | 用同一 `deviceId` 重新登记（覆盖 token），或面板强制下线 | 该设备需重新粘贴加入串 |
| 登记票据 | `org.ticket.revoke` 或等待 24h 过期 | 不影响已登记设备 |
| `org_auth` | master `org.rotate`（保留 `org_id`，旧 master token 失效，已登记设备继续有效） | 主控重新注册即可；设备无需重新入网 |
| 组织密钥 | 生成新密钥 = 新 `org_id`，重新登记全部设备 | 影响最大，仅在泄露时执行 |
| 隧道票据 | 60 秒自动过期，一次性 | 无需人工轮换 |

组织密钥泄露处置：

1. 立即通过面板 `POST /api/orgs/{id}/revoke` 熔断该组织（断开全部连接并禁止新连接）。
2. 导出审计定位异常邀请、目标与设备。
3. 生成新组织密钥与新 `org_id`，重建组织；重新分发登记票据。
4. 复盘泄露路径（终端、日志、聊天记录），启用目标白名单与更严格配额。

## 13. 吊销与熔断

| 操作 | 入口 | 效果 |
| --- | --- | --- |
| 设备下线 | 面板 `POST /api/devices/{id}/offline` | 断开该设备控制连接，token 仍有效，设备可自动重连 |
| 吊销设备 | master `device.revoke` 或面板 | 设备置为 `revoked`，断开连接，后续邀请拒绝 |
| 熔断组织 | master `org.kill` 或面板 `POST /api/orgs/{id}/revoke` | 组织置为 `disabled`，断开全部连接、禁止新连接、写审计 |
| 中止任务 | 面板 `POST /api/jobs/{id}/kill` 或 master `job.close` | 取消待处理邀请、关闭隧道、通知 agent |
| 目标黑名单 | 主控 `cluster_target_allowlist` | 默认拒绝未登记目标；变更写审计 |

> 控制消息 `org.rotate`、`device.revoke`、`org.kill` 已实现；面板提供等价的吊销与熔断操作。`org.rotate` 后当前 master 连接也会被要求重新 `org.register`，旧 master token 同时失效。

熔断后恢复：

- 设备：重新登记或由 owner 恢复状态。
- 组织：`status=disabled` 需人工改回 `active`（直接改库或实现提供的运维接口），并评估是否更换组织密钥。

## 14. 备份与恢复

备份对象：

- `/app/astroman/data/`（SQLite：orgs/devices/enroll_tickets/jobs/invites/audit）
- `/app/astroman/relay.json`
- `/app/astroman/relay.crt`、`relay.key`、`org.key`（单独加密保管；org.key 丢失后主控无法用原组织密钥登录）
- systemd 单元与版本目录清单

在线备份（WAL 模式必须用 `.backup`，不要直接 `cp`）：

```bash
# 目录与文件都归运行用户，直接以当前用户执行即可；root 下可加 sudo -u "$RUN_USER"
install -d -m 0700 /app/astroman/backup
sqlite3 /app/astroman/data/relay.db \
  ".backup '/app/astroman/backup/relay-$(date +%F-%H%M).db'"
# 校验
sqlite3 /app/astroman/backup/relay-*.db "PRAGMA integrity_check;"
```

> SQLite 文件名以实际实现为准（`ls /app/astroman/data/`）。备份前确认文件名，避免备份空库。

冷备份（最简单可靠）：

```bash
sudo systemctl stop astroman-relay
sudo tar czf /app/astroman/backup/relay-$(date +%F).tgz \
  -C /app/astroman data relay.json relay.crt relay.key org.key
sudo systemctl start astroman-relay
```

恢复：

```bash
sudo systemctl stop astroman-relay
sqlite3 /app/astroman/data/relay.db ".restore '/app/astroman/backup/relay-2026-12-01.db'"
sudo chown -R "$RUN_USER":"$RUN_GROUP" /app/astroman/data
sudo systemctl start astroman-relay
```

恢复后：在线状态从零重建，agent 会自动重连；审计保留到备份时点；已签发 token 仍有效（只存哈希）。

## 15. 监控与告警

### 15.1 指标

面板 `GET /api/metrics` 返回 JSON 计数器快照；`GET /metrics` 返回 Prometheus 文本（`text/plain; version=0.0.4`）。两者都需要 Bearer token，抓取端在 `scrape_config` 里带上即可：

```yaml
scrape_configs:
  - job_name: astroman-relay
    scheme: http                 # 面板启用 HTTPS 时改 https 并配置 tls_config
    metrics_path: /metrics
    static_configs:
      - targets: ["127.0.0.1:9443"]
    authorization:
      type: Bearer
      credentials: "<relay.json 里的 adminToken>"
```

指标名中的 `.` 会转成 `_`（`tunnel.bytes{direction=in}` → `tunnel_bytes{direction="in"}`），同名指标只声明一次 `TYPE`，非数字值跳过。主要指标：

| 指标 | 含义 | 建议告警 |
| --- | --- | --- |
| `relay_connections_active` | 当前连接数 | 突降 > 50% |
| `relay_agents_online{org}` | 组织在线 agent | 掉线 > 50% |
| `relay_tunnels_active` | 活跃隧道 | 长时间为 0 但有任务 |
| `relay_invites_total{result}` | 邀请结果计数 | 拒绝率异常升高 |
| `relay_errors_total{code}` | 错误码计数 | `E_AUTH` 突增、`E_TLS` 出现 |
| `relay_control_latency_ms` | 控制面处理延迟 | P95 > 500ms |
| `relay_bytes_forwarded_total` | 转发字节数 | 异常尖峰（疑似滥用） |
| `cluster_nodes{state}` | 主控节点状态（主控侧） | `lost`/`reconnecting` 增多 |
| `cluster_samples_dropped_total` | 丢弃采样 | 持续增长 |
| `cluster_resume_total` | 重连次数 | 突增 |
| `relay_uptime_seconds` | relay 运行时长 | 数值突降说明刚重启 |

> 面板概览同时给出主机自监控与告警：CPU / 内存 ≥ 90%、`dataDir` 所在分区磁盘 ≥ 85% 时首屏提示，磁盘 ≥ 95% 标红；磁盘直接对应 SQLite / WAL 增长，写满会导致审计与票据落库失败。

### 15.2 日志

- journald 字段：`ts, level, event, relayId, orgId, deviceId, jobId, tunnelId, reqId, code, durationMs, msg`。
- 不含密钥、token、环境变量、池数据、采样内容。
- 常用查询：

```bash
journalctl -u astroman-relay -p warning --since today
journalctl -u astroman-relay | grep -E 'E_AUTH|E_TLS|E_TUNNEL_TICKET'
journalctl -u astroman-relay -o json | jq -r 'select(.MESSAGE|test("tunnel"))|.MESSAGE' | tail
```

### 15.3 每日检查

- 在线 agent 数与昨日同时段对比。
- 错误码 Top 3；`E_AUTH` 是否来自异常 IP。
- 审计是否持续写入（写入失败是高优告警）。
- 磁盘占用与 SQLite/WAL 大小。
- 证书剩余有效期（< 30 天告警）。

## 16. 故障排查

| 现象 | 可能原因 | 排查与处理 |
| --- | --- | --- |
| `systemctl start` 失败，日志 `Permission denied` | 非 root 绑定 443 缺少能力 | 确认单元含 `AmbientCapabilities=CAP_NET_BIND_SERVICE`；或改用高位端口 |
| `--check` 报证书不匹配 | cert/key 不成对或路径错 | `openssl x509 -noout -modulus` 与 `openssl rsa -noout -modulus` 对比；修正路径/重签 |
| 启动报 `dataDir` 不可写 | 目录归属/权限错，或 `ProtectSystem` 未放行 | `chown -R astroman:astroman /app/astroman/data && chmod 700`；确认 `ReadWritePaths` |
| 端口未监听 | 配置 `listen` 写错、端口被占用 | `ss -lntp`；`journalctl` 查 bind 错误 |
| 客户端 TLS 握手失败 | SAN 不含域名、指纹不符、系统时间偏差 | 用 `openssl s_client -connect host:443 -servername host` 检查；核对指纹口径；校时 |
| 指纹校验不通过 | 客户端/服务端算法口径不一致 | 统一用 MVP 口径（证书 DER SHA-256）；重新分发指纹 |
| 设备池为空 | relay 地址错、组织不匹配、票据过期、agent 开关未开 | 用 `relay_probe.py agents-list` 对齐；检查 agent 日志 `E_AUTH`/`E_TUNNEL_TICKET` |
| `agent.enroll` 返回 `E_AUTH` | 票据过期/已用/吊销，或 `orgId` 不匹配 | 重新生成票据；确认 `orgId` 由同一组织密钥派生 |
| 邀请被拒绝 | 设备 busy、已有待处理邀请、频率超限 | 查 `state`、`allowInvite`、组织邀请频率 |
| 卡在 tunnel / 隧道 30 秒被关 | 票据过期（60s）、被复用、双端未到齐、角色写错 | 重新 `job.invite`；确认两端 `tunnelId/role` 与票据一致；检查时钟 |
| `job.tunnel.ticket` 收不到 | 接受后事件未订阅/连接已断 | 用 `relay_probe.py respond --wait 3` 观察；检查控制连接是否空闲超时 |
| 报告缺段 | 重连宽限/补发超限、时钟阈值、relay 重启 | 看 `cluster_resume_total`、`dropped_samples`；确认 15 秒宽限、20 秒重连窗口与 900 秒本机缓冲 |
| 主控重启丢任务 | `cluster_job_journal` 未写入、系统休眠 | 检查 DB 迁移与 journal 写入；关闭休眠 |
| 面板打不开 | 9443 未放行、adminToken 错、监听回环 | `curl 127.0.0.1:9443/healthz`；SSH 隧道访问；核对 Bearer token |
| `curl --cacert` 仍报证书错误 | 用了 IP 访问而 SAN 只有域名 | 用域名访问；或证书补 IP SAN；临时 `--insecure` |
| 文件描述符耗尽 | `LimitNOFILE` 太小或连接泄漏 | `ls /proc/<pid>/fd | wc -l`；确认单元 65535；排查未关闭连接 |
| 大量 `E_LIMIT` | 配额或速率超限 | 调整 `limits`；检查是否有客户端疯狂重试 |
| 审计表增长过快 | 邀请/设备事件异常或保留期过长 | 检查异常组织；按 180 天策略清理/归档 |
| 时间漂移导致票据刚发就过期 | 服务器时钟不同步 | `timedatectl set-ntp true`；检查 chrony |

排障通用命令：

```bash
python3 -m relay --check --config /app/astroman/relay.json
python3 -m relay --config /app/astroman/relay.json --print-fingerprint
openssl s_client -connect relay.example.com:443 -servername relay.example.com -CAfile relay.crt </dev/null
python3 tools/relay_probe.py agents-list --url relay.example.com --token <TOKEN> --verbose
```

## 17. 验收清单

部署完成后逐项打勾（本清单已在 Debian 12 + systemd 实机验证，过程与输出见 §20）：

- [ ] `python3 -m relay --check` 通过，证书与私钥匹配。
- [ ] `ss -lntp` 显示 443、8443、9443（面板仅回环）处于监听。
- [ ] `curl -sS http://127.0.0.1:9443/healthz` 返回 200（面板启用 TLS 时改用 `curl --cacert relay.crt https://<域名>:9443/healthz`）。
- [ ] `relay_probe.py org-register` 返回 `masterToken`。
- [ ] `relay_probe.py ticket-create` 返回可复制的明文票据。
- [ ] `relay_probe.py agent-enroll` 返回 `deviceToken`。
- [ ] `agent-heartbeat` 持续发送无报错，`agents-list` 能看到该设备。
- [ ] `job-create → invite → respond --accept` 能收到 `tunnelId` 与隧道票据。
- [ ] `tunnel-echo` 双端能互收字节。
- [ ] 指纹已分发到主控与全部 agent，且口径一致。
- [ ] 443/8443 公网可达，9443 不可从公网访问。
- [ ] `journalctl` 无 `E_AUTH`/`E_TLS`/`E_INTERNAL` 持续刷屏。
- [ ] 面板可查看概览、组织、设备、任务、审计；破坏性操作有二次确认。
- [ ] 备份任务已配置并验证过一次恢复。
- [ ] 证书有效期监控与 30 天告警已配置。
- [ ] 域名备案/合规状态已确认并留档。
- [ ] 升级与回滚流程已演练（含 drain）。

## 18. 附：目录与文件清单

| 文件 | 用途 |
| --- | --- |
| `tools/relay_probe.py` | 协议级探测与冒烟工具（标准库，10 个子命令） |
| `deploy/install-relay.sh` | 一键安装脚本（用户/目录/配置/证书/systemd） |
| `deploy/install.sh` | 离线包零参数入口：探测公网 IP、调用安装脚本、装好 `relay-ctl` |
| `deploy/uninstall.sh` | 一键卸载：停服务、删 systemd 单元与 `/app/astroman`（`--keep-data` 保留数据） |
| `deploy/bootstrap-relay.sh` | 全新服务器引导脚本（下载仓库后调用安装脚本） |
| `deploy/relay-ctl.sh` | 日常运维入口（安装/升级/自检/状态/日志/备份/恢复/卸载） |
| `deploy/local-sim.sh` | macOS + OrbStack 本地模拟部署（起 systemd 容器走真实安装） |
| `relay/init.py` | `--init` 初始化：配置、自签证书、指纹 |
| `deploy/astroman-relay.service` | systemd 单元（非 root、能力、加固、drain） |
| `deploy/Dockerfile` | 容器镜像（python:3.12-slim，非 root） |
| `deploy/relay.example.json` | 完整配置示例 |
| `docs/deployment/relay-deployment.md` | 本文（部署与运维） |
| `docs/deployment/relay-operations-manual.md` | 完整操作手册（含 §15 实机验证与修复记录、附录 A 联调脚本） |
| `docs/deployment/relay-protocol.md` | 控制协议与隧道协议规范 |

## 19. 主控端与施压机使用（P4）

> P4 已交付：主控侧公网任务创建/邀请、施压机「公网接入」、本机同意弹窗与隧道拼接。完整联网流程见 [relay-online-operation-guide.md](./relay-online-operation-guide.md)。

### 19.1 入口

打开 **分布式压测 → 公网设备池**。

### 19.2 连接 relay

1. 中转地址填固定域名（如 `relay.example.com`，可带端口）。
2. 组织密钥填 owner 手里的 32 字节密钥（64 位 hex 或 base64）。
3. 证书指纹填 relay `--print-fingerprint` 输出的整串（大写冒号分隔）。
4. TLS 保持开启；回环联调才允许关闭。
5. 点「连接」。成功后显示 relayId、orgId、role（当前为 owner）。

注意：连接成功后地址、指纹与组织密钥会 AES 加密保存到本机设置；「记住并自动连接」默认开启，进入页面或断线后自动恢复（需停留在「分布式压测」页），换组织时点「清除」再填新密钥。

### 19.3 生成登记票据

1. 设置数量（1-20）、有效期（小时）、每张可用次数。
2. 点「生成」后，本页会高亮新票据并显示**明文**；明文只出现这一次。
3. 点「复制加入串」，格式为：

```text
astroman://relay?url=<relay地址>&org=<orgId>&ticket=<ticket>&tunnel=8443&fp=<指纹>
```

其中 `tunnel` 为隧道端口（默认 8443），`fp` 为证书指纹（留空校验时省略）。

4. 票据列表可撤销未使用票据；列表接口永远不返回明文。

服务器侧也可以直接签发（不需要打开桌面端）：

```bash
sudo bash deploy/relay-ctl.sh join --count 3 --ttl-hours 24 --max-uses 1
```

输出即为可发的 `astroman://` 加入串；`relay-ctl handoff` 输出完整交付块，`relay-ctl info` 默认只显示掩码信息（`info --show-token` 才显示明文）。

### 19.4 设备池

- 连接成功后每 2 秒刷新一次状态与设备池。
- 支持状态筛选（全部 / idle / busy / offline）与标签关键字筛选。
- 列包含：设备名/ID、标签、系统架构、核数内存、并发预算、状态、允许邀请、当前任务、CPU/内存、最近心跳、RTT、版本。
- 设备在线、允许邀请且空闲时，「邀请」按钮可用；支持单台、勾选批量、全部空闲三种邀请方式。
- 邀请前需先在「公网任务」中从本地配对阶段的主控任务创建 relay 任务；也可以直接点「一键开局」，用首个配对任务创建并邀请全部空闲设备。
- 施压机粘贴加入串后自动解析并接入；设备令牌加密保存，应用重启或断线后自动恢复在线。

### 19.5 运维面板

relay 自带运维面板（`relay/admin.html`），默认监听 `127.0.0.1:9443`：

- 默认回环 + HTTP：用 `ssh -N -L 9443:127.0.0.1:9443 <user>@relay.example.com` 后打开 `http://127.0.0.1:9443/`；
- 安装时加 `--panel-public`：监听 `0.0.0.0:9443` 并自动启用 HTTPS（自签证书），只建议在管理网使用；
- 令牌用 `relay-ctl info` 查看（默认掩码）或 `relay-ctl handoff` 获取完整交付块；页面提供概览趋势与主机资源（CPU / 内存 / 网卡 / 数据目录磁盘）、设备资源与详情、任务邀请/隧道流量、组织、票据（可撤销）、审计筛选导出、指标页，自动刷新可选 5/15/30 秒。
- 面板登录用 `adminToken`（`adminTokenExpiresAt` 可设绝对过期时间），成功后换成默认 12 小时的会话令牌（`adminSessionTtlHours` 可调），默认 30 分钟无请求自动失效（`adminSessionIdleMinutes` 可调，0 关闭），到期、空闲过久、来源地址变化或 relay 重启需重新登录；顶栏显示会话剩余时间。配置 `adminTotpSecret` 后登录还需认证器 App 的 6 位动态码（`sudo bash deploy/relay-ctl.sh 2fa` 生成密钥与 otpauth 链接），此时 `/api/*` 只接受会话令牌，`/metrics` 仍接受长期令牌供 Prometheus 抓取。
- 设备页与票据页支持「导出 CSV」（导出当前筛选结果，带 UTF-8 BOM，Excel 直接打开不乱码）；票据页支持勾选后批量撤销（单次最多 100 张，`POST /api/tickets/revoke`）；组织页底部展示在线主控连接的组织、主控名称、来源 IP、连接 ID 与在线时长（`GET /api/masters`）。
- 来源 IP 为 relay 看到的 TCP 对端地址；relay 在反向代理 / NAT 之后时是代理地址，异常登录请结合审计 `org.auth_failed` 的 peer 字段。
- 概览首屏带主机告警条：CPU 或内存 ≥ 90%、数据目录磁盘 ≥ 85% 时提示（磁盘 ≥ 95% 标红）；接口失败会在状态栏列出失败路径，避免把 500 误判成空数据。
- 面板是只读 + 熔断：吊销组织、中止任务、强制下线、撤销票据需要输入目标 ID 二次确认；动作经 relay 事件循环执行，目标不存在返回 404，成功后写 `org.revoked` / `job.killed` / `device.offline` / `ticket.revoked` 审计。
- 安全加固：CSP / `X-Frame-Options: DENY` / `no-referrer` / `nosniff` / `no-store`；单 IP 60 秒内认证失败 10 次返回 429（仅记 IP，不记令牌）；拒绝超过 64 KB 的 POST 请求体。详见 [relay 安全基线](relay-security.md)。

### 19.6 常见问题

| 现象 | 排查 |
| --- | --- |
| 连接失败 `E_TLS_PIN_REQUIRED` | 非回环地址必须填指纹 |
| 连接失败 `证书指纹不匹配` | 两端口径不一致；统一用 relay `--print-fingerprint` 输出 |
| 连接失败 `E_AUTH` | 组织密钥不对，或组织已被熔断 |
| 设备池为空 | agent 未登记、已离线，或登记到了别的 relay/组织 |
| 票据无效 | 票据已使用、已过期或已撤销；重新生成 |
| 邀请按钮置灰 | 未创建公网任务，或设备离线/忙/未允许邀请 |
| 接受后节点未出现 | 本地主控任务已离开配对阶段，或隧道未在 30 秒内配对 |

> 完整操作步骤见 [relay-online-operation-guide.md](./relay-online-operation-guide.md)。桌面端在「分布式压测」页打开期间会按 8 秒间隔自动重连控制面；隧道断开后不续传。主控全部离线超过 `limits.masterJobGraceSec`（默认 90 秒）后 relay 会关闭该组织的 open 任务，详见该文档 §13。

## 20. 实机验证结论与部署脚本修复记录（2026-12-11）

> 完整命令、逐项输出与复现步骤见 [relay-operations-manual.md](./relay-operations-manual.md) §15；端到端联调脚本见该文档附录 A。本节只保留结论，便于部署时快速对照。

### 20.1 验证环境

| 项 | 值 |
| --- | --- |
| 系统 | Debian 12 aarch64，systemd 作为 PID 1（特权容器模拟服务器） |
| 运行时 | Python 3.11.2、OpenSSL 3.0.22、SQLite 3.40.1 |
| 证书 | 自签，域名 `relay.test`，容器内回环 |
| 执行身份 | root 执行 `relay-ctl`，业务进程以 `astroman` 运行 |

### 20.2 已验证通过的项目

| 项目 | 结论 |
| --- | --- |
| `relay-ctl install`（含 `--open-firewall`） | 准备目录（不建用户）/证书/systemd 单元，服务 active，监听 443/8443/9443 |
| 重复 `install`（不带 `--force`） | 幂等，配置与证书不被覆盖 |
| `upgrade` | 保留 relayId 与证书，服务重启后 active |
| `check` / `fingerprint` / `status` / `logs` | 正常；status 的端口、healthz、指纹三段均有效 |
| `restart` / `stop` / `start` | 状态切换正确 |
| `backup`（sqlite3 在线热备） | 成功，包权限 600，含 db/json/crt/key |
| `backup`（无 sqlite3 的停服复制） | 成功，trap 自动恢复服务 |
| `restore`（带/不带 `--yes`） | 带 `--yes` 恢复并自检启动；不带则拒绝 |
| `uninstall`（默认 / `--purge`） | 默认保留数据；`--purge` 删除安装与数据目录 |
| `bootstrap-relay.sh --archive` | 本地包安装成功，服务 active |
| 协议全链路 | 注册→票据→登记→心跳→设备池→建任务→邀请→同意→隧道双向字节→关单→面板/审计，全部通过 |
| TLS 安全 | 证书指纹固定生效；8443 伪造票据被立即拒绝 |

### 20.3 本次修复的部署脚本缺陷

| 编号 | 缺陷 | 影响 | 修复 |
| --- | --- | --- | --- |
| D-01 | `install-relay.sh` 先建组又用 `useradd --user-group` | Debian 报 `group astroman exists`，安装中断 | 改用 `--gid astroman` |
| D-02 | `relay-ctl.sh` 无条件 `sudo -u astroman`，且在调用目录执行 python | 无 sudo 的服务器自检/指纹失败；`No module named relay` | root 下优先 `runuser`、其次 `sudo`，并统一 `cd` 安装目录 |
| D-03 | 备份临时目录由 root 创建（0700） | `sqlite3 .backup` 以 astroman 身份无法写入 | 备份前 `chown astroman` 临时目录 |
| D-04 | `uninstall --purge` 先提示“数据目录保留”再删除 | 输出与实际行为矛盾，易误判 | 仅非 `--purge` 时提示保留 |

> 以上为当时的排查记录。现行安装脚本已不创建 `astroman` 系统用户，服务改以执行 `sudo` 的登录用户运行。

复测结论：修复后上述命令全部按预期执行；`bash -n` 与示例配置 JSON 校验通过。

### 20.4 上线前仍需补做

| 项 | 说明 |
| --- | --- |
| 云网络 | 容器内为回环，需在真实主机验证安全组/NAT 下 443、8443 出网与入站 |
| 桌面端 | 未做 GUI 点击级回归，按 §19 与联网指南走一遍 |
| Windows 施压机 | 未在 Windows 实机登记与同意 |
| 规模 | 未做 100 设备 / 160 隧道并发压测 |
| 会话级 E2E | 当前 relay 可见隧道字节，边界见操作手册 §11 |
