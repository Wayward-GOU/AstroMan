# AstroMan

<p align="center">
  <img src="docs/social-preview.png" alt="AstroMan — Sail across the API universe" width="1020" />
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
  <img alt="version" src="https://img.shields.io/badge/version-2.0.0-3B7DDD?style=flat-square" />
</p>

AstroMan 是一款**本地优先**的 HTTP API 研发工具箱：接口调试、环境与变量、脚本签名、批量运行、性能压测、抓包分析、记事本与待办、离线工具箱与 AI Agent，收敛在同一个桌面工作台里。无需注册、无需后端服务，项目、历史、报告、待办与密钥全部保存在本机。

以「星际宇航」为产品意象：每条请求是一次发射，每个服务是一颗星球，压测流量是推进器，而你是驾驶 AstroMan 的宇航员。

> 原项目名 **FbinHttp**，自 1.0.7 起更名为 **AstroMan**；内置 AI 助手「小HI」同步更名为「航仔」。旧数据首次启动自动迁移。

## 产品定位

市面上的工具各占一段：Postman 强在调试与协作，JMeter 强在压测，在线工具箱强在零散小工具——但三者互不相通，一个日常联调往往要在三个窗口间来回倒。AstroMan 补的就是这个交集。

### 能力对标

> 表格只写**已实现**的能力，未实现的方向统一标「规划中」，与 [路线图](docs/roadmap.md) 保持一致。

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
| 批量回归 / 数据驱动 | 强（Runner） | 强（自动化测试） | 中 | — | 强（集合 Runner + CSV / JSON 驱动） |
| 链路 / 流程编排 | 中（`setNextRequest`） | 中 | 中（控制器组合） | — | 弱（仅集合顺序批量，Flow 规划中） |
| 性能压测 | 弱（付费、云端配额） | 弱（轻量） | 强（专业） | 弱（仅重放，非压测） | 强（单机轻量：固定 / 阶梯并发、RPS 限速、SLA 判定） |
| 压测报告 | 弱 | 弱 | 中（需插件） | — | 强（JSON / HTML / 经典 HTML / Excel，支持报告横向对比、按接口汇总与按接口 QPS 曲线） |
| 定时拨测 / 巡检 | 中（Monitor，付费云端） | 中（定时任务） | 无（需外挂 Jenkins） | — | 无（规划中） |
| 离线工具箱 | 无 | 无 | 无 | — | 强（9 分类 92 个工具，纯本地计算） |
| AI 辅助 | 中（付费，云端） | 中（以问答为主） | 无 | — | 强（自带 Key，147 个工具可直接操作软件） |
| 文档 / 团队协作 | 强 | 强（一体化） | 无 | — | 弱（仅 OpenAPI 导出，无多人协作） |
| 导入兼容 | — | 支持 Postman 迁移 | — | HAR / 会话文件 | cURL / Postman / Apifox / OpenAPI 3.0 / Swagger 2.0 |
| 数据存放 | 云端为主 | 云端为主 | 本地 | 本地 | 本地 SQLite，无账号、无遥测 |
| 部署形态 | 桌面 + SaaS | 桌面 + SaaS | 桌面 / CLI | 桌面（Windows / macOS / Linux） | 桌面（Windows / macOS） |
| 资源占用 | 高（Electron） | 高（Electron） | 偏高（JVM） | 中（Java） | 低（Tauri，标准安装包约 5MB） |
| 中文体验 | 一般 | 强 | 一般 | 一般 | 强（原生中文，含国内模型预设） |
| 开源 | 否（闭源） | 否（闭源） | 是（Apache-2.0） | 否（闭源，付费） | 是 |

> Charles 是专业抓包工具，非抓包维度仅作参考；标「—」表示该维度不适用。

**怎么读这张表：**

- **领先**：抓包归档与重发（HTTPS 解密、域名分组、HAR / ZIP、改参重发、断点改包 / Map Local / 弱网模拟；较 Charles 多 ZIP 归档，且调试 / 回归 / 压测在同一应用内）、离线工具箱、可实操的 AI Agent、本地数据、体积与资源占用、压测报告的展示与导出。
- **持平**：单接口调试、环境变量、脚本、断言、批量回归——日常主力场景不输 Postman。
- **待补齐**：链路编排 Flow、定时巡检、团队协作；抓包进阶能力（WebSocket 抓包 / HTTP3）尚未提供，分布式压测已到二期（自动发现、审批配对、能力分配、池切片），计划级编排、断线重连与跨网段仍在路线图中。团队协作与云端 Mock 类场景，当前不适合选它。

### 差异化定位

- **一个应用覆盖五件事**：接口调试、批量回归、性能压测、抓包分析、离线工具，不必在 Postman + JMeter + Charles + 在线工具箱之间来回切换，也不会因为工具站要联网而卡在内网。
- **本地优先，没有账号体系**：项目、历史、报告、模型 Key 全部落在本机 SQLite。内网、隔离网、客户现场可直接用，不用申请席位，也不用担心数据被同步到别人的服务器。
- **AI 真的能干活**：航仔不止聊天，能建项目、改接口、发请求、写脚本、跑批量、发起压测，写操作一律先给计划再执行；模型用你自己的 Key，可接 DeepSeek / Kimi / 智谱 / 通义千问 / Ollama。
- **不做 JMeter 的界面复刻**：不堆线程组、配置元件这些工程化概念，保持 Postman 式低门槛交互，压测结果直接产出可交付的报告（HTML / Excel / 横向对比）。
- **兼容现有生态**：cURL 一键导入，Postman 集合、Apifox 导出、OpenAPI 3.0 / Swagger 2.0 都能进来，项目也可导出为 JSON 归档，迁移成本低。

### 能力边界

- 压测以**单机轻量引擎**为主，可选主从分布式节点（二期：局域网发现 + 审批配对、能力感知分配、环境变量加密下发、池切片与集群报告）；适合容量摸底与发版前验证，不追求 JMeter 级别的协议覆盖与集群编排。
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

- **请求调试**：GET / POST / PUT / DELETE / PATCH / HEAD / OPTIONS，Params、Headers、Cookie、Auth、Form-Data、Binary、GraphQL、JSON 注释与语法着色；顶栏图标化，新增「实际请求」页签（最终 URL、带来源标记的请求头、未解析变量告警），大响应分块渲染、超过 128KB 关着色
- **环境与变量**：多环境切换、`{{变量}}` 替换、时间 / 随机内置变量、环境脚本生成运行时变量
- **脚本与加密**：同步 JS 沙箱，前后置脚本、断言、`vars` / `env` / `cipher` / `rsa`，覆盖 MD5 / HMAC / AES / DES / 3DES / RSA
- **批量运行**：集合级 Runner，迭代、间隔、CSV / JSON 数据驱动，脚本与断言全部生效
- **自动化测试**：可保存的测试套件与用例（HTTP / Python / 压测），声明式断言、Python 前后置钩子、数据驱动、失败重试、运行历史与 HTML / JSON / JUnit 报告；套件包可在机器间导入导出
- **本地压测**：固定并发 / 阶梯加压、RPS 限速、自动停止、SLA 验收、实时曲线、统一口径的 QPS 指标组（平均 / 峰值 / 90% 分布 / 单并发 / 目标达成率）；支持一次合并多个接口（最多 20 个，按权重分发流量、共享 Token / 参数池），产出一份含「按接口汇总」与「接口 QPS」曲线的报告；JSON / HTML / 经典 HTML / Excel 导出与横向对比，套件内压测用例支持 SLA 与基线回归门禁
- **分布式压测（二期）**：局域网自动发现与审批配对、按本机预算自动 / 平均 / 权重分配并发、变量加密下发与变量体检、节点采样与集群峰值报告；v1.1.9 起按需下发引用变量与 Cookie（不再依赖从节点本机登录态）、per-VU 池按节点窗口切片、预检走与压测一致的代理与证书，并在任务结束后立即释放监听端口、预检期不再被心跳误判失联、失联节点连接自动回收；节点区默认「一台机器一张卡片」，配置、实时资源与本次配对以来的峰值一屏看完，可切回 13 列表格；参数池 / Token 池按全局 VU 切片下发，Token 刷新由主节点单飞
- **公网 relay 与运维面板**：零参数一条命令完成安装（自动探测公网 IP 生成证书 SAN、默认不改主机防火墙、可按需 `--open-firewall`、生成组织密钥与面板令牌、打印加入串）；`relay-ctl info / join / org-key / panel` 管理加入串与凭据；面板提供在线/隧道趋势、设备 CPU / 内存 / RTT 与详情曲线、任务邀请与隧道流量、审计筛选导出与指标页；主控连接参数加密保存并自动重连，施压机粘贴加入串自动接入并记住设备令牌
- **参数池 / Token 池**：建池先定自定义列，下载 Excel 模板填表导入；支持全部列同名注入、指定列映射、每 VU 固定 / 逐请求轮换 / 随机、401 换条目与 HTTP 刷新；敏感池逐列脱敏，开跑前强制预览分配
- **抓包分析**：本机 MITM 代理解密 HTTP / HTTPS，按域名分组查看请求与响应、关键字过滤、全部 / 单条 / 分组导出 HAR 或 ZIP（ZIP 解压后打开 `index.html` 即可阅读）、保存请求与响应体；手机同 Wi-Fi 代理，支持根证书一键安装与系统代理接管；任意流量可改方法 / URL / 头 / Body 重发，未录制时也能直接重发；支持断点改包、Map Local / Map Remote、弱网模拟
- **记事本与待办**：待办 / 笔记 / 灵感 / 资料四种类型，今天 / 本周 / 全部 / 已完成视图，按逾期与截止分组；自然语言快速记录（「明天10点 交周报 #工作 !」）、多标签、列表 / 卡片双视图；应用内提醒、提前量、重复、稍后 10 分钟、暂停与免打扰；截图生成待办、图片附件；托盘菜单与 `Ctrl+Alt+N` 全局快速记录
- **导入导出**：cURL、Postman / Apifox、OpenAPI 3.0 / Swagger 2.0、HAR 1.2 导入；项目 JSON、OpenAPI 导出
- **离线工具箱**：9 大分类 92 个工具，全部本地计算，支持收藏与最近使用
- **本机 Token 看板**：读本机 WorkBuddy / Codex / Claude 的调用日志，按真实 usage 统计 token、请求、缓存命中、积分与主力模型；日期 × 小时热力图、工作空间分布、单次请求大小分布、模型小时堆叠与逐日明细，读不到的客户端如实标注而不估算
- **航仔 AI Agent**：三协议模型接入、147 个工具（134 业务 + 12 工具箱 + `tool_search`，含 9 抓包域 / 22 测试域 / 22 集群域 / 10 池工具）、写操作确认、上下文预算与摘要、复盘时间线；v1.1.8 新增局域网在线设备与邀请、并发预算调整、Token 看板、自动捕获、接口 / 节点曲线、Excel 报告、池列管理与计划模板工具，v1.1.9 起 `cluster_start` 支持多接口与计划内池绑定
- **外观**：24 套配色主题（16 浅 / 8 深，含低饱和「陶土红」与白卡大圆角的「清透」）、可拖到窗口任意位置的宇航员挂件、64px 窄侧栏与命令面板；请求区与 8 个双栏工具支持左右 / 上下分栏拖拽
- **本地优先**：SQLite 存储、无账号、无云依赖；数据目录可自定义与迁移
- **跨平台**：Windows 10/11（x64 / x86）与 macOS 10.15+（Intel / Apple Silicon）

## 典型工作流

| 场景 | 路径 |
|---|---|
| 日常联调 | 选环境 → 新建请求 → Params / Headers / Body → 发送 → 查看「实际请求」→ 存进集合 |
| 签名 / 加密接口 | 环境变量放密钥 → 前置脚本用 `cipher` / `rsa` 生成签名 → Header 里用 `{{sign}}` 引用 |
| 回归验证 | 集合 Runner → CSV / JSON 数据驱动 → 断言 → HTML / JSON / JUnit 报告 |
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
- 系统下限、Gatekeeper / SmartScreen 放行、安装器报错处理：[docs/compatibility.md](docs/compatibility.md)
- macOS 一键安装：`bash install-macos.sh v2.0.0`（Release 附件自带）

## 快速开始

1. 新建项目与集合，打开「示例项目」可以直接练习
2. 在「环境」里配置 `base_url`、`token` 等变量，请求里写 `{{base_url}}`
3. 新建请求，填方法 / URL / Params / Headers / Body，点发送
4. 需要签名或密文时，在请求的「脚本」页写前置 / 后置脚本
5. 需要回归时用「批量运行」，需要容量摸底时用「压测」
6. 想看 App 或网页实际发了什么，用「抓包」：开始录制 → 信任根证书 → 接管系统代理，流量按域名分组查看，可导出 HAR / ZIP、断点改包或弱网模拟
7. 要记待办或随手记，用「记事本」：输入「明天10点 交周报 #工作」回车即存，到点应用内提醒；截图也能识别成待办
8. 点击右侧的宇航员挂件「航仔」（可按住拖到任意位置，单击进入），配置模型服务后可用自然语言操作软件

完整步骤：[快速开始](docs/quick-start.md) · 抓包：[抓包](docs/capture.md) · 变量与脚本：[脚本 API](docs/script-api.md)

## 航仔 AI Agent

航仔由你自备的模型 Key 驱动，支持 OpenAI 兼容 / Anthropic / Gemini，可接 DeepSeek、Kimi、智谱、通义千问、Ollama 等。

- 聊天、答疑、出方案时不碰本机数据；明确说「帮我查 / 改 / 跑」才进入操作模式
- 建项目、改接口、发请求、写脚本、跑批量、发起压测都能代劳
- 所有写操作先给计划，确认后弹结构化卡片，取消即不执行
- Key 加密存本机，只回显掩码；对话、用量与工具流水全部本地
- 可停止生成、自动重试、查看预算条、按轮次复盘并导出脱敏诊断包

详见 [航仔：内置 AI Agent](docs/ai-agent.md)。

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
│  ├─ views/                 # 页面：调试 / 压测 / 集群 / 抓包 / 记事本 / Token 看板…
│  ├─ components/            # 通用组件、图表与编辑器
│  ├─ stores/                # Pinia 状态、主题与项目上下文
│  ├─ api/                   # Tauri IPC 封装
│  └─ utils/                 # 报告模板、AI 工具注册、分配算法
├─ src-tauri/
│  ├─ src/commands/          # IPC 命令：请求 / 压测 / 集群 / 抓包 / 池 / 报告
│  ├─ src/services/          # 压测引擎、集群协议、数据池、抓包、测试运行器
│  ├─ src/db/                # SQLite 迁移与数据访问
│  └─ src/prompts/           # 航仔系统提示词与工具说明
├─ docs/                     # 使用文档与各版本发布说明
├─ scripts/                  # 安装与打包脚本
├─ CHANGELOG.md              # 版本变更与各版本发布说明入口
├─ package.json
└─ vite.config.ts
```

## relay 服务端部署（只拉必要文件）

公网 relay 是独立 Python 服务，运行期只用标准库，**不需要整仓代码、不需要 Node/Rust、不需要构建**。

常驻服务器实际只需要：

| 路径 | 服务器落点 | 必需 | 用途 |
| --- | --- | --- | --- |
| `relay/` | `/app/astroman/relay/` | 是 | 服务端全部 Python 代码，`python3 -m relay` 入口 |
| `deploy/install-relay.sh` | 临时源码目录 | 是 | 准备目录/证书/systemd 单元（默认 `/app/astroman`，不新建系统用户） |
| `deploy/astroman-relay.service` | `/etc/systemd/system/astroman-relay.service` | 是 | systemd 单元模板，安装时按目录与用户渲染 |
| `deploy/relay-ctl.sh` | 临时源码目录（建议另存到 `/app/astroman/relay-ctl.sh`） | 建议 | 日常运维入口（状态/备份/恢复/升级） |
| `deploy/relay.example.json` | —（仅字段参考，`--init` 会生成实际配置） | 可选 | 手工安装时的配置参考 |
| `deploy/local-sim.sh` | 本机 macOS | 可选 | OrbStack 本地模拟部署 |

安装后运行期只有 `/app/astroman/`（代码 + 配置 + 证书 + `org.key`）、`/app/astroman/data`（SQLite）、`/app/astroman/backup` 与 systemd 单元；临时源码目录可直接删除。

不需要：`src/`、`src-tauri/`、`node_modules/`、`target/`、`scripts/`、`docs/`、`tools/`。仓库里的 `tools/relay_probe.py` 只在联调机上用，不必进服务器。

**方式 A：官方引导脚本（全新服务器，推荐）**

一条命令装完并输出完整交付块（自动探测公网 IP 作为证书 SAN、生成组织密钥与面板令牌、签发 1 张加入串）。**安全默认不修改主机防火墙**，需要放行时显式加 `--open-firewall`：

```bash
curl -fsSL https://raw.githubusercontent.com/Wayward-GOU/AstroMan/main/deploy/bootstrap-relay.sh \
  | sudo bash -s -- --open-firewall
```

默认安装到 `/app/astroman`（数据在 `/app/astroman/data`、备份在 `/app/astroman/backup`），**不新建系统用户**：服务以执行 `sudo` 的登录用户运行，443 端口由 systemd 授予 `CAP_NET_BIND_SERVICE`。

安装结束会直接给出（一个完整交付块，整段复制即可转发）：

- 运维面板地址与令牌（默认仅回环 `127.0.0.1:9443`，按提示用 SSH 隧道；`--panel-public` 才监听 0.0.0.0 并启用 HTTPS）
- 证书指纹、组织密钥与组织 ID
- 一条 `astroman://` 加入串，发给施压机粘贴即接入
- 后续随时 `relay-ctl handoff` 重新输出完整交付信息，或 `relay-ctl join --count 3` 只补签发加入串

生产建议带域名并显式放行本机防火墙：

```bash
curl -fsSL https://raw.githubusercontent.com/Wayward-GOU/AstroMan/main/deploy/bootstrap-relay.sh \
  | sudo bash -s -- --domain relay.example.com --open-firewall
```

说明：

- 仓库要能被服务器访问：public 仓库直接可用；私有仓库请改用方式 B/C，或把安装包放到内网地址后用 `--archive`。
- `main` 上还没有 `relay/` 时，用 `--ref` 指定包含 relay 代码的分支或标签。
- 脚本会下载整仓 tar.gz 到临时目录，只把 `relay/` 复制进 `/app/astroman`（数据在 `/app/astroman/data`），临时包随脚本退出清理。
- 不新建系统用户：服务以执行 `sudo` 的登录用户运行，443 由 systemd 授予 `CAP_NET_BIND_SERVICE`，进程不提升为 root。
- 固定版本并防篡改：追加 `--ref vX.Y.Z --sha256 <安装包SHA-256>`。
- `--open-firewall` 只处理服务器上的 ufw/firewalld；云厂商安全组仍需在控制台放行 443/8443。

**方式 B：只拷最小集合（内网/私有仓库）**

```bash
# 以登录用户上传到 /app/astroman-src（只是临时源码目录，安装后可直接删除）
ssh relay.example.com 'sudo mkdir -p /app/astroman-src/deploy && \
  sudo chown -R "$(id -un)":"$(id -gn)" /app/astroman-src'
rsync -a relay relay.example.com:/app/astroman-src/
rsync -a deploy/install.sh deploy/install-relay.sh deploy/astroman-relay.service deploy/relay-ctl.sh \
  deploy/relay.example.json relay.example.com:/app/astroman-src/deploy/

ssh relay.example.com 'cd /app/astroman-src && sudo bash deploy/install.sh --open-firewall'
```

临时源码目录里 `relay/` 与 `deploy/` 必须同级（`deploy/install.sh` 靠这个相对路径找代码）；安装完成后代码已复制到 `/app/astroman/relay`，临时目录可删。`deploy/install.sh` 会自动探测公网 IP、装到 `/app/astroman`、输出连接信息，并把 `relay-ctl` 装进 PATH。

**方式 C：最小离线包（Release 附件直接下载，最省事）**

每次发版都会把最小离线包挂到 Release 附件：`astroman-relay.tar.gz` 是固定链接、始终指向最新版，需要锁版本时用 `astroman-relay-<版本号>.tar.gz`。包内是 `relay/` 与 `deploy/` 的最小集合，适合内网、私有仓库或访问不了 GitHub raw 的服务器：

```bash
# 1) 下载并校验（Linux 上把 shasum -a 256 -c 换成 sha256sum -c）
curl -fLO https://github.com/Wayward-GOU/AstroMan/releases/latest/download/astroman-relay.tar.gz
curl -fLO https://github.com/Wayward-GOU/AstroMan/releases/latest/download/astroman-relay.tar.gz.sha256
shasum -a 256 -c astroman-relay.tar.gz.sha256

# 2) 传到服务器（放哪个目录都行，装完可删）
scp astroman-relay.tar.gz relay.example.com:/tmp/

# 3) 解压后一条命令装完：自动探测公网 IP、装到 /app/astroman、启动并打印连接信息
ssh relay.example.com 'sudo mkdir -p /tmp/astroman-src && \
  sudo tar xzf /tmp/astroman-relay.tar.gz -C /tmp/astroman-src && \
  sudo bash /tmp/astroman-src/deploy/install.sh'
```

`deploy/install.sh` 是零参数入口，不需要记 `--domain` 或目录：自动用本机公网 IP 作为证书 SAN、装到 `/app/astroman`、服务以执行 `sudo` 的登录用户运行（不新建系统用户），结束时直接打印面板地址与令牌、证书指纹、组织密钥和一条 `astroman://` 加入串，整段复制发给施压机即可连接。

需要域名、换目录或放行防火墙时，把参数原样带上（默认不改主机防火墙）：

```bash
sudo bash deploy/install.sh --domain relay.example.com --open-firewall
sudo bash deploy/install.sh --dir /srv/astroman
```

装完 `relay-ctl` 已进 PATH：`relay-ctl handoff` 重新输出交付块，`relay-ctl info` 看面板与组织密钥，`relay-ctl status` 看服务与端口。

**一键卸载**：服务与全部文件都在 `/app/astroman`（代码、`relay.json`、证书、`org.key`、`data/`、`backup/`），删这个目录就等于删干净：

```bash
sudo bash deploy/uninstall.sh --yes              # 停服务 + 删除 /app/astroman（含数据与备份）
sudo bash deploy/uninstall.sh --yes --keep-data  # 只删服务与代码，保留 data/
```

装好后也可以直接 `sudo relay-ctl uninstall --purge --yes`；临时源码目录不再需要时 `rm -rf /tmp/astroman-src` 即可。

内网机器连 GitHub 也不通时，在仓库根目录本地打出同一份内容再上传：

```bash
COPYFILE_DISABLE=1 tar czf astroman-relay.tar.gz \
  --exclude='__pycache__' --exclude='*.pyc' \
  relay deploy/install.sh deploy/uninstall.sh deploy/install-relay.sh \
  deploy/astroman-relay.service deploy/relay-ctl.sh deploy/relay.example.json
```

**方式 D：本地模拟部署（macOS + OrbStack）**

不想先买服务器时，可在本机用 OrbStack 起一个带 systemd 的 Debian 容器，完整走一遍真实安装流程，并把 443/8443/9443 发布到本机，装完即可用桌面端直接连接：

```bash
bash deploy/local-sim.sh          # 一键创建 + 安装 + 输出完整交付块（面板/令牌/组织密钥/加入串）
bash deploy/local-sim.sh handoff  # 重新输出完整交付信息（含新加入串）
bash deploy/local-sim.sh info     # 再看一次面板地址/令牌/组织密钥
bash deploy/local-sim.sh join     # 再签发一条加入串
bash deploy/local-sim.sh status   # 服务状态 / 端口 / healthz / 指纹
bash deploy/local-sim.sh shell    # 进入模拟服务器
bash deploy/local-sim.sh clean    # 删除容器（加 --image 连镜像一起删）
```

- 容器内以 systemd 启动 `astroman-relay`，与真实服务器同一套 `install-relay.sh` + 单元文件，不是“假跑”。
- 443/8443/9443 只发布到 `127.0.0.1`，本机可直连，不对外暴露；面板走 HTTPS（自签证书）。
- 容器使用 privileged + systemd 并挂载 cgroup，仅用于本机模拟与演练，不要放在承载生产服务的宿主机上。
- 可在容器内继续演练 `relay-ctl backup / restore / upgrade`，命令与生产一致。
- 镜像首次准备需要几分钟（拉取 `debian:12` 并安装 systemd/python3），之后复用。

前置条件：Python ≥ 3.9（仅标准库）、`openssl`；`sqlite3` 可选（没有时 `relay-ctl backup` 会短暂停服复制）；443 由 systemd 单元的 `CAP_NET_BIND_SERVICE` 授予，8443 为高位端口无需特权，进程本身不必以 root 运行。部署完用 `sudo bash deploy/relay-ctl.sh check` 与 `status` 验证。

完整步骤见 [公网 relay 部署与运维](docs/relay-deployment.md) 与 [部署与完整操作手册](docs/relay-operations-manual.md)。

## 数据与隐私

- 所有数据保存在本机 SQLite；默认位置见 [开发与打包](docs/development.md#数据位置)
- 模型 API Key 使用 AES-256-GCM 加密后落库，列表只返回掩码
- 工具结果、日志导出、会话导出统一脱敏
- 无账号、无遥测上传；AI 请求只发送给你自己配置的模型服务
- 公网 relay 安全默认：不自动改主机防火墙；面板默认仅回环并可走 SSH 隧道；`relay-ctl info` 默认掩码，完整交付用 `handoff`；面板带 CSP / 防嵌套 / 认证失败限速；证书默认 365 天。完整检查表见 [relay 安全基线与运维检查表](docs/relay-security.md)

## 版本策略与升级

- 版本号遵循 SemVer：功能迭代走次版本号，修复走修订号，破坏性变更才动主版本。
- 数据库启动自动迁移，当前结构 v26；升级前建议在「设置 → 数据」做一次备份，迁移失败不会覆盖原库。
- 分布式主从协议为 v3：主从必须同版本，旧从节点会被主节点拒绝并提示升级；错误明细、心跳错误类型等新字段随 v3 一起生效。
- 安装包分标准 / 离线 / 便携 / 32 位与 macOS 通用包，覆盖安装保留数据；回退旧版前请先备份，旧版本无法打开更高版本的数据库。

## 质量与验证

| 门禁 | 命令 | 当前基线 |
|---|---|---|
| Rust 单测 | `cargo test --lib` | 573 例通过 |
| 前端单测 | `npm run test` | 484 例通过（46 个文件） |
| 类型检查 | `npx vue-tsc --noEmit` | 通过 |
| 格式与静态检查 | `cargo fmt --check --all`、`cargo clippy --all-targets -- -D warnings` | CI 同源 |
| 主题与对比度 | `npm run ui:check` | 24 套主题基线 |

> 数值随版本变化，以最新 CI 与本地运行结果为准；完整门禁说明见 [开发与打包](docs/development.md#测试与质量门禁)。

## 文档

| 文档 | 内容 |
|---|---|
| [快速开始](docs/quick-start.md) | 安装后第一个请求、环境变量、脚本、压测、AI |
| [完整功能清单](docs/features.md) | 按当前代码逐项列出的能力 |
| [系统兼容性](docs/compatibility.md) | Windows / macOS 下限、安装包差异、兼容矩阵、长稳回归 |
| [企业部署与交付](docs/enterprise.md) | 数据目录、policy.json、更新渠道与灰度、代码签名、离线安装、诊断包 |
| [公网 relay 部署与运维](docs/relay-deployment.md) | relay 服务端部署、证书指纹、配置、备份恢复、升级 drain、故障排查 |
| [公网联网操作说明（用户指导书）](docs/relay-online-operation-guide.md) | 从部署到出报告的七步全流程：主控连接、施压机接入、同意、隧道与排障 |
| [relay 控制与隧道协议](docs/relay-protocol.md) | 消息目录、字段、错误码、测试向量与握手时序 |
| [relay 安全基线与运维检查表](docs/relay-security.md) | 安全默认值、端口与防火墙、密钥与证书、面板加固、备份与事件处置 |
| [relay 完整操作手册](docs/relay-operations-manual.md) | 部署脚本、主控/施压机接入、日常运维、实机验证与修复记录 |
| [脚本 API](docs/script-api.md) | 前后置脚本对象、内置变量、加密示例 |
| [压测与报告](docs/load-testing.md) | 压测配置、指标、SLA、数据池轮换语义、变量来源、报告导出与对比 |
| [分布式压测优化方案](docs/cluster-optimization-plan.md) | 集群侧的优化清单与已落地项：从机资源采集、任务历史、采样节流、时钟复测 |
| [抓包](docs/capture.md) | 本机 / 手机 HTTPS 抓包、根证书、断点改包、Map Local / Remote、弱网、HAR / ZIP 导出与改参重发 |
| [记事本与待办](docs/notes-design.md) | 技术设计与交互约定：类型、视图、快速记录、提醒规则、截图识别与附件 |
| [自动化测试](docs/automated-testing.md) | 测试场景、Python 钩子、压测门禁、套件包与 CLI / CI |
| [离线工具箱](docs/toolbox.md) | 9 大类 92 个工具清单 |
| [航仔 AI Agent](docs/ai-agent.md) | 模型接入、工具、安全、预算与会话 |
| [开发与打包](docs/development.md) | 环境要求、开发启动、安装包构建、代码约定 |
| [常见问题](docs/faq.md) | 安装、构建、数据恢复、AI 与脚本 FAQ |
| [路线图](docs/roadmap.md) | 已交付能力与规划中方向 |
| [CHANGELOG](CHANGELOG.md) | 版本变更与问题修复记录，含各版本发布说明入口 |

## 路线图

已交付 M1–M17：请求调试、环境变量、历史、压测与报告、AI Agent、导入导出、品牌升级与双安装包、自动化测试与 CLI / CI、抓包分析（含断点 / 映射 / 弱网）、记事本与待办、压测计划中心与任务注册表、v1.1.2 的分布式压测二期（局域网发现 / 审批配对 / 能力分配 / 变量加密下发 / 池切片）与参数池 / Token 池（自定义列、Excel 导入、401 换条目与 HTTP 刷新），以及 v1.1.3 的分布式压测优化（采样裁剪 / 落库节流 / 通道背压 / 配对码限速 / 时钟漂移复测）、从机资源指标、主从历史记录与主节点渲染节流。
v1.1.5 完成请求页交互重做（图标化顶栏、实际请求页签）、请求体解析容错（单引号 / 全角 / 尾逗号 / 多行表单 / Raw 与 XML 格式化）、大响应分块渲染与请求体 / 上传体积上限、工具箱与请求区双向分栏拖拽、分布式节点机器卡片，并修正 macOS 句柄上限导致的并发预算塌陷。

v1.1.6 完成多接口合并压测（最多 20 个接口、按权重分发、共享 Token / 参数池、报告按接口汇总）、报告与导出改版（经典 HTML、完整时间轴与自动标签密度、应用内报告页布局）、局域网设备发现在线与邀请加入、并发预算与指标口径修正，并把航仔升级到 130 个工具（支持 `requestIds` / `requestWeights` 与 `format=classic`）。

v1.1.7 补齐按接口 QPS 曲线：多接口报告可在「全部接口（汇总）」与单个接口间切换，分布式按同秒把各节点接口 QPS 相加；报告详情页、标准 HTML、经典 HTML 与 Excel「接口采样」同口径。数据库升级到 v24（新增 `report_interface_samples`），主从协议仍为 v2，旧报告与旧节点均不影响使用。

v1.1.8 把计划迁移与多接口压测补全：计划导出包含全部接口的 Headers / Params / Body / 认证，导入时按「方法 + URL」重建接口；多接口计划按可用接口数判断能否运行，刷新 / 回填 / 分布式创建都能恢复完整接口清单。报告「按接口汇总」改用引擎终态统计，不再受 URL 归并影响；池切片新增加密能力标识，per-VU 定位在条目失效时保持同一全局身份；航仔升级到 147 个工具，新增在线设备与邀请、并发预算、Token 看板、自动捕获、接口 / 节点曲线、Excel 报告、池列管理与计划模板。

v1.1.9 让分布式压测开箱即用：Cookie 随加密环境包跨节点下发、环境包只带实际引用的变量，从节点不再依赖本机登录态；per-VU 池按节点窗口切片，多机不重复使用同一行账号；预检改走与压测一致的代理与证书，准备超时放宽到 30s，准备阶段不再被心跳误判失联；思考时间分布、预热曲线与 VU 起始抖动一并透传，`cluster_start` 支持多接口与计划内池绑定。本次重发补齐错误诊断：网络错误展开具体原因，HTTP 错误带状态短语与响应摘要，从节点错误明细按节点合并并标注施压节点；主从协议升级到 v3、数据库 v25（`report_errors` 新增节点列），抓包自动捕获默认关闭、域名 / 文件夹默认折叠；`cargo audit` 归零。收尾再补齐集群健壮性：任务结束即释放监听端口、预检期免心跳误判、从节点写通道断开即收尾、失联连接 65s 回收并落库、准备阶段锁粒度收敛，以及 TTFB / 时钟丢弃 / 状态码完整性的口径修正与邀请令牌绑定设备。

v2.0.0 把分布式压测扩到公网：新增独立 relay 服务端（TLS 控制面、隧道、运维面板）与桌面端公网接入，配套目标白名单（默认拒绝）、主控仅调度、调度审计与 relay 证书指纹信任、任务 journal、15 秒断线宽限与引擎级采样补发，报告写入 `transport / relayId / clockQuality` 并支持一键复制诊断；部署收敛为一条命令装到 `/app/astroman`、以执行 `sudo` 的登录用户运行且不再新建系统用户，每次发版附带 relay 最小离线包；抓包在 Windows 上补齐 PAC 按域名分流，CI 增加 macOS Rust 门禁。数据库升到 v26（新增集群审计 / 信任 relay / 任务 journal 三表），旧报告与旧计划保持可读。

规划中：链路编排 Flow、定时巡检与告警、分布式压测三期（计划级编排 / 断线重连 / 跨网段）、团队同步、Linux 桌面端。完整说明见 [路线图](docs/roadmap.md)。

## 参与贡献

- 提交前请先看 [开发与打包](docs/development.md)
- 提交前本地过一遍与 CI 同源的门禁：`npm run test`、`npm run build`、`cargo fmt --check --all`、`cargo clippy --all-targets -- -D warnings`、`cargo test --lib`；覆盖率门槛见 [测试与质量门禁](docs/development.md#测试与质量门禁)
- 新增 IPC 命令必须注册到 `src-tauri/src/lib.rs` 的 `generate_handler!`
- UI 变更请遵循现有设计令牌与 Ant Design Vue 组件规范（颜色只用 `--fm-*`，主题在 `src/stores/theme.ts`）
- Issue / PR 请附复现步骤、系统版本与截图

## License

[MIT](LICENSE) © AstroMan

---

> AstroMan — 发射每一次请求，探索服务的每一颗星球。
