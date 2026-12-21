# AstroMan

<p align="center">
  <img src="docs/assets/social-preview.png" alt="AstroMan — Sail across the API universe" width="1020" />
</p>


<p align="center">
  <strong>Sail across the API universe · 航行于 API 星际</strong>
</p>

<p align="center">
  <img alt="Tauri" src="https://img.shields.io/badge/Tauri-2.x-24C8DB?style=flat-square" />
  <img alt="Rust" src="https://img.shields.io/badge/Rust-stable-B7410E?style=flat-square" />
  <img alt="Vue" src="https://img.shields.io/badge/Vue-3.5-42B883?style=flat-square" />
  <img alt="SQLite" src="https://img.shields.io/badge/SQLite-bundled-003B57?style=flat-square" />
  <img alt="License" src="https://img.shields.io/badge/license-MIT-22C55E?style=flat-square" />
  <img alt="Platform" src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS-4B5563?style=flat-square" />
  <img alt="version" src="https://img.shields.io/badge/version-2.0.4-3B7DDD?style=flat-square" />
</p>

AstroMan 是一款**本地优先**的 HTTP API 研发工作台：接口调试、环境与变量、脚本签名、批量回归、自动化测试、性能压测（单机 / 局域网分布式 / 公网 relay）、抓包分析、参数池、记事本与待办、离线工具箱与 AI Agent「航仔」融进同一个桌面应用。无需注册、无需后端服务，项目、历史、报告、待办与密钥全部保存在本机。

以「星际宇航」为产品意象：每条请求是一次发射，每个服务是一颗星球，压测流量是推进器，而你是驾驶 AstroMan 的宇航员。

> 原项目名 **FbinHttp**，自 1.0.7 起更名为 **AstroMan**；内置 AI 助手「小HI」同步更名为「航仔」。旧数据首次启动自动迁移。

**快速导航**：[下载安装](#下载安装) · [核心能力](#核心能力) · [能力对标](#能力对标) · [典型工作流](#典型工作流) · [文档](#文档) · [路线图](#路线图)

## 产品定位

市面上的工具各占一段：Postman 强在调试与协作，JMeter 强在压测，在线工具箱强在零散小工具——但三者互不相通，一个日常联调往往要在三个窗口间来回倒。AstroMan 补的就是这个交集。

### 能力对标

> 表格只写**已实现**的能力，未实现的方向统一标「规划中」，与 [路线图](docs/guides/roadmap.md) 保持一致。

| 能力维度 | Postman | Apifox | JMeter | Charles | **AstroMan** |
| --- | --- | --- | --- | --- | --- |
| 单接口调试 | 强 | 强 | 弱 | — | 强 |
| 抓包 / 流量录制 | 中（内置代理） | 中（导入 HAR / cURL，需外部抓包） | 强（录制脚本） | 强（HTTP / HTTPS 代理） | 强（本机 MITM，断点改包 / Map Local / 弱网） |
| HTTPS 解密 / 证书 | 中（需手动信任证书） | 弱（依赖外部工具） | 中（需手动导入证书） | 强（需安装并信任根证书） | 强（一键安装根证书、接管系统代理） |
| 手机抓包 | 中（手动代理 + 证书） | 弱（依赖外部工具） | 中（手动代理 + 证书） | 强（手动代理 + 证书） | 强（同 Wi-Fi 代理，证书可导出安装） |
| 流量归档 / 重发 | 弱（无原生 HAR / ZIP 导出） | 中（HAR 导入后可调试） | 弱（需另存或转换） | 强（HAR / 会话导出、改参重发） | 强（HAR / ZIP、域名分组导出、改参重发） |
| 环境 / 变量管理 | 强 | 强 | 弱 | 弱（无环境体系） | 强 |
| 脚本扩展与签名 | 强（JS 沙箱） | 中 | 中（需 Java / Groovy） | 中（Rewrite / 断点 / 脚本） | 强（JS 沙箱 + `cipher` / `rsa` 内置加解密） |
| 用例集合 / 断言 | 强 | 强 | 中（断言强、组织弱） | — | 强 |
| 批量回归 / 数据驱动 | 强（Runner） | 强（自动化测试） | 中 | — | 强（集合 Runner + 自动化套件 + CSV / JSON 驱动） |
| 链路 / 流程编排 | 中（`setNextRequest`） | 中 | 中（控制器组合） | — | 弱（仅集合顺序批量，Flow 规划中） |
| 性能压测 | 弱（付费、云端配额） | 弱（轻量） | 强（专业） | 弱（仅重放，非压测） | 强（单机轻量：固定 / 阶梯并发、RPS 限速、SLA 判定） |
| 压测报告 | 弱 | 弱 | 中（需插件） | — | 强（JSON / HTML / 经典 HTML / Excel，支持报告横向对比、按接口汇总与按接口 QPS 曲线） |
| 定时拨测 / 巡检 | 中（Monitor，付费云端） | 中（定时任务） | 无（需外挂 Jenkins） | — | 无（规划中） |
| 离线工具箱 | 无 | 无 | 无 | — | 强（9 分类 98 个工具，纯本地计算） |
| AI 辅助 | 中（付费，云端） | 中（以问答为主） | 无 | — | 强（自带 Key，148 个工具可直接操作软件） |
| 文档 / 团队协作 | 强 | 强（一体化） | 无 | — | 弱（仅 OpenAPI 导出，无多人协作） |
| 导入兼容 | — | 支持 Postman 迁移 | — | HAR / 会话文件 | cURL / Postman / Apifox / HAR / Bruno / OpenAPI 3.0 / Swagger 2.0 |
| 数据存放 | 云端为主 | 云端为主 | 本地 | 本地 | 本地 SQLite，无账号、无遥测 |
| 部署形态 | 桌面 + SaaS | 桌面 + SaaS | 桌面 / CLI | 桌面（Windows / macOS / Linux） | 桌面（Windows / macOS） |
| 资源占用 | 高（Electron） | 高（Electron） | 偏高（JVM） | 中（Java） | 低（Tauri，标准安装包约 5MB） |
| 中文体验 | 一般 | 强 | 一般 | 一般 | 强（原生中文，含国内模型预设） |
| 开源 | 否（闭源） | 否（闭源） | 是（Apache-2.0） | 否（闭源，付费） | 是 |

> Charles 是专业抓包工具，非抓包维度仅作参考；标「—」表示该维度不适用。

**怎么读这张表：**

- **领先**：抓包归档与重发（HTTPS 解密、域名分组、HAR / ZIP、改参重发、断点改包 / Map Local / 弱网模拟；较 Charles 多 ZIP 归档，且调试 / 回归 / 压测在同一应用内）、离线工具箱、可实操的 AI Agent、本地数据、体积与资源占用、压测报告的展示与导出。
- **持平**：单接口调试、环境变量、脚本、断言、批量回归——日常主力场景不输 Postman。
- **待补齐**：链路编排 Flow、定时巡检、团队协作；抓包进阶能力（WebSocket 抓包 / HTTP3）尚未提供，分布式压测已支持局域网自动发现 / 审批配对 / 能力分配 / 池切片，以及经自建 relay 的跨网段公网中转与断线重连，计划级编排、任务级多 relay 冗余仍在路线图中。团队协作与云端 Mock 类场景，当前不适合选它。

### 差异化定位

- **一个应用覆盖五件事**：接口调试、批量回归、性能压测、抓包分析、离线工具，不必在 Postman + JMeter + Charles + 在线工具箱之间来回切换，也不会因为工具站要联网而卡在内网。
- **本地优先，没有账号体系**：项目、历史、报告、模型 Key 全部落在本机 SQLite。内网、隔离网、客户现场可直接用，不用申请席位，也不用担心数据被同步到别人的服务器。
- **AI 真的能干活**：航仔不止聊天，能建项目、改接口、发请求、写脚本、跑批量、发起压测，写操作一律先给计划再执行；模型用你自己的 Key，可接 DeepSeek / Kimi / 智谱 / 通义千问 / Ollama。
- **不做 JMeter 的界面复刻**：不堆线程组、配置元件这些工程化概念，保持 Postman 式低门槛交互，压测结果直接产出可交付的报告（HTML / Excel / 横向对比）。
- **兼容现有生态**：cURL 一键导入，Postman 集合、Apifox 导出、OpenAPI 3.0 / Swagger 2.0 都能进来，项目也可导出为 JSON 归档，迁移成本低。

### 能力边界

- 压测以**单机轻量引擎**为主，可选主从分布式节点与公网 relay；适合容量摸底与发版前验证，不追求 JMeter 级别的协议覆盖与集群编排。
- 当前**纯本地**：无团队协作、无云端 Mock、无定时巡检（均在路线图中）。
- 接口调试覆盖 HTTP / HTTPS、SSE 与 WebSocket；抓包与压测仍以 HTTP / HTTPS 为主，gRPC 尚未支持。
- 抓包是**本机 MITM 代理**：不做 VPN / TUN 全局劫持，证书固定（pinning）与 HTTP/3（QUIC）流量无法解密；部分 App（如微信）可能绕过 Wi-Fi 代理或不信任用户证书。

### 什么时候选它

| 你的场景 | 更合适的选择 |
| --- | --- |
| 团队协作、云端文档、Mock Server、多人共享工作区 | Apifox / Postman |
| 大规模分布式编排、gRPC / MQTT 压测、依赖 JMeter 插件生态 | JMeter |
| 内网或隔离网、数据不能出本机、想在一个应用里完成调试 + 回归 + 压测 + 零散小工具 | **AstroMan** |
| 想用自然语言让 AI 代劳建接口、跑回归、发压测 | **AstroMan** |
| 只偶尔转个 JSON、算个哈希 | 在线工具箱够用；需要离线或天天用再看 AstroMan |

### 目标用户

| 用户角色                | 核心诉求                                                       |
| ----------------------- | -------------------------------------------------------------- |
| 后端开发工程师          | 日常构造请求、联调接口、脚本签名、查看响应、快速回归           |
| 测试工程师              | 用例集管理、断言、数据驱动批量回归、压测摸底与报告交付         |
| 架构师 / 技术负责人     | 容量压测摸底、SLA 判定、多份报告横向对比（链路编排在路线图中） |
| 运维 / SRE              | 本机排障、发版前接口验证、内网离线使用（定时巡检在路线图中）   |
| 开源爱好者 / 独立开发者 | 免费、无账号、无云依赖、数据本地保存                           |

### 适配架构

- **单体应用**：单机调试、本地服务联调、上线前压测摸底。
- **微服务架构**：多环境切换、按集合组织跨服务接口、单服务容量摸底（链路编排与依赖拓扑规划中）。
- **内网 / 隔离环境**：标准包、内置 WebView2 的离线包与便携版，无需联网授权即可使用。
- **DevOps 流程**：桌面端或 `astroman-cli` 执行同一套测试场景，产出 HTML / JSON / JUnit，直接接入 GitHub Actions / Jenkins 门禁。

## 核心能力

> 每项只列关键特性与文档入口，逐项细节见 [完整功能清单](docs/guides/features.md)。

### 接口调试与脚本

- **统一项目工作区**：`/project/:id` 与请求编辑页合并为同一工作区；左侧为 Apifox 风格多层嵌套接口树（目录下悬停 `+` 新建接口、集合新建子集合 / 重命名 / 删除、接口删除、搜索命中集合展示子树、展开状态按项目记忆），顶部项目工具栏集成项目统计、AI 体检、导入导出、Mock、契约与文档站；进入项目自动恢复上次打开的接口标签。
- **请求调试**：支持 GET / POST / PUT / DELETE / PATCH / HEAD / OPTIONS，Params、Headers、Cookie、Auth、Form-Data、Binary、GraphQL、JSON 注释与语法着色；顶栏图标化，提供「实际请求」页签（最终 URL、带来源标记的请求头、未解析变量告警），大响应分块渲染与体积保护。
- **Body JSON 智能容错**：格式化兼容单引号、尾逗号、缺少逗号、中文属性名、无引号值、注释、全角标点、特殊空白与非标准数字；19 位大整数原样保留不丢精度；编辑时实时提示「合法 / 可自动修复 / 语法错误」，错误行列一键定位并标红，Worker 异常自动降级主线程。
- **环境与变量**：多环境切换、`{{变量}}` 替换、时间 / 随机内置变量、环境脚本生成运行时变量。
- **脚本与加密**：同步 JS 沙箱，前后置脚本、断言、`vars` / `env` / `cipher` / `rsa`，覆盖 MD5 / HMAC / AES / DES / 3DES / RSA；响应区「脚本输出」集中展示环境 / 前置 / 后置日志、断言结果与运行时变量，请求未发出时也能看到脚本错误。
- **导入导出**：cURL、Postman / Apifox、HAR 1.2、Bruno 目录、OpenAPI 3.0 / Swagger 2.0 导入；项目 JSON、OpenAPI 与 Postman 导出，侧栏顶部 `+` 与导入菜单可直接操作。
- **相关文档**：[脚本 API 与加密示例](docs/guides/script-api.md) · [完整功能清单](docs/guides/features.md)

### 回归与自动化测试

- **批量运行**：集合级 Runner，迭代、间隔、CSV / JSON 数据驱动，脚本与断言全部生效；结果明细保留并展示每次执行的前置 / 后置脚本日志。
- **自动化测试**：可保存的测试套件与用例（HTTP / Python / 压测），声明式断言、Python 前后置钩子、数据驱动、失败重试、运行历史与 HTML / JSON / JUnit 报告；套件包可跨机器导入导出，支持 `astroman-cli` 与 CI。
- **执行可视化**：套件支持执行流程图与依赖告警，可按草案确认调整用例执行顺序。
- **相关文档**：[自动化测试](docs/guides/automated-testing.md)

### 压测与报告

- **本地压测**：固定并发 / 阶梯加压、RPS 限速、自动停止、SLA 验收、实时曲线；支持 HTTP 协议偏好（auto / HTTP/1.1 / HTTP/2）与单机阶梯自动饱和；一次可合并多个接口（最多 20 个，按权重分发、共享 Token / 参数池），产出一份含「按接口汇总」与「接口 QPS」曲线的报告。
- **报告与对比**：JSON / HTML / 经典 HTML / Excel 导出，支持报告横向对比、按接口汇总与基线回归门禁。
- **相关文档**：[本地压测与报告](docs/guides/load-testing.md)

### 分布式压测与公网 relay

- **局域网分布式**：局域网自动发现与审批配对、按本机预算自动 / 平均 / 权重分配并发、配对阶段按每节点并发换算总并发、变量加密下发与体检、per-VU 池按节点窗口切片、节点资源采集与集群峰值报告。
- **公网 relay**：独立 Python 中转服务（运行期仅标准库），支持跨网段设备接入、设备邀请与同意、隧道转发、断线重连与企业级运维面板（Prometheus 指标、审计检索、登记票据、TOTP 二次因子）。
- **参数池 / Token 池**：自定义列与 Excel 模板导入，支持全部列同名注入 / 指定列映射、每 VU 固定 / 逐请求轮换 / 随机、401 换条目与 HTTP 刷新，敏感列脱敏与开跑前分配预览。
- **相关文档**：[公网联网操作说明](docs/deployment/relay-online-operation-guide.md) · [relay 部署与运维](docs/deployment/relay-deployment.md) · [公网 relay 部署（压缩包与一条命令）](#公网-relay-服务端部署)

### 抓包分析

- **本机 MITM 代理**：解密 HTTP / HTTPS，按域名分组查看请求与响应，支持关键字过滤、根证书一键安装与系统代理接管、手机同 Wi-Fi 代理抓包。
- **归档与重发**：全部 / 单条 / 分组导出 HAR 或 ZIP，保存请求与响应体；任意流量可改方法 / URL / 头 / Body 重发，未录制时也能直接重发。
- **进阶能力**：断点改包、Map Local / Map Remote、弱网模拟；自动捕获默认关闭，开启后按 PAC 按域名分流。
- **相关文档**：[抓包](docs/guides/capture.md)

### 航仔 AI Agent

- **三协议模型接入**：OpenAI 兼容 / Anthropic / Gemini，自带 Key，可接 DeepSeek / Kimi / 智谱 / 通义千问 / Ollama。
- **148 个工具直接操作软件**：建项目、改接口、发请求、写脚本、跑批量、跑自动化、发起压测与集群、管理抓包 / 报告 / 参数池 / 记事本；写操作先给计划、确认后执行，可分析套件执行流程图并调整用例顺序。
- **可控与可追溯**：上下文预算与摘要、流式输出、停止与重试、确认卡、复盘时间线、用量统计；对话与流水全部本地，日志与导出统一脱敏。
- **相关文档**：[航仔：内置 AI Agent](docs/guides/ai-agent.md)

### 工具箱、记事本与效率

- **离线工具箱**：9 大分类 98 个工具，全部本地计算，支持收藏与最近使用；含「数据工厂」按 JSON 模板批量造数（固定字段不变，空字段可按字段名自动生成手机号 / 身份证 / 银行卡等，也支持占位符与 JSON / JSON Lines / CSV 输出）。
- **记事本与待办**：待办 / 笔记 / 灵感 / 资料四种类型，自然语言快速记录、多标签、列表 / 卡片双视图、应用内提醒与重复、截图生成待办、`Ctrl+Alt+N` 全局快速记录。
- **外观与体验**：25 套配色主题（新增「棱镜」玻璃主题并保留原有 24 套；统一令牌派生、亮 / 深色适配、设置页缩略图卡片切换）、1 秒棱镜开屏与水滴 / 呼吸微光动效（尊重减少动效偏好）、对标 Postman / Apifox 的扁平控件语言、可拖到窗口任意位置的宇航员挂件、64px 窄侧栏与命令面板、请求区与 8 个双栏工具左右 / 上下分屏拖拽、页面状态保留（切换页面不丢现场）。
- **相关文档**：[离线工具箱](docs/guides/toolbox.md) · [记事本与待办](docs/design/notes-design.md)

### 本地优先与跨平台

- SQLite 本地存储、无账号、无云依赖；数据目录可自定义与迁移。
- Windows 10/11（x64 / x86）与 macOS 10.15+（Intel / Apple Silicon）。

## 典型工作流

| 场景 | 路径 |
|---|---|
| 日常联调 | 选环境 → 新建请求 → Params / Headers / Body → 发送 → 查看「实际请求」→ 存进集合 |
| 签名 / 加密接口 | 环境变量放密钥 → 前置脚本用 `cipher` / `rsa` 生成签名 → Header 里用 `{{sign}}` 引用 |
| 回归验证 | 集合 Runner 或自动化套件 → CSV / JSON 数据驱动 → 断言 → HTML / JSON / JUnit 报告 |
| 容量摸底 | 压测计划 → 固定 / 阶梯并发 → 实时曲线 → SLA 判定 → 报告与历史基线对比 |
| 多机压测 | 集群页建任务 → 配对码 / 局域网邀请加入 → 下发配置与变量体检 → 同步起跑 → 集群报告 |
| 线上问题复现 | 抓包录制 → 按域名定位 → 改参重发 → 存为请求或回归用例 |
| 自然语言操作 | 打开航仔 → 描述目标 → 查看计划 → 确认执行 → 复盘时间线 |
| 随手记录 | `Ctrl+Alt+N` 全局快速记录 → 自动识别时间与标签 → 到点提醒 |

## 下载安装

| 平台 | 安装包 | 说明 |
|---|---|---|
| Windows 10/11（x64） | `AstroMan_*_x64-setup.exe` | 标准包（约 5MB），缺 WebView2 时安装过程联网补齐 |
| Windows 离线（x64） | `AstroMan_*_x64-offline-setup.exe` | 内置 WebView2（约 211MB），断网 / 内网 / LTSC / Server 用 |
| Windows 10（32 位） | `AstroMan_*_x86-setup.exe` / `_x86-offline-setup.exe` | 32 位系统专用 |
| Windows 便携版 | `AstroMan_*_x64-portable.zip` / `_x86-portable.zip` | 解压双击 `astroman.exe`，不写注册表 |
| macOS 10.15+ | `AstroMan_*_universal.dmg` | 通用包，Intel 与 Apple Silicon 均可 |

- 下载入口：[GitHub Releases](https://github.com/Wayward-GOU/AstroMan/releases)
- 系统下限、Gatekeeper / SmartScreen 放行、安装器报错处理：[系统兼容性与安装](docs/getting-started/compatibility.md)
- 企业离线安装、更新渠道与灰度、诊断包：[企业部署与交付](docs/deployment/enterprise.md)
- macOS 一键安装：`bash install-macos.sh v2.0.4`（Release 附件自带）

### 通用压测包（astroman-agent，无界面施压节点）

任意 Linux / macOS / Windows 机器都可通过通用压测包接入分布式压测，无需安装桌面端。Release 为每个 `v*` 版本自动产出三端「解压即启动」包，并同步到分发服务器 `/app/astroman`（固定最新别名 + 版本化包 + `.sha256` + `manifest.json`）。

```bash
# Linux x86_64 一行下载并启动（macOS / Windows 命令见部署文档）
mkdir -p ~/astroman-agent && cd ~/astroman-agent && curl -fL "http://<服务器IP>:18765/api/version/download/astroman-agent-linux-x86_64.tar.gz" -o .agent-download.tar.gz && tar -xzf .agent-download.tar.gz && rm -f .agent-download.tar.gz && chmod +x start.sh astroman-agent && ./start.sh --name linux-01
```

- 支持局域网在线池（默认，自动接受主控邀请）、配对码加入、relay 常驻与一次性任务码；首次运行自动生成 `agent.json` 与数据目录。
- 一键脚本、长期后台运行、分发服务器配置、Windows Defender 误报处理与排障见 [通用压测包部署与操作](docs/deployment/agent-deployment.md)。

## 公网 relay 服务端部署

公网 relay 是独立 Python 服务（运行期仅标准库，不需要 Node / Rust / 构建），用于把跨网段施压机接入分布式压测。服务器上只需上传压缩包或执行一条引导命令，安装到 `/app/astroman` 后所有运维都在该目录内完成，进程不以 root 常驻。

**方式一：引导脚本（全新服务器，能访问 GitHub）**

```bash
curl -fsSL https://raw.githubusercontent.com/Wayward-GOU/AstroMan/main/deploy/bootstrap-relay.sh | sudo bash
```

**方式二：最小离线包（内网 / 无法访问 GitHub / 固定版本）**

从 Release 附件下载 `astroman-relay.tar.gz`，上传服务器解压到 `/app/astroman` 后执行 `sudo bash /app/astroman/deploy/install.sh` 即可；完整下载校验、端口规划、本地 OrbStack 模拟、备份恢复、升级与卸载步骤见部署文档。

- 部署、端口、证书、升级 drain、故障排查：[relay 部署与运维手册](docs/deployment/relay-deployment.md)
- 部署脚本、主控 / 施压机接入、日常运维与实机验证：[relay 完整操作手册](docs/deployment/relay-operations-manual.md)
- 从部署到出报告的七步流程：[公网联网操作说明](docs/deployment/relay-online-operation-guide.md)
- 安全默认值与检查表：[relay 安全基线与运维检查表](docs/deployment/relay-security.md)
- 控制与隧道协议：[relay 协议规范](docs/deployment/relay-protocol.md)

## 快速开始

1. 新建项目与集合，打开自带的「示例项目」可直接练习
2. 在「环境」配置 `base_url`、`token` 等变量，请求里用 `{{base_url}}` 引用
3. 新建请求，填方法 / URL / Params / Headers / Body，点发送；需要签名时在「脚本」页写前置 / 后置脚本
4. 需要回归时用「自动化测试」或「批量运行」，需要容量摸底时用「压测」，想看 App 或网页实际流量时用「抓包」
5. 点击右侧宇航员挂件「航仔」，配置模型服务后可直接用自然语言操作软件

完整九步上手、变量与脚本、抓包、记事本与航仔配置见 [快速开始](docs/getting-started/quick-start.md)；安装与常见问题见 [常见问题](docs/getting-started/faq.md)。

## 技术栈

| 层 | 技术 |
|---|---|
| 桌面壳 | Tauri 2 |
| 核心逻辑 | Rust（reqwest、rusqlite、tokio） |
| 前端 | Vue 3 + TypeScript + Vite |
| 组件库 | Ant Design Vue 4 |
| 状态管理 | Pinia |
| 本地存储 | SQLite（bundled） |

```mermaid
graph LR
    UI["Vue 3 + Ant Design Vue"] -->|"Tauri IPC"| CMD["Rust 命令层"]
    CMD --> DB[("SQLite<br/>astroman.db")]
    CMD --> HTTP["reqwest HTTP 引擎"]
    HTTP --> TARGET[("目标 API")]
    UI --> AGENT["航仔 Agent"]
    AGENT -->|"工具调用"| CMD
```

## 项目结构

```text
AstroMan/
├─ src/                      # Vue 3 前端
│  ├─ views/                 # 页面：调试 / 压测 / 集群 / 抓包 / 记事本…
│  ├─ components/            # 通用组件、图表与编辑器
│  ├─ stores/                # Pinia 状态、主题与项目上下文
│  ├─ api/                   # Tauri IPC 封装
│  └─ utils/                 # 报告模板、AI 工具注册、分配算法
├─ src-tauri/
│  ├─ src/commands/          # IPC 命令：请求 / 压测 / 集群 / 抓包 / 池 / 报告
│  ├─ src/services/          # 业务服务：数据池、抓包、文档、诊断、AI 策略（集群实现见 crates/astroman-cluster）
│  ├─ src/db/                # SQLite 迁移与数据访问
│  ├─ src/prompts/           # 航仔系统提示词与工具说明
│  └─ crates/                # 独立 workspace：proto / engine / cluster / agent（无 Tauri 依赖）
├─ docs/                     # 文档索引：入门 / 指南 / 部署 / 开发 / 设计（含 archive 归档）/ 报告 / 发布说明
├─ scripts/                  # 安装与打包脚本
├─ CHANGELOG.md              # 版本变更与各版本发布说明入口
├─ package.json
└─ vite.config.ts
```

## 数据与隐私

- 所有数据保存在本机 SQLite；默认位置见 [开发与打包](docs/development/development.md#数据位置)
- 模型 API Key 使用 AES-256-GCM 加密后落库，列表只返回掩码
- 工具结果、日志导出、会话导出统一脱敏
- 无账号、无遥测上传；AI 请求只发送给你自己配置的模型服务
- 公网 relay 安全默认：不自动改主机防火墙；面板默认仅回环并可走 SSH 隧道；登录换默认 12 小时会话令牌，可选 TOTP 二次因子与长期令牌过期；完整检查表见 [relay 安全基线与运维检查表](docs/deployment/relay-security.md)

## 版本策略与升级

- 版本号遵循 SemVer：功能迭代走次版本号，修复走修订号，破坏性变更才动主版本。
- 数据库启动自动迁移；升级前建议在「设置 → 数据」做一次备份，迁移失败不会覆盖原库。
- 分布式主从协议需主从同版本，旧从节点会在 Hello 阶段被拒绝并提示升级。
- 安装包分标准 / 离线 / 便携 / 32 位与 macOS 通用包，覆盖安装保留数据；回退旧版前请先备份。

## 文档

完整分类索引见 [docs/README.md](docs/README.md)。

| 分类 | 入口 |
|---|---|
| 入门 | [快速开始](docs/getting-started/quick-start.md) · [系统兼容性](docs/getting-started/compatibility.md) · [常见问题](docs/getting-started/faq.md) |
| 功能指南 | [完整功能清单](docs/guides/features.md) · [脚本 API](docs/guides/script-api.md) · [压测与报告](docs/guides/load-testing.md) · [自动化测试](docs/guides/automated-testing.md) · [抓包](docs/guides/capture.md) · [离线工具箱](docs/guides/toolbox.md) · [航仔 AI Agent](docs/guides/ai-agent.md) · [路线图](docs/guides/roadmap.md) |
| 部署与运维 | [企业部署与交付](docs/deployment/enterprise.md) · [通用压测包部署](docs/deployment/agent-deployment.md) · [公网 relay 部署与运维](docs/deployment/relay-deployment.md) · [relay 联网操作说明](docs/deployment/relay-online-operation-guide.md) · [relay 协议](docs/deployment/relay-protocol.md) · [relay 安全基线](docs/deployment/relay-security.md) · [relay 操作手册](docs/deployment/relay-operations-manual.md) |
| 开发 | [开发与打包](docs/development/development.md) · [项目规范 skills](skill/astroman-overview/SKILL.md) |
| 设计 | [设计文档目录](docs/README.md#设计文档) · [记事本与待办](docs/design/notes-design.md) · [历史方案归档](docs/design/archive/README.md) |
| 报告 | [自动化测试与批量运行优化评估报告](docs/reports/automation-runner-optimization-report.md) |
| 发布 | [版本发布说明](docs/release/) · [CHANGELOG](CHANGELOG.md) |

## 路线图

已交付 M1–M21，覆盖请求调试、环境变量、压测与报告、AI Agent、自动化测试与 CLI / CI、抓包分析、记事本与待办、分布式压测（局域网发现 / 审批配对 / 公网 relay）、参数池 / Token 池、通用压测包与核心 crate 拆分，以及 v2.0.3 的界面改版、页面状态保留、98 个离线工具与 Body JSON 智能容错、v2.0.4 的视觉体系重构、25 套主题适配与项目 / 请求工作区合并等。近期版本动态见 [CHANGELOG](CHANGELOG.md) 与 [版本发布说明](docs/release/)，当前最新为 [v2.0.4](docs/release/release-v2.0.4.md)。

规划中：链路编排 Flow、定时巡检与告警、分布式压测后续（计划级编排 / 任务级多 relay 冗余）、团队协作 / 同步、Linux 桌面端等。完整阶段与状态见 [路线图](docs/guides/roadmap.md)。

## 质量与验证

CI 与本地共用同一套门禁：Rust 单测、`fmt`、`clippy`、前端 vitest 与 `vue-tsc`、relay Python 单测、Playwright 冒烟，以及全主题对比度与硬编码样式检查。当前基线与完整命令见 [测试与质量门禁](docs/development/development.md#测试与质量门禁)。

## 参与贡献

- 提交前请先看 [开发与打包](docs/development/development.md)
- 提交前本地过一遍与 CI 同源的命令：`npm run test`、`npm run build`、`cargo fmt --check --all`、`cargo clippy --all-targets -- -D warnings`、`cargo test --lib`；覆盖率门槛见 [测试与质量门禁](docs/development/development.md#测试与质量门禁)
- 新增 IPC 命令必须注册到 `src-tauri/src/lib.rs` 的 `generate_handler!`
- UI 变更请遵循现有设计令牌与 Ant Design Vue 组件规范（颜色只用 `--fm-*`，主题在 `src/stores/theme.ts`）
- Issue / PR 请附复现步骤、系统版本与截图

## License

[MIT](LICENSE) © AstroMan

---

> AstroMan — 发射每一次请求，探索服务的每一颗星球。
