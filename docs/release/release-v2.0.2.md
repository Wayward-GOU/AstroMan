# AstroMan v2.0.2 发布说明

- 发布日期：2026-12-15
- 重发日期：2026-12-16（版本号仍为 v2.0.2，含 Windows Defender 误报修复）
- 主题：通用压测包（astroman-agent）独立拆分、下载即启动、发布即打包并自动分发到服务器 `/app/astroman`
- 配套文档：[通用压测包使用与部署](../deployment/agent-deployment.md)、[通用包技术方案](../design/agent-universal-package-tech-plan.md)

## 0. 重发说明（2026-12-16）

本次为同版本 v2.0.2 覆盖重发：初版的 crate 拆分、通用包与 Release 自动分发保持不变；重发包补充了单机施压利用率、协议偏好、自动饱和、集群并发与稳定性改动。因为版本号不变，应用内更新不会提示，请重新下载安装包覆盖安装。

### 0.1 压测引擎与单机施压利用率

- agent 启动时自动提升文件描述符软上限；systemd / launchd / Docker 示例设置 `LimitNOFILE=100000`，避免服务默认 1024 把自动并发预算压到 768。
- 无模板、无池绑定的请求预构建静态请求并在发送时复用；状态码计数改为原子槽位，URL 聚合使用 `Arc` 原子计数 + 线程内缓存，降低高 QPS 热路径的锁竞争与逐请求分配。
- 压测协议偏好支持 `auto` / `http1` / `http2`：`auto` 在 HTTPS 目标支持时按 ALPN 使用 HTTP/2，HTTP/2 语义下自动剔除 `Connection` / `Keep-Alive` / `Transfer-Encoding` 等连接级头；分布式随 Prepare 下发到每个节点。
- 阶梯模式新增单机「自动饱和」：按 2 倍递增生成阶段，连续两档 QPS 增幅不足 5% 或单档错误率超过 5% 自动停止并写入报告原因；分布式明确不接受自动饱和，按峰值固定并发运行。
- 压测前预检与节点预算展示补充 `limitedBy` / 预算受限来源；从节点整机指标改为每 2 秒刷新并复用缓存，降低遥测开销。

### 0.2 分布式与通用包

- 配对阶段支持按每节点并发换算总并发：当前参与节点（主控参与 + 有效从节点）数量参与换算，新增 `cluster_master_set_total` 命令并同步 `cluster_jobs.total_concurrent`；仅 `pairing` 阶段可调，配置下发后锁定。
- 池切片 v4 起按 256 KB 分块下发并强制加密，单节点切片上限 16 MB；未启用池加密的旧从节点明确失败并提示升级；`done` 帧按预算裁剪，采样桶 / 接口数量设上限。
- 通用包新增 `--budget-mode auto|manual` / `--budget-max N`，也可用 `ASTROMAN_STRESS_BUDGET_MODE` / `ASTROMAN_STRESS_MAX_CONCURRENT`；便携包、oneclick 与安装脚本透传或写入服务环境（systemd / launchd / Windows 机器环境）。
- 通用包默认自动接受邀请，`--no-auto-accept` / `--manual-accept` 可改回人工确认；注册宿主 Tokio 运行时句柄并补充无运行时上下文的任务派生兜底，修复同步命令 / 发现线程引发的闪退。
- relay 邀请失败 / 任务关闭时清理加入授权并 detach 隧道；oneclick / 包内启动脚本完善 `--keep-data`、`--exit`、交互输入与帮助提示。

### 0.3 航仔、文档与验证

- 航仔新增 `cluster_set_total` 工具；`plan_save` / `stress_start` 增加 `protocol` 与 `autoSaturation` 校验（单机、至少 4 个递增阶段）；工具描述、提示词、确认卡标签与 `tool_search` 关键词同步。
- 航仔工具数更新为 148（135 业务 + 12 工具箱 + `tool_search`），集群域 23 个；README、CHANGELOG、路线图、`docs/getting-started/quick-start.md`、`docs/guides/load-testing.md`、`docs/deployment/agent-deployment.md`、`docs/guides/ai-agent.md` 与相关 skill 同步。
- 重发验证：前端 `vue-tsc` 与 vitest 486 项通过；Rust `cargo check` 通过，引擎 / 集群 / agent 测试分别为 38 / 115 / 6 通过；重发前在本地运行安装脚本语法与参数校验。

### 0.4 再次重发补丁：Windows Defender 误报修复

- 移除 Windows 包内 `start.bat` 与 oneclick 脚本中的后台隐藏 PowerShell 监视器（`-EncodedCommand` + `WindowStyle Hidden` + 递归 `Remove-Item`），避免被 Windows Defender 启发式判定为 `HEUR:Trojan/Vei.la`。
- 直接运行包内 `start.bat` 退出后保留节点目录；oneclick 脚本仍在节点正常退出后清理，异常关闭后的残留用 `--exit` 清理；同步更新包内 README、`docs/deployment/agent-deployment.md` 与 `docs/getting-started/faq.md` 的误报处理说明。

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
  - 必填：`AGENT_DIST_SSH_HOST`（如 `root@<服务器IP>`）、`AGENT_DIST_SSH_KEY`；
  - 可选：`AGENT_DIST_PATH`（默认 `/app/astroman`）、`AGENT_DIST_PORT`（默认 22）；仓库 Variable `AGENT_DIST_URL` 用于日志回显；
  - 未配置时仅跳过服务器上传，不影响 GitHub Release 与 artifact 产出。
- 新增 `deploy/agent/publish-dist.sh`：支持内网 / 手动发布到本地静态目录或 SSH 目标（默认 `/app/astroman`），发布前按 `.sha256` 校验完整性。

## 4. 修复与工程门禁

- 修复版本同步遗漏：`sync-version.mjs` 现在同步并校验全部 workspace crate 的版本，避免下次发版出现包名与二进制版本不一致。
- 修复 macOS universal `lipo` 合并后签名失效的隐患：合并后重新 ad-hoc 签名并校验。
- 修复 CI 脚本语法检查只检查首个文件的问题，改为逐个检查；新增启动模板解压 + `--help` 冒烟检查。
- 修正包内 README 运行库说明（Linux 要求 `libssl3`、`ca-certificates`，与构建产物一致）、安装/发布脚本帮助输出截断、`install.ps1` 的 Windows ARM64 提示。
- 重写通用包操作手册 `docs/deployment/agent-deployment.md`，按 Linux / macOS / Windows 直接给出可复制的下载启动命令、服务器发布配置、Nginx 示例、平台支持矩阵与排障表；同步更新技术方案、README 与路线图。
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
