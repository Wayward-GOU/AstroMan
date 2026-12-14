AstroMan v2.0.1 — 本地优先的 API 调试、抓包、压测、记事本与开发工具箱（可选用自建 relay 做公网分布式压测）。

### 下载
- macOS 10.15+（Apple Silicon / Intel 通用）：`AstroMan_*_universal.dmg` + 一键安装脚本 `install-macos.sh`
- Windows 10/11（x64）：`AstroMan_*_x64-setup.exe`（约 5MB，缺 WebView2 时联网补齐）
- Windows 离线安装（断网 / 内网）：`AstroMan_*_x64-offline-setup.exe` / `AstroMan_*_x86-offline-setup.exe`（约 211MB，内置 WebView2）
- Windows 10（32 位 x86）：`AstroMan_*_x86-setup.exe`
- Windows 便携版（无需安装）：`AstroMan_*_x64-portable.zip` / `AstroMan_*_x86-portable.zip`，解压双击 `astroman.exe` 即用；安装器报错时优先用这个
- Linux relay 服务端（最小离线包）：`astroman-relay.tar.gz`（一个压缩包，含 relay 代码、安装 / 卸载 / 运维脚本、systemd 单元与五篇 relay 文档；上传解压后执行 `sudo bash deploy/install.sh` 一条命令装完并打印连接信息；Ubuntu 22.04+ / CentOS Stream 9+ 开箱可用，CentOS 7 需 `PYTHON_BIN` 指向 3.9+ 且控制面端口 >1024；端口可用 `--control-port / --tunnel-port / --admin-port` 自定义，默认 443 / 8443 / 9443。固定链接始终指向最新版，锁版本用 `astroman-relay-<版本号>.tar.gz`）

> 系统要求：Windows 10 1809+ / Windows 11（ARM64 可直接运行 x64 包）；macOS 10.15+。Windows 7 / 8 / 8.1 与 macOS 10.14 及更早系统无法运行。
> 标准安装包约 5MB，缺 WebView2 时安装过程联网补齐；断网、内网、LTSC / Server 机器请用带 offline 的安装包。
> macOS dmg 是通用包，已内置 Intel（`x86_64`）与 Apple Silicon（`arm64`）两个切片，**Intel Mac 无需单独下载 Intel 版**。
> 若出现「Apple 无法验证 AstroMan.app 是否包含可能危害 Mac 安全或泄漏隐私的恶意软件」，这是系统对未公证应用的拦截，与芯片架构无关。
> 若提示「AstroMan 已损坏，无法打开，你应该将它移到废纸篓」，是浏览器下载带来的隔离属性问题，不要点「移到废纸篓」，在终端执行 `sudo xattr -dr com.apple.quarantine /Applications/AstroMan.app` 后重新打开即可。

### macOS 安装（推荐一键脚本）
脚本会自动校验本机架构、安装到「应用程序」、清除隔离属性、ad-hoc 重新签名并启动：

```bash
curl -fLO https://github.com/Wayward-GOU/AstroMan/releases/download/v2.0.1/install-macos.sh
bash install-macos.sh v2.0.1
```

手动安装：把应用拖到「应用程序」后，打开「系统设置 → 隐私与安全性」，在「安全性」一栏点击「仍要打开」并输入密码（macOS 15 起右键「打开」不再能绕过该提示）；或在终端执行 `sudo xattr -dr com.apple.quarantine /Applications/AstroMan.app`。

### Windows 安装
双击安装，可选语言与安装目录，当前用户安装无需管理员权限；标准包在缺 WebView2 时自动联网补齐，离线包无需联网。

> 安装包已做 ad-hoc 签名但未做 Apple 公证，SmartScreen / Gatekeeper 首次提示属正常现象。

### 本次更新（v2.0.1 重发）

> 本次为 v2.0.1 的修包重发，只列本次构建相对初版的改动；初版能力（面板指标 / 2FA / 票据、节点身份与追溯、自定义端口与 CentOS 7 适配）全部保留。

**分布式压测（局域网）**
- 自动开始看门狗：从节点全部配对就绪后自动下发配置、全部就绪后自动开跑，界面显示倒计时；计划绑定了参数 / Token 池时自动停手并提示人工确认，不再出现「点了没反应」
- 主节点仅调度：`master_participates=false` 时主节点不跑本地引擎、不占并发、不进报告节点，结算也不等它
- 运行期采样上界：单节点最多保留 3600 条，超出后把最旧的两秒合并为一条，总量与直方图不丢，长任务内存有明确上界；合并落库后回落到 300 条诊断窗口
- 准备阶段在途配置预算 256MB：大池加密切片按回执释放名额，避免 64 节点同时排队把主节点内存打满
- 快照 `seq` 单调：前端据此丢弃迟到的旧快照，长任务下不再因为 1s 轮询与事件并发而界面抖动
- 集群端口并发连接上限（`MAX_NODES + 16`）：半开连接与洪泛不会耗尽句柄；心跳按 `(org_id, device_id)` 定位，同名设备不再串状态
- `done` 帧 7MB 预算：超限依次裁剪错误样例（保留 20 条）、URL 统计、池统计，避免超限断连导致整份报告被标为「不完整」
- 断线重连后的采样按秒去重，峰值与采集健康度、调度时间线在同一条链路上更新

**公网分布式压测（relay）**
- 断线重连：主节点签发 `resumeToken` 并维护连接代数，旧连接迟到的断开通知被忽略；公网任务断线先进入宽限期（`wan_grace_sec` 可调），到期才判失联；重连次数计入节点详情
- 隧道可靠性：配对看门狗回收半开隧道；写缓冲前置判定 + `drain` 超时，对端零窗口时按硬上限回收而不是永久挂住；曾接通的隧道断开后自动续签票据（每任务每设备最多 3 次），从未接通则向主控回报失败原因
- 生命周期级联：任务关闭 / 过期 / 熔断、设备吊销都会同步关闭相关隧道，已吊销设备无法继续参与压测
- 邀请一致性：接受邀请后票据发放失败（多为隧道配额打满）时，邀请回滚为待响应并释放设备，不再出现「已接受但没有隧道」的卡死状态；主控只在票据签发成功后才收到「已接受」
- 安全与限速：匿名建组织按来源限速，PBKDF2（建组织与 `org.rotate`）全部移入线程池，轮换口令不再卡住事件循环；单连接 50 条/秒、认证失败 10 次/分钟、超长行与畸形 JSON 都有明确错误码；心跳表、认证失败表、来源限速表按分钟淘汰
- 存储：写连接 `busy_timeout`，面板审计检索走独立只读连接（关键词全表扫描不再抢写锁）；任务 30 天 / 邀请 7 天 / 审计 90 天分层清理，保留窗口内审计哈希链连续
- 容量建议：单个 relay 默认 512 条隧道，请保证「并发任务数 × 单任务节点数 ≤ maxTunnels」，超限现在会明确报错并干净回滚

**relay 运维面板**
- 会话空闲上限 `adminSessionIdleMinutes`（默认 30 分钟，0 表示关闭），会话与登录来源 IP 绑定，来源变化需重新登录；失败登录表按来源淘汰
- 面板连接 30s socket 超时，keep-alive 空转连接与慢速请求不再长期占用 handler 线程
- 修复：面板任务页始终为空——任务管理器同名属性覆盖了 `/api/jobs` 的 provider 方法

**桌面端数据与报告**
- 报告跟随 `retentionDays` 与请求历史同口径级联清理，设置页文案与实际行为一致
- 启动时按空闲页阈值（约 8MB）自动 VACUUM，删除大量报告后库文件真正缩小，而不是只增不减

**文档与测试**
- relay 部署 / 运维 / 联网 / 安全 / 协议五篇文档与 `relay.example.json` 同步会话空闲、连接上限、邀请回滚与容量建议
- 回归基线：Rust lib 573 项、relay Python 200 项、前端 vitest 484 项；新增 relay 会话空闲与来源绑定、邀请回滚、面板任务列表等回归用例

### 主要功能
- 项目 / 集合 / 接口管理：cURL、Postman / Apifox、OpenAPI、HAR 导入，项目 JSON / OpenAPI 导出，接口全局搜索
- HTTP 调试：Params / Headers / Body、环境变量与环境脚本、前置 / 后置脚本、断言测试、代码片段；JSON Body 支持注释与语法着色；请求页右侧直接管理环境，项目页记住上次打开的接口
- 抓包分析：本机 MITM 代理、HTTPS 解密与根证书、系统代理接管、手机同 Wi-Fi 抓包、域名分组、HAR / ZIP 导出、改参重发、断点改包、Map Local / Map Remote、弱网模拟
- 记事本与待办：四种类型、自然语言快速记录、多标签、应用内提醒与稍后提醒、截图生成待办、图片附件、托盘与全局快捷键
- 航仔（AI 助手）：147 个工具（134 业务 + 12 工具箱 + tool_search，含 22 个测试域、9 个抓包域、22 个集群域与 10 个池工具），可建项目与接口、真实发送请求、写脚本、批量运行、发起压测、查集群与变量体检、管理数据池、抓包查询 / 重发 / 导出、查历史与报告、汇总 Token 用量；支持停止、重试、上下文预算与摘要、确认卡、复盘时间线、会话管理、跨页面后台任务与页面现场交接
- 自动化测试：套件 / 用例 / 数据集、Python 钩子、声明式断言、压测用例 SLA 与基线门禁、HTML / JSON / JUnit 报告、套件包导入导出与 CLI
- 批量运行：多接口按迭代次数或 CSV 每行参数化执行，环境变量、前置 / 后置脚本与断言全部生效，单次上限 5000 个请求
- 本地压测：固定并发与阶梯加压、RPS 限速、SLA 验收、逐请求明细与 JSON / HTML / Excel 报告导出
- 数据大屏与请求历史：近 14 天趋势、状态码 / 方法 / 耗时分布、项目与接口 Top 5、压测 P95 走势；历史保留 10 万条
- 脚本加密：AES / DES / 3DES 加解密、MD5 / SHA / HMAC 摘要、RSA 公钥加密，满足签名与密文入参场景
- 系统监控、离线工具箱（9 大类 92 个工具）、自动更新、单实例与窗口状态记忆
