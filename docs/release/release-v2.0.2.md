# AstroMan v2.0.2 发布说明

- 发布日期：2026-12-15
- 主题：通用压测包（astroman-agent）独立拆分、下载即启动、发布即打包并自动分发到服务器 `/app/astroman`
- 配套文档：[通用压测包使用与部署](../agent-deployment.md)、[通用包技术方案](../agent-universal-package-tech-plan.md)

## 1. 通用压测包与核心 crate 拆分

- 新增 Cargo workspace，核心能力拆为四个独立 crate，均不依赖 Tauri / WebView：
  - `astroman-proto`：共享模型、集群协议、EnvBundle、目标/身份算法、SQLite 结构、密钥与日志脱敏、池与工具函数；
  - `astroman-engine`：压测引擎、预检、池运行期、HTTP 客户端构建、并发预算与任务注册表；
  - `astroman-cluster`：主从客户端/服务端、在线发现与邀请、relay 控制面与 agent 传输、报告合并与审计；
  - `astroman-agent`：通用包入口与 CLI、轻量无头状态、局域网与 relay 编排。
- 新增 `EngineHost` / `ClusterState` / `ClusterApp` 解耦接口；桌面端通过 `TauriHost` 与 `pub use` 兼容层保持原有模块路径与行为不变。
- 通用包二进制彻底脱离桌面共享库：Linux 构建只需 Rust + `pkg-config` + `libssl-dev`，不再安装前端依赖与 GTK / WebKit；CI 执行 `ldd astroman-agent` 断言不链接 `libgtk` / `libwebkit` / `libjavascriptcore`，并检查依赖树不含 `tauri`。

## 2. 下载即启动：通用包使用体验

- 新增 `astroman-agent up` 一键启动子命令；包内提供 `start.sh`（Linux / macOS）、`start.bat`（Windows）与 `README.txt`。
- 首次运行自动生成 `agent.json` 与 `data/`（0600 配置），包内不预置配置；升级覆盖二进制 / 启动脚本不会覆盖已有配置、设备令牌与数据。
- 可执行文件同目录存在 `agent.json` 时管理命令自动发现，无需手写 `--config`。
- 支持三种接入方式，启动参数统一：
  - 局域网在线池常驻：`./start.sh`（默认人工确认；`--auto-accept` 自动接受）；
  - 局域网任务加入：`./start.sh --master <IP:端口> --code <配对码>`（审批模式 `--request`）；
  - relay 公网 / 跨网段：`./start.sh --relay 'astroman://relay?...'`；
  - 一次性任务码：`./start.sh --task <任务码> --relay-url <host:port>`。
- 配置中的 `logLevel` 生效（`RUST_LOG` 优先，其次配置文件，默认 `warn`）。
- 支持通过 `./astroman-agent status` / `invites` / `accept` / `reject` / `pause` / `resume` 管理当前节点。

## 3. Release 自动打包与分发

- 推送 `v*` tag 后自动执行：
  - `agent_linux`：`astroman-agent-<version>-linux-x86_64.tar.gz` + 固定最新名 `astroman-agent-linux-x86_64.tar.gz` + `.sha256`；
  - `agent_macos`：同时构建 x86_64 与 arm64 并用 `lipo` 合成 universal，`lipo` 后重新 ad-hoc `codesign` 并校验：`astroman-agent-<version>-macos-universal.tar.gz` + 固定最新名 + `.sha256`；
  - `agent_windows`：`astroman-agent-<version>-windows-x86_64.zip` + 固定最新名 `astroman-agent-windows-x86_64.zip` + `.sha256`；
  - `agent_manifest`：生成 `manifest.json`（`latest`、各平台 `file / sha256 / fixedFile / fixedSha256 / start / supported`），上传安装脚本到 Release；
  - `agent_dist`：下载并逐个校验所有包与固定别名 sha256，上传 Actions artifact `agent-dist`；配置服务器 Secrets 后自动同步到服务器统一分发目录 `/app/astroman`。
- 每个平台在打包后会解压并执行 `start.sh --help` / `agent --help` 自检，避免发出缺失启动脚本的包。
- 自动上传服务器配置（GitHub Actions Secrets）：
  - 必填：`AGENT_DIST_SSH_HOST`（如 `root@47.109.109.11`）、`AGENT_DIST_SSH_KEY`；
  - 可选：`AGENT_DIST_PATH`（默认 `/app/astroman`）、`AGENT_DIST_PORT`（默认 22）；仓库 Variable `AGENT_DIST_URL` 用于日志回显；
  - 未配置时仅跳过服务器上传，不影响 GitHub Release 与 artifact 产出。
- 新增 `deploy/agent/publish-dist.sh`：支持内网 / 手动发布到本地静态目录或 SSH 目标（默认 `/app/astroman`），发布前按 `.sha256` 校验完整性。

## 4. 修复与工程门禁

- 修复版本同步遗漏：`sync-version.mjs` 现在同步并校验全部 workspace crate 的版本，避免下次发版出现包名与二进制版本不一致。
- 修复 macOS universal `lipo` 合并后签名失效的隐患：合并后重新 ad-hoc 签名并校验。
- 修复 CI 脚本语法检查只检查首个文件的问题，改为逐个检查；新增启动模板解压 + `--help` 冒烟检查。
- 修正包内 README 运行库说明（Linux 要求 `libssl3`、`ca-certificates`，与构建产物一致）、安装/发布脚本帮助输出截断、`install.ps1` 的 Windows ARM64 提示。
- 重写通用包操作手册 `docs/agent-deployment.md`，按 Linux / macOS / Windows 直接给出可复制的下载启动命令、服务器发布配置、Nginx 示例、平台支持矩阵与排障表；同步更新技术方案、README 与路线图。
- `.gitignore` 修正 `docs/release/` 被 `release/` 规则误忽略的问题，发布说明文档重新纳入版本控制。

## 5. 兼容性与验证

- 桌面端行为保持不变；主从协议 v3、数据库版本 v27 不变；通用包与桌面端可共用同一套集群协议与报告口径。
- 验证基线：
  - `cargo test --workspace --lib`：桌面端 370 + 验收 1、agent 5、cluster 104、engine 34、proto 76，全部通过；
  - `cargo clippy --workspace --lib --all-targets -- -D warnings`、`cargo fmt --all --check`：通过；
  - `node scripts/sync-version.mjs`：7 个版本文件一致；
  - 本地模拟打包 tar.gz 解压后 `./start.sh --help`、无配置直接 `./start.sh --name ...` 启动并自动生成 `agent.json`、`status` 识别配置：通过；
  - macOS ad-hoc 重新签名与 `codesign --verify --strict`：通过；
  - `ci.yml` / `release.yml` YAML 解析与内嵌 Node 脚本 `node --check`：通过。
- 平台矩阵：已发布 Linux x86_64（glibc 2.35+，需 `libssl3`）、macOS 11+ universal、Windows 10/11 x86_64；Linux arm64 / Windows arm64 与 Android / iOS 原生节点暂未包含，需要时再补构建矩阵或原生工程。

## 6. 升级说明

- 桌面端：正常覆盖安装即可，数据与服务配置不受影响。
- 通用包：直接在新目录解压或覆盖旧包的二进制 / `start.sh`；`agent.json`、`data/`、`agent.token` 不会被覆盖。
- 分发站：升级后首次发版需在仓库配置 `AGENT_DIST_SSH_HOST` / `AGENT_DIST_SSH_KEY`，默认同步到 `/app/astroman`；已有 relay 部署可继续使用同目录，agent 文件以 `astroman-agent-*`、`manifest.json`、`install*` 命名，不冲突。
