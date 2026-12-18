# AstroMan 通用压测包（astroman-agent）使用与部署说明

> 配套设计：[agent-universal-package-tech-plan.md](../design/agent-universal-package-tech-plan.md)
> 适用版本：v2.0.3+（主从协议 v4，主从必须同版本）

通用包是**不需要安装桌面客户端**的施压节点：下载解压后执行 `./start.sh`（Windows 为 `start.bat`）即可启动，复用主控同一套主从协议 v4、压测引擎、加密下发与报告口径。

---

## 0. 最简方式：一键脚本（推荐给终端用户）

把仓库里的两个一键脚本上传到服务器分发目录 `/app/astroman/`（和安装包放一起）：

- `deploy/agent/oneclick/start-agent.sh`：macOS / Linux 通用
- `deploy/agent/oneclick/start-agent.bat`：Windows

例如上传到服务器：

```bash
scp deploy/agent/oneclick/start-agent.sh deploy/agent/oneclick/start-agent.bat root@<服务器IP>:/app/astroman/
```

脚本顶部已经固定好平台包地址；**每次发版只需要改脚本里的地址一行**（如果使用固定最新别名 `astroman-agent-<平台>.*`，通常长期不用改）。脚本会自动下载、解压到 `~/astroman-agent`（Windows 为 `%USERPROFILE%\astroman-agent`）并启动节点。

> **默认退出即清理（Unix）/ 正常退出清理（Windows 一键脚本）**：macOS / Linux 一键脚本在节点退出（Ctrl+C、关闭终端窗口或任务结束）后自动清理本机节点目录与数据；Windows 一键脚本在节点正常退出后清理，包内 `start.bat` 直接运行时保留目录。Windows 旧版后台隐藏 PowerShell 监视器已移除，避免被 Defender 误报；窗口被关闭或进程被强制结束后的残留可用 `--exit` 清理。若需要保留 `agent.json`、`data/`、`agent.token` 供下次复用，请启动时加 `--keep-data`（Windows 设置环境变量 `ASTROMAN_AGENT_KEEP_DATA=1`）。
>
> **默认自动加入**：一键脚本与通用包默认自动接受主节点邀请；如需改回人工确认，启动时设置 `ASTROMAN_AGENT_MANUAL_ACCEPT=1`，或在 `agent.json` 中将 `policy.autoAccept` 设为 `false`。

### macOS / Linux

```bash
# 一条龙：下载一键脚本并执行（默认启动局域网在线池）
wget -qO start-agent.sh http://<服务器IP>:18765/api/version/download/start-agent.sh && bash start-agent.sh

# 或使用 curl（macOS 默认不带 wget）
curl -fsSL http://<服务器IP>:18765/api/version/download/start-agent.sh -o start-agent.sh && bash start-agent.sh

# 也可拆成两步手动执行
curl -fLO http://<服务器IP>:18765/api/version/download/start-agent.sh
bash start-agent.sh

# 一条龙并带参数（参数直接透传给 start.sh）
wget -qO start-agent.sh http://<服务器IP>:18765/api/version/download/start-agent.sh && bash start-agent.sh --name mac-01 --auto-accept
wget -qO start-agent.sh http://<服务器IP>:18765/api/version/download/start-agent.sh && bash start-agent.sh --master 192.168.1.10:17801 --code 123456
wget -qO start-agent.sh http://<服务器IP>:18765/api/version/download/start-agent.sh && bash start-agent.sh --relay 'astroman://relay?...'
```

> 不要使用 `wget -O- ... | bash`：脚本通过标准输入读取时可能影响后续节点的交互行为，建议先落盘再执行。

### Windows

```powershell
Invoke-WebRequest -Uri "http://<服务器IP>:18765/api/version/download/start-agent.bat" -OutFile "start-agent.bat"
.\start-agent.bat
```

也可以把 `start-agent.bat` 下载到桌面后直接双击运行，参数同样透传给 `start.bat`（如 `start-agent.bat --name win-01`）。Windows 脚本兼容本地文件路径或 `file://` 地址，便于内网离线测试：

```powershell
$env:ASTROMAN_AGENT_PACKAGE_URL = "D:\dist\astroman-agent-windows-x86_64.zip"
.\start-agent.bat --name win-01
```

环境变量：`ASTROMAN_AGENT_DIR` 可改安装目录；`ASTROMAN_AGENT_PACKAGE_URL` 可临时覆盖下载地址；`ASTROMAN_AGENT_KEEP_DATA=1` 等价于 `--keep-data`；`ASTROMAN_AGENT_MANUAL_ACCEPT=1` 关闭默认自动接受邀请；`ASTROMAN_NO_PAUSE=1` 可关闭 Windows 退出后的按键等待。

### 退出与清理

| 场景 | macOS / Linux | Windows |
| --- | --- | --- |
| 启动（Unix 退出默认清理） | `bash start-agent.sh --name mac-01` | `start-agent.bat --name win-01` |
| 退出后保留配置与数据 | `bash start-agent.sh --keep-data` | 先 `set ASTROMAN_AGENT_KEEP_DATA=1` 再运行 |
| 强制停止节点并清理残留 | `bash start-agent.sh --exit` | `start-agent.bat --exit` |
| 查看一键脚本帮助 | `bash start-agent.sh --help` | `start-agent.bat --help` |

- Unix 默认清理范围：默认目录（`~/astroman-agent`）整体删除；若通过 `ASTROMAN_AGENT_DIR` 自定义了目录，只删除脚本管理的文件（`data/`、`agent.json`、`agent.token`、二进制、`start.sh` 等），目录内其他文件不会被删除。Windows 一键脚本正常退出时按同样规则清理布局；包内 `start.bat` 直接运行不自动清理。
- 运行中按 `Ctrl+C`：Unix 会先终止节点进程并等待安全退出，再清理目录 / 数据并打印结果；Windows 建议正常停止节点后用 `start-agent.bat --exit` 清理。
- 终端异常关闭（如直接关窗口）：Unix 通过信号捕获自动清理；Windows 不再启动后台监视器，需要手动删除目录或用 `start-agent.bat --exit` 清理。
- macOS / Linux 启动初期会校验下载地址：若脚本顶部仍是示例占位符 `YOUR_SERVER_IP`，会直接提示修改而不是静默下载失败。

### Windows Defender 误报处理

旧版 Windows 包内 `start.bat` 使用后台隐藏 PowerShell 监视器，在节点退出后自动删除目录；其中的编码命令、隐藏进程与递归删除组合可能被 Defender 启发式判定为木马（本次截图中的 `HEUR:Trojan/Vei.la`）。新版已移除该监视器：`start.bat` 不再包含隐藏 PowerShell，一键脚本只保留安装器/清理用的普通命令。

如果仍被拦截，建议按以下顺序处理：

1. 先核对 Release 页面或分发目录 `manifest.json` 里的 sha256，确认文件来自可信发布包，不要直接关闭整机防护。
2. 在 Windows 安全中心“病毒和威胁防护 → 保护历史记录”里恢复被隔离的 `start.bat`；若确认是内部可信包，只为 `%USERPROFILE%\astroman-agent`（或自定义的 `ASTROMAN_AGENT_DIR`）添加排除项，不要排除整个 C 盘或整个下载目录。
3. 也可以绕过批处理，直接运行解压目录中的程序：

   ```powershell
   .\astroman-agent.exe up --auto-accept --name win-01
   ```

   需要手动预算时追加 `--budget-mode manual --budget-max 8000`。这种方式不会自动清理目录，退出后需要手动删除目录或用一键脚本的 `--exit` 清理。

4. 若企业 EDR 仍对未签名 `astroman-agent.exe` 报毒，需对节点程序做 Authenticode 代码签名并把样本提交为 Microsoft Defender 误报；批处理脚本本身无法做 Authenticode 签名，不能只靠改名解决。

---

## 0.1 直接下载压缩包并启动（一行命令）

不依赖一键脚本，也可以直接用一行命令下载、解压并启动。下面命令中的 `<服务器IP>` 换成你的真实服务器地址；端口为当前默认 `18765`，如果服务器改了端口或静态目录前缀，同步替换 URL 即可。

> 发布流水线会在推送 `v*` 标签时自动构建三个平台的「解压即启动」包并同步到服务器 `/app/astroman`；下载地址形如 `http://<服务器IP>:18765/api/version/download/<文件名>`。

### macOS（Apple Silicon / Intel 通用）

```bash
mkdir -p ~/astroman-agent && cd ~/astroman-agent && curl -fL "http://<服务器IP>:18765/api/version/download/astroman-agent-macos-universal.tar.gz" -o .agent-download.tar.gz && tar -xzf .agent-download.tar.gz && rm -f .agent-download.tar.gz && chmod +x start.sh astroman-agent && ./start.sh
```

带节点名 / 自动接受邀请：

```bash
mkdir -p ~/astroman-agent && cd ~/astroman-agent && curl -fL "http://<服务器IP>:18765/api/version/download/astroman-agent-macos-universal.tar.gz" -o .agent-download.tar.gz && tar -xzf .agent-download.tar.gz && rm -f .agent-download.tar.gz && chmod +x start.sh astroman-agent && ./start.sh --name mac-01 --auto-accept
```

> macOS 命令行下载默认不带隔离属性；如从浏览器下载后提示「无法验证开发者」，执行 `xattr -dr com.apple.quarantine ~/astroman-agent/astroman-agent` 或改用上面的命令行下载。

### Windows x86_64（PowerShell）

```powershell
$ProgressPreference='SilentlyContinue'; $d="$env:USERPROFILE\astroman-agent"; New-Item -ItemType Directory -Force $d | Out-Null; Invoke-WebRequest -Uri "http://<服务器IP>:18765/api/version/download/astroman-agent-windows-x86_64.zip" -OutFile "$d\.agent-download.zip"; Expand-Archive -Path "$d\.agent-download.zip" -DestinationPath $d -Force; Remove-Item "$d\.agent-download.zip" -Force; & "$d\start.bat"
```

带节点名 / 自动接受邀请：

```powershell
$ProgressPreference='SilentlyContinue'; $d="$env:USERPROFILE\astroman-agent"; New-Item -ItemType Directory -Force $d | Out-Null; Invoke-WebRequest -Uri "http://<服务器IP>:18765/api/version/download/astroman-agent-windows-x86_64.zip" -OutFile "$d\.agent-download.zip"; Expand-Archive -Path "$d\.agent-download.zip" -DestinationPath $d -Force; Remove-Item "$d\.agent-download.zip" -Force; & "$d\start.bat" --name win-01 --auto-accept
```

### Linux x86_64

```bash
mkdir -p ~/astroman-agent && cd ~/astroman-agent && curl -fL "http://<服务器IP>:18765/api/version/download/astroman-agent-linux-x86_64.tar.gz" -o .agent-download.tar.gz && tar -xzf .agent-download.tar.gz && rm -f .agent-download.tar.gz && chmod +x start.sh astroman-agent && ./start.sh
```

带节点名 / 自动接受邀请：把末尾 `./start.sh` 换成 `./start.sh --name linux-01 --auto-accept`（下同）。

> Unix 直接解压启动时，包内 `start.sh` 默认在节点退出后清理（关闭窗口、Ctrl+C 或正常退出时信号捕获会处理）；Windows 包内 `start.bat` 调整为退出后保留目录，不再启动隐藏 PowerShell 监视器，需要清理请用一键脚本 `start-agent.bat --exit` 或手动删除。两种平台都默认自动接受邀请；需要保留配置/令牌请设置 `ASTROMAN_AGENT_KEEP_DATA=1`，需要人工确认邀请请设置 `ASTROMAN_AGENT_MANUAL_ACCEPT=1`。关闭终端即停止前台进程，长期后台运行见第 3 节。

### 启动后会发生什么

1. 首次运行自动在包目录生成 / 读取 `agent.json`，数据放在包目录 `data/`；
2. 默认以**局域网在线池**模式运行，监听 UDP/TCP 17803 广播与接收邀请，终端显示节点设备号与节点名；
3. 主控（AstroMan 桌面端）进入「分布式压测 → 在线设备」，同网段会看到带 `AST-XXXXXX` 编号的节点；
4. 默认自动接受主节点邀请（自动加入）；如需人工确认，启动时设置 `ASTROMAN_AGENT_MANUAL_ACCEPT=1` 或把 `agent.json` 中 `policy.autoAccept` 设为 `false`，再用 `./astroman-agent invites` 查看、`./astroman-agent accept <邀请ID>` 接受；
5. 当前终端保持前台运行，按 `Ctrl+C` 停止；需要开机自启 / 后台服务时使用第 3 节的安装脚本。

### 如何确认节点已经启动

- **看终端**：局域网模式启动成功会打印 `局域网在线池已启动：端口 UDP/TCP 17803`、设备号、节点名、邀请策略，并提示等待主控「在线设备」发现并邀请；relay 模式会打印 relay 连接状态。
- **看状态命令**：另开一个终端进入节点目录执行 `./astroman-agent status`（Windows 为 `.\astroman-agent.exe status --config .\agent.json`），可看到节点名、设备号、运行状态、待处理邀请；`./astroman-agent invites` 查看待处理邀请。
- **终端交互命令**：局域网模式直接在当前终端输入 `status` / `accept <邀请ID>` / `reject <邀请ID>` / `pause` / `resume` / `quit`；输入 `quit` 或按 `Ctrl+C` 退出（一键脚本默认退出后清理目录，保留数据用 `--keep-data`）。
- **看进程与端口**：`ps -ef | grep astroman-agent`；Linux 可用 `ss -lunpt | grep 17803` 或 `lsof -i :17803`；Windows 可用 `tasklist | findstr astroman-agent`、`netstat -ano | findstr 17803`。

> 注意：服务器上只启动 `astroman-dist` 下载服务只是提供文件下载，不会把这台服务器变成施压节点；要让服务器参与压测，仍需在服务器上启动 `start-agent.sh` / `start-agent.bat` 或安装 `astroman-agent` 服务。识别下载服务用 `systemctl status astroman-dist` 与 `curl http://127.0.0.1:18765/healthz`。

### 主控会自动发现吗

- **同一局域网 / 同一广播域**：会。通用包默认以局域网在线池运行，每 3 秒向 UDP 17803 广播/多播 `239.255.77.89`，并监听 TCP 17803 接收主控邀请；主控端打开 AstroMan 桌面端「分布式压测 → 在线设备」即可看到节点（通常几秒内出现，显示 `AST-XXXXXX` 节点编号、主机名、IP、系统/架构、并发预算等）。
- **发现前提**：两端在同一内网且防火墙放行 UDP/TCP 17803；主控侧还需放行任务端口 17801–17860。Docker 运行 agent 做局域网发现需要 `--network host`。
- **不同网段 / 云服务器 / 跨公网**：不会自动发现（UDP 广播/多播无法跨公网或跨网段）。请用下面两种方式之一：
  1. 直连主控：主控创建任务生成配对码后，节点执行 `./start-agent.sh --master <主控可达IP:17801> --code <配对码>`（审批模式加 `--request`）；
  2. 公网 relay：主控生成加入串后执行 `./start-agent.sh --relay 'astroman://relay?...'`，连接成功后主控「公网设备池」可见，不依赖局域网广播。
- 主控邀请后：默认自动接受（自动加入），接受后节点会主动出站连接主控任务端口开始施压；如设置为人工确认，则在当前终端输入 `accept <邀请ID>`。

### 指定版本 / 校验完整性

文件名带版本号可固定版本，例如当前 `2.0.3`：

```bash
# Linux 示例，macOS 把平台换成 macos-universal，Windows 换成 windows-x86_64.zip
wget http://<服务器IP>:18765/api/version/download/astroman-agent-2.0.3-linux-x86_64.tar.gz
wget http://<服务器IP>:18765/api/version/download/astroman-agent-2.0.3-linux-x86_64.tar.gz.sha256
sha256sum -c astroman-agent-2.0.3-linux-x86_64.tar.gz.sha256
tar -xzf astroman-agent-2.0.3-linux-x86_64.tar.gz
./start.sh
```

固定文件名（`astroman-agent-linux-x86_64.tar.gz` 等）指向最新发布；`manifest.json` 里同时列出所有平台当前版本与 sha256。

---

## 1. 三种接入方式

| 方式 | 场景 | 是否需要 relay | 启动命令 |
| --- | --- | --- | --- |
| 局域网在线池（默认） | 同网段空闲设备，主控在线设备发现并邀请 | 否 | `./start.sh` |
| 局域网任务加入 | 临时加入某次任务的指定主节点 | 否 | `./start.sh --master 192.168.1.10:17801 --code 123456`（审批模式加 `--request`） |
| relay 公网 / 跨网段 | 主控与施压机互不可达 | 是 | `./start.sh --relay 'astroman://relay?...'` |

内网可路由的跨 VLAN 场景直接填写主控内网地址即可直连；只有双方确实无法互相访问时才需要部署 relay。

启动参数（Linux / macOS 用 `./start.sh ...`，Windows 用 `.\start.bat ...`，参数一致）：

| 参数 | 说明 |
| --- | --- |
| `--name NAME` | 节点展示名（默认主机名） |
| `--labels a,b` | 设备标签 |
| `--auto-accept` | 自动接受主控邀请（默认已开启，保留该参数用于兼容显式写法） |
| `--max-concurrency N` | 并发硬上限（0 = 本机预算） |
| `--budget-mode auto\|manual` | 本机并发预算模式；默认自动按 CPU / 内存 / 句柄估算 |
| `--budget-max N` | 手动预算并发（1..100000）；传入时如未指定模式自动切到 manual |
| `--trust owned\|borrowed` | 信任级别，默认 owned |
| `--master HOST:PORT --code CODE` | 加入指定主节点任务（一次性，`--request` 可走审批配对） |
| `--relay 'astroman://relay?...'` | 登记并进入 relay 模式（加入串由主控生成） |
| `--task CODE --relay-url HOST:PORT` | 一次性任务码认领（可加 `--tunnel-port` / `--fingerprint`） |
| `--config PATH` / `--data-dir PATH` | 覆盖配置 / 数据目录（默认包内 `agent.json` 与 `data/`） |
| `--help` | 打印完整帮助 |

无头节点没有设置页，可用 `--budget-mode manual --budget-max 8000` 手动放宽本机预算；也可以直接给进程设置环境变量 `ASTROMAN_STRESS_BUDGET_MODE` 与 `ASTROMAN_STRESS_MAX_CONCURRENT`。便携包 `start.sh` / `start.bat` 与 oneclick 脚本会原样透传这些参数与环境变量；服务安装脚本 `install.sh` / `install-mac.sh` 支持 `--budget-mode` / `--budget-max`，`install.ps1` 支持 `-BudgetMode` / `-BudgetMax`，会写入 systemd / launchd 服务环境（Windows 写入机器级环境变量，由计划任务继承）。参数不会写入 `settings.json`；自行编排非标准服务时仍需把参数或环境变量写入服务配置。`--max-concurrency` 是对外的节点并发硬上限，不会抬高本机预算。

---

## 2. 包内文件与配置

解压后的目录（所有平台内容一致）：

```text
astroman-agent / astroman-agent.exe   节点主程序（不依赖 Tauri / GTK / WebKit）
start.sh / start.bat                  一键启动脚本
README.txt                            离线说明
agent.json                            首次启动自动生成（0600），之后可自行修改
data/                                 首次启动自动创建的数据与状态目录
```

> 包内不预置 `agent.json`、不覆盖用户配置：升级时把新包的二进制 / 启动脚本覆盖到原目录即可，已有 `agent.json`、`data/`、`agent.token` 保持不变。

首次启动生成的 `agent.json` 默认内容：

```json
{
  "mode": "daemon",
  "transport": "lan",
  "relay": { "url": "", "tunnelPort": 8443, "fingerprint": "", "orgId": "", "tls": true },
  "device": { "name": "", "labels": [], "trustLevel": "owned", "maxConcurrency": 0 },
  "policy": { "autoAccept": true },
  "tokenFile": "",
  "dataDir": "data",
  "logLevel": "info"
}
```

- 启动脚本传入的 `--name` / `--labels` / `--auto-accept` 等参数会写回包内 `agent.json`，下次直接 `./start.sh` 沿用；
- 可执行文件同目录存在 `agent.json` 时，包内执行 `./astroman-agent status` 等管理命令会自动使用它，无需手写 `--config`；
- 令牌（relay 设备令牌）以 0600 保存在配置同目录 `agent.token`。

---

## 3. 长期后台运行（可选）

`./start.sh` 是前台运行，适合临时节点、容器或终端值守。需要开机自启时使用系统服务安装脚本（同样从分发站下载安装包并校验 sha256）：

### Linux + systemd

```bash
# 下载安装脚本（或使用仓库 deploy/agent/install.sh）
curl -fsSL http://<分发地址>/install.sh -o install.sh
sudo bash install.sh --lan --auto-accept --name web-01 \
  --mirror http://<分发地址>
```

- `--mirror` 指向静态分发目录（含 `manifest.json` 与包）；
- 离线安装：`sudo bash install.sh --offline ./astroman-agent-2.0.3-linux-x86_64.tar.gz --lan --auto-accept`；
- 一次性加入任务：`sudo bash install.sh --master 192.168.1.10:17801 --code 123456 --mirror ...`。
- 手动放宽本机预算：`sudo bash install.sh --lan --budget-mode manual --budget-max 8000 --mirror ...`（写入 systemd `Environment=`）。
- systemd 单元会写入 `LimitNOFILE=100000`，agent 启动时也会把 `RLIMIT_NOFILE` 软上限抬到硬上限（最多 100000），避免自动并发预算被服务默认的 1024 句柄压在 768 并发；macOS launchd 与 Docker 示例同样放宽了句柄上限。

### macOS + launchd

```bash
bash install-mac.sh --user --lan --auto-accept --name mac-01 --mirror http://<分发地址>
bash install-mac.sh --user --lan --budget-mode manual --budget-max 8000 --mirror http://<分发地址>
# 系统级服务：sudo bash install-mac.sh --lan --mirror ...
```

### Windows（管理员 PowerShell）

```powershell
.\install.ps1 -Lan -AutoAccept -Name win-01 -Mirror http://<分发地址>
.\install.ps1 -Lan -AutoAccept -Name win-01 -BudgetMode manual -BudgetMax 8000 -Mirror http://<分发地址>
.\install.ps1 -Master 192.168.1.10:17801 -Code 123456 -Mirror http://<分发地址>
```

### Docker

```bash
docker build -f deploy/agent/Dockerfile -t astroman-agent:latest .
docker run -d --name astroman-agent --restart unless-stopped --network host --stop-timeout 15 \
  -e ASTROMAN_LAN=1 -e ASTROMAN_AUTO_ACCEPT=1 -e ASTROMAN_NAME=web-01 \
  -v astroman-agent-data:/var/lib/astroman-agent \
  astroman-agent:latest

# 一次性任务码（跑完自动退出）
docker run --rm --stop-timeout 15 \
  -e ASTROMAN_TASK_CODE=ABCD2345 -e ASTROMAN_RELAY_URL=relay.example.com:18443 \
  astroman-agent:latest join
```

> `install.sh` / `install-mac.sh` / `install.ps1` 位于仓库 `deploy/agent/`，也会随 Release 与分发目录同步（即 `http://<分发地址>/install.sh`）；它们不依赖包内 `start.sh`，会自行初始化系统服务与配置。

---

## 4. 常用管理命令

在包目录内执行（`astroman-agent` 会自动发现同目录 `agent.json`）：

```text
./astroman-agent status [--json] [--quiet]     # 节点编号、设备号、IP、运行状态、待处理邀请
./astroman-agent invites                        # 查看待处理邀请
./astroman-agent accept <邀请ID>                # 人工确认接受（关闭自动接受后使用）
./astroman-agent reject <邀请ID>                # 拒绝邀请
./astroman-agent pause | resume                 # 暂停 / 恢复接受邀请
./astroman-agent start | stop | restart         # 启停系统服务（使用安装脚本注册后可用）
./astroman-agent logs                           # 查看最近日志（服务模式）
./astroman-agent uninstall [--purge]            # 卸载服务与二进制；--purge 清配置/令牌/数据
```

Windows 把 `./astroman-agent` 换成 `.\astroman-agent.exe`。前台运行模式下管理命令通过本机控制文件提交给当前进程（邀请回复、暂停等即时生效）。

---

## 5. 发布与分发服务器（自动打包 + 自动上传）

### 5.1 产物与命名

每次推送 `v*` 标签由 `.github/workflows/release.yml` 自动构建，每个平台产出**版本化包** + **最新固定别名** + `.sha256`：

| 平台 | 版本化文件 | 最新固定别名 |
| --- | --- | --- |
| Linux x86_64 | `astroman-agent-<version>-linux-x86_64.tar.gz` | `astroman-agent-linux-x86_64.tar.gz` |
| macOS universal（arm64 + x86_64） | `astroman-agent-<version>-macos-universal.tar.gz` | `astroman-agent-macos-universal.tar.gz` |
| Windows x86_64 | `astroman-agent-<version>-windows-x86_64.zip` | `astroman-agent-windows-x86_64.zip` |

另有汇总 `manifest.json`（`latest` / 各平台 `file`、`sha256`、固定别名、`start` 脚本名）。包内顶层即 `astroman-agent`、`start.sh`/`start.bat`、`README.txt`（不预置 `agent.json`，首次启动生成），解压后直接 `./start.sh`。

### 5.2 发布流水线

```text
push tag v2.0.3
  → preflight（版本号一致 + relay 测试）
  → create_release
  → agent_linux / agent_macos / agent_windows（编译、ad-hoc 签名、打包、自检 start.sh --help）
  → agent_manifest（汇总 sha256 生成 manifest.json）
  → agent_dist（下载并校验全部资产 → Actions artifact「agent-dist」→ 可选上传分发服务器）
```

- 构建通用包的 job **不再安装 WebKitGTK / GTK / 前端依赖**，只编译 Rust agent crate，验证不依赖桌面 GUI；
- macOS 在 `lipo` 合并 universal 后会重新 ad-hoc `codesign`，避免 Apple Silicon 因签名失效无法执行；
- 每个平台打包后会解压并运行 `start.sh --help` / `agent --help` 自检。

### 5.3 自动上传到你的服务器（一次性配置）

在 GitHub 仓库 `Settings → Secrets and variables → Actions` 配置：

| 类型 | 名称 | 示例 / 说明 |
| --- | --- | --- |
| Secret | `AGENT_DIST_SSH_HOST` | `root@<服务器IP>`（服务端需有 ssh、tar、mkdir） |
| Secret（可选） | `AGENT_DIST_PATH` | 默认 `/app/astroman`；只有服务器目录不是该路径时才需要覆盖 |
| Secret | `AGENT_DIST_SSH_KEY` | 可登录该主机的私钥（PEM，不含口令） |
| Secret（可选） | `AGENT_DIST_PORT` | SSH 端口，默认 22 |
| Variable（可选） | `AGENT_DIST_URL` | `http://<服务器IP>:18765/api/version/download`（仅用于流水线日志回显） |

配置后每次发版 `agent_dist` 会把整个 `agent-dist/`（包、固定别名、sha256、manifest、安装脚本）同步到服务器 `/app/astroman/`（可用 `AGENT_DIST_PATH` 覆盖），无需任何手工上传。该目录也是 relay 默认安装目录；agent 分发文件均以 `astroman-agent-*` / `manifest.json` / `install*` 命名，不会与 `relay/`、`data/`、`relay.json` 冲突。

#### 服务器没有 Nginx 时：用内置轻量下载服务（推荐）

不需要安装 Nginx / Apache / 任何第三方包，只用服务器上已有的 Python 3 标准库即可把 `/app/astroman` 暴露成下载目录，并保持地址为 `http://<服务器IP>:18765/api/version/download/<文件名>`。

1）把下载服务、安装脚本和通用包文件放到服务器 `/app/astroman/`（包已上传的话只需补前两个和两个一键脚本）：

```bash
scp deploy/agent/dist-server.py deploy/agent/install-dist-server.sh \
    deploy/agent/oneclick/start-agent.sh deploy/agent/oneclick/start-agent.bat \
    root@<服务器IP>:/app/astroman/
```

2）在服务器上安装并启动 systemd 服务（在 `/app/astroman` 内会同时把一键脚本整理到根目录）：

```bash
ssh root@<服务器IP>
bash /app/astroman/install-dist-server.sh --dir /app/astroman --port 18765
```

脚本会创建 `astroman-dist.service`（非 root 运行、只读文件系统加固、异常自动重启），并在启动前检查端口占用、启动后等待 `/healthz` 就绪；重复执行会平滑更新服务，支持 `sudo bash /app/astroman/install-dist-server.sh --uninstall` 卸载 systemd 服务（默认不删除分发目录文件）；需要连同本脚本安装的分发文件一起清理时执行 `sudo bash /app/astroman/install-dist-server.sh --uninstall --purge`（只删除 `dist-server.py`、`start-agent.*`、`astroman-agent-*` 等本脚本管理的文件，不会动 `relay/`、`data/`、`relay.json`、`relay.key`、`relay.crt`）。它只暴露白名单类型文件（安装包、`start-agent.sh/.bat`、`manifest.json`、`.sha256` 等），**不会暴露** `relay.json`、`relay.key`、`relay.crt`、`data/`、`relay/` 或目录列表。

3）放行 TCP 18765：脚本会自动尝试对本机已启用的 `ufw` / `firewalld` 执行放行；云服务器还需在控制台安全组入站规则放行 TCP 18765（未自动放行时可按下面命令手动执行）：

```bash
# ufw
sudo ufw allow 18765/tcp
# firewalld
sudo firewall-cmd --permanent --add-port=18765/tcp && sudo firewall-cmd --reload
```

4）验证并给终端用户一键启动命令：

```bash
curl -fsS http://<服务器IP>:18765/healthz

# macOS / Linux 用户（一条龙）
wget -qO start-agent.sh http://<服务器IP>:18765/api/version/download/start-agent.sh && bash start-agent.sh
# 或
curl -fsSL http://<服务器IP>:18765/api/version/download/start-agent.sh -o start-agent.sh && bash start-agent.sh

# Windows 用户（PowerShell，一条龙）
Invoke-WebRequest -Uri "http://<服务器IP>:18765/api/version/download/start-agent.bat" -OutFile "start-agent.bat"; .\start-agent.bat
```

日常运维：

```bash
systemctl status astroman-dist --no-pager
journalctl -u astroman-dist -f
systemctl restart astroman-dist
```

#### 卸载下载服务

按需选择只卸载服务，或连同本脚本安装的分发文件一起清理：

```bash
# 1）只停止并移除 systemd 服务，保留 /app/astroman 中的文件与 relay 数据
sudo bash /app/astroman/install-dist-server.sh --uninstall

# 2）卸载服务 + 清理本脚本安装的分发文件
sudo bash /app/astroman/install-dist-server.sh --uninstall --purge
```

- 卸载服务：停止并禁用 `astroman-dist`、删除 `/etc/systemd/system/astroman-dist.service` 并执行 `systemctl daemon-reload`。
- `--purge` 额外清理：`dist-server.py`、`install-dist-server.sh`、`start-agent.sh` / `start-agent.bat`、`install.sh` / `install-mac.sh` / `install.ps1`、`manifest.json`、`astroman-agent-*` 安装包与 `.sha256`。
- **不会删除**：`relay/`、`data/`、`relay.json`、`relay.key`、`relay.crt` 等 relay 服务与证书数据。
- `--purge` 必须与 `--uninstall` 一起使用；分发目录不是 `/app/astroman` 时追加 `--dir <目录>`。
- 如果使用了 `--purge` 删除 `install-dist-server.sh` / `dist-server.py`，之后重装需要先重新上传这两个文件，再执行：

```bash
sudo bash /app/astroman/install-dist-server.sh --dir /app/astroman
```

> 如果服务器没有 systemd，可前台/自行用 nohup 运行：
> `python3 /app/astroman/dist-server.py --dir /app/astroman --host 0.0.0.0 --port 18765`。
> 端口 18765 被占用时，把 `--port` 换成可用端口，同时同步修改两个一键脚本顶部的下载地址。

如果以后部署了 Nginx，也可以改用静态映射（功能等价）：

```nginx
location /api/version/download/ {
    alias /app/astroman/;
    autoindex off;
    add_header Cache-Control "no-cache";
}
```

未配置 `AGENT_DIST_SSH_HOST` 时自动上传步骤只打印 notice 并跳过，不影响 Release 产出；产物仍在 GitHub Release 与 Actions run 的 `agent-dist` artifact 中。

> 若你的分发站是自有上传 API（而不是静态目录），可在 `agent_dist` job 末尾按你的 API 追加一个 `curl` 上传步骤，或使用下面的内网发布脚本落到静态目录。

### 5.4 内网 / 手动发布

内网机器无法被 GitHub Runner 直连时：

1. 在 Actions 运行记录下载 `agent-dist` artifact（或从 GitHub Release 下载全部 `astroman-agent-*` 与 `manifest.json`）；
2. 在内网跳板机执行：

```bash
bash deploy/agent/publish-dist.sh ./agent-dist root@<服务器IP>:/app/astroman
# 或本机静态目录（默认 /app/astroman）
bash deploy/agent/publish-dist.sh ./agent-dist /app/astroman
```

脚本会先按所有 `.sha256` 校验安装包，再通过 SSH + tar（或本地复制）发布到目标目录；远端目录可直接由 Nginx / Apache 提供静态下载。也可以给自建 runner 配置同一组 `AGENT_DIST_*` Secrets，让 tag 发布时自动上传到内网。

---

## 6. 一次性任务码与 relay

主控在「公网设备池 → 当前公网任务」生成 8 位一次性任务码（默认 30 分钟有效、单次使用、可撤销），临时机器执行：

```bash
./start.sh --task ABCD2345 --relay-url relay.example.com:18443 --fingerprint <证书指纹>
```

流程：relay 原子消耗任务码 → 创建临时设备并签发设备令牌 → 通知主控授权该设备 → 签发隧道 → 临时节点加入任务；任务结束 / 过期 / 熔断 / 面板中止时 relay 自动清理临时设备。

relay 常驻节点首次用加入串启动，令牌会保存在包内 `agent.token`，后续直接 `./start.sh` 即按已保存的 relay 配置重连：

```bash
./start.sh --auto-accept --relay 'astroman://relay?url=relay.example.com%3A18443&org=...&ticket=...&fp=...'
```

---

## 7. 端口与网络要求

- 通用包下载服务（无 Nginx 方案）默认使用 **TCP 18765**（HTTP，`http://<服务器IP>:18765/api/version/download/...`），需放行防火墙 / 云安全组。

- 局域网直连：Agent 主动出站到主控 TCP 17801–17860；在线池使用 UDP/TCP 17803（广播发现 + 邀请监听）；主控侧需放行 17801 段与 17803。
- relay：Agent 只需出站访问 relay 控制面与隧道面端口（默认 443 / 8443，或自定义端口）。
- 安装脚本默认不修改防火墙；Linux `install.sh` 支持 `--open-firewall` 显式放行 17803。

---

## 8. 安全与信息展示

- 每个节点上报完整设备信息：节点编号 `AST-XXXXXX`（由硬件指纹稳定派生）、主机名、网卡 IP/MAC、网关、系统/内核/版本、CPU 型号与核数、内存、并发预算、运行形态（桌面端 / 通用包）、服务管理方式、容器信息、标签与信任级别。
- 主控在线列表、设备池、节点详情、历史、报告与导出统一展示节点编号与网卡信息，可复制。
- `trustLevel=borrowed` 的借用设备默认不允许接收敏感环境变量 / Cookie / 数据池，主控会以 `E_BORROWED_SENSITIVE` 拒绝，除非任务显式设置 `allowBorrowedSensitive=true`。
- 设备令牌 / 配置以 0600 保存（Windows 走受保护目录），日志不输出令牌或变量明文；relay 自签证书必须配置 SHA-256 指纹。
- 同机同时运行桌面端与通用包时按 `hardwareId` 识别重复实例，不会重复分配并发。

---

## 9. 平台支持与环境要求

| 平台 | 状态 | 说明 |
| --- | --- | --- |
| Linux x86_64 | 已发布 | glibc 2.35+（Ubuntu 22.04+ / Debian 12+ / 同类发行版）；需 `libssl3`、`ca-certificates` |
| macOS 11+（arm64 + x86_64） | 已发布 | universal 包；已做 ad-hoc 签名，命令行下载可直接运行 |
| Windows 10/11 x86_64 | 已发布 | 生成 windows-x86_64.zip；Windows ARM64 可通过 x64 模拟运行 |
| Linux arm64 / Windows arm64 | 未发布 | 需要时可在对应架构 runner/交叉编译环境中补构建矩阵 |
| Android / iOS 手机客户端 | 未包含 | 手机端需要独立原生工程与签名分发（路线图）；当前手机浏览器只能访问主控的 Web 功能，不能作为原生施压节点 |

Linux 构建机只需要 Rust 与 `pkg-config libssl-dev`，不安装 GTK / WebKit；CI 上执行 `ldd astroman-agent` 断言无图形库依赖。

---

## 10. 排障对照

| 现象 | 常见原因 | 处理 |
| --- | --- | --- |
| 下载 404 | 分发目录没有同步、路径不对，或文件名不在白名单类型 | 确认服务器 `/app/astroman`（或自定义 `AGENT_DIST_PATH`）下有 `manifest.json` 与固定别名包；无 Nginx 方案检查 `systemctl status astroman-dist`，并确认访问 `/api/version/download/<文件名>` |
| 下载连接超时 | 防火墙 / 云安全组未放行 | 放行 TCP 18765（`ufw allow 18765/tcp` 或 firewall-cmd），云服务器同时检查安全组入站规则 |
| 无 Nginx 下载服务启动失败 | 端口被占用或目录无权限 | `journalctl -u astroman-dist -n 50 --no-pager`；换 `--port` 或修正 `/app/astroman` 权限后 `systemctl restart astroman-dist` |
| 卸载后端口仍被占用 | 存在手动启动的 `dist-server.py` 或旧进程 | `ss -lntp | grep 18765` 找到 PID 后停止；或重新执行 `install-dist-server.sh --uninstall` 清理服务 |
| `./start.sh: Permission denied` | 解压工具丢了执行位 | `chmod +x start.sh astroman-agent` 后重试 |
| macOS 提示无法验证开发者 / 已损坏 | 从浏览器下载带了隔离属性 | `xattr -dr com.apple.quarantine ./astroman-agent`，或改用 curl 命令下载 |
| 局域网主控「在线设备」看不到节点 | 不同网段 / 未开设备发现 / UDP 17803 被防火墙拦 | 确认同网段并放行 UDP/TCP 17803；或改用 `./start.sh --master <IP:17801> --code <配对码>` |
| 节点在线但邀请后一直待确认 | 本机被设为人工确认（`ASTROMAN_AGENT_MANUAL_ACCEPT=1` 或 `policy.autoAccept=false`） | `./astroman-agent invites` 后 `./astroman-agent accept <ID>`；或去掉手动确认设置/将 `policy.autoAccept` 设为 `true` |
| `start.sh --master` 报错连接失败 | 主控地址/端口错误、主控未创建任务、防火墙 | 核对主控页面的 `IP:端口`；放行主控 17801 段 |
| relay 模式证书指纹错误 | 指纹与 relay 当前证书不一致 | 用 `relay-ctl info` 的指纹重新 `./start.sh --relay ...` |
| 任务码提示无效/过期/已使用 | 超过 30 分钟、已被使用、任务已关闭或已撤销 | 主控重新生成；检查白名单与任务状态 |
| `E_BORROWED_SENSITIVE` | 任务含敏感变量/Cookie/数据池且包含借用设备 | 换用 `trustLevel=owned` 设备，或任务显式设置 `allowBorrowedSensitive=true` |
| 节点失联/报告标注不完整 | 网络中断、进程被杀、主控断线超过宽限期 | 看 `./astroman-agent status`/日志；公网宽限期默认 15 秒可配置 0–120 秒；重试任务 |
| 主/从 CPU 很闲、QPS 上不去 | 总并发拆分后偏小、目标/网络先饱和，或从节点预算被文件句柄上限压住 | 集群节点详情看「预算并发 / 预算受限 / 文件句柄上限」；`./astroman-agent status` 看「本机预算」与受限项；按 `QPS ≈ 活跃并发 ÷ 平均 RT` 估算所需并发，再检查目标端 CPU、连接数与响应时间 |
| Linux 启动报缺共享库 | 精简系统缺 OpenSSL 运行库 | 安装 `libssl3 ca-certificates`（或使用 Docker 镜像）；通用包不依赖 GTK/WebKit |

---

## 11. 已知限制

- 局域网节点失联后不自动重分配并发；公网任务沿用现有宽限期重连与采样补发（默认 15 秒，可配 0–120 秒）。
- 手机客户端（Android / iOS 原生节点）未包含在本交付中；当前支持 Linux x86_64、macOS universal、Windows x86_64 三个平台。
- 自动上传分发服务器当前走 SSH + tar（需要远端有 ssh/tar），尚未内置 S3/OSS 等对象存储 SDK；可在 `agent_dist` job 追加对应 CLI，或把静态目录挂载后使用 `publish-dist.sh`。
