AstroMan v2.0.2（2026-12-16 再次重发）— 修复 Windows 启动脚本杀软误报，包含本轮压测利用率、协议偏好、自动饱和、集群并发与稳定性改进。

> 版本号仍为 v2.0.2。本次为同版本再次覆盖重发，会替换同版本安装包与通用包资产；应用内更新按版本号比较，不会提示同版本更新，请重新下载安装包覆盖安装。初版（2026-12-15）的完整说明见 [docs/release/release-v2.0.2.md](docs/release/release-v2.0.2.md)。

### Windows Defender 误报修复（本次重发）

- 移除 Windows 包内 `start.bat` 与 oneclick 脚本中的后台隐藏 PowerShell 监视器（编码命令 + 隐藏进程 + 递归删除），消除被 Windows Defender 启发式判定为 `HEUR:Trojan/Vei.la` 的主要触发点。
- Windows 直接运行包内 `start.bat` 现在退出后保留节点目录；oneclick 脚本仍在节点正常退出后清理，关闭窗口或强制结束后的残留用 `--exit` 清理。
- 如果企业 EDR 仍拦截，先核对 Release / `manifest.json` 的 sha256，再按 `docs/deployment/agent-deployment.md` 的「Windows Defender 误报处理」恢复或仅排除节点目录，也可以直接运行 `astroman-agent.exe up --auto-accept --name win-01` 绕过批处理。

### 下载
- macOS 10.15+（Apple Silicon / Intel 通用）：`AstroMan_*_universal.dmg` + 一键安装脚本 `install-macos.sh`
- Windows 10/11（x64）：`AstroMan_*_x64-setup.exe`（约 5MB，缺 WebView2 时联网补齐）；离线包 `AstroMan_*_x64-offline-setup.exe` / `_x86-offline-setup.exe`（约 211MB，内置 WebView2）
- Windows 10（32 位 x86）：`AstroMan_*_x86-setup.exe`；便携版：`AstroMan_*_x64-portable.zip` / `_x86-portable.zip`
- Linux relay 服务端（最小离线包）：`astroman-relay.tar.gz`（含 relay 代码、安装/卸载/运维脚本、systemd 单元与五篇文档；上传解压后执行 `sudo bash deploy/install.sh`；Ubuntu 22.04+ / CentOS Stream 9+ 开箱可用，CentOS 7 需 `PYTHON_BIN` 指向 3.9+ 且控制面端口 >1024）
- 通用压测包（无界面施压节点，独立于桌面端；随 tag 自动打包并同步分发目录 `/app/astroman`）：
  - Linux x86_64：`astroman-agent-linux-x86_64.tar.gz`（版本化 `astroman-agent-<版本>-linux-x86_64.tar.gz`）
  - macOS（Apple Silicon / Intel 通用）：`astroman-agent-macos-universal.tar.gz`（版本化 `astroman-agent-<版本>-macos-universal.tar.gz`）
  - Windows x86_64：`astroman-agent-windows-x86_64.zip`（版本化 `astroman-agent-<版本>-windows-x86_64.zip`）
  - 均带 `.sha256` 与汇总 `manifest.json`；解压后直接 `./start.sh`（Windows 为 `start.bat`），完整命令与服务器发布配置见 [docs/deployment/agent-deployment.md](docs/deployment/agent-deployment.md)。

### macOS 安装（推荐一键脚本）

```bash
curl -fLO https://github.com/Wayward-GOU/AstroMan/releases/download/v2.0.2/install-macos.sh
bash install-macos.sh v2.0.2
```

> macOS dmg 为通用包，Intel 与 Apple Silicon 均无需单独下载；未公证应用首次打开拦截属正常，按 `docs/getting-started/compatibility.md` 处理。

### Windows 安装
双击安装，可选语言与安装目录，当前用户安装无需管理员权限；标准包缺 WebView2 时自动联网补齐，离线包无需联网。

### 本次新增与改动（相对 2026-12-15 初版）

**压测引擎与单机施压利用率**
- 通用包 agent 启动时自动提升文件描述符软上限；systemd / launchd / Docker 示例设置 `LimitNOFILE=100000`，避免服务默认 1024 将自动并发预算压到 768。
- 无模板、无池绑定的请求在 prepare 阶段预构建静态请求，发送时复用；状态码计数改为原子槽位，URL 聚合使用 `Arc` 原子计数与线程内缓存，降低高 QPS 下的锁竞争和逐请求分配。
- 新增压测协议偏好 `auto` / `http1` / `http2`：`auto` 在 HTTPS 目标支持时按 ALPN 使用 HTTP/2，HTTP/2 语义下自动剔除 `Connection` / `Keep-Alive` / `Transfer-Encoding` 等连接级头；分布式随 Prepare 下发到每个节点。
- 阶梯压测新增单机「自动饱和」：按 2 倍递增生成阶段，连续两档 QPS 增幅不足 5% 或单档错误率超过 5% 时自动停止并在报告写明原因；分布式明确不接受自动饱和，按峰值固定并发运行。

**分布式压测**
- 配对阶段支持按「每节点并发」换算并调整总并发（主控参与 + 有效从节点），新增 `cluster_master_set_total` 命令与历史入库同步；配置下发后锁定，节点变化可重新应用。
- 池切片数据 v4 起按 256 KB 分块下发并强制会话密钥加密，单节点切片上限 16 MB；未启用池加密的旧从节点明确失败并提示升级；`done` 帧按预算裁剪，采样桶 / 接口数量设置上界。
- 从节点整机 CPU / 内存 / 网卡指标改为每 2 秒刷新并复用缓存，降低遥测开销；节点卡片、详情与报告继续按 2 秒刷新值展示。
- relay 邀请失败 / 任务关闭时清理加入授权并 detach 隧道；新增通用包预算参数 `--budget-mode` / `--budget-max` 与环境变量 `ASTROMAN_STRESS_BUDGET_MODE` / `ASTROMAN_STRESS_MAX_CONCURRENT`，Linux / macOS / Windows 安装脚本会把预算写入服务环境。

**通用包与稳定性**
- 通用包默认自动接受邀请，`--no-auto-accept` / `--manual-accept` 可切回人工确认；同步注册宿主 Tokio 运行时句柄并补充无运行时上下文时的任务派生兜底，修复同步命令 / 发现线程触发的闪退。
- oneclick 与包内启动脚本完善保留数据（`--keep-data`）、退出清理（`--exit`）、交互输入、帮助提示与 Windows / Linux 参数透传；预算参数会继续透传给 agent。
- 补齐通用包一键脚本、安装脚本、服务单元和发布分发文档；新增预算参数校验（非法模式、越界数值、`auto` 与 `--budget-max` 冲突均会拒绝）。

**航仔与文档**
- 航仔新增 `cluster_set_total` 工具；`plan_save` / `stress_start` 增加协议偏好与自动饱和参数校验（单机、至少 4 个递增阶段），工具描述、提示词、确认卡标签和 `tool_search` 关键词同步。
- 航仔工具数更新为 148（135 业务 + 12 工具箱 + `tool_search`），集群域 23 个；README、CHANGELOG、路线图、`docs/getting-started/quick-start.md`、`docs/guides/load-testing.md`、`docs/deployment/agent-deployment.md`、`docs/guides/ai-agent.md` 与相关 skill 已同步。

### 升级说明
- 桌面端：正常覆盖安装即可，数据、计划、报告与服务配置不受影响。
- 通用包：直接覆盖二进制 / 启动脚本或在新目录解压；已有 `agent.json`、`data/`、`agent.token` 保留。需要手动预算时在启动命令或服务环境中带上预算参数。
- 本版为同版本重发：请重新下载安装包覆盖安装；版本号不变，应用内更新不会提示。
- 分发站：沿用 `AGENT_DIST_SSH_HOST` / `AGENT_DIST_SSH_KEY`，默认发布到 `/app/astroman`；完整说明见 [docs/release/release-v2.0.2.md](docs/release/release-v2.0.2.md)。
