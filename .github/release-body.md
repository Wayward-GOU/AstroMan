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

### 本次更新（v2.0.1）

**relay 部署：自定义端口与 CentOS 兼容**
- 安装脚本新增 `--control-port` / `--tunnel-port` / `--admin-port`（默认 443 / 8443 / 9443），初始化生成的 `publicUrl` 跟随控制面端口，加入串里的隧道端口跟随隧道面端口；`handoff` / `join` 未显式指定时读取 `relay.json` 的 `listen.tunnel`，自定义端口后不会再把客户端指回 443 / 8443
- `relay-ctl status` 从 `relay.json` 读取三个实际端口做监听检查与健康检查，不再写死默认值；`relay-ctl` 支持 `--dir` 自定义安装目录（解析软链与脚本目录，不再固定 `/app/astroman`）
- 安装器支持 `PYTHON_BIN` 指定 3.9+ 解释器，并把实际路径写入 systemd 单元与 `.python`，修复 CentOS 7 / conda / pyenv 环境因系统 `python3` 版本过低启动失败；证书生成改用临时 OpenSSL 配置写扩展项，兼容 CentOS 7 自带的 OpenSSL 1.0.2（不再依赖 `-addext`）
- relay 离线包纳入部署、运维、联网、安全、协议五篇文档，服务器无外网也能查操作说明

**公网 relay 运维面板**
- 新增 Prometheus 文本指标 `GET /metrics`（`text/plain; version=0.0.4`），面板令牌或会话令牌均可抓取，附 `relay_uptime_seconds`
- 审计改为服务端检索与游标分页（`limit / before / kind / org / device / job / q / since / until`），搜索覆盖全量历史；面板新增事件筛选与「加载更多」
- 新增「票据」页：查看已用 / 上限、过期与状态，逐张或勾选批量撤销（`POST /api/tickets/revoke`，去重、单次 ≤ 100），逐张写审计
- 设备页 / 票据页支持导出 CSV（UTF-8 BOM，Excel 中文不乱码，防公式注入）；组织页新增在线主控来源 IP（`GET /api/masters`）
- 概览新增数据目录磁盘占用与 CPU / 内存 / 磁盘告警条（≥90% / ≥85% 提示，≥95% 标红）；任一接口失败在状态栏列出失败路径
- 修复：吊销组织 / 中止任务 / 强制下线协程未执行却返回 200（现调度回事件循环并校验 404）、注册表并发读取偶发 `RuntimeError`、设备 / 审计搜索框输入失焦

**面板登录与二次因子**
- 登录改为短期会话：`POST /api/session` 换取默认 12 小时会话令牌（`adminSessionTtlHours` 可调），只存内存与 SHA-256，relay 重启即失效；`POST /api/logout` 注销，顶栏显示剩余时间
- 新增 TOTP 二次因子：`sudo bash deploy/relay-ctl.sh 2fa` 生成密钥与 otpauth 链接，写入 `relay.json` 的 `adminTotpSecret` 后生效；启用后 `/api/*` 只接受会话令牌，长期 `adminToken` 仅保留 `/metrics` 抓取用途
- `adminTokenExpiresAt` 支持长期令牌绝对过期；401 区分 `unauthorized` / `token_expired` / `session_required` / `session_expired`，面板自动回到登录页
- `relay-ctl info` 显示令牌有效期与二次因子状态，`handoff` 标注是否启用 2FA

**分布式压测节点身份与追溯**
- 从节点加入时上报 `NodeFacts`：主机名、系统与版本、CPU 架构、AstroMan 版本、非回环 IP、设备指纹、文件句柄上限与并发预算；旧节点显示「未上报」，新旧节点可混跑
- 集群页新增「节点详情」抽屉：卡片整卡与表格节点名可点开，集中展示身份、算力分配、运行资源、链路时钟、采集健康与调度时间线，指纹 / 内网 IP 可复制
- 节点卡片与表格新增「系统 / 版本」「链路」：公网节点显示真实内网 IP 并标记「公网 · relayId」，不再显示 `127.0.0.1`；从节点页面显示所连主节点信息
- 历史任务、报告页、HTML / Excel 导出与一键诊断包补同一组字段，HTML 集群区块补「传输方式」「时钟质量」，旧报告统一显示「未上报」
- 数据库升到 v27（`cluster_workers` 新增 `device_id / facts_json / transport / relay_id`，启动自动补列），旧任务、旧报告与旧节点保持可读

**文档与流水线**
- 四篇 relay 文档同步面板会话 / 2FA / 票据 / 指标 / 审计检索 / 升级回滚，并补充端口规划、自定义端口安装与 Ubuntu / CentOS 两套环境要求；联网指导新增「升级与回滚 relay」，安全基线新增退役与密钥销毁检查项
- 压测文档新增「集群排障对照表」与节点身份说明；开发文档补 relay 门禁命令；skill 与首页 FAQ（32 条）同步
- README 的 relay 安装方式改为「本地下载离线包 → 上传服务器 → 解压安装」，明确没有域名时直接用公网 IP，并补充 CentOS 7 的 Python / systemd 限制
- CI 的 relay 门禁覆盖编译、190 项单测、部署脚本语法与协议探针；发布流水线新增发布前校验：tag 与版本号一致、relay 编译与单测通过才进入构建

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
