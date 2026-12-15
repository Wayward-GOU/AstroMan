AstroMan v2.0.2 — 通用压测包（astroman-agent）独立拆分、下载即启动、发布自动打包分发。

### 下载
- macOS 10.15+（Apple Silicon / Intel 通用）：`AstroMan_*_universal.dmg` + 一键安装脚本 `install-macos.sh`
- Windows 10/11（x64）：`AstroMan_*_x64-setup.exe`（约 5MB，缺 WebView2 时联网补齐）；离线包 `AstroMan_*_x64-offline-setup.exe` / `_x86-offline-setup.exe`（约 211MB，内置 WebView2）
- Windows 10（32 位 x86）：`AstroMan_*_x86-setup.exe`；便携版：`AstroMan_*_x64-portable.zip` / `_x86-portable.zip`
- Linux relay 服务端（最小离线包）：`astroman-relay.tar.gz`（含 relay 代码、安装/卸载/运维脚本、systemd 单元与五篇文档；上传解压后执行 `sudo bash deploy/install.sh`；Ubuntu 22.04+ / CentOS Stream 9+ 开箱可用，CentOS 7 需 `PYTHON_BIN` 指向 3.9+ 且控制面端口 >1024）
- 通用压测包（无界面施压节点，独立于桌面端；随 tag 自动打包并同步分发目录 `/app/astroman`）：
  - Linux x86_64：`astroman-agent-linux-x86_64.tar.gz`（版本化 `astroman-agent-<版本>-linux-x86_64.tar.gz`）
  - macOS（Apple Silicon / Intel 通用）：`astroman-agent-macos-universal.tar.gz`（版本化 `astroman-agent-<版本>-macos-universal.tar.gz`）
  - Windows x86_64：`astroman-agent-windows-x86_64.zip`（版本化 `astroman-agent-<版本>-windows-x86_64.zip`）
  - 均带 `.sha256` 与汇总 `manifest.json`；解压后直接 `./start.sh`（Windows 为 `start.bat`），完整命令与服务器发布配置见 [docs/agent-deployment.md](docs/agent-deployment.md)。

### macOS 安装（推荐一键脚本）

```bash
curl -fLO https://github.com/Wayward-GOU/AstroMan/releases/download/v2.0.2/install-macos.sh
bash install-macos.sh v2.0.2
```

> macOS dmg 为通用包，Intel 与 Apple Silicon 均无需单独下载；未公证应用首次打开拦截属正常，按 `docs/compatibility.md` 处理。

### Windows 安装
双击安装，可选语言与安装目录，当前用户安装无需管理员权限；标准包缺 WebView2 时自动联网补齐，离线包无需联网。

### 本次更新（v2.0.2）

**核心 crate 拆分与无 GUI 依赖**
- 新增 Cargo workspace：`astroman-proto`（模型/协议/DB/密钥）、`astroman-engine`（压测引擎/预算/任务注册表）、`astroman-cluster`（集群/relay/发现/合并）、`astroman-agent`（通用包 CLI 与无头状态），均不依赖 Tauri。
- 新增 `EngineHost` / `ClusterState` / `ClusterApp` 解耦接口；桌面端通过 `TauriHost` 与兼容导出保持原行为不变。
- Linux 构建通用包不再安装或链接 GTK / WebKit，只需 Rust + `pkg-config` + `libssl-dev`；CI 用 `ldd` 断言无图形库依赖。

**通用包「下载即启动」**
- 新增 `astroman-agent up` 一键启动；包内提供 `start.sh` / `start.bat` / `README.txt`；首次运行自动生成 `agent.json` 与 `data/`，升级覆盖二进制不冲掉已有配置、设备令牌与数据。
- 支持局域网在线池（默认）、`--master ... --code ...` / `--request` 任务加入、`--relay 'astroman://relay?...'`、`--task ... --relay-url ...` 一次性任务码。
- 管理命令自动发现同目录 `agent.json`；配置 `logLevel` 生效（`RUST_LOG` 优先）。

**发布流与分发服务器**
- tag 发布自动构建 Linux x86_64 / macOS universal / Windows x86_64 三端解压即启动包（版本化 + 固定最新别名 + `.sha256` + `manifest.json`），打包后解压自检 `start.sh --help`。
- macOS universal 在 `lipo` 后重新 ad-hoc `codesign` 并校验，避免 Apple Silicon 签名失效无法运行。
- `agent_manifest` 校验固定别名齐全并上传安装脚本；新增 `agent_dist` job 校验全部 sha256、上传 `agent-dist` artifact，并在配置 `AGENT_DIST_SSH_HOST` / `AGENT_DIST_SSH_KEY` 后自动同步到服务器统一目录 `/app/astroman`（`AGENT_DIST_PATH` 可覆盖）。
- 新增 `deploy/agent/publish-dist.sh` 支持内网 / 手动发布（默认目标 `/app/astroman`）。

**修复与文档**
- `sync-version.mjs` 同步全部 workspace crate 版本，防止发版版本漂移；CI 修复脚本语法检查并新增启动模板冒烟。
- 修正包内 README 运行库说明、安装/发布脚本帮助与 Windows ARM64 提示；`.gitignore` 修正 `docs/release/` 被误忽略。
- 重写 `docs/agent-deployment.md` 操作手册（各终端一条命令、服务器发布配置、Nginx 示例、平台矩阵、排障），同步更新 README、技术方案与路线图。

**升级说明**
- 桌面端正常覆盖安装，数据与服务配置不受影响。
- 通用包直接覆盖二进制 / 启动脚本即可，已有 `agent.json`、`data/`、`agent.token` 保留；完整说明见 [v2.0.2 发布说明](docs/release/release-v2.0.2.md)。
