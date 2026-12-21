# Changelog

## 版本索引

| 版本 | 日期 | 发布说明 |
|---|---|---|
| 2.0.4 | 2026-12-21 | [v2.0.4 发布说明](docs/release/release-v2.0.4.md) |
| 2.0.3 | 2026-12-18 | [v2.0.3 发布说明](docs/release/release-v2.0.3.md) |
| 2.0.2 | 2026-12-16 | [v2.0.2 发布说明](docs/release/release-v2.0.2.md) |
| 2.0.1 | 2026-12-14 | [v2.0.1 发布说明](docs/release/release-v2.0.1.md) |
| 2.0.0 | 2026-12-11 | [v2.0.0 发布说明](docs/release/release-v2.0.0.md) |
| 1.1.9 | 2026-12-11 | [v1.1.9 发布说明](docs/release/release-v1.1.9.md) |
| 1.1.8 | 2026-12-10 | [v1.1.8 发布说明](docs/release/release-v1.1.8.md) |
| 1.1.7 | 2026-11-27 | [v1.1.7 发布说明](docs/release/release-v1.1.7.md) |
| 1.1.6 | 2026-11-27 | [v1.1.6 发布说明](docs/release/release-v1.1.6.md) |
| 1.1.5 | 2026-11-25 | [v1.1.5 发布说明](docs/release/release-v1.1.5.md) |
| 1.1.4 | 2026-11-23 | [v1.1.4 发布说明](docs/release/release-v1.1.4.md) |
| 1.1.3 | 2026-11-22 | [v1.1.3 发布说明](docs/release/release-v1.1.3.md) |
| 1.1.2 | 2026-11-22 | [v1.1.2 发布说明](docs/release/release-v1.1.2.md) |
| 1.0.9 | 2026-11-04 | [v1.0.9 发布说明](docs/release/release-v1.0.9.md) |
| 1.0.8 | 2026-11-02 | [v1.0.8 发布说明](docs/release/release-v1.0.8.md) |

> 1.1.1 / 1.1.0 / 1.0.7 未单独出发布说明，变更见对应小节。

## 2.0.4 — 2026-12-21

发布说明：[v2.0.4 发布说明](docs/release/release-v2.0.4.md)

本版重构界面设计体系：先落地「棱镜」玻璃视觉与动效，再按 Postman / Apifox 的开发者工具定位收敛为专业扁平风格；保留原有 24 套主题并新增 `prism` 共 25 套全量适配；项目详情页与请求编辑页合并为统一工作区，移除独立的项目详情页。

### 视觉体系与主题

- 新增统一设计令牌（`src/design/glassTokens.ts`、`glass.css`、`motion.css`）：柔光画布、卡片高光棱、彩光底影与内圆角嵌套；随后整体收敛为中性灰画布、纯色卡片、1px 描边与扁平控件，去除糖果色与框中框。
- 25 套主题全量适配（原有 24 套 + 新增「棱镜」），亮 / 深色分别派生；设置页主题缩略图卡片重做，支持即时切换与持久化。
- 动效体系：1 秒棱镜开屏（`PrismSplash.vue`）、滑块水滴张力、详情 0.2 秒原位缩放、跨区域水滴飞行轨迹、数据呼吸弹性与任务完成微光反馈，尊重减少动效偏好。
- 重做请求编辑页与批量运行页：请求栏去嵌套边框、分段切换胶囊、面板扁平化；批量运行页改为运行控制台布局（进度环 / 结果环 / 配置区 / 执行详情）；工作台、设置页与航仔挂件同步适配。

### 项目与请求工作区合并

- `/project/:id` 与 `/request/:id?projectId=` 共用统一工作区：顶部为项目工具栏（项目信息与统计、AI 体检、导入 / 导出、Mock、契约、文档站、环境设置），左侧为接口树，选中接口后显示请求编辑区，无选中时显示空态引导。
- 删除 `src/views/Project.vue`；集合管理并入侧栏：新建子集合、重命名、删除集合与删除接口。接口树支持 Apifox 风格嵌套层级、展开状态持久化、搜索命中集合展示子树、目录悬停 `+` 新建接口。
- 侧栏顶部 `+` 菜单（新建接口 / 新建集合 / cURL 导入）与导入菜单（Postman / Apifox / HAR、OpenAPI / Swagger、Bruno 目录、cURL 命令）。
- 进入项目自动恢复上次打开的接口标签；关闭最后标签或删除当前接口后回到空态；修复同实例切换项目时侧栏接口列表串项目与环境不同步的问题。

### 工程与文档

- 版本同步至 2.0.4（`package.json`、`package-lock.json`、`tauri.conf.json`、`Cargo.toml` 与五个 workspace crate、`Cargo.lock`）。
- `.github/release-body.md` 仅保留 v2.0.4 本版本新增与改动；`release.yml` 的 `preflight` 增加 `npm ci`、前端单测、样式门禁、构建与发布说明文件校验，通过后再创建 Latest Release 并构建各平台产物。
- 更新 README、CHANGELOG、功能清单、路线图、文档索引并新增 `docs/release/release-v2.0.4.md`。
- 验证：`vue-tsc --noEmit`、`npm test`（50 文件 / 555 条）、`npm run ui:check`、`npm run build`、Playwright smoke（18 条）全部通过。

## 2.0.3 — 2026-12-18

发布说明：[v2.0.3 发布说明](docs/release/release-v2.0.3.md)

本版聚焦前端体验与工具箱升级：项目管理页与工具箱页对齐 Postman / Apifox 风格重做，主要页面统一视觉与信息层级；请求 Body JSON 增加宽松语法修复、大整数保真、实时体检与错误行列定位；页面状态与工具草稿按会话保留；离线工具箱扩充到 9 分类 98 个工具，并移除 Token 看板及相关后端命令。

### 界面与交互

- 项目管理页与离线工具箱页重做：项目概览、分类导航、自定义接口列表 / 工具卡片、`/` 快捷键搜索、最近使用与收藏快捷面板；保留 `?tool=<id>` 深链与原有快捷操作。
- 批量运行、自动化测试、抓包、数据池、压测计划、报告列表、历史记录、AI 用量 / 日志等页面统一视觉；自动化测试新增执行流程图、用例顺序调整与依赖风险提示。
- 新增统一脚本输出面板（`ScriptOutputPanel.vue`）与日志查看组件（`CodeLogViewer.vue`）：环境 / 前置 / 后置日志、断言、运行时变量集中展示；请求未发出时也展示脚本错误；批量运行结果与运行详情复用。
- 页面状态保留：路由级 keep-alive + `usePageState` / `usePageActive` / `useToolDraft` 持久化筛选、分页、选中项、表单草稿与工具输入；失活时暂停定时器与轮询。

### 请求 Body JSON

- 宽松解析支持缺少逗号、中文无引号属性名、无引号字符串、NBSP / 零宽字符、非标准数字与 Python 字面量；逗号写在下一行按合法 JSON 处理；连续多余逗号按尾逗号处理。
- 大整数掩码保护后原样还原，19 位裸整数格式化不丢精度；`bigNumber` 不再混入非标准写法提示。
- 实时体检状态胶囊（合法 / 可自动修复 / 语法错误）、宽松修复说明与「立即修复」、错误行列提示与「定位到第 N 行」、错误行标红；Worker 异常 / 超时自动退回主线程重试。
- 编辑器高亮扩展到单引号字符串、宽松数字、中文属性名与 `True / None`。

### 离线工具箱

- 工具总数 93 → 98：新增数据工厂（JSON 模板造数、字段名自动填充、批量手机号 / 身份证 / 银行卡，JSON / JSON Lines / CSV）、cURL 转代码（Fetch / Axios / Python / Go）、chmod 权限换算、JSON 生成 Python / Kotlin / Swift 实体类。
- 修复 RC4、人民币大写、进制、颜色、日期 ISO 解析、XML / YAML / CSV、MyBatis、格式化器、Markdown 任务列表、二维码、文件哈希与工作台异步竞态等缺陷。
- 工具箱输入按工具缓存；工具箱页搜索、分类导航、快捷面板与卡片重做。

### 移除与工程

- 移除 Token 看板页面、相关 AI 工具、抓包侧 LLM 记账及对应后端命令与类型。
- 文档目录按用途重组（入门 / 指南 / 部署 / 开发 / 设计 / 报告 / 发布）并新增索引；同步 README、路线图与 skills。
- 验证：`vue-tsc`、`npm test`（50 文件 / 555 条）、`ui:check`、`npm run build`、Playwright smoke（18 条）全部通过；`release.yml` 新增发布说明版本校验并显式标记 Latest。

## 2.0.2 — 2026-12-16（重发）

发布说明：[v2.0.2 发布说明](docs/release/release-v2.0.2.md)

### 重发说明（2026-12-16）

版本号仍为 v2.0.2，本次覆盖重发补充施压机利用率、协议偏好、自动饱和、集群并发与稳定性改动；应用内更新按版本号比较，不会提示同版本更新，需重新下载安装包覆盖安装。初版的 crate 拆分、通用包与 Release 自动分发内容见本节后续小节。

- **单机施压利用率**：agent 启动提升文件描述符上限，systemd / launchd / Docker 示例设置 `LimitNOFILE=100000`；无模板 / 无池请求预构建静态请求，状态码与 URL 聚合改为原子计数 + 线程缓存；从节点整机指标改为 2 秒刷新缓存。
- **协议与自动饱和**：`StressConfig.protocol` 支持 auto / http1 / http2，HTTP/2 下剔除连接级头；单机阶梯模式支持自动饱和（2 倍递增，连续两档 QPS 增幅不足 5% 或单档错误率超过 5% 自动停止）；分布式明确拒绝自动饱和。
- **集群与通用包**：配对阶段支持按每节点并发换算总并发（`cluster_master_set_total`），配置下发后锁定；池分片 v4 起强制加密并按 256 KB 分块下发，单节点上限 16 MB，旧节点不支持加密时明确失败；通用包新增预算参数 / 环境变量及安装脚本写入服务环境；默认自动接受邀请，修复无 Tokio 上下文时派发任务导致的闪退。
- **航仔与文档**：新增 `cluster_set_total` 工具、协议 / 自动饱和参数校验和提示词；工具数更新为 148（135 业务 + 12 工具箱 + `tool_search`），集群域 23 个；同步 README、路线图、quick-start、部署文档、压测文档与相关 skill。
- **Windows Defender 误报修复**：移除包内 `start.bat` 与 oneclick 脚本中的隐藏 PowerShell 监视器（编码命令 + 隐藏进程 + 递归删除），避免被启发式误报为 `HEUR:Trojan/Vei.la`；直接运行包内 `start.bat` 保留目录，oneclick 正常退出后再清理，残留用 `--exit`；处理步骤见 `docs/deployment/agent-deployment.md`「Windows Defender 误报处理」。

本版完成通用压测包（astroman-agent）的独立拆分与「下载即启动」交付：把 `proto / engine / cluster / agent` 拆为独立 workspace crate，通用包二进制不再依赖 Tauri / GTK / WebKit；Release 在 tag 发布时自动打出三端解压即启动包并可选同步到服务器 `/app/astroman` 统一分发，同时补齐操作手册、版本同步与 CI 门禁。

- **核心 crate 拆分**：新增 `astroman-proto`、`astroman-engine`、`astroman-cluster`、`astroman-agent` 四个 workspace crate；`EngineHost` / `ClusterState` / `ClusterApp` 解耦桌面宿主；桌面端通过 `TauriHost` 与 `pub use` 兼容层保持原模块路径与行为。
- **无 GUI 依赖**：Linux 构建通用包只需 Rust + `pkg-config` + `libssl-dev`，不再安装/链接 GTK、WebKit 或前端依赖；CI 执行 `ldd` 断言无图形库依赖并检查依赖树无 `tauri`。
- **通用包一键启动**：新增 `astroman-agent up`；包内提供 `start.sh` / `start.bat` / `README.txt`；首次运行自动生成 `agent.json` 与 `data/`，升级不覆盖已有配置、令牌与数据；支持局域网在线池、配对码/审批加入、relay 常驻与一次性任务码；配置 `logLevel` 生效。
- **Release 自动打包与分发**：`v*` tag 自动产出 Linux x86_64、macOS universal、Windows x86_64 三端包（版本化 + 固定最新别名 + `.sha256` + `manifest.json`）；macOS `lipo` 后重新 ad-hoc 签名并校验；打包后解压自检 `start.sh --help`；`agent_manifest` 上传安装脚本；新增 `agent_dist` 校验全部 sha256、上传 `agent-dist` artifact，并在配置 `AGENT_DIST_SSH_HOST` / `AGENT_DIST_SSH_KEY` 后自动同步到服务器 `/app/astroman`（`AGENT_DIST_PATH` 可覆盖）；新增 `deploy/agent/publish-dist.sh` 支持内网发布。
- **修复与门禁**：`sync-version.mjs` 覆盖全部 workspace crate 版本，防止包名与二进制版本漂移；CI 修复 shell 语法检查并新增启动模板冒烟；修正 README 运行库说明、安装脚本帮助与 Windows ARM64 提示；`.gitignore` 修正 `docs/release/` 被误忽略。
- **文档**：重写 `docs/deployment/agent-deployment.md`（各终端一条命令、服务器发布配置、Nginx 示例、平台矩阵、排障），同步更新 `README.md`、`docs/guides/roadmap.md` 与通用包技术方案。

## 2.0.1 — 2026-12-14

发布说明：[v2.0.1 发布说明](docs/release/release-v2.0.1.md)

本版不改变压测协议与运行方式，重点是三件事：把公网 relay 运维面板补到企业可用（Prometheus 指标、审计服务端检索、票据批量撤销与 CSV、在线主控来源、磁盘告警、面板会话 + TOTP 二次因子），给分布式压测补上节点身份与追溯（从节点上报系统 / 版本 / 内网 IP / 设备指纹，节点详情抽屉与报告导出同口径，数据库升到 v27），以及让 relay 部署适配自定义端口与 CentOS 7（三端口可配、`relay-ctl` 读实际端口、`PYTHON_BIN` 与 OpenSSL 1.0.2 兼容）。同时修正面板异步动作失效、注册表并发读取、样式令牌与 CI 门禁。

### 重发补丁：分布式压测与公网 relay 企业级加固

同一 tag 的第二次构建，只列本次构建相对初版的改动；初版内容见本节后续小节。

- **局域网自动开始**：新增自动开始看门狗（就绪后自动下发、全部就绪后自动开跑，带倒计时与重新计时）；计划绑定参数 / Token 池时自动停手并提示人工确认。
- **主节点仅调度**：`master_participates=false` 时主节点不跑本地引擎、不占并发、不进报告节点，结算也不等它。
- **采样上界与合并**：运行期单节点最多 3600 条，超出后合并最旧两秒（总量与直方图不丢），合并落库后回落到 300 条诊断窗口，长任务内存有明确上界；断线重连后按秒去重。
- **准备在途预算**：池切片按「已下发未回执」字节预算（256MB）串行化下发，`PrepareAck` 释放名额，`SETUP_TIMEOUT` 兜底。
- **快照 `seq`**：快照单调自增，前端丢弃迟到旧快照，长任务不再整页重绘。
- **连接与心跳**：集群端口按 `MAX_NODES + 16` 限制并发连接；心跳按 `(org_id, device_id)` 定位，同名设备不串状态。
- **`done` 帧预算**：按 7MB 裁剪（错误样例保留 20 条 → URL 统计 → 池统计），避免超限断连把报告标成「不完整」。
- **公网断线重连**：主节点签发 `resumeToken` + 连接代数，旧连接的迟到断开被忽略；断线先进入 `wanGraceSec` 宽限，到期才判失联；重连次数与去重起点记入节点详情。
- **隧道可靠性**：配对看门狗回收半开隧道；写缓冲前置判定 + `drain` 超时防止对端零窗口挂死；曾接通的隧道断开后自动续签票据（每任务每设备最多 3 次），未接通向主控回报原因。
- **生命周期级联**：任务关闭 / 过期 / 熔断、设备吊销同步关闭隧道；已吊销设备无法用新票据重新登记。
- **邀请一致性**：票据发放失败时邀请回滚为待响应并释放设备，主控只在票据签发成功后收到「已接受」。
- **relay 安全与限速**：匿名建组织按来源限速；PBKDF2（建组织与 `org.rotate`）移入线程池，口令轮换不再阻塞事件循环；单连接 50 条/秒、认证失败 10 次/分钟、超长行与畸形 JSON 有明确错误码；心跳 / 认证失败 / 来源限速表按分钟淘汰。
- **relay 存储**：写连接 `busy_timeout`，面板审计检索走只读连接；任务 30 天 / 邀请 7 天 / 审计 90 天分层清理，审计哈希链逐条可校验。
- **面板会话**：新增 `adminSessionIdleMinutes`（默认 30 分钟，0 关闭），会话绑定来源 IP；失败登录表按来源淘汰；面板连接 30s socket 超时。
- **修复**：面板任务页始终为空（任务管理器同名属性覆盖 `/api/jobs` provider 方法）。
- **桌面端**：报告跟随 `retentionDays` 与请求历史同口径清理；启动按空闲页阈值（约 8MB）自动 VACUUM。
- **文档与测试**：relay 五篇文档与 `relay.example.json` 同步会话空闲、连接上限、邀请回滚与容量建议；回归基线 Rust 573 / relay 200 / 前端 484，并新增会话空闲与来源绑定、邀请回滚、面板任务列表用例。



### relay 部署：自定义端口与 CentOS 兼容

- 安装脚本新增 `--control-port` / `--tunnel-port` / `--admin-port`，初始化生成的 `publicUrl` 跟随控制面端口；`handoff` / `join` 未显式指定时读取 `relay.json` 的 `listen.tunnel`，避免自定义端口后加入串仍指向 443/8443。
- `relay-ctl status` 改为从 `relay.json` 读取控制面、隧道面、面板端口做监听检查与健康检查，不再写死 `443/8443/9443`；`relay-ctl` 支持 `--dir` 自定义安装目录（解析软链与脚本目录，不再固定 `/app/astroman`）。
- 安装器支持 `PYTHON_BIN` 指定 3.9+ 解释器，并把实际路径写入 systemd 单元与 `.python`；修复 CentOS 7 / conda / pyenv 环境因 `/usr/bin/python3` 版本过低导致的启动失败；修正单元 `Documentation` 地址。
- 证书生成改用临时 OpenSSL 配置写扩展项，兼容 CentOS 7 自带的 OpenSSL 1.0.2（不再依赖 `-addext`）。
- README 的方式 A 改为「本地下载 → 上传压缩包 → 服务器解压安装」，明确没有域名时直接用公网 IP；补充 CentOS 7 的 Python / systemd 限制与自定义端口示例。
- relay 离线包纳入部署、运维、联网、安全、协议五篇文档，服务器无外网也能查操作说明。
- 部署文档补充端口规划、自定义端口安装与防火墙示例；运维手册、联网指导、安全基线与 relay skill 同步。

### 分布式压测节点身份与追溯

- 从节点加入时上报节点身份与配置 `NodeFacts`：主机名、操作系统与版本、CPU 架构、AstroMan 版本、非回环 IP、设备指纹、文件句柄上限与并发预算；旧节点缺省不报，界面显示「未上报」，不做推断，新旧节点仍可混跑。
- 集群页新增「节点详情」抽屉：卡片整卡与表格节点名都可点开，集中展示身份信息、算力与分配、运行资源、链路与时钟、采集健康与调度时间线；设备指纹 / 内网 IP 点击可复制。
- 节点卡片与表格新增「系统 / 版本」「链路」：公网节点不再显示 `127.0.0.1`，改显真实内网 IP，并标记「公网 · relayId」。
- 从节点页面新增「主节点信息」：名称、系统 / 架构、内网 IP、软件版本、配置与设备号，解决「我连的是谁」。
- 历史任务节点表、报告页、HTML / Excel 导出与一键诊断包都补上「系统 / 版本」「链路」；HTML 集群区块补「传输方式」「时钟质量」，公网任务在报告头标注 relay 与 relayId，旧报告统一显示「未上报」。
- 数据库升到 v27：`cluster_workers` 新增 `device_id` / `facts_json` / `transport` / `relay_id` 四列，启动自动补列，旧任务、旧报告与旧节点保持可读。
- 修正节点详情抽屉与集群页新增样式里的未定义 CSS 变量（`--text-*` / `--brand` / `--fm-accent`）与字面色值，改用设计令牌，保证浅色主题下文字对比度与全站一致。
- 航仔的集群节点摘要同步「系统 / 版本 / 内网 IP / 设备指纹 / 链路」，可直接回答节点系统与公网中转问题；`docs/guides/load-testing.md` 补集群排障对照表，`docs/development/development.md` 补 relay 门禁命令。

### 公网 relay 运维面板

- 新增 Prometheus 文本指标 `GET /metrics`（`text/plain; version=0.0.4`，与面板共用 Bearer token）：指标名里的 `.` 转 `_`、同名只声明一次 `TYPE`、非数字值跳过，并附 `relay_uptime_seconds`；`scrape_config` 示例见部署文档 §15.1。
- 审计改为服务端检索 + 游标分页：`GET /api/audit?limit&before&kind&org&device&job&q&since&until` 返回 `{items, nextBefore}`，面板新增事件筛选、「加载更多（更早）」与「检索」按钮，搜索覆盖全量历史而不是已加载的一页；旧 provider 仍按数组返回，前端自动兼容。
- 修复设备 / 审计搜索框每输入一个字符就失焦：重绘后恢复焦点与光标位置。
- 修复面板破坏性操作无效：吊销组织 / 中止任务 / 强制下线此前是同步调用 `async def`，协程从未执行却返回 200；现通过 `run_coroutine_threadsafe` 调度回 relay 事件循环，成功后写审计，目标不存在返回 404。
- 面板新增「票据」页：列出各组织的登记票据（已用 / 上限、过期时间、可用 / 已用尽 / 已过期 / 已撤销），可按 ticketId 撤销泄露票据；对应 `GET /api/tickets`、`POST /api/tickets/{id}/revoke`。
- 概览新增数据目录磁盘监控与主机告警条：CPU / 内存 ≥ 90%、磁盘 ≥ 85% 首屏提示（≥ 95% 标红）；`/api/overview` 新增 `alerts` 与 `host.diskUsedMb|diskTotalMb|diskUsedPct`，便于提前发现 SQLite / WAL 写满。
- 面板任一接口失败会在状态栏列出失败路径，不再把 500 当成「没有数据」。
- `DeviceRegistry` 的字典操作统一加锁：面板线程读快照与事件循环线程注册 / 注销并发时不再偶发 `RuntimeError`。
- 认证失败限速记录增加来源 IP 上限（512 个），避免被随机 IP 撑大内存；面板支持 HEAD 请求，`/healthz` 可直接用于探针。
- 面板设备页 / 票据页新增「导出 CSV」：导出当前筛选结果，带 UTF-8 BOM（Excel 直接打开中文不乱码），单元格统一转义并防公式注入。
- 票据支持批量撤销：勾选（含全选）后二次确认，走 `POST /api/tickets/revoke`（`{"ids": [...]}`，去重、单次 ≤ 100），逐张写 `ticket.revoked` 审计，返回 `{requested, revoked, missing}`。
- 组织页新增「在线主控连接」表：列出组织、主控名称、来源 IP、连接 ID 与在线时长，对应 `GET /api/masters`；来源 IP 为 relay 看到的 TCP 对端地址，反向代理 / NAT 后为代理地址。
- 面板登录改为短期会话 + 可选二次因子：`POST /api/session` 用 `adminToken`（启用 `adminTotpSecret` 时还需 6 位 TOTP 动态码）换取默认 12 小时的会话令牌（`adminSessionTtlHours` 可调，只存内存与 SHA-256，relay 重启即失效），`POST /api/logout` 注销；面板顶栏显示会话剩余时间，401 区分 `session_expired` / `session_required` / `token_expired` 并自动回到登录页。
- 新增 TOTP 实现 `relay/totp.py`（RFC 6238，±1 个 30 秒窗口、同一步动态码防重放）与 `python3 -m relay --gen-2fa` / `relay-ctl 2fa` 生成密钥与 otpauth 链接；启用后 `/api/*` 只接受会话令牌，长期令牌仅保留 `/metrics` 抓取用途。
- `adminTokenExpiresAt` 支持长期令牌绝对过期；`relay-ctl info` 显示令牌有效期与二次因子状态，`handoff` 标注是否启用 2FA。

### 验证

- relay 单测 190 项通过，新增用例覆盖初始化 `publicUrl` 跟随控制面端口、`handoff/join` 默认隧道端口读取配置。
- `python3 -m compileall relay tools`、`bash -n deploy/*.sh`、`git diff --check` 与文档相对链接检查全部通过。
- 冒烟：自定义端口（18443 / 18444 / 19443）初始化、`relay-ctl` 软链后端口识别与健康检查符合预期；证书 SAN 在 OpenSSL 1.0.2 写法下 IP / DNS 均正确。

## 2.0.0 — 2026-12-11

发布说明：[v2.0.0 发布说明](docs/release/release-v2.0.0.md)

本版把分布式压测从局域网搬到公网：新增独立 relay 服务端（TLS 控制面、隧道、运维面板）与桌面端公网集群接入，配套目标白名单、主控仅调度、调度审计与 relay 指纹信任、任务 journal、断线宽限与引擎级采样补发；部署收敛为一条命令装到 `/app/astroman`、以执行 `sudo` 的登录用户运行且不再新建系统用户，每次发版附带 relay 最小离线包；抓包在 Windows 上补齐 PAC 按域名分流，CI 增加 macOS Rust 门禁。数据库升到 v26（新增集群审计、信任 relay、任务 journal 三表，启动自动创建），主从协议为 v3，主从节点需同版本；旧报告、旧计划保持可读。

### 公网 relay 服务端

- 新增独立 Python 服务端 `relay/`：运行期只用标准库，不需要 Node / Rust，也不必构建；`python3 -m relay` 即启动，代码、`relay.json`、证书与 `org.key` 都在安装目录，数据落 SQLite。
- 控制面走 TLS + 组织密钥：13 条业务命令（`org.register`、`org.ticket.create|list|revoke`、`agent.enroll`、`agents.list`、`job.create|invite|cancel_invites|resume|close`、`invite.respond`、`agent.heartbeat`）加 `ping`，字段、错误码与握手样例见 `relay/CONTRACT.md` 与 `docs/deployment/relay-protocol.md`。
- 隧道中转：主控与施压机各自连到 relay，按票据配对后双向转发字节；票据带 TTL 与续签、配对看门狗、`drain` 排空（升级时先停新连接，等存量隧道退出）。
- 设备注册与邀请：接入需组织密钥签发的 enroll 票据（默认 24 小时），邀请逐条签发并落库，单组织默认每分钟最多 60 条，配额与 TTL 可在 `relay.json` 调整。
- 桌面端新增「公网接入 / 公网设备池」页面与 relay 客户端（`src-tauri/src/services/cluster/relay/`）：填地址、证书指纹与组织密钥，即可把局域网集群扩到跨网段。

### 运维面板与一键部署

- 公网 relay 零参数一条命令：`bootstrap-relay.sh` 自动探测公网 IP 作为证书 SAN、生成组织密钥与面板令牌，结束直接输出完整交付块并签发 1 张 24 小时加入串；**安全默认不修改主机防火墙**，需要时显式 `--open-firewall`；`--panel-public`、`--no-join` 可按需开启。
- 新增 `relay-ctl info|join|org-key|panel`：随时查看面板地址/令牌/指纹/组织密钥/组织 ID、补签发加入串、轮换组织密钥、查看面板访问方式；安装与恢复流程同步纳入 `org.key`。
- 新增 `relay-ctl handoff`：一次性输出中转地址、组织密钥、证书指纹、面板地址/令牌与加入串的完整交付块，安装结束直接打印，整段复制即可转发；`start/restart` 也会打印面板与组织信息。
- 本地模拟 `local-sim.sh` 默认把 443/8443/9443 发布到 `127.0.0.1`，装完即可用桌面端直连；新增 `handoff` / `info` / `join` 动作。
- 公网设备池与公网接入页重排：连接、任务、票据、接入表单统一网格与控件高度，补三步引导、元信息标签与响应式折行，修复字段错位和按钮挤压。
- 运维面板重做：概览新增在线设备/隧道 15 分钟趋势、配额与错误计数；设备页补齐 CPU/内存/RTT/版本/允许邀请/能力位，支持筛选、排序与详情抽屉（含单机资源曲线）；任务页按任务聚合邀请结果与隧道双向字节；新增指标页；审计支持事件/关键字筛选、条数切换与 JSONL 导出，自动刷新可选 5/15/30 秒。
- 服务端新增 5 秒环形采样与 `/api/history`、`/api/invites`、`/api/tunnel-stats`；设备接口不再丢失心跳里的资源字段。

### 报告与诊断

- 集群报告新增 `transport` / `relayId` / `clockQuality` 三个元数据：公网任务在报告备注中写明「经公网 relay 中转（relayId=…）」，事后可与局域网任务区分。
- 时钟质量按最差从节点的不确定度给出 good / warn / poor / unknown，报告与排障口径一致。
- 节点新增调度时间线：记录接入、下发配置、目标预检、就绪、开跑、首条采样、结束、失联、中止、拒绝，最多保留 24 条。
- 主节点页新增「时间线」抽屉与「复制诊断」按钮：诊断包包含任务、节点、时间线与 relay 状态，脱敏后可直接贴给排障人员；公网任务标题旁显示「公网 · relayId」。

### 公网治理与稳定性

- **目标白名单（默认拒绝）**：公网任务必须先登记允许压测的域名 / `*.` 后缀 / IP / IPv4 CIDR / 端口；白名单为空时全部拒绝，避免被当成压测跳板。
- **主控仅调度模式**：创建任务时可关闭「本机参与施压」，主控只负责调度与合并，不占并发、不进报告节点。
- **调度审计与信任 relay**：主控新增 `cluster_audit`，记录任务创建/准备/开跑/中止/关闭、邀请、白名单与信任变更；首次连接固化 relay 证书指纹，变化直接拒绝并提供「重置信任」。
- **任务 journal**：新增 `cluster_job_journal` 保存任务状态与节点游标，异常退出后启动标记 `interrupted`，仍可核对收到多少采样。
- **公网断线宽限**：relay 任务节点断线先进入「重连中」并显示倒计时（默认 15 秒，可配），到期未回才判失联。局域网行为不变。
- **引擎级采样补发**：断线期间施压机本机引擎继续运行，采样进本地环形缓冲（900 秒）；relay 监测到隧道断开后自动续签票据（每设备最多 3 次），主控收到票据自动重拨，从节点带 `resumeToken` 重连并补发缺口，主控按 elapsed 秒去重，断线不再留下报表缺段。
- **协议测试向量**：新增 `protocol/vectors/control.json`，Python 与 Rust 共读同一份字段/错误码/握手样例，任一侧漂移即测试失败。
- **relay 主机自监控**：面板概览新增主机 CPU、内存、网卡速率三张卡（Linux 读 `/proc`，其他平台显示 —）。
- 数据库版本升到 v26（新增三张表，启动自动创建，旧库无需手工处理）。

### 加入流程简化

- 主控连接参数（地址、指纹、组织密钥）加密持久化，进入页面自动连接，断线后 8 秒节流重连；组织密钥可一键清除。
- 公网任务卡新增「一键开局」：用首个配对任务创建公网任务并立即邀请全部空闲设备。
- 施压机粘贴 `astroman://` 加入串后自动解析并接入；设备令牌加密保存，应用重启或断线后自动恢复在线。
- 施压机新增「自动接受邀请」与「断线自动重连」开关：自动接受默认关闭以保留本机逐台确认，批量施压机可一键开启。

### 部署口径变更（2026-12-11）

- 安装目录统一为 `/app/astroman`：代码、`relay.json`、证书与 `org.key` 都在此；数据在 `/app/astroman/data`（0700），备份在 `/app/astroman/backup`；可用 `--dir` / `--data-dir` 自定义。
- 不再创建 `astroman` 系统用户：服务以执行 `sudo` 的登录用户运行（直接 root 登录则为 root，可用 `ASTROMAN_RELAY_USER` 指定已有用户）；443 由 systemd `CAP_NET_BIND_SERVICE` 授予，进程不提升为 root。
- 安装脚本按实际目录与用户渲染 systemd 单元（`User=` / `Group=` / `WorkingDirectory` / `ExecStart` / `ReadWritePaths`），`relay-ctl` 改从单元读取运行用户，备份 / 恢复 / runuser 不再硬编码 `astroman`。
- Docker 镜像、`relay.example.json` 与 `relay/init.py` 示例路径同步为 `/app/astroman`；OrbStack `local-sim.sh up` 实装验证通过（systemd active、443/8443/9443 监听、`/healthz` 返回 ok）。
- 兼容说明：本版本为 relay 首次对外发布，无需迁移；旧路径 `/opt/astroman-relay` 与 `astroman` 用户只存在于部署 / 运维文档的历史排障记录中，已标注「当时版本」。
- 新增运维 skill `astroman-relay-ops`（目录与运行用户口径、部署变更流程、排障对照）；`astroman-build-release` 发版门禁加入「部署改动需 `local-sim` 实装验证」。
- 每次发版在 Release 附件生成最小离线包 `astroman-relay.tar.gz`（含 `relay/` 与安装所需的 `deploy/` 最小集合），另附固定版本 `astroman-relay-<版本号>.tar.gz` 与 SHA-256 校验文件；内网 / 私有仓库可直接下载安装，不必再本地打包。
- 离线包改为「一个压缩包、一条命令」：上传 `astroman-relay.tar.gz` 后直接解压到 `/app/astroman`，执行 `sudo bash /app/astroman/deploy/install.sh` 即完成安装（源码已在安装目录时跳过复制）。入口自动探测公网 IP 作为证书 SAN、启动 systemd、打印面板/令牌/指纹/组织密钥/加入串，并把 `relay-ctl` 放进 PATH；`--domain` / `--dir` / `--open-firewall` 等参数原样透传。装完代码、配置、证书、`org.key`、`data/`、`backup/`、`deploy/` 全在 `/app/astroman` 内。
- 新增一键卸载 `deploy/uninstall.sh`：`sudo bash /app/astroman/deploy/uninstall.sh --yes` 停服务、删 systemd 单元与 `/app/astroman`（代码、配置、证书、`data/`、`backup/` 都在此目录），`--keep-data` 只删服务保留数据；`relay-ctl uninstall` 同步清理 `/usr/local/bin/relay-ctl` 软链并提示自定义备份目录。离线包同时去掉 `relay/tests`，只保留运行所需文件。

### 平台支持（Windows / macOS）

- Windows 的自动捕获补上 PAC 按域名分流：写当前用户 `AutoConfigURL` 并临时关闭 WPAD 自动检测与全局代理，只把模型接口域名指向本机，停止 / 退出后按备份还原原 PAC 与代理设置；此前 Windows 只能退化为全局代理。
- CI 新增 macOS Rust 门禁（clippy + `cargo test --lib`，含 universal sidecar 准备），macOS 专属代码不再只在打 tag 发版时才编译。
- CI 的 relay job 增加最小离线包结构校验，发版前就能发现包内缺 `relay/` 或 `deploy/` 的问题。

### 文档

- README 新增「relay 服务端部署（只拉必要文件）」四种方式（引导脚本 / 最小集合 / Release 离线包 / 本地模拟）与公网 relay 能力、安全默认说明；`docs/guides/roadmap.md` 记录 M17，新增 `docs/release/release-v2.0.0.md` 与运维 skill，`release.yml` 的发版说明改为只写本版内容。

## 1.1.9 — 2026-12-11

发布说明：[v1.1.9 发布说明](docs/release/release-v1.1.9.md)

本版专注「分布式压测开箱即用」：把配置下发链路（变量 / 密钥 / Cookie / 数据池）补全，修正准备阶段的超时与失联误判，让从节点的预检与真实请求走同一条代理与证书路径；同时透传思考时间、预热曲线与 VU 起始抖动，`cluster_start` 支持多接口与计划内池绑定。本次重发补齐错误诊断与长任务稳定性，收尾补齐终态端口释放、预检误判、失联落库与合并口径；数据库为 v25，主从协议为 v3，主从节点需同版本；旧报告、旧计划保持可读。

### 分布式下发链路

- Cookie 跨节点下发：主节点按本次实际请求渲染 URL 后取对应 Cookie，随加密环境包一并下发，从节点不再需要本机登录态；接口明确设置的 `Cookie` Header 仍优先。
- 环境包按需下发：只包含配置实际引用的变量与密钥，不再把整个环境的变量值全部传给从节点；变量体检与下发摘要按同一口径统计。
- per-VU 池切片改为按节点窗口切分：权重或并发不同的节点拿到互不重叠的全局 VU 区间，不会多机重复使用同一行账号；`per_request` / `random` 仍按节点紧凑轮换。
- 池数据一次加载：同一轮准备只读一次池，节点间复用，避免多节点反复解析大池。
- 代理 / 证书感知预检：从节点用与压测相同的客户端（含系统代理、自定义证书）做 HEAD → GET 探测，预检失败会带出具体原因，不再出现「预检通过但请求全失败」。
- 准备阶段超时从 15s 放宽到 30s，覆盖大池加密切片与代理预检；节点全部掉线时立即失败，不再空等。

### 分布式稳定性

- 准备阶段不再按心跳判定失联（大池解析期间不再被误判），失联判定仍覆盖运行期。
- 从节点缺少同名环境时改用主节点下发的值继续执行，不再直接失败。
- 单接口任务与 AI `cluster_start` 同样补发接口认证配置，修复部分节点请求全部 401 的问题。
- 变量体检识别池注入变量并校验池可用性；`{{pool:NAME}}` 占位符支持运行期取值。
- 节点卡片新增集群总并发：显示「分配值 / 集群值」，一眼看出本节点在集群中的占比。

### 思考时间与预热

- 透传思考时间分布模式（固定 / 均匀 / 正态），从节点按主节点配置执行，不再统一退化为固定值。
- 透传预热曲线与 VU 起始抖动，阶梯与 ramp-up 在多机上按同一时间轴起跑。
- 开环限速在创建页明确提示「按节点生效」，报告中的达成率按节点数合计计算。

### AI 与报告

- `cluster_start` 支持 `requestIds` / `requestWeights` 多接口与计划内池绑定，AI 可直接发起多接口集群任务。
- 经典 HTML 报告保留 Token 池 / 参数池统计，日期单行展示，时间轴 45°、横轴中等密度自动换挡，耗时 Top10 接口地址单行不折断，并补从节点多接口计划展示。

### 错误诊断与长任务稳定性（重发补充）

- 网络错误展开完整 `reqwest` 错误链：DNS、连接拒绝、连接重置、超时、TLS 失败分别给出具体原因和目标地址，不再只有 `NETWORK` / `CONNECT`。
- HTTP 4xx / 5xx 错误附带状态短语与单行响应体摘要；经典报告保持现有「错误测试地址详情」版式，只展示更具体的错误信息。
- 从节点随 `Done` 回传错误明细，报告按节点分配 500 条额度并标注「施压节点」；错误样例按接口分层，避免单个高频接口占满。
- 心跳携带累计错误类型，失联节点也能补全类型分布；`Done` 改为带超时等待，避免关键结果被队列丢弃。
- 修正长任务报告只覆盖最后 300 秒的问题；采集健康度改用累计计数，任务结束后不再误报丢失。
- 抓包自动捕获默认关闭，启动应用不再自动接管系统代理；抓包域名 / 文件夹默认折叠。

### 集群健壮性与统计口径（收尾）

- 任务正常完成后统一收尾：发出最后一帧采样后立即释放监听端口与 accept / watchdog，配对码同步失效。此前只有中止或手动关闭才释放，连续跑多个任务端口会不断漂移。
- 预检阶段不再按心跳判失联：预检最长 10s、心跳阈值 6s，慢目标或高延迟代理会把正在预检的节点误判为掉线并取消整轮任务。
- 从节点写通道断开立即收尾：发送失败即中止引擎并标记失联，不再出现「主节点已断开、从节点还在跑满时长、报告缺节点」。
- 失联节点连接加 65s 空闲兜底并落库：半开连接不再长期占用任务与 TCP，节点台账不再停在 running。
- 掉线 / 被拒节点不再阻塞准备与并发分配，配对阶段单个节点掉线不必关闭整个任务。
- 准备阶段锁内只复制字段：池切片序列化、环境包查库解密与加密移到锁外，16 节点准备不再卡住采样与心跳；环境包明文按一次计算复用。
- 预检改用真实接口地址（多接口按主机去重，最多 4 个），407 与 5xx 判失败；池绑定已声明但未收到切片时直接失败，不再静默回落到本机同名池。
- 统计口径：TTFB P95 分母改用真实桶数（失联节点不再被顶成最大值）、时钟误差超 200ms 丢弃采样时报告置 `incomplete` 并写明条数、失联时标注 `statusCodesComplete=false`、节点曲线抽稀步长取整、`avg_qps` 分母最小 1s。
- 安全与发现：邀请令牌绑定设备号与来源 IP、发起邀请强制内网 IP、非法消息超过 8 条断开连接、停止设备发现时等待监听线程退出（快速开关不再端口占用）、过期邀请自动淘汰、在线设备与附近主节点表加上限。

### 依赖与安全

- `cargo audit` 归零：升级 `calamine` 0.40、`x25519-dalek` 3、`serde_json` 1.0.157、`serde` 1.0.230、`curve25519-dalek` 5.1、`pin-project-lite` 0.2.19，修复 5 个安全公告；剩余仅 unmaintained / yanked 提示。

### 文档

- README 收敛版本发布说明入口到 CHANGELOG，新增典型工作流、版本策略与质量基线；`docs/guides/features.md`、`docs/guides/load-testing.md`、航仔提示词与后端 Skill 同步 Cookie 下发、按需变量、池窗口与代理预检口径；新增本发布说明并更新 `release.yml`。

## 1.1.8 — 2026-12-10

发布说明：[v1.1.8 发布说明](docs/release/release-v1.1.8.md)

本版补全「计划迁移 + 多接口压测 + 报告口径 + 航仔工具」四条链路：计划导出携带全部接口定义并可跨机器导入重建，多接口计划按可用接口判断健康度，报告按接口汇总改用引擎终态统计，航仔扩到 147 个工具。数据库仍为 v24，主从协议仍为 v2（新增字段可选），旧报告 / 旧计划 / 旧节点保持兼容。

### 航仔：147 个工具

- 新增 `cluster_presence_get` / `cluster_invite_device`：查看局域网在线设备（主机名、地址、核数 / 内存 / 并发预算、忙闲、是否可邀请）并向指定设备发出一次性邀请；`cluster_discovered_masters` 补发现监听状态。
- 新增 `stress_budget_get` / `stress_budget_set` / `stress_stop_all`：查看与调整本机并发预算（auto / manual 1000–100000），一次停止本机全部任务。
- 新增 `token_usage_summary` / `token_usage_clients`：只读本机 WorkBuddy / Codex / Claude / CC Switch 代理 / 抓包观测日志，按时间窗口汇总 token、请求与费用，并做数据源体检；不做估算。
- 新增 `capture_auto_get` / `capture_auto_set`：查看与开关自动捕获（PAC 只接管模型接口域名），返回范围、PAC、端口、证书与上游代理。
- 新增 `report_interface_series` / `report_node_series` / `report_export_xlsx`：按接口 / 按节点读取逐秒曲线，导出 Excel 报告。
- 新增 `pool_columns_set` / `pool_item_toggle` / `pool_health_refresh`：改列（`{from, name}` 重命名迁移）、启停单条、重算健康度。
- 新增 `plan_templates` / `plan_duplicate` / `plan_export`：内置模板、复制计划、导出计划 JSON（默认剔除敏感信息）。
- 提示词补充功能地图、写操作确认与 Token 看板 / 在线设备 / 自动捕获教学口径；`tool_search` 增加设备、预算、Token 用量、曲线、Excel、模板、池列别名。

### 计划导入导出与多接口

- 计划导出新增全部接口的 Headers / Params / Body / 认证（敏感值默认清空）；导入按「方法 + URL」复用或新建接口，多接口计划跨机器导入后不再指向旧 ID。
- 计划列表新增接口总数 / 可用接口数：主接口删除但仍有可用接口时计划可运行，全部缺失才禁用并提示缺失数量。
- 压测页刷新、报告回填、分布式创建任务都能恢复完整接口清单与权重；旧报告只有归一占比时近似恢复并提示，快照新增 `weightInput` 保留原始权重。
- 集群限速按每节点生效，报告写入 `targetRpsScope / targetRpsNodes / targetRpsTotal`，达成率按合计目标计算。

### 报告与导出

- 「按接口汇总」改用引擎 `interfaceStats` 终态统计，同路径不同查询串不再混算；旧报告回退 URL 归并并标注仅供参考。
- 经典 HTML 与 Excel 输出按接口汇总；节点 QPS 合计与报告 KPI 同口径；报告时长缺起止时间时退回最后采样秒；接口图例带序号。
- 标准 HTML / 经典 HTML / Excel 的接口曲线与多接口目标显示保持一致。

### 数据池与集群

- 池切片新增 `poolCrypto` 加密能力标识，节点表把「池数据加密下发」纳入新版判定；旧节点提示 Token / 账号明文传输。
- per-VU 定位改为全量下标起点 + 环形探测可用条目，条目失效时同一全局 VU 仍保持同一身份；per-request / random 仍按可用条目紧凑轮换，401 只做整体平移。
- 集群切片报告容量按主节点下发的全局条目数展示。

### 文档

- README、`docs/guides/roadmap.md`、`docs/guides/ai-agent.md` 更新到 147 工具与 v1.1.8 能力；新增本发布说明；`release.yml` 更新 1.1.8 变更摘要。

## 1.1.7 — 2026-11-27

发布说明：[v1.1.7 发布说明](docs/release/release-v1.1.7.md)

本版在 1.1.6 基础上补齐「按接口看吞吐」：多接口压测报告现在能按接口查看每秒 QPS 曲线，单机与分布式同口径，报告详情页、标准 HTML / Excel 与经典 HTML 三处导出一致。数据库从 v23 升到 v24（新增 `report_interface_samples` 表，启动自动迁移）；集群协议仍为 v2（`SamplePayload` 仅新增可选 `interfaces` 字段，旧节点照常参与，只是接口曲线标记不完整）。

### 按接口 QPS 曲线

- 引擎按配置 `requests` 下标维护独立计数器，每秒采样同时产出全局与各接口的 QPS / 成功 / 失败 / 平均耗时增量；单接口报告行为与之前完全一致。
- 分布式：从节点随每秒采样上报各接口增量，主节点按 `(秒, 接口下标)` 把 QPS 与计数相加、平均耗时按请求数加权；旧节点未上报时报告写入 `interfaceSamplesComplete=false`。
- 存储：新增 `report_interface_samples(report_id, elapsed_sec, interface_index, qps, success_count, error_count, avg_rt)` 与索引，`DB_VERSION` 24；旧库缺表时报告照常打开，接口曲线显示为空。
- 报告详情页「统计分析」新增「接口 QPS」卡片，可在「全部接口（汇总）」与单个接口之间切换；单接口或旧报告不显示切换器。
- 标准 HTML 报告新增「接口 QPS 趋势」多线图；Excel 新增「接口采样」工作表（秒 / 接口 / QPS / 成功数 / 失败数 / 平均耗时）；经典 HTML 在成功 QPS 图下方新增同口径多线图，接口多时图例自动换行。
- 接口曲线按每接口最多 2 万点抽稀，长压测不会把报告表撑爆。

## 1.1.6 — 2026-11-27

发布说明：[v1.1.6 发布说明](docs/release/release-v1.1.6.md)

> 2026-11-27 覆盖重发：同一版本号下的安装包已替换为本次构建，新增「多接口合并压测 / 报告改版 / 航仔多接口能力」等内容。数据库仍为 v23、主从协议仍为 v2，无破坏性变化，直接覆盖安装即可。

本版围绕「并发上限、指标口径、多机协作」三件事交付：局域网内装了 AstroMan 的机器会自动出现在在线设备列表，主节点可一键邀请、对方在本机接受或拒绝；并发预算改为按 CPU / 内存 / 句柄推导的纯函数，macOS 启动时自动抬高句柄软上限、Windows 用独立句柄预算兜底；压测指标口径全面校正（采样改区间增量、阶段汇总用真实直方图、TTFB 与响应体只统计有响应的请求、APDEX 失败计入失望、报告时长不含 drain），分布式合并补齐响应数 / Body 桶 / APDEX 分子并在新旧节点混跑时回退标注。数据库仍为 v23（仅新增 `report_samples.response_count` 一列），主从协议仍为 v2（仅新增可选字段）。

### 本机 Token 用量看板（新增页面）

- 侧栏「智能」组新增「Token 看板」（`/token-usage`）：解析本机 WorkBuddy / Codex / Claude 写在盘上的 `*.jsonl` 日志，只读真实 usage 字段（`providerData.usage` / `type=token_usage_record`），不做估算、不上传。
- 六个 KPI（合计 token、请求数、会话 / 活跃天、缓存命中率、官方积分、主力模型）+ 数据源体检 + 日期 × 小时热力图 + 工作空间分布 + 单次请求大小分布（p50 / p90 / p99）+ 模型小时堆叠图 + 逐日模型明细表；支持今日 / 近 7 天 / 近 30 天 / 全部与按来源过滤，30 秒增量轮询 + 手动全量重扫。
- Rust 侧新增 `commands/token_usage.rs`：按文件字节偏移增量解析（截断自动重解析）、按 `messageId` / `response_id` 去重（精确记录优先于 Codex `token_count` 汇总）、目录体积走 `du`、在访达 / 资源管理器中显示。实测本机 18 个文件 / 3,301 条记录全量扫描约 1 秒，增量扫描结果与首次完全一致。
- 读不到的客户端（Cursor / Trae / Windsurf / Zed / Claude 桌面版等）标注为「读不到」并给出本地数据体积；浏览器网页版、第三方中转、手机等无法被本机日志覆盖的调用方式单独列出，不用体积或次数估算冒充用量。
- 新增「清透」亮色主题（第 24 套）：白卡、14px 圆角、极轻投影、冷调画布与明度更高的图表色板。`BasePalette` 增加可选的 `shadow` / `radius`，只有显式定义的主题才启用 antd 浮层投影，其余 23 套观感与硬编码基线均不变。
- 新增「CC Switch 代理」数据源：只读 `~/.cc-switch/cc-switch.db` 的 `proxy_request_logs`，只取 `data_source=proxy` 且 `app_type` 不属于 WorkBuddy / Codex / Claude 的行（避免与自己解析的会话日志重复计数），把原本「读不到」的 Claude 桌面版补齐（实测本机 519 次 / 1.036 亿 token）。
- 新增费用口径：代理流水直接用 CC Switch 记账的 `total_cost_usd`（账面），本地日志按同一份 `model_pricing` 价目表估算（输入 / 输出 / 缓存读 / 缓存写分别计价），无价目的记录单独计数不计入；KPI 与逐日明细同时给出美元与按固定汇率 7.10 折算的人民币，页面标注「估算 / 非实时」。
- 新增「供应商 / 中转」切面：卡片 2 可在「工作空间 / 供应商」之间切换，看 token 流向哪个通道；本地日志来源没有供应商字段时按客户端名归组，脚注写明。
- 新增「抓包观测」数据源（第五来源）：抓包录制期间对流式响应做旁路，从 `*/v1/messages`（Anthropic `message_start` / `message_delta`）、`*/chat/completions`（末包 `usage`）、`*/responses`（`response.completed`）抽真实 token 与模型，一条 assistant 消息写一行 `<数据目录>/capture/llm-usage.jsonl`；只记数字不落正文、不改写客户端字节、不缓冲整段响应。桌面版直连别家中转（不经任何代理后台）时不再只有金额估算，KPI 与明细都能看到输入 / 输出 / 缓存读 / 缓存写。与 CC Switch 代理流水按「总量 + 输出 + 一分钟内」判重，费用走同一份价目表估算。
- 新增 8 个 Rust 单测（ISO 时间解析、Anthropic 口径补缓存、Codex 精确 / 汇总记录、工作空间取末段）与 11 个聚合单测；`npm run test`（465 例）、`npm run ui:check`（24 套对比度 + 硬编码基线）、`npm run build` 全绿。
- 文档口径校正：`skill/astroman-appearance` 的主题表按 `PALETTES` 实际顺序重写为 24 套（16 浅 / 8 深，此前误记为 23 套 / 7 深且缺 `paper` / `night`），新增主题流程改为「`THEME_IDS` + 11 个基色 + 派生 24 个令牌」，并补上 `radius` 需同步 `tokens.css` 的注意事项；README、`docs/guides/features.md`、`docs/development/development.md` 的主题数量一并校正。

### 抓包支持上游代理（Clash / Surge 等）

- 之前 `CaptureConfig.upstream_proxy` 只是契约字段，`proxy.rs` 根本没实现；用户开着 Clash 时自动捕获若接管 PAC，会把本该出海的接口变成直连，等于替用户改了网络策略。
- 现在补上真正的链式转发：`proxy::run_via_upstream` 用 hyper-util 的 `Tunnel` 建 CONNECT 隧道，再用 hyper-rustls 在隧道上做 TLS，出口仍是用户原来的代理。直连路径保持原样（仍走 hudsucker 自带的 rustls 连接器），所以没有上游时行为零变化。
- 自动捕获启动时探测系统代理（`sysproxy::current_http_proxy`：macOS 读 `-getsecurewebproxy` / `-getwebproxy`，Windows 读 `ProxyEnable` + `ProxyServer`），命中就把它设为上游；抓包页开关旁显示「经上游」标签，鼠标悬停说明出口未改变。
- 参数过多的 clippy 告警用 `ProxyParts` 结构体收口，`run` / `run_via_upstream` 都只收一份零件 + 上游 + shutdown。
- 新增端到端测试 `upstream_proxy_carries_traffic_and_keeps_accounting`：真起一个只会 CONNECT 的上游代理 + SSE 目标，断言流量确实经上游隧道（命中计数 ≥ 1）且 usage 记账仍是 21 / 700 / 9。

### Token 看板：补齐趋势、构成与占比

- 新增「每日用量趋势」折线（`TokenTrend.vue`）：Token / 请求数 / 费用 / 缓存命中率四个指标一键切换，按日历天补 0 让折线不断，宽度跟卡片自适应（ResizeObserver），下方给合计 / 日均 / 峰值 / 有调用的天数。
- 新增「Token 构成」（`TokenComposition.vue`）：新输入 / 缓存读 / 缓存写 / 输出四项 100% 堆叠条 + 明细。`input` 字段本身含缓存读取，这里拆开算，避免「输入」被重复统计；顺带给出缓存命中率与推理 token。
- 新增「模型占比」环形图（`TokenDonut.vue`）：Top 模型 + 其他，环与图例同色，中心放总量；用 `stroke-dasharray` 手绘，不引入图表库。
- 「用量分布」增加第三个切面「来源」：工作空间 / 供应商 / 来源三段切换，看每个客户端各占多少 token。
- 卡片重排为 1–8，数据源体检提到图前；聚合层新增 `daily` / `composition` / `sources` 三个切面与 4 个单测（日历天补 0、按天缓存率不为 NaN、构成四项相加守恒、来源按中文名聚合）。

### 自动捕获：打开就在抓（PAC 分流）

- 应用启动即自动拉起代理并接管系统代理，不用先去抓包页点「录制」；抓包页工具栏新增「自动捕获」开关，默认开启，关掉后恢复纯手动。
- 接管方式换成 PAC 分流：`capture/pac.rs` 生成脚本，只把 DeepSeek / OpenAI / Anthropic / OpenRouter / 硅基流动 / 智谱 / 月之暗面等模型接口域名指向 `127.0.0.1:端口`，浏览器、iCloud、系统更新等流量直连，不再被全局 MITM。脚本末尾是 `PROXY ...; DIRECT`，代理进程被强杀时客户端自动回落直连，不会出现「系统代理指向死端口导致全机断网」。
- PAC 由内置的极小 HTTP 服务提供（`http://127.0.0.1:<随机端口>/proxy.pac`，独立线程 + 单线程 runtime），不落盘、不占固定端口；`sysproxy.rs` 增加 PAC 模式的备份 / 接管 / 还原，与原有全局代理模式互斥切换，退出、停止录制、下次启动三条路径都会按备份还原。
- 实测校正：macOS 上管理员组用户执行 `networksetup -setwebproxy / -setautoproxyurl` 免密直接生效，不再必然弹管理员授权；文档里「需要一次管理员授权」的说法改为「失败时才弹」。
- 配置存 `<数据目录>/capture/auto.json`（`enabled` + `scope: llm / all`），新增 `capture_auto_get` / `capture_auto_set` 两个命令，切换后立即启停；手动点「停止」会同时关闭自动捕获，避免下次启动又悄悄接管。
- 新增 8 个单测（PAC 脚本内容与 DIRECT 兜底、PAC HTTP 服务 200/404、`-getautoproxyurl` 解析、还原顺序、配置读写、真机接管往返）；`cargo test` 515 例、clippy `-D warnings`、fmt 0 diff、`npm test` 467 例、`npm run ui:check` 全绿。

### 局域网设备发现在线 + 邀请加入（17803）

- 开启「设备发现」的实例每 3 秒通过 UDP 17803 广播在场信息（多播 + 受限广播 + 定向广播），10 秒未刷新即移除；保留原有 UDP 17802 主节点发现。
- 在线设备列表展示主机名、地址、系统 / 架构、核数 / 内存 / 并发预算、忙闲状态与是否可邀请，本机单独标记且不可被邀请。
- 主节点在配对阶段选中设备发起邀请；被邀请方弹全局窗口展示主节点、任务与预计并发，「接受」后自动连入，「拒绝」仅回执。
- 安全边界：只接受私网 / 回环来源；回连地址以 TCP 真实来源 IP 为准；令牌 32 字节随机、一次性、绑定任务、120 秒过期；每 IP 5 分钟最多 3 次；同设备同时仅 1 条待处理；只接受在线列表内设备的邀请。
- 设置页新增开关、设备名与邀请策略（询问 / 自动接受 / 关闭），保存即时生效。

### 并发预算与网络栈

- `auto_budget` 改为纯函数：每核 512、每 GB 384、句柄 ×0.75，上限 10 万、下限 1,000，受限项按中文展示，并补单测覆盖「句柄软上限只有 256」等组合。
- 启动时把 `RLIMIT_NOFILE` 抬到 `min(硬上限, 100000)`（只升不降）；Windows 按 16,384 句柄预算兜底。
- 压力客户端开启 `tcp_nodelay`、每主机空闲连接上限提到 100,000；限速器改 100ms 节拍 + 小数令牌累计并改用 `Notify` 唤醒。

### 指标采集与统计精度

- 每秒采样改为区间增量：QPS 按真实采样间隔计算，2s / 5s 降频采样不再放大 2 / 5 倍。
- 阶梯阶段汇总改用阶段内真实直方图与累计耗时，QPS 按阶段实际覆盖秒数计算；阶梯切换强制补采样点，避免跨阶段串档。
- TTFB / 响应体只统计拿到响应的请求（新增 `responses` 分母），失败请求不再按 0 拉低均值；响应体耗时在单次请求内单独测量，401/403 重试不再混入第一次请求。
- APDEX 分子只累计成功请求，失败请求计入失望；标准差改精确平方和；分位数改桶内中点插值。
- 报告时长与 `end_time` 按停止发压时刻计算，不含最长 5 秒的 drain。
- 状态码计数 8 分片、URL 聚合 16 分片 + 线程内键缓存；慢请求队列有界；报告采样批量写入。

### 分布式合并

- `SamplePayload` 新增 `responseCount`、`sumBodyMs`、响应体稀疏桶；`DonePayload` 新增 `responses`、`sumBodyMs`、`metricsVersion` 与 APDEX 分子。
- `metricsVersion >= 2` 且无失联节点时用精确 APDEX / 响应数口径，否则回退直方图估算并在「数据完整性」标注。
- 合并后逐秒 Body P95 由响应体桶重算，不再恒为 0；TTFB / Body 均值以响应数为分母。

### 平台适配

- Windows 的 UDP `ConnectionReset`（ICMP port unreachable）与 TCP `accept` 的 `ConnectionAborted` 不再终止发现 / 邀请线程，只按瞬时事件跳过。
- 复核 `rlimit` / `libc` 平台分支；打包矩阵覆盖 Windows x64 / x86 与 macOS universal。

### 安全与依赖

- `cookie` 0.18.2 → 0.18.3，修复 RUSTSEC-2026-0594（`PrivateJar` 在 fork 后可能复用 AES-GCM nonce；本应用不使用该 API 也不 fork，实际不可达）
- 新增 `src-tauri/.cargo/audit.toml`：仅忽略 Linux-only 依赖 glib 的 RUSTSEC-2024-0429 并写明原因，`cargo audit` 恢复 0 漏洞通过

### 修复

- 修复 macOS 继承 256 句柄上限时并发预算被压到 153 的问题。
- 修复降频采样下 QPS 被放大、阶梯阶段 QPS 串档、报告时长被 drain 拉长等口径错误。
- 修复重试请求把第一次请求耗时算进响应体、失败请求拉低 TTFB 均值的问题。

### 多接口合并压测

- 压测页支持一次选中多个接口（上限 20 个），每个接口保留自己的 `method` / headers / params / body / auth，共享计划级的 Token 池与参数池绑定；选中顺序的第一个接口作为报告主目标。
- 新增流量权重：按权重占比把请求分发给各接口，留空或全部为 0 时平均分配；未配置 `requests` 的旧计划自动回退到单接口逻辑，无需迁移。
- 新增 `StressRequestDef` 与 `StressConfig.requests`；引擎 `RunCtx` 持有 `PreparedRequest` 列表，按累计权重随机选择目标，单接口时走原来的直通路径。
- prepare 阶段统一归一化多接口、预检与变量收集；报告快照写入 `requestCount` 与 `requests`（接口名、方法、解析后地址、模板地址、归一权重）。
- 报告页与经典报告的目标统一显示「全部接口（共 N 个）」，不再展示首个接口地址误导读者。

### 报告与导出改版

- 报告详情新增「按接口汇总」：把 URL 统计按「方法 + 地址」归并成每个接口的请求数、成功 / 失败、成功率、平均响应与最长响应，多接口报告可直接逐接口解读。
- 导出格式新增 `classic`（经典 HTML）：封面、目录、KPI 卡片与斑马表格重做；趋势图控制点夹紧在绘图区内防止样条过冲出界，横轴改为每秒短刻度 + 完整日期时间标签，标签数量按像素宽度自动计算并统一 -60° 左下倾斜。
- 默认 HTML 报告同步改版：封面渐变与 Kicker、KPI 卡片与语义色条、目录胶囊、表格斑马纹与悬停高亮，并补齐移动端与打印分页适配。
- 应用内报告页布局优化：补卡片内边距、`overview-main` 改弹性布局、章节标题加竖条与分隔线、指标卡加大、间距统一。

### 航仔工具升级

- `plan_save` / `stress_start` 新增 `requestIds` 与 `requestWeights`：id 去重、最多 20 个，权重按顺序对应，缺省或 0 交给后端平均分配；保存时只落 id 与权重，执行时再读取请求库中的最新定义。
- `report_get` 对多接口报告额外返回「按接口汇总」，系统提示要求模型优先引用该字段，禁止按 URL 自行猜测。
- `report_export` 新增 `format: html | classic`；压测计划与报告解读提示词同步补充多接口说明。

## 1.1.5 — 2026-11-25

发布说明：[v1.1.5 发布说明](docs/release/release-v1.1.5.md)

> 2026-11-25 覆盖重发：同一版本号下的安装包已替换为本次构建，新增「请求体解析容错」一节的内容（单引号 JSON、全角标点、表单多行粘贴等）。功能与数据库结构无破坏性变化，直接覆盖安装即可。

本版围绕「请求页顺手 + 请求体不挑格式 + 大体积数据稳定 + 多机压测看得清」交付：请求页交互重做并新增「实际请求」页签，请求体解析按粘贴实际形态放宽（单引号 / 全角 / 尾逗号 / 多行表单都能读），大响应改为分块渲染、请求体与上传文件有了明确上限，工具箱与请求区统一支持左右 / 上下分栏拖拽，分布式压测节点区改为机器卡片；同时修掉 macOS 句柄上限导致的并发预算塌陷与缩放误触问题。数据库结构未变（v23），主从协议仍为 v2（仅新增可选字段）。

### 请求页交互重做

- 顶栏 12 个文字按钮收为图标组：历史 / 文档 / 代码 / Cookie / AI 发送选项 / 证书 / 删除，证书关闭时用危险色底提示；发送按钮定宽、协议下拉保证 `HTTP/1.1` 不被截断，URL 条去掉多余竖分隔线。
- 新增「实际请求」页签：展示最终 URL、带来源标记（用户 / 认证 / 自动）的请求头、未解析变量的橙色告警，支持筛选与复制；底部注明 Host / UA / Accept-Encoding 由底层 HTTP 客户端补齐，前端拿不到。
- Headers 页签加筛选框、`n/总数` 计数与「复制全部」；响应状态栏按「状态 · 耗时 · 大小 · 协议」分组，并保留停止 / 重试 / 跳转 / 断言入口。
- 页签改细线风格（gap 14px、padding 8px 0、字号 12px）并隐藏无意义徽标（认证「无」、Body「none」、计数 0），1440px 下 6 个页签不再折叠。

### 大响应与请求体边界

- 响应正文超过 1MB 改为分块渲染（首屏 96KB、后续每块 192KB，切点落在换行之后），已渲染的块不再重新排版，避免单个 `<pre>` 对几 MB 字符做折行排版占满主线程。
- 着色与搜索阈值拆分：超过 128KB 关闭语法着色、超过 1MB 关闭搜索，顶部标注体积与降级原因（实测 128KB 约 0.13s、512KB 约 1.7s、1MB 约 6.7s）。
- 请求体上限 32MB：前端在触发前置脚本之前拦截，后端 `check_request_body_size()` 兜住批量 / 套件 / AI / CLI 等入口；单个上传文件上限 2GB，先读元数据再决定是否读入内存。
- multipart 的本地文件与 Binary 正文不计入 32MB 请求体上限，避免「选一个视频就被拒」；新增 `bodySize` / `textChunk` 两组单测。

### 分栏拖拽

- `SplitPane` 打通纵向分栏，新增 `useSplitLayout`（方向 + 比例状态，比例按 `vertical` / `horizontal` 分键存 localStorage，默认上下）与 `SplitLayoutSwitch`（自绘 SVG 方框图标，替换形似字母的 antd 图标）。
- 8 个双栏工具（JSON 工作台、代码格式化、AES、Markdown、Diff、正则、MyBatis、图片 Base64）与请求编辑器统一接入，分隔条可拖动、方向可一键切换。
- 清除容器内写死的 `min-height` / `max-height`（如 Markdown 预览 420–620px、图片预览 260px），高度改由 `clamp()` 档位控制：左右 `clamp(560px, 76vh, 1080px)`、上下 `clamp(620px, 82vh, 1200px)`，窗口窄于 1200px 时换紧凑档。

### 分布式压测：节点改为机器卡片

- 节点区默认改为卡片视图：每台已完成配对的机器一张长方形卡片，展示主机名 / 地址 / 角色 / 状态、CPU 核数 / 内存 / 预算并发三格配置、整机 CPU 与内存仪表条（70% 转警示色、85% 转危险色）、分配并发 / QPS / 峰值 / 时钟偏移四项指标，以及并发范围、网络上下行、线程数、负载、采集健康、新旧版本等徽标。
- 顶部 2px 色条按角色与状态着色（主节点铜色、正常绿色、告警橙色、异常红色），保留 `自定义权重` 模式下的权重与并发范围输入，位置移到卡片底部。
- 面板头新增「卡片 / 表格」切换，选择写入 `localStorage`；表格保留原 13 列密集对照，两者数据同源。卡片指标格由 4 列收为 3 列（分配并发 / QPS / 时钟偏移），原「峰值 QPS/并发」并入底部峰值行。
- 栅格用 `auto-fit`，1–2 个节点时铺满整行，3 个以上按 318px 最小宽自动分列；卡片内「时钟偏移」取紧凑写法（± 不确定度放 title），避免四列挤成省略号。
- 卡片底部新增一行灰度小字汇总全部峰值：「峰值 QPS 1,800 · 并发 200 · CPU 86% · 内存 52% · 网卡 6.5 MB/s」，实时值留在仪表条与指标格里，峰值统一收在这一行；hover 显示「峰值 vs 当前」对照，未跑过的维度自动省略。CPU / 内存 / 网卡峰值由主节点在心跳里累计（只升不降，NaN / inf 丢弃），节点重新配对时归零。
- e2e 新增「卡片展示机器配置 + 可切回表格」用例，断言两档资源峰值文案；假桥补了整机 CPU/内存、网络、线程、负载、时钟与峰值字段。

### 压测并发预算修复

- 启动时自动抬升 `RLIMIT_NOFILE` 软上限到系统硬上限（上限 10 万，只升不降；GUI 与 CLI 两条入口都会执行）。此前全仓没有 `setrlimit` 调用，macOS 从 Finder / launchd 启动时若继承到 256 的软上限，整机并发预算会被压到 153，用户只能看到「受 fd 限制」却查不出原因；提升失败或硬上限本身就低时会记一条 warn，写明被压到多少并发。
- 句柄折算系数 0.8 → 0.6：每个在途连接占 1 个 fd，原系数下高并发几乎吃满句柄，没给 SQLite、日志、WebView 与抓包留余量。
- 并发预算推导抽成纯函数 `auto_budget()` 并补 5 条单测（含句柄 256、内存受限、探测抬升、10 万硬上限），设置页「受限项」改为中文口径，受句柄限制时给出 `ulimit -n 65535` 的可操作提示。
- 文档补充预算公式与「一次性拉起上千 VU 会撞 accept 队列」的边界说明。

### 修复

- 缩放：移除滚轮缩放监听（macOS 触控板捏合会带 `ctrlKey`，一路打到 50% 下限并持久化），加一次性迁移把历史误调值清回 100%，折叠态保留百分比徽标、点击复位。
- 工作台在接口 / 报告 / 项目数据为空时白屏：`aiProviderList`、`notePreview` / `stressJobs`、`store.projects` 三处补空值兜底。
- 折叠侧边栏后底部、本地卡片与版本号样式丢失：补回被误删的 9 组样式（含 `.main { flex: 1 }`，这是「页面只剩一半」的真因），并加孤儿 class 排查脚本。

### 请求体解析容错

请求体会被复制粘贴自控制台、Java / Python 日志、DevTools 面板、微信 / Word，这些来源经常不是严格 JSON / 表单格式。此前一律按严格规则解析，表现为「点格式化就报错」或更糟的「不报错但发错数据」。本版按「严格解析优先、失败再宽松兜底」重做了解析链路，宽松兜底只在用户主动触发格式化 / 表单渲染时生效，且**每次都会提示改了哪里**——因为规范化会改变实际发出的字节。

- 新增宽松 JSON 解析器 `utils/looseJson.ts`（手写递归下降，不引第三方依赖）：支持单引号字符串、尾逗号、无引号属性名、`//` 与 `/* */` 注释、全角标点（`｛｝［］：，＆`、全角空格、`“”‘’`）、BOM 头、尾随分号；返回 `{ value, repairs }`，报错带行列位置。`repairs` 去重并按首次出现顺序返回，用于告诉用户「修正了单引号字符串、尾逗号」。
- 裸写超出安全范围的整数（如 `1067132549934354559`）会标记 `bigNumber` 并单独提示「末尾几位可能变化，需要原样传输请写成字符串」——这类精度损失是 JSON 双精度浮点的固有上限，无法修复，只能提醒。引号内的长数字串不受影响。
- JSON 格式化在 Worker 与主线程两条路径上都是「先严格、后宽松」，大 Body 仍不阻塞输入；`formatJson.ts` 新增 `formatJsonLooseAsync` / `formatJsonTemplateLooseAsync` / `checkJsonTemplate`，并把 `maskJsonTemplateVars` 改为跟踪引号类型，单引号串内的 `{{变量}}` 不再被当成裸值补引号。
- 发送前体检：`json` 类型正文不是合法 JSON 时先弹确认框（「当前正文不是标准 JSON（单引号字符串），可用「格式化 JSON」先修正。服务端大概率返回 400。」/「JSON 语法错误：缺少「:」（第 1 行第 8 列）」，按钮为「仍然发送」/「返回修改」）。校验前先掩掉 `{{变量}}`，`"ts": {{timestamp}}` 这类模板写法不会被误报；`raw` 表达的是原样发送，不拦。
- Form（urlencoded）解析抽成 `utils/formBody.ts::parseFormBody`：换行也当分隔符（`a=1\nb=2` 不再合成一条错误参数）、支持 `key: value` 行式（DevTools Form Data 面板的写法）、容忍前导 `?` 与全角 `＆＝：`；编码侧保持标准，`{{变量}}` 不编码。此前多行粘贴会把 `b=2` 拼进上一条的值里，属于**静默发错数据**。
- Form-Data 字段列表与 GraphQL Variables 改为宽松兜底：手改过字段列表（单引号 / 尾逗号）不再显示为空表单、不再导出空 multipart；GraphQL 变量用单引号时按真实变量发送，只有两种解析都失败才回落空对象并提示。
- Raw 类型新增「格式化」入口：按内容自动识别 JSON（含宽松写法与 `{{变量}}`）或 XML；都不识别时提示「Raw 目前支持 JSON 与 XML 格式化」。新增 `utils/xmlFormat.ts`（tokenizer + 树 + 序列化，无依赖）：混合内容（`<p>见 <b>说明</b> 结束</p>`）整体保持一行以免插入的换行进入文本节点，纯文本元素单行、空元素与自闭合标签保持原样，注释 / CDATA / 处理指令 / DOCTYPE 原样保留，标签内部不重排，幂等；标签名支持 Unicode，报错带行列。
- Content-Type 推断前后端对齐：新增 `utils/bodyContentType.ts::inferBodyContentType` 与后端 `http.rs::infer_content_type` 同一套规则（`json` / `graphql` → `application/json`、`form` → `application/x-www-form-urlencoded`、`binary` → `application/octet-stream`、Raw 按内容猜 JSON / XML / 纯文本，空正文也补头，用户手写过则一律不覆盖）。修掉「实际请求」页签把 Raw 一律显示成 `application/json`、而实际发的是 `text/plain` 的展示偏差；两侧判断都会先把 `{{变量}}` 掩成 `0`，Raw 里的 JSON 模板不会被降级成纯文本。
- 单测：新增 `looseJson.spec.ts`（15 例）、`formBody.spec.ts`（12 例）、`xmlFormat.spec.ts`（11 例）、`bodyContentType.spec.ts`（4 例），`formatJson.spec.ts` 扩到 14 例（含模板体检与 BOM / 全角端到端）。

## 1.1.4 — 2026-11-23

发布说明：[v1.1.4 发布说明](docs/release/release-v1.1.4.md)

本版围绕「压测报告企业级重构 + 图表增强 + 依赖安全」交付：报告改为纯事实展示，新增 URL 聚合、施压机明细、分时段趋势与完整时间轴，页面与 HTML / Excel 导出同步升级；数据库升级到 v23，主从协议仍为 v2（新字段全部可选，旧节点照常参与）。

### 压测报告重构（企业级）

- 报告去主观化：HTML / Excel / 页面不再输出关键发现、优化建议、四维评分与推断性容量结论，章节调整为结果汇总、配置、吞吐与并发、响应时间、错误与状态码、URL 与施压机、附录。
- URL 聚合统计：引擎按「方法 + 地址 + 状态码」聚合请求数、成功/失败、总耗时、最长耗时及时间、流量与首条错误样例；与 `recordDetail=off/sample/full` 无关，16 片分片锁、2000 键上限、溢出桶与 URL 截断。
- 脱敏：URL 查询参数与错误信息中的 token / password / secret / authorization / cookie / Bearer / sk- 等统一掩码，入库与读取双层兜底。
- 施压机明细：单机 1 行、集群按节点展开，新增总/成功/失败、平均耗时、TPS、出站带宽平均；失联节点缺失字段显示「—」，不推断。
- 报告交互：支持编辑报告标题；报告页「再次运行」优先复用关联计划，计划或请求不存在时回退配置快照；页面、HTML、Excel 统一免责声明。
- 图表补齐：修复响应时间累积分布在开放区间（>60s）与零计数桶下横轴被压成 0~1 的空图问题；页面与 HTML 新增 QPS、并发请求数、平均响应时间独立趋势图，成功/失败 QPS、QPS-延迟散点、接收带宽、TTFB/Body 趋势，以及请求结果、状态码、错误类型、流量构成的环形图（HTML 中四张一排紧凑展示）；多 URL / 多施压机 / 多阶段时输出平均响应、TPS、阶段 QPS 与 P95 对比条形图。
- 分时段查看：报告页新增时间范围筛选（时间选择器 + 双滑块共用同一区间），趋势图横轴改为报告实际完整时间（`YYYY-MM-DD HH:mm:ss`，旋转展示）；「分时段趋势」按所选时间段展示成功 QPS、失败 QPS、并发请求数与平均响应时间，支持一键恢复全量区间。
- 导出报告时间轴：HTML 导出的所有趋势图（含集群节点曲线）同步改为完整时间轴并旋转标签，成功 / 失败 QPS 拆成两张独立趋势图，缺少开始时间的旧报告回退为相对秒数。
- 核心指标配色：页面与 HTML 导出的指标网格按语义分色（吞吐主色、峰值蓝、90% 分布绿、单并发紫、延迟警示色、成功率与 APDEX 按结果取色），顶部加细色条与淡色底，保持纯事实展示不引入评价。
- AI 解读：报告解读提示词与 `report_get` 工具接入 URL 统计、错误地址、施压机明细、TTFB/Body/带宽与数据完整性；旧报告缺失字段明确标注「未记录」，不补 0、不猜测。
- 导出：HTML 新增「06 URL 与施压机」；Excel 新增「说明 / URL 统计 / 错误地址 / 施压机详情」工作表，说明页含口径、完整性、脱敏与免责声明。
- 数据库升级到 v23：新增 `report_url_stats` 表与索引，`test_reports` 新增 `report_title`；只补表补列，旧报告保持可读，缺失数据统一显示「未记录」。
- 集群协议保持 v2：`DonePayload` 增加可选 `url_stats` / `url_stats_complete`，旧从节点照常加入；主节点合并 URL 统计，旧节点或失联节点自动标记统计不完整，不阻塞任务。
- 测试：新增 URL 聚合/溢出/截断/脱敏、集群合并、落库读取、单机施压机行、标题回退与导出结构用例。

### 依赖安全

- `calamine` 0.26 → 0.38、`rust_xlsxwriter` 0.77 → 0.103：移除带 11 条安全公告的 `zip 2.1.6` 与 `quick-xml 0.31`（含 RUSTSEC-2026-0369 提权与 RUSTSEC-2026-0436 畸形输入 OOM），Excel 模板/导入导出行为不变（模板回环用例通过）。
- `url` 2.5.8 → 2.5.9、`rustix` 1.1.5 → 1.1.6、`async-executor` 1.14.0 → 1.14.1；`cargo audit` 漏洞数 11 → 0（余下为 glib / zbus 等 Linux 侧 `unsound` 与 `unmaintained` 提示，无修复版本）。
- 上述升级晚于 1.1.3 安装包，随 1.1.4 进包。

### 测试

- 新增 `perf_url_aggregation_overhead`（`cargo test --lib perf_url_aggregation_overhead -- --ignored --nocapture`）：debug 构建下 URL 聚合单请求新增约 0.66µs，按 10k QPS 估算 CPU 占比约 0.66%，低于 1% 目标；引擎采用线程内聚合键缓存，避免逐请求字符串分配与哈希。
- `cluster::acceptance::two_node_smoke_matches_sum_of_independent_runs` 改为 `#[ignore]`：这是吞吐对照（3% 偏差），共享 CI runner 上合并轮与基线轮抢同一份 CPU，偏差稳定在 10% 左右，无论怎么放宽都只是噪声；需要时 `--ignored` 在空载机器上单独跑。功能断言由同文件的 `two_node_smoke_merges_reports` 覆盖。

## 1.1.3 — 2026-11-22

发布说明：[v1.1.3 发布说明](docs/release/release-v1.1.3.md)

本版围绕「分布式压测优化 + 配对/执行历史 + 从机资源指标 + 主节点渲染节流」交付，数据库升级到 v21，主从协议仍为 v2（新字段全部 `#[serde(default)]`，旧节点照常参与）。

### 分布式压测优化

- 采样内存：主节点 `node.samples` 由无上限改为环形缓冲，只保留最近 300 条；30 分钟 × 16 节点的会话不再累积十几 MB 直方图，合并与 AI 诊断仍能取到完整近期采样。
- 落库节流：节点采样由「每次采样一次 UPDATE」改为 5 秒一次批量落库，压测期间 SQLite 写锁不再被采样抢占。
- 心跳回写资源：`EngineStats` 回写 `cpu / mem / host_*`，运行期节点表的 CPU / 内存不再显示 `—`。
- 通道背压：从节点采样走有界队列（1024），队列余量 ≤ 16 时主动丢采样并累计 `droppedSamples`，不再让 WS 发送拖住引擎。
- 配对码限速：同 IP 10 秒内 5 次配对失败即拒绝，累计 10 次自动换码，避免 6 位码被枚举。
- 时钟漂移复测：施压期每 60 秒随心跳发一次 `TimeProbe`，只记录 `clockDriftMs` 与不确定度，不改配对偏移（避免曲线时间轴跳变）；漂移超过 50ms 在节点表与报告标注。
- 可维护性：`server.rs` 4219 行拆分为 `server/{mod,persist,pairing,tests}.rs`，持久化、配对码与时钟计算、测试各自独立。

### 从机资源指标

- 新采集：整机 CPU、整机内存、进程线程数、网卡收/发速率、1 分钟负载随采样上行（`HostSample`），主节点自身走同一采集器，报告口径统一。
- 节点表：新增整机 CPU 与时钟漂移，进程 CPU 与整机 CPU 分开显示，能直接看出「是压测引擎吃满还是机器被别的进程拖慢」。
- 报告：`cluster_report_samples` 新增 CPU / 整机 CPU / 内存 / 线程 / 网络收发 5 列，节点表新增「资源峰值」；集群曲线可切 QPS / 并发 / P95 / 整机 CPU / 进程内存 / 网络六种指标。
- 兼容：旧报告没有资源样本时，新增指标置灰而不是画 0；旧从节点未上报资源时显示 `—`，报告注明「部分节点未上报资源指标」。
- 导出：HTML / JSON / Excel 报告同步资源列与指标说明。

### 配对历史与执行历史

- 主节点：新增 `cluster_jobs_list` / `cluster_job_detail` / `cluster_jobs_clear`，集群页新增「历史」tab：状态筛选、关键字（计划 / 主节点）、分页，行点击打开详情抽屉，展示每个节点的地址、并发、QPS、资源峰值、时钟偏差与采集健康度，可跳到对应报告。
- 从节点：新增 `cluster_slave_history` 表（DB v21），记录本机连过哪些主节点、参与过哪些任务、加入方式、并发、峰值 QPS、本机资源峰值与结束状态；从节点面板下方「本机参与过的任务」可查看并清空。
- 隐私边界：主节点不把历史推给从机，从机不落主节点报告；历史只在进入 tab 时拉一次，不做实时刷新。
- 清理策略：只删已结束的任务，运行中的任务不会被清理；从节点历史按本机视角独立清空。

### 主节点渲染节流

- 后端按秒聚合 `cluster:sample-frame` 帧，IPC 事件从「节点数 × 每秒」降到每秒 1 帧；含直方图的原始采样只留在后端做合并与诊断。
- 前端改为非响应式缓冲 + 节拍提交：可选实时（1 秒）/ 平衡（2 秒，默认）/ 省资源（5 秒），存 localStorage。
- 页面隐藏（最小化到托盘）时停止渲染节拍只保留缓冲，回到前台一次性补齐；曲线超过 60 点按步长抽稀，图表用 `shallowRef` 避免整表深响应。
- 缺失的秒补 `null` 断线，不再按下标等距压缩时间轴（原来丢秒会把曲线拉平，看起来像「没掉速」）。

### 体验与修复

- 压测配置新增「本次变量」自查：开跑前按普通 / 密钥 / 系统分类展示每个占位符的来源、状态与缺失原因，不返回值；有问题自动展开，没问题保持收起。
- 修复 `{{os:NAME}}` 会被环境变量或数据池同名变量顶掉的问题：系统值改走专用注入键，只有进白名单的变量才解析。
- 航仔新增 4 个只读工具：`cluster_jobs_list`、`cluster_job_detail`、`cluster_slave_history`、`stress_var_sources`，可直接回答「上次哪个节点拖后腿」「这台机器参与过哪些任务」。
- 样式门禁口径修正：排除 HTML 实体误判、排除已令牌化的 `var(--fm-*)` 声明与浮层投影，基线按真实值收紧（hex 234 → 129、rgba 19 → 12、radius 447 → 175、shadow 51 → 0），并清理各处 `var(--fm-x, #hex)` 兜底色。

### 升级说明

- 数据库由 v20 升级到 v21：新增 `cluster_slave_history` 表，`cluster_report_samples` 补 CPU / 整机 CPU / 内存 / 线程 / 网络收发列，`cluster_slave_history` 补 `host_cpu_peak` / `net_peak_kbps`；只补表补列，老数据保留。
- 主从协议保持 v2：新字段均为可选，旧从节点可继续参与，只是资源列显示 `—`；旧主节点接入新从节点也不会报错。
- 验证基线：`cargo test --lib`（串行）与 `cargo check --all-targets` 通过；`npx vitest run`、`npx vue-tsc --noEmit` 通过；`cargo test --lib cluster::acceptance::two_node_smoke` 单独跑通过（并行跑易受机器负载影响，属既有的吞吐波动用例）。

## 1.1.2 — 2026-11-22

发布说明：[v1.1.2 发布说明](docs/release/release-v1.1.2.md)

本版围绕「分布式压测二期 + 参数池 / Token 池」交付，数据库升级到 v20，主从协议仍为 v2。

### 分布式压测（二期）

- 局域网发现：主节点每 2 秒经 UDP 17802 多播 + 各网卡广播 Beacon（TTL 6 秒、不含令牌），从节点可一键发现并加入；6 位配对码（5 分钟有效、单次使用）与手动 IP 保留为兜底。
- 审批配对：加入请求进入待接受列表，支持接受 / 拒绝 / 自动接受；每 IP 5 秒限流、待接受上限 3 个；连接后 5 轮握手做时钟对齐，偏移误差超过 200ms 的采样丢弃并计数。
- 并发预算：按 CPU / 内存 / 文件句柄自动估算本机预算，设置页可切手动（上限 100000）；跨任务并发受同一预算约束，前端与 AI 不再写死 500 / 5000；新增 `stress_budget_get / set`。
- 分配与端口：`auto` 按能力、`even` 平均、`custom` 权重 + 每节点 min/max；上限不足或下限冲突直接拒绝。端口按 17801 → 17811..17860 → 系统临时端口自动避让，任务终态自动释放监听，会话数量不再有固定上限。
- 采集健康度：心跳携带累计 `EngineStats`，节点表展示首样超时、采样缺口与失联；首样 5s / 10s 分级提示，失联 7s 内标记 `lost`。
- 环境变量下发：EnvBundle 经 X25519 + HKDF-SHA256 + AES-256-GCM 加密，随 prepare 下发；从节点先读本机同名环境再合并，`varPolicy` 支持 `master_wins`（默认）与 `local_wins`；`{{os:NAME}}` 走白名单；内置占位符不再误报缺失；`required_vars` 缺失会让该节点 prepare 失败并回传缺失项。
- 变量体检：集群页按普通 / 密钥 / 系统 / 数据池展示主节点与各从节点的来源、状态和缺失原因，不返回明文；报告配置快照记录环境名、摘要与冲突策略。
- 池切片：主节点在 prepare 时读取池条目，按全局 VU 区间切片下发（`per_vu` 条目不足时下发全量并用 startIndex 对齐；`per_request` / `random` 按节点分片），从节点只用 `config.pool_slices`，不读本地池；单节点序列化超过 64 MB 报 `E_POOL_SLICE_TOO_LARGE`。
- Token 刷新单飞：从节点 401 经 `PoolRefreshRequest / Result` 由主节点统一刷新并加密回传，同一 token 只刷一次；主节点本地引擎复用同一核心。
- 版本兼容：计划存在非空 `column`（含 `*`）绑定时，主节点拒绝未上报 `poolColumns` 能力的旧从节点并列出节点名；缺少公钥的旧节点只能读本机同名环境，集群页「兼容」列会明确标注。
- 下发前体量提示：创建会话时按池条目估算总字节，节点表显示「池切片 X / 64 MB」，接近上限时提示精简条目或增加节点。
- 报告集群化：首屏集群总览（节点数、合并 / 峰值 QPS、贡献占比、完整性）、峰值专题（QPS / 并发 / P95 / P99 / 带宽 / 错误率 + 出现时刻 + 平台期）、节点 QPS 曲线；节点序列落库 `cluster_report_samples`，Excel 拆分为「集群峰值 / 集群节点 / 节点采样」。

### 数据池 / Token 池

- 自定义列（v20）：建池时先定列（`[A-Za-z_][A-Za-z0-9_]*`，最多 24 列、单列名 ≤ 32），首列必填；列可随时重命名 / 增删 / 排序，重命名按列迁移数据，删除列丢弃该列数据；旧池按 `value,account` 兼容。
- Excel 模板与导入：一键下载 `<池名>-导入模板.xlsx`（首行即列名，整列文本格式，第二个 Sheet 写规则），按表头导入，缺非首列留空、缺首列报错，未知表头 `ignoredColumns`，空行跳过，单次上限 5 万行，超 15 位数字给 `numericWarnings`。模板生成与文件导入只由用户在数据池页操作。
- 动态列展示与检索：列表按池列定义展示 `data`，搜索匹配任意列，敏感池逐列脱敏，「查看明文」一次展示整行且 30 秒自动隐藏。
- 绑定与预览：支持「全部列（同名注入）」（`column: "*"`，列名即变量名）、指定列映射与旧式首列取值；同池多绑定共用同一条目，同池 mode 必须一致；开跑前强制预览，列不存在 / 变量名为空 / 条目不足直接拦截。
- 执行语义：`per_vu` 固定、`per_request` 逐请求轮换、`random`；401 / 403 可换下一条重试一次；Token 刷新支持到期前 30 秒预刷新、失败指数退避、连续失败 3 次标记失效；拟人化支持 `thinkTimeMode`（fixed / uniform / normal / lognormal）、`rampUpMode`（linear / step / spike）与 `vuStartJitterMs`。
- 健康度与统计：过期 / 冷却 / 失效 / 停用状态、权重、失败次数、最近使用；报告写入 `config_json.pools`（不含明文），Excel 增加「池统计」sheet，集群报告按节点汇总 used / requests / refreshed。
- 示例项目：内置「07 数据池示例」集合、「示例账号池（自定义列）」与「示例参数池（Excel 模板导入）」，以及「示例压测：自定义列数据池」（per_vu + 指定列映射）和「示例压测：Excel 导入池（逐请求轮换）」（per_request + 全部列）两个计划；老库升级同样补齐，删除后不复活。

### AI 与文档

- 航仔新增 `cluster_*` / `pool_*` / `stress_budget_get` 等工具，写操作一律先确认；集群摘要新增「池兼容 / 变量下发 / 池切片 / 数据池体量」，可直接回答分发与兼容问题。
- 系统提示词补齐数据池 8 步教学、Excel 导入与改列规则、集群环境变量下发、池切片机制、旧节点兼容与体量口径。
- 工作台补充数据池完整流程与 Excel 导入 FAQ；`docs/guides/features.md`、`docs/guides/load-testing.md`、`docs/guides/ai-agent.md` 与相关 skill 同步到 v1.1.2。

### 体验与修复

- 请求编辑器「格式化 JSON」支持 `{{变量}}`：数值占位可不加引号（如 `"ts": {{timestamp}}`），格式化后占位符与引号保持原样。
- 修复航仔输入法回车误发送（composition 状态 + `compositionend` 80ms 窗口 + `keyCode 229` + `key === 'Process'` 四重守卫）。
- 修复旧报告缺少 Body 指标时显示 0、GET 请求体被丢弃、跨域重定向携带认证头、GBK 响应乱码、Mock 中文路径 panic、SSE 重连次数不归零、脚本超时变量未回滚等问题。

### 升级说明

- 数据库由 v16 升级到 v20：`data_pools` / `data_pool_items`（v17）、池健康度字段（v18）、Token 刷新配置与节点采样表（v19）、池自定义列 `columns_json` / `data_json`（v20）。
- 主从协议保持 v2；旧从节点可继续参与不使用自定义列的计划，使用 `column` 绑定时需升级。
- 验证基线：`cargo test --lib` 426 passed / 6 ignored；`npx vitest run` 35 文件 / 322 项通过；`npx vue-tsc --noEmit` 与 `cargo check` 通过。

## 1.1.1 — 2026-11-18

### 压测引擎与任务模型

- 任务注册表替代全局单一 `stress_running`：支持多任务并行、按 `jobId` 停止、任务快照与主窗口「运行中的压测」面板；窗口关闭不再中断任务，重新打开同一任务可恢复进度。
- 新增「新窗口运行」：每个任务独立 `stress-*` 窗口，二次启动通过单实例参数 `--stress-plan=<id>` 在已有进程内开窗。
- 并行保护：默认最多 3 个任务、跨任务并发之和默认 ≤ 1000（硬上限 2000）；同目标默认拒绝、同主机仅警告，忽略后写入报告留痕；新增 `runGroupId` 关联同批多计划报告。
- 长稳支持：快速固定时长上限 7200s，计划固定 / 阶梯总时长上限 86400s；新增 4h / 8h / 24h 长稳模板与超 2h 风险确认。
- 采集模式显式化：`capacity` / `locate` / `auto`，记录实际降档结果与降档时间点；定位模式支持 TopN 慢请求与慢阈值。
- 首字节与响应体耗时拆分：新增 Body 直方图及 `body_avg` / `body_p95`，分位数统一从直方图重算，不用两个分位数相减。
- 本机施压能力检测：回环阶梯探测（16–1024 并发），结果保留最近 10 次；压测配置与报告写入能力快照，报告展示「客户端极限 / 本次平均 / 负载占比」，接近上限时给出谨慎结论。

### 压测计划中心

- 新增独立路由 `/plans`：跨项目计划列表，展示方法、完整地址、环境、压测方式、最近状态与报告数。
- 计划详情：配置快照 v2（目标 / 环境 / 采集预设）、最近报告，以及 QPS 与 P95 的历史趋势图。
- 计划操作：运行、新窗口运行、复制、删除（运行中禁止删除）；基线 / 阶梯 / 长稳模板。
- 计划导入导出：`astroman.stress-plan/v1`，默认剔除 auth、密钥变量与解析后地址，导入前展示环境 / 变量映射预览，支持批量。
- 修复报告未关联计划、无接口计划无法保存、计划只存 `envId` 导致换机错位：`request_id` 改为可空并 `ON DELETE SET NULL`，同时保存环境名与解析后地址。

### 报告与结果展示

- 被测目标与请求 URL 在详情页、HTML、Excel 中完整展示，不再截断。
- 报告详情补齐 findings、风险标签、阶段扩展效率、RT 漂移、采样偏差提示与历史基线对比；阶段表新增稳态 QPS、吞吐增幅、扩展效率。
- 旧报告兼容：双存 `urlTemplate` / `resolvedUrl`，缺失时按配置与明细兜底；旧报告没有 Body 指标时显示「—」，不再按 0 展示。
- 报告结构预留 `externalMetrics`（source / metric / unit / points），V1.1.1 只预留字段，不实现导入。
- 报告详情与 HTML 导出新增「施压端能力」区块，未检测时明确标注，不推断数值。

### 分布式压测（一期）

- 主从模型：从节点反向连接主节点（WebSocket + JSON），手动 IP + 6 位配对码，配对码 5 分钟有效、单次使用。
- 时钟对齐：5 次往返握手取最小 RTT 样本，偏移误差 > 200ms 的采样丢弃并计入 `droppedSamples`。
- 合并口径：QPS 相加、均值按请求数加权、百分位合并直方图桶后重算；不对各节点 P95 取平均。
- 启动前对每个从节点做 DNS / TCP / TLS / 状态码预检；运行中失联标记 `lost`，报告标注「结果不完整（N/M 节点）」，不做并发重分配。
- 合并结果复用既有 `test_reports`，报告分析、导出、HTML / Excel 全部复用；DB 升级至 v16。
- 代码级验收 27 项通过（16 并发合并偏差 0.62%、不可达拦截、失联标记、缺失变量、±5 分钟时钟偏移）；真实双机验收列入发布前人工清单。
- 页面统一为现有设计令牌配色：阶段轨、状态胶囊、指标卡、配对码面板替代通用卡片与彩色标签；新增各节点 QPS 实时曲线（消费已有的每秒采样事件）、配对信息一键复制、配对阶段按权重预估分配并发、总并发少于节点数告警；项目没有计划时直接跳转压测计划页；「本机配对地址」端口跟随集群端口输入。

### 编辑器体验

- Body / JSON 编辑器改用 CodeMirror 6：只渲染可视区域，长 Body 输入不再整段重算与重绘；输入法、撤销重做、Tab 缩进与括号匹配使用原生实现。
- 新增 Ctrl/Cmd + F 查找替换（中文面板）与「查找」入口；`{{变量}}` 增加底色，注释、字段名、字符串、数字、布尔与标点重新配色，并补充当前行、选区、搜索命中与括号匹配高亮。

### 修复的问题

- 复制 cURL 报 `NotAllowedError`：Tauri（WKWebView）会同时拦截 Clipboard API 与 `execCommand`，改用官方 `clipboard-manager` 插件写入；浏览器环境仍保留 Clipboard API + 临时 textarea 兜底，统一 31 处复制入口。
- 报告详情与导出中的完整 URL 无法复制、长 URL 被截断。
- 旧报告缺少 Body 指标时显示为 0，误导为「响应体耗时为 0」。
- 「关闭跟随重定向」不生效：手工发送改用不自动跟随的客户端，跳转由 `send_chain` 逐跳处理并在响应中列出完整跳链。
- 「停止」只改 UI 状态：取消标志生效后立即放弃在途请求，不再等服务端返回。
- GET / HEAD 的请求体被静默丢弃：GET 保留用户填写的 Body，仅 HEAD 按协议不带正文。
- 跨域重定向把 `Authorization` / `Cookie` / `Proxy-Authorization` 带到第三方域：仅在同源跳转时转发。
- 声明了 GBK / GB18030 或 HTML `<meta charset>` 的响应被当作二进制：按声明字符集解码，中文不再乱码或变成下载。
- Mock 规则匹配中文路径时切片 panic 导致连接断开。
- SSE 自动重连次数在连接恢复后不归零，累计到上限后永久停连。
- 脚本执行超时或中途抛错时变量未回滚，可能留下半写入值；现在统一回滚到执行前快照。
- cURL 导出缺少认证信息、变量被提前编码：补 Basic / Bearer / API Key（`-u` 与查询参数），`{{变量}}` 保持原样并在导出前替换。
- 抓包单条 body 上限写死 2MB、低内存档不生效：单条保留与采集上限改按当前性能档位（2MB / 5MB）执行。

### 本版本未包含（按计划延后）

- V1.2 并发透视：worker 状态机、按需 worker 快照、自动诊断提示。
- 外部监控指标导入与指标映射（3.6.1 / 3.6.2）。
- 分布式压测二期（mDNS 发现、设备列表、能力上报、权重可视化）与三期（计划级编排、断线重连、跨网段）。
- 真实双机、4h 长稳、多窗口生命周期等人工实机验收。

## 1.1.0 — 2026-11-11

### 界面：「深空钛」视觉重设计

- 设计令牌统一：颜色、圆角、投影、字体全部收敛到 `--fm-*` 变量；清理页面里散落的 hex / rgba / 字面圆角 / 装饰投影与渐变。20 个视图统一为 2/3px 圆角、28px 紧凑行高、等宽数字与发丝描边；选中态统一为左侧 2px 主色内阴影。
- 23 套主题全部重做：每套独立维护画布 / 卡片 / 次级底 / 侧栏 / 描边 / 正文 / 次级文字 / 弱化文字 / 主色 / 明暗等 13 个基色，其余 25 个令牌自动派生；侧栏选中文字自动提亮到 ≥5.5:1。亮色主题的侧栏统一改为深色锚点。
- 主题引擎收敛：`theme.ts` 从 1,140 行手写变量降到约 90 行，新增主题只改 `themes.ts` 的基色表；主题顺序、localStorage 键与启动行为不变。
- 新增 `components.css` 组件层与首帧兜底 `tokens.css`；补齐 13 个历史页面已在用但从未声明的兼容变量（例如 `RequestEditor` 的 `--fm-text-3` 此前一直失效）。
- `PageHeader` 全站重做：等宽铜色 eyebrow、28px 衬线标题、12px 副标题，操作区与标题底对齐。
- 工作台首屏重排：4 宫格 KPI、最近项目 + 今日待办双栏、4 个常用入口、十格上手路径与底部状态条；长教程默认折叠。
- 设置页主题预览改为迷你卡片（侧栏条 + 画布 + 卡片 + 主色点 + 两行文字），23 套差异一眼可见。
- 记事本页头操作顺序改为「搜索 → 截图生成 → 提醒 → 通知 → 设置 → 新建」，主操作靠右，与工具箱 / 项目页一致。
- 功能、路由数量与业务流程不变；12 项导航、快捷键、28px 行高与 32–34px 控件保持不变。

### 新增：响应 HTML 预览

- 响应为 `text/html` / `application/xhtml+xml`（或正文以 `<!DOCTYPE html>` / `<html>` 开头）时，Body 视图从「Pretty / Raw」切换为「源码 / 预览」。
- 预览使用 `sandbox=""` 的 `iframe srcdoc`，脚本、表单、弹窗与顶层跳转全部禁用，并带 `referrerpolicy="no-referrer"`；正文超过 2MB 时只给源码。
- 预览是临时视图，不写入页面现场快照；切回「源码」或按 Ctrl+F 立即卸载 iframe 并恢复响应搜索。
- 预览时 Body 页签角标显示响应体大小；切「源码」不覆盖全局 Pretty/Raw 偏好，避免影响后续 JSON 响应。

### 修复的问题

- 压测报告详情页不跟系统主题、始终固定深色：移除嵌套深色 provider 与「夜航舱」固定作用域，报告页改为跟随当前主题，卡片、表格、图表与状态色全部读 `--fm-*`，23 套主题下均正确。
- 深色侧栏悬停后文字与图标接近黑色，看起来像「点上去变黑」；折叠态同时补上图标放大 1.22 倍与名称提示。
- 窄宽度下响应头指标与 Pretty/Raw 视图切换换行错位。
- 设置页主题选中勾压在缩略图描边上。
- 大文本编辑器行号错位、超大 JSON 格式化阻塞界面（虚拟行号 + 延迟着色，格式化移入 Worker）。
- 请求 / 抓包 / 航仔页面切走再返回丢失现场（改为内存现场 + 后台完成回填）。

### 1.1.0 同时包含（自 1.0.9 起）

- 页面现场保持：请求 / 抓包 / 航仔切走再返回保留现场，后台请求完成后自动回填。
- 航仔（AI）跨页面任务：任务镜像、页面现场交接与后台执行，离开页面任务不中断；上下文预算、场景化提示词、运行记录摘要 / 详情按需加载与参数脱敏。
- 抓包列表按「域名 + 路径」树形化，过滤自动展开命中项。
- 接口资产化：请求版本历史（保留 50 条、合并回滚）、实体 → OpenAPI schema、契约快照 / diff、只读文档站、文档导出（Markdown / HTML）。
- 复用能力：本地 Mock Server、Faker 变量、Postman / Insomnia / Bruno / OpenAPI 导入、Postman 导出、加密异地备份（AES-256-GCM + Argon2id，本地目录 / WebDAV）。
- 协议广度：SSE / WebSocket 实时调试、GraphQL introspection 与 Schema 浏览、Git 友好工作区导入导出。
- 工程化：CLI 补齐 `request send` / `docs export` / `mock start` / `backup upload`；Playwright 冒烟与视觉回归接入 CI；SBOM、版本一致性检查与 release 安全断言。
- 企业交付：最低窗口 900×560、窄屏抽屉导航、启动骨架、>1MB 响应关闭着色、减弱动效、`policy.json` 企业策略、路径与外部协议校验、日志脱敏、诊断包、更新 SHA-256 校验 / 防降级 / beta / 灰度。
- AI 专项：视觉输入、原生 function calling、成本预算与单价、上下文摘要模型、翻页与写回滚、发送前预览、provider 回退、20 条本地评测集、AI 权限模式与工具取消。
- 安全与性能：`audit_logs` 审计表、结构化 JSON 日志 + panic 落盘、项目表阈值分页、内存分档与性能基线。

> 升级说明：数据库结构 6 → 14（1.0.9 为 6；1.1.0 早期为 8，本次新增版本 / 契约 / 审计 / 协议 / AI 治理等表与列），启动时自动增量迁移，只补表补列，不重建、不丢存量数据。默认主题为「宣纸 paper」；亮色主题侧栏统一改为深色，首次升级视觉变化较大，功能与数据不受影响。

## 1.0.9 — 2026-11-04

发布说明：[v1.0.9 发布说明](docs/release/release-v1.0.9.md)

### 抓包分析（新增模块 M9）

- 本机 MITM 代理录制 HTTP / HTTPS，支持 HTTP/1.1 与 HTTP/2；HTTPS 按 SNI 动态签发证书，根证书保存在 `<数据目录>/certs/`
- 默认监听 `127.0.0.1:8888`，端口占用自动向后顺延；监听地址可切 `0.0.0.0`，显示可复制的「电脑 IP:端口」供手机同 Wi-Fi 抓包
- Windows 当前用户根证书一键安装（`certutil -addstore -user Root`，无需管理员），支持重新生成、导出 PEM、查看 SHA-1 / SHA-256 指纹与有效期；状态自动检测（已信任后停止轮询，可手动刷新），检测增加 `certutil` 兜底，修复「已安装却显示未信任」
- 只接管 Windows 当前用户 WinINET 代理，接管前备份、停止时无条件还原；启动时清理异常退出留下的代理备份，避免断网
- 流量按域名分组，支持关键字 / 状态过滤、只看错误、展开折叠与自动滚动；详情含概览、请求、响应、原始报文，Body 可格式化 / 复制 / 另存 / 预览图片
- 全部或单个域名分组导出 HAR 1.2，或导出 ZIP：`index.html` 汇总页、`README.txt`、`summary.json`、`capture.har` 与每条流量的 `meta.json` / `request.txt` / `response.txt`，图片与二进制另存原始文件
- 任意流量可改方法 / URL / Header / Body 重发：自动剔除 `host` / `content-length` / `connection` 等重算头，不跟随重定向，超时 120 秒；录制中经本机代理并新增记录，未录制时直连、响应只在弹窗展示
- 流量只存内存（5000 条 / 128 MB body），重启清空；证书固定（pinning）与 HTTP/3（QUIC）无法解密

### 抓包进阶：断点改包 / 映射 / 弱网

- 断点：按 URL 规则在请求前或响应后暂停，可改方法、URL、头、Body、状态码后再放行，也可直接丢弃；同时挂起上限 32 条、120 秒未处理自动放行
- Map Local：匹配规则后返回内联响应或本地文件（≤ 50 MB），可设状态码、响应头与 Content-Type
- Map Remote：匹配后把请求改写到另一个地址再转发
- 弱网模拟：可配置延迟、抖动、带宽上限与丢包率，超过等待上限直接返回 504
- 规则持久化到 `<数据目录>/capture/intercept.json`，抓包页新增拦截抽屉与断点弹窗，规则可逐条启停

### 记事本与待办（新增模块 M10）

- 四种记录类型：待办、笔记、灵感、参考；待办有状态（进行中 / 已完成）、优先级、截止时间与提醒，其余类型按笔记本视图浏览
- 列表：左栏类型与标签筛选、中间卡片流、右侧 50% 宽度详情抽屉；标签可新建并整块配色，侧栏、列表、卡片颜色一致
- 编辑 / 新建同样走 50% 抽屉，支持 Markdown 正文、标签、置顶、完成、删除与撤销
- 到点提醒：应用内 30 秒轮询，弹出提醒卡片；支持提前提醒、重复（每天 / 工作日 / 每周 / 每月）、稍后 10 分钟（会改写提醒时间并重新到点提醒）、暂停提醒与免打扰时段
- 快速记录：`Ctrl + Alt + N` 全局快捷键唤起迷你窗口，一行文本自动识别截止时间、重复规则、标签与优先级；快捷键注册失败（被占用）会明确提示并可关闭
- 截图生成：粘贴 / 拖入 / 选择截图，调用勾选了「支持图片识别」的模型识别成待办草稿；上传前压缩，原图另存为附件
- 图片附件按内容哈希去重，附件缺失可单独补充；重开抽屉、卡片「稍后」都会同步最新提醒时间
- 数据全部保存在本地 SQLite（`notes` / `note_files` / `note_file_links`），不联网、不上传；工作台新增「今日待办」卡片

### HAR 导入与请求认证加密

- 导入新增 HAR 1.2（浏览器 DevTools / Charles / Fiddler）：按 host 分组建集合，查询串拆进 Params，表单与 multipart 拆进 Form；敏感头保留但默认禁用，base64 上传体跳过
- 请求级认证配置（Bearer / Basic / API Key / OAuth2 的 token、password、value、client_secret）改为 AES-256-GCM 加密入库，启动时自动迁移历史明文，读取时解密

### 航仔 AI Agent：74 → 92 个工具

- 抓包域 +7：`capture_status`、`capture_flow_list`、`capture_flow_get`、`capture_start`、`capture_stop`、`capture_repeat`、`capture_export`
- 测试域 +10：数据集增删改查、套件包导入导出、运行列表、产物列表 / 导出、预检
- 新增 `request_batch_create`：同一集合一次确认最多新建 50 个请求
- `send_request` 传 `requestId` 时完整执行环境脚本 → 前置脚本 → HTTP → 后置脚本与断言；`run_batch` 每个请求同样走完整链路，成功判定改为「2xx/3xx + 断言全过 + 无脚本错误」
- 抓包启停 / 重发 / 导出与测试数据集、套件包、产物导出全部走确认卡，并新增抓包计划预览
- 系统提示词补齐抓包、测试数据集 / 套件包 / 运行列表 / 产物 / 预检规则；工具目录保持核心 27 个，其余按关键词检索

### 界面与请求编辑器

- 侧边栏新增「抓包」与「记事本」；工作台新增抓包卡片、四步上手、手机检查清单与边界提示，以及今日待办卡片
- 抓包页会话栏收窄、详情加宽；重发弹窗限制高度并可滚动；域名分组右键菜单按实际高度修正贴边裁切
- 请求编辑器：修复快速切换标签时上一个接口的响应串到新标签（加载令牌 + 发送归属校验）；切换时先落盘草稿再跳转；新响应或切换 Pretty / Raw 后正文滚回顶部；标签过多时自动把当前标签滚进视野；重命名后快速打开下拉同步更新
- 多标签页记住草稿并按标签恢复；项目页记住上次打开的接口
- README 能力对标新增 Charles 列；新增抓包与记事本文档、对应 skill

### 修复的问题

- 航仔给已保存接口发请求时环境脚本、前后置脚本与断言不执行
- `run_batch` 绕过脚本与断言，失败只看状态码
- 抓包重发必须先录制且不能改参；停止抓包后系统代理残留导致断网；根证书已装却显示未信任
- 域名分组右键菜单贴底被裁、重发弹窗过高无法滚动、分组只能导出 HAR
- 测试运行列表把当前页条数当总数
- 延后 10 分钟提醒只弹一次、不更新提醒时间
- 请求编辑器标签切换后残留上一个接口的执行结果

> 升级说明：数据库结构版本 4 → 6，新增 `notes` / `note_files` / `note_file_links` 三张表并通过迁移补列，不丢存量数据；抓包流量与拦截规则只存本机，不参与数据库迁移。

## 1.0.8 — 2026-11-02

发布说明：[v1.0.8 发布说明](docs/release/release-v1.0.8.md)

### 自动化测试（新增模块）

- 套件模型：`test_suites / test_cases / test_datasets / test_runs / test_run_cases / test_run_assertions / test_artifacts` 七张表；v1.0.7 老库自动补列，不改动存量数据
- 执行引擎：顺序执行、依赖与跳过、失败策略、重试、并发/数据行参数化、套件级 setup / teardown、运行取消与崩溃恢复
- 声明式断言：状态码、响应时间、Header、Body、JSONPath、正则；断言失败即用例失败并记录可读差异
- 数据集：CSV / JSON 内联或文件，嵌套字段以 `{{a.b.c}}` 渲染，运行期变量优先并跨用例传递
- Python 能力：本地解释器探测、显式授权、`context.json / result.json` 协议、pre / post / main 钩子、套件 setup / teardown；输出与日志限长、附件白名单与大小限制、密钥脱敏与脚本哈希审计；随包 `astroman_runtime.py`
- Python 授权入口：「设置 → 网络与安全」新增 Python 脚本开关与解释器路径输入框，可点「探测」直接看到可用版本、失败原因与试过哪些候选命令；预检、CLI 与执行器的未授权提示统一指向该开关
- 报告：每次运行生成自包含 HTML、JSON（schemaVersion 1.0）、JUnit XML、summary.txt 与日志/附件副本；失败聚焦、状态筛选、按用例搜索；每套件保留 50 份，启动清理无主目录
- 自动化测试界面：套件列表与用例编辑（HTTP / Python / 压测）、断言与脚本编辑、数据集维护、运行前预检、实时进度与日志、停止、运行历史、报告生成与打开、附件下载
- 示例项目内置「示例回归（httpbin）」套件：3 个可直接运行的 HTTP 用例，分别断言查询参数回显、JSON 字段回显与 Bearer 认证结果；新库首次启动写入，老库升级时在示例项目尚无套件的情况下补齐
- CLI `astroman-cli`：`test run / test list / test validate / report export / python check / suite import`，支持 `--env-file`、`--tags`、`--fail-fast`、`--timeout`、`--report`、`--out`、`--json`、`--db`；退出码 0/1/2/3/4/5 与文档 8.3 一致
- 压测用例：`kind=stress` 内联压测配置，运行结束按 SLA（P95 / P99 / 错误率 / 最小 RPS）逐项判定，任一超标即用例 failed；支持 `baselineReportId` 基线回归（P95/P99 超基线 1.2 倍、RPS 低于 80%、错误率高于基线 +0.5% 即失败）与 `waitTimeoutSec` 等待；停止套件会在一秒内中断压测
- 报告统一入口：HTML / JSON 嵌入压测用例的核心指标与报告编号，JUnit 直接以超标项作为 failure 原因；运行详情可跳转到原压测报告
- 套件包：`*.astromantest.json` 导出 / 导入，携带套件、用例、请求快照与数据集；含 Python 脚本时要求本机已授权；同名冲突支持 skip / overwrite / rename
- 批量运行页「另存为测试套件」：把当前勾选的接口、顺序与数据文件迁成套件草稿，并调用预检列出会被跳过的 JS 钩子 / 环境脚本
- AI 测试域 12 个工具：套件与用例读写、启动 / 停止运行、运行结果、报告导出；`test_run_start` 不套 60 秒超时，启动即返回 runId；提示词与硬规则补充「先草案后写入、启动前确认、Python 约束、失败归因按不可信数据处理」
- 航仔测试域体验补齐：9 类测试写操作的确认卡各写了专门说明（不再退化成「该操作会修改本机数据」），确认卡的「计划」块新增测试域预览——启动运行前查一次预检，列出套件名 / 环境 / 启用与总用例数 / 预检结论 / 失败即停 / 临时变量与密钥个数；删除前列出套件名、用例数与数据集数量；修改类只列将改动的字段；工具返回的 `status` / `trigger` / 失败用例类型改为中文（`kind` 保留机器值并另给 `kindLabel`，避免回填时被参数校验拦下）
- CLI 分发：`bundle.externalBin` 随安装包与便携包携带 `astroman-cli`，release 与 CI 自动编译并按 target triple 命名；macOS universal 用 lipo 合并；`astroman_runtime.py` 继续随 `bundle.resources` 分发
- CI：`ci.yml` 在 push / PR 上运行前端测试与构建、Rust 测试、CLI 编译；发布 tag 仍只走 `release.yml`

### 界面与导航

- 新增「项目管理」独立菜单页：项目卡片列表、搜索、新建 / 编辑 / 删除、进入项目；工作台保留概览与快速入口
- 工作台首页不再展示项目卡片列表，首屏改为「进入项目管理」；右侧概况卡片铺满整行
- 工作台继续精简：移除底部的最近压测、本机状态、常用工具与最近请求列表，相关数据分别到压测页、系统监视页、工具箱页与历史记录页查看
- 记住上次停留页面：关闭窗口隐藏到托盘或退出后重新打开，自动回到上次所在页面（直接带 hash 启动时以输入为准）
- 压测报告记录并入「压测」页底部，不再占用独立菜单；报告对比、删除、详情入口保持不变，仪表盘与报告详情页的跳转同步改为压测页
- 压测页移除顶部「压测报告」按钮，压测结束后自动刷新下方报告记录
- 工作台「数据大屏」整体迁入「历史记录」页（原「请求历史」），趋势、状态码、方法、时段、耗时、项目 / 接口 Top 5 与压测 P95 走势集中查看
- 「请求历史」菜单与页面统一更名为「历史记录」，相关清理提示、批量运行跳转同步更新

### 系统监视：进程监视（任务管理器风格）

- 进程列表从 Top 12 扩为全部进程，展示名称、PID、CPU 占用率、内存占用与占比、可执行文件路径，默认按 CPU 排序，可切换按内存排序
- 支持按进程名 / PID / 路径搜索，可勾选「只看高占用」（CPU ≥ 50% 或内存占物理内存 ≥ 10%），高占用行标红并带标签
- 新增「结束进程」操作：二次确认后终止目标进程；拒绝结束 AstroMan 自身与 System、csrss、lsass、winlogon 等系统关键进程，权限不足时返回明确错误
- 进程表布局整理：名称与路径靠左、PID / CPU / 内存数值右对齐，固定列宽避免宽屏下被随机拉伸；高占用改为左侧红色标记 + 标签，不再整行染色
- 系统监视页间距与图表响应式调整：系统信息卡片与上方模块留出间距，中等宽度下趋势图改为两列并让第三张铺满

### 工具箱：新增 17 个工具（75 → 92）

- **JSON**：JSONPath 查询（`$.a.b[0]` / `$..name` / `$.list[*]`，输出命中路径与合并结果）、JSON 结构化对比（`---` 分隔两段，按路径列出增删改）、JSON 生成 Schema（draft-07，识别 date-time / email / uuid / uri）
- **加密编码**：TOTP / HOTP 动态口令（Base32、SHA-1/256/512、上下周期与 otpauth 链接）、JWT 验签（HS / RS / PS / ES 全系列，公钥支持 PEM 与 JWK，校验 exp / nbf）、Base58、Ascii85 / Base85、Quoted-Printable、文件哈希校验（拖入文件流式计算 MD5 / SHA-1 / SHA-256 / SHA-512 / CRC32）、图片 Base64（双向 + 预览）
- **文本**：文本脱敏（手机号 / 身份证 / 邮箱 / 银行卡 / IP / 姓名）
- **格式化**：Markdown 预览（实时渲染，可查看与复制 HTML）
- **开发辅助**：测试数据生成（姓名 / 手机号 / 身份证 / 银行卡 / 统一社会信用代码 / 地址 / 公司，校验位真实有效，导出文本 / CSV / JSON / SQL）、证件与卡号校验（身份证校验位与出生日期、USCC、银行卡 Luhn、手机号）、ULID / NanoID
- **网络**：User-Agent 解析（含微信 / 企微 / 钉钉 / 支付宝 / curl / Postman）、HTTP 原始报文解析（起始行、查询参数、全部头、Body 与缺失头提示）

### 工具箱平台能力

- 收藏：卡片星标与详情页收藏按钮，最多 20 个，持久化到本机
- 最近使用：打开即记录，最多 10 个，列表页顶部快捷入口，可一键清空
- 别名搜索：`ToolDef.aliases` 并入搜索，`jp` / `打码` / `b85` / `ua解析` 均可命中
- 新增 38 条单测：JSONPath、JSON diff、Schema、编码往返、脱敏、造数校验位、ULID、UA / HTTP 解析、TOTP 官方测试向量、JWT 验签

> 本版本方案文档：自动化测试见《AstroMan的自动化测试方案》，工具箱见《AstroMan工具箱v1.0.8技术方案》，压测能力提升见《AstroMan压测能力提升与报告优化技术方案》。

### 本地能力补强（可信执行 + 数据兜底）

#### 脚本沙箱

- 前置 / 后置 / 环境脚本改为在独立 Web Worker 中执行，主线程只负责 `terminate()` 与收结果；`while(true)` 之类的死循环不再卡死界面
- 脚本超时可配 1–30 秒（设置 → 密钥与加密 → 脚本沙箱），默认 5 秒；超时直接终止 Worker 并把本次脚本写入的变量**回滚**到执行前快照
- 超时错误文案带阶段与耗时：`脚本执行超时（5s），已终止（前置脚本）；变量改动已回滚`
- Worker 不可用（老 WebView / CSP 受限）时自动降级为主线程同步执行，行为与旧版一致，不会因环境差异直接报错
- `scriptRunner.ts` 的纯函数签名保持不变，新增 `executeScriptJob()` / `setRuntimeVars()` 供 Worker 与主线程共用

#### 密钥加密

- 敏感环境变量与 AI 接口 Key 改用主密钥 AES-256-GCM 加密后入库，格式 `enc:v1:<base64(nonce || ciphertext)>`，AAD 绑定「表名:列名」—— 密文搬到别的列解密必然失败
- 主密钥三种来源：Windows 凭据管理器（推荐）、降级文件 `keys/master.key`（界面上明确标注「等同于没有加密」）、口令模式（Argon2id 派生，密钥不落盘）
- 口令模式下启动后处于锁定状态，需在设置页解锁；锁定期间敏感变量为空，相关请求会失败并给出原因
- 环境变量列表对敏感项只返回掩码 `••••••` 与 `hasValue`；保存时若提交值是掩码或空，沿用旧密文，避免「改一个普通变量把整个环境的密钥清空」
- v1.0.7 的 `v1:` 静态混淆格式仍可读取，启动时自动迁移为 `enc:v1:`；老库升级不丢值
- 密钥包导出 / 导入（口令加密）：换机或重装前先导出，否则已加密的值在新机器上解不开；导入前做只读预检，选错文件不会覆盖现有密钥
- 主密钥按数据目录隔离：钥匙串条目改为 `AstroMan/master-key/<数据目录指纹>`，多份安装、开发实例与测试库不再共用同一个条目互相覆盖；旧版共享条目会在首次启动时自动迁移到新条目，已有数据不受影响
- 启动时校验主密钥：`key_check` 密文 + 密钥指纹 + 抽样解密（老库兜底）三重确认「这把钥匙就是加密这批密文的那把」；对不上时不再把解不开的值静默当空串，设置页「密钥与加密」直接提示「主密钥与已保存的密钥值不匹配」并给出受影响条数
- 测试与 CI 构建永不写系统钥匙串（`keyring_allowed`；也可用 `ASTROMAN_DISABLE_KEYRING=1` 强制走文件密钥）。此前测试通过 `AppState::headless` 用临时库跑，首次启动会生成新主密钥并写进共享钥匙串条目，把真实安装的密钥覆盖掉
- 「导入密钥包」在密钥已不匹配时也能成功：旧版会因为「用错钥匙重加密」整体报错，而这条路径正是密钥丢失时的恢复手段
- 迁移 `v1:` 旧格式时，解不开的条目不再静默跳过，日志指出服务商编号并提示重新填写
- 日志写入入口统一脱敏：本次运行解密过的敏感值会被登记，写日志时替换成 `••••`

#### 备份与恢复

- 启动后自动快照（每天一份、每周一份），保留策略：日备 7、周备 4、恢复/升级前快照各 10，总量上限 2GB
- 快照用 `VACUUM INTO` 写入 `.part` 再改名，失败不会留下半个文件；写之前检查剩余空间 ≥ 库大小 × 1.5
- 恢复不原地替换：写入 `restore.pending` 标记 → 重启 → 启动时在打开连接池之前完成替换，并先把当前数据备份成 `pre-restore` 快照
- 数据库自检：`quick_check` 每次启动自动跑（秒级），`integrity_check` 只在设置页手动触发；启动自检发现损坏会提示并保留现场
- 诊断包导出：日志片段 + 环境信息 + 表统计，不含请求正文与密钥
- 迁移前自动快照：库结构升级前先留一份 `pre-migrate`，升级失败可从设置页回退

#### 二进制响应

- 响应正文按形态分流：文本直接返回（上限 5MB，超出截断并提示），二进制落盘到 `responses/` 并返回相对路径，超过 2MB 的文本响应同时保留截断正文与完整落盘文件
- 图片 / PDF 返回 64KB 预览（Base64），前端用 `asset:` 协议或 data URL 直接显示；自定义数据目录下自动降级为缩略图，不影响可用性
- 内容判定链：解压 → `Content-Type` / `Content-Disposition` → 魔数嗅探（PK / %PDF / PNG / JPEG / GIF / gzip）→ UTF-8 校验，避免把 zip 当文本渲染成乱码
- 「另存为」在响应已落盘时走文件拷贝而不是回写正文，导出的是完整文件；新增 `file_write_binary` / `file_copy` / `response_file_path` 三个命令
- 响应文件清理：30 天、单目录 1GB LRU，启动后异步执行；压测运行中自动退让，不抢 IO

#### 耗时分解与重定向

- 用 `connector_layer` 包装 `ProbeService` 统计建连：`call()` 是否被调用就是「是否新建连接」，复用连接时 `connectMs = 0` 且 `reusedConnection = true`（界面明确标注「这是没有新建连接，不是连接很快」）
- 响应区新增「计时」页签：DNS / TCP+TLS / 等待首字节 / 正文下载四段瀑布图，附代理场景「不含代理握手」的口径说明
- 重定向改为手工跟随（最多 10 跳），每跳记录状态码、Location、主机与耗时；303 与 301/302 的非 GET 会改写成 GET
- 请求取消：发送中可点「停止」，50ms 轮询取消标志，连接 / 等待 / 下载阶段都能中断；取消的结果标记 `cancelled`，界面提示「已停止」而不是报错
- 重试：仅对 408 / 429 / 5xx，退避 200 → 400 → 800 ms，尊重服务端 `Retry-After`（上限 10s）；默认只重试幂等方法，非幂等需显式勾选
- 发送选项面板（协议 / 重定向 / 重试）作为本地偏好保存，不改动接口定义

#### 协议与压缩

- 支持按请求切换协议（自动 / HTTP/1.1 / HTTP/2），响应头旁显示实际协商结果；选择 HTTP/2 且 URL 是 `http://` 时直接报 `E_PROTOCOL`（h2c 需要预置知识，暂不支持）
- HTTP/2 下自动剔除 `connection` / `keep-alive` / `transfer-encoding` 等 8 个禁用逐跳头，被剔除的头会在 Headers 页签列出并说明原因
- 启用 `brotli` / `deflate` 解压，压缩前后字节数分别记录，响应区可见「压缩传输：x KB → 解压后 y KB」

#### 数据库与迁移

- 库结构版本升到 2（`PRAGMA user_version`）；库版本高于程序时拒绝启动并提示升级程序，不再静默读坏数据
- 迁移从「逐条 `let _ =` 吞掉所有错误」改为判存式：`PRAGMA table_info` 先判列是否存在，只忽略「列已存在」，其它错误上报并中断；整个迁移包在一个事务里
- 启动时校验核心表（projects / collections / requests / environments）是否存在，缺失报 `E_CORRUPT` 而不是后续随机报错
- 新增 `app_meta` 表存主密钥创建时间等元信息（主密钥本身不入库）

#### 日志与门禁

- 日志落盘到 `logs/astroman-YYYYMMDD.log`，单文件 5MB、保留 7 天，按天滚动并自动清理
- CI 增加四道门禁：`cargo fmt --check`、`cargo clippy -- -D warnings`、三处版本号一致性校验、Rust 覆盖率；首次接入清理了 29 条 clippy 告警
- 覆盖率门禁单独一个 `coverage` job（`ubuntu-latest`，tarpaulin 的 ptrace 后端只支持 Linux x86_64），阈值与排除项集中在 `src-tauri/tarpaulin.toml`：只统计 lib 测试、排除 `main.rs` 与 `bin`，`fail-under` 取 25% 先做防倒退，报告（XML / HTML）作为 artifact 上传；门槛目标仍是全量行覆盖 60%，按版本分批抬升
- 新增 `scripts/sync-version.mjs`：`node scripts/sync-version.mjs` 校验、`node scripts/sync-version.mjs 1.0.8` 统一 `package.json` / `tauri.conf.json` / `Cargo.toml`
- 仓库补 MIT `LICENSE`

### 压测与报告（QPS 指标组 + 体验修正）

- 压测弹窗「选择目标接口」改为一行三列：项目 30% / 环境变量 20% / 接口 50%，下拉撑满各自列宽；接口下拉双行展示「方法色标 + 接口名称 / URL」，选中后回显只留「方法 + 名称」，下方的目标卡片展示接口名称、所属集合与完整地址
- 接口下拉里的 URL 用当前环境的非敏感变量渲染成完整路径（如 `http://localhost:8080/post`），不再是 `{{base_url}}/post` 模板原文；变量缺失时保留占位符，敏感变量不出后端
- 压测报告「被测目标」「请求地址」改为记录**渲染后的实际地址**（含变量替换与拼接的查询参数）；此前存的是模板原文，报告里会看到 `{{base_url}}/xxx`。老报告重新导出时用运行明细里第一条请求的 URL 兜底还原
- 弹窗内控件统一 32px 高度、13px 字号，区块间距与卡片内边距整体收紧，可视区域能多显示约三分之一参数
- 新增统一 QPS 指标组（`qpsOverview()`）：平均 / 峰值 / 最低 / 90% 分布 / 单并发 / 目标 QPS 与达成率，页面与两种导出共用同一口径，避免同一个报告里「平均 QPS」三处数字不一致；最低 QPS 与 90% 分布共用稳态窗口（剔除升压段与末点），不会被升压首秒拉低成几十 req/s
- 报告详情页 KPI 由 8 张扩到 10 张（5 列两行），新增「90% 分布 QPS」（悬停说明口径）与「单并发 QPS」；标题区增加「目标 QPS · 达成 x%」；统计表的 QPS 区补齐最低 QPS、单并发 QPS、目标 QPS 与达成率
- HTML 报告：核心指标卡「平均 RPS」改为「平均 QPS」，新增 90% 分布 QPS 与单并发 QPS 两张卡（原「持续时长」移到封面已有位置）；摘要句同时给出平均 / 90% 分布 / 峰值三个 QPS 值；指标总览与口径定义补齐最低 QPS、单并发 QPS、目标达成率，分阶段表头统一为 QPS
- Excel 报告：概览页新增 90% 分布 / 最低 / 单并发 / 目标 QPS 与达成率 5 行；采样明细、分阶段汇总、配置快照的表头由 RPS 统一为 QPS
- 压测页实时指标新增「平均 QPS」，「当前 RPS」更名为「当前 QPS」，吞吐图副标显示本次采样峰值 QPS

### 外观与航仔（主题 8 → 21 套、可拖拽宇航员）

- 配色主题从 8 套扩到 **21 套**：新增紫罗兰、天青、薄荷、珊瑚、可可、青柠、钢蓝、陶土红 8 套浅色，与靛夜、梅夜、松夜、岩夜、极光青 5 套深色（共 14 浅 / 7 深）；每套覆盖 35 个 `--fm-*` 颜色与阴影变量（背景 / 卡片 / 边框 / 正文 / 侧栏 / 代码块 / JSON 着色 / 阴影；HTTP 方法色与圆角沿用 `main.css`），设置页网格按 `auto-fill` 自动换行
- 浅色里的「陶土红」是克制的暖红：主色取低饱和砖红 `#b8564a`（白字对比度 4.7:1），底色用微暖的米调而非纯白，长时间看表格与日志不刺眼；危险色仍保留更纯的 `#c33a30`，避免与主色混同
- 航仔入口从「贴右侧的小机器人」换成**宇航员形象**，直接用设计稿出图（`src/assets/buddy.png`，288×483）：四边泛洪去底 + 边缘羽化 + 轻度锐化，抠出透明底贴图，外形与大弧面深蓝面罩、双准线发光眼、白色装甲配青绿光条、胸口「AI」徽标、分段机械关节与厚底靴完全一致；待机上下浮动，悬停放大、拖拽倾斜；侧栏 / 空状态 / AI 抽屉的图标为同款线框版
- 航仔支持**按住拖拽**到窗口任意位置，松手停在原地并记住坐标（`astroman.buddy.pos`），重启后复位；拖拽时按水平速度倾斜、松手回正，有挂件甩动的手感，靠近窗口边缘自动收进可点区域
- 单击（位移 < 4px 才算点击）进入航仔页面，拖拽不会误触发；键盘 Enter / Space 同样可打开；首次使用浮出一次「可以拖着我走」的提示；`prefers-reduced-motion` 下关闭全部动画

## 1.0.7 — 2026-10-29

### 品牌与安装

- 项目更名为 **AstroMan**，内置 AI 助手「小HI」更名为「航仔」
- 新增 AstroMan 全套图标：macOS `icns`、Windows `ico` / 多尺寸 PNG、托盘图标、NSIS 安装器图标与 GitHub 社交预览
- Windows 提供标准包（约 5MB，缺 WebView2 时联网补齐）与离线包（约 211MB，内置 WebView2），同时支持 x64 / x86 / 便携版
- macOS 最低支持降到 10.15（Catalina），dmg 仍为 Intel + Apple Silicon 通用包
- 重写 README，并把安装、功能、脚本、压测、工具箱、AI、开发、FAQ、路线图拆分到 `docs/`

### 数据迁移

- identifier 从 `com.fbinhttp.app` / `com.finkmeter.app` 迁到 `com.astroman.app`，自动复制旧配置
- 数据目录改为 `AstroMan`、数据库改为 `astroman.db`，自动从 `FbinHttp` / `FinkMeter` 迁移（含 WAL / SHM）
- 自定义数据目录里的旧数据库自动改名；旧项目导出格式 `fbinhttp.project` / `finkmeter.project` 仍可导入

### 航仔（AI Agent）

- 停止生成：随时中止模型输出，丢弃在途工具结果，不再自动调工具
- 工具硬超时：普通 60 秒、文件类 120 秒、批量为轮数 × 单请求超时，压测不误杀
- 自动重试：首个增量前 429 / 5xx / 网络错误按 `Retry-After` 重试 ≤2 次，已出字只保留手动重生成
- 上下文预算与异步摘要：按模型窗口动态分配，预算条实时显示轮次 / token / 费用 / 占用，历史过长自动压缩
- 安全加固：工具结果、附件、页面快照统一不可信数据隔离；API Key 只回显掩码；CSP 收紧；导出覆盖二次确认
- 工具生态扩到 61 个业务工具 + `tool_search`，工具目录分层，结果带 `summary / total / truncated`
- 动态模型清单（缓存 24 小时）、最大输出 token 与超时配置
- 结构化确认卡：任务 / 影响对象 / 计划 / 参数 / 风险 / 预检
- 消息级操作：复制、引用、重新生成、编辑重发、删除
- 复盘时间线：按轮次查看工具调用、耗时与结果，导出脱敏诊断包
- 会话搜索、置顶、导出 Markdown、首轮自动标题
- 页面内 AI 按模型窗口分配上下文，大报告保留头尾

### 压测引擎与报告（能力提升）

- HTML 报告全面重设计为正式交付物版式：封面（结论徽章 / 编号 / 关键信息）+ 目录 + 7 个编号章节 + 3 个附录，打印时封面独立成页
- 图表引擎重写：完整时间轴与数值刻度、目标 RPS / SLA 阈值参考线、升压期高亮、面积填充，修复旧版拉伸变形与无坐标轴问题；新增响应时间累积分布（CDF）图
- 自动结论与叙述层（reportNarrative）：通过 / 有条件通过 / 未通过三档判定，关键发现（饱和、错误窗口、尾部放大、RT 漂移、施压端瓶颈）与 P0/P1/P2 优化建议全部自动生成并绑定数据依据
- 体检打分系数按真实业务分布校准（稳定性 ×150、尾部 ×25），阶梯加压容量维度改用阶段稳态 RPS 峰值，避免被低压阶段稀释
- 分阶段汇总新增「扩展效率」（吞吐增幅 ÷ 并发增幅），Excel 新增「优化建议」工作表；修复 Excel 压测模式显示原始枚举的问题

- 并发上限由 500 放开到 5000（引擎与前端统一常量），支持单机万级 QPS 摸底；并发 > 1000 时给出资源与端口提示
- 新增「明细记录」策略：完整 / 1% 采样 / 关闭 / 自动；自动档按预估与实测 QPS 只降不升（≥2000 转采样、≥5000 关闭），降档通过进度事件提示
- 采集逻辑下推到请求路径：关闭明细时不再读取响应体、不序列化请求头；响应体改为**始终排空**，修复响应体 > 2KB 时连接无法复用、高 QPS 下退化成每请求一次 TCP 握手的问题
- 流量统计修正：chunked 响应不再被 2000 字节封顶；新增发送方向字节统计，报告可给出「总流量（入 + 出）」
- 采样口径修正：每秒 QPS 改按真实采样间隔归一（`Δcount / Δt`），高负载下不再虚高
- 进度事件改为下发增量采样点，8 小时长压测不再每秒克隆全量序列（原 O(n²)）；长压测自动放宽采样间隔（>2h 为 2s，>6h 为 5s）
- 连接池空闲连接上限按峰值并发放开，普通请求客户端保持原值；错误/明细丢弃均新增计数，报告可见「已丢弃 N 条」
- 报告新增：统计表（对齐 JMeter）、90% 分布 QPS（剔除升压段）、收发带宽、错误双口径占比、Top 5 错误、Top 10 慢请求
- 报告新增图表：并发趋势、错误率、字节吞吐、TTFB、成功失败堆叠、负载-延迟散点，RT 趋势补 P50 线；全部 SVG，超 300 点自动降采样
- 报告新增自动分析：阶梯模式饱和拐点检测（最大有效容量 = N 并发 / M QPS）、四维体检打分（容量 / 稳定性 / 错误 / 尾部延迟）、数据自洽校验
- 报告新增可编辑的测试场景与报告总结、施压端信息卡（核数 / 内存 / 压测期 CPU 与内存峰值）
- HTML 报告不再内嵌采样、请求、错误三张明细表，体积与压测时长脱钩；明细改由「导出请求明细 CSV / 错误明细 CSV」后端流式直写（几十万行不占内存，UTF-8 BOM 兼容 Excel）
- 报告页新增「清理逐请求明细」，只删明细、保留汇总与采样

### 请求与体验

- 请求页环境变量抽屉、项目页记住上次接口、全局错误弹窗与脚本错误行号定位
- README / 文档 / 发布说明中英命名统一为 AstroMan

### 问题修复

- 修复长回答无法中断、停止后仍继续调工具
- 修复工具可无限挂起、失败后没有超时反馈
- 修复 429 / 5xx / 网络抖动直接失败、没有恢复机会
- 修复长会话超出模型上下文后直接报错
- 修复工具结果、附件、页面快照可能被提示词注入
- 修复服务商列表与日志可能出现明文 Key
- 修复 42 个工具全部写进提示词导致的膨胀与选错工具
- 修复列表类结果被模型逐条计数、把截断当成完整数据
- 修复消息无法复制、重新生成、编辑重发
- 修复工具调用链路不可复盘、会话难搜索与导出
- 修复模型清单写死、Anthropic 输出上限与超时不可配
- 修复写操作确认只有纯文本、信息不完整
- 修复页面内 AI 固定只截前 12k、丢掉报告尾部关键指标
- 修复 Windows 任务栏 / 安装器图标带白色底板、安装包缺少离线能力
- 修复打开抓包页后整个软件卡顿：流量列表改为浅层响应式且只在条数变化时刷新，详情正文格式化结果缓存、超大 Body 跳过美化，状态 / 流量 / 拦截轮询合并为一次
- 修复抓包时反复闪 CMD 控制台窗口：证书状态查询等子进程统一隐藏窗口，轮询降到 10 秒并在已信任后停止
- 修复抓包查询阻塞界面：流量 / 详情 / 导出 / 证书等命令移出主线程，代理运行时改为多线程
