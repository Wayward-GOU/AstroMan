AstroMan v2.0.4（2026-12-21）— 界面设计全面重构：落地棱镜玻璃视觉体系并收敛为对标 Postman / Apifox 的专业扁平风格，项目详情页与请求编辑页合并为统一工作区，25 套主题全量适配。

### 本次新增与改动

**视觉体系与 25 套主题**
- 新增「棱镜」玻璃主题与统一设计令牌：柔光画布、卡片顶左高光棱、彩光底影与内圆角嵌套；随后按开发者工具定位整体收敛为中性灰画布、纯色卡片、1px 细描边与扁平控件，去除糖果色与「框中框」。
- 保留原有 24 套配色主题，加「棱镜」共 25 套；全部主题使用同一套令牌派生与扁平控件语言，亮色 / 深色分别适配，设置页改为主题缩略图卡片即时切换。
- 动效体系：1 秒棱镜开屏、滑块水滴张力、详情 0.2 秒原位缩放、跨区域水滴飞行轨迹、数据呼吸弹性与任务完成微光反馈；统一尊重减少动效偏好。
- 重做请求编辑页与批量运行页：请求栏去嵌套边框、分段切换胶囊、面板扁平化；批量运行页改为运行控制台布局（进度环 / 结果环 / 配置区 / 执行详情）；工作台、设置页与航仔挂件同步适配。

**项目详情页与请求工作区合并**
- `/project/:id` 与 `/request/:id?projectId=` 共用同一工作区：顶部统一为项目工具栏（项目信息与统计、AI 体检、导入 / 导出、Mock、契约、文档站、环境设置），左侧为接口树，右侧选中接口时显示请求编辑区、无选中接口时显示空态引导。
- 移除原项目详情页（`Project.vue`），集合管理并入侧栏：支持新建子集合、重命名、删除集合与删除接口；接口树支持 Apifox 风格多层嵌套、展开状态按项目持久化、搜索命中集合展示整棵子树、目录悬停 `+` 新建接口。
- 侧栏顶部 `+` 支持新建接口 / 新建集合 / 从 cURL 导入；导入菜单支持 Postman / Apifox / HAR 文件、OpenAPI / Swagger 文件、Bruno 目录与 cURL 命令。
- 进入项目自动恢复上次打开的接口标签；关闭最后一个标签或删除当前接口后回到空态引导；修复同实例切换项目时侧栏接口列表串项目与环境不同步的问题。

**工程与文档**
- README、CHANGELOG、功能清单、路线图与文档索引同步至 v2.0.4，新增 v2.0.4 发布说明；`.github/release-body.md` 仅保留本版本新增与改动。
- `release.yml` 发布前校验补充前端测试、样式门禁、构建与发布说明文件检查，继续校验 tag 与版本号一致后创建 Latest Release 并构建三端安装包与通用压测包。
- 验证：`vue-tsc --noEmit`、`vitest`（50 文件 / 555 条）、`npm run ui:check`（硬编码样式门禁 + 全主题对比度）、`vite build`、Playwright smoke（18 条）全部通过；版本同步脚本校验 7 个版本文件一致。

### 下载

- macOS 10.15+（Apple Silicon / Intel 通用）：`AstroMan_*_universal.dmg` + 一键安装脚本 `install-macos.sh`
- Windows 10/11（x64）：`AstroMan_*_x64-setup.exe`（约 5MB，缺 WebView2 时联网补齐）；离线包 `AstroMan_*_x64-offline-setup.exe` / `_x86-offline-setup.exe`（约 211MB，内置 WebView2）
- Windows 10（32 位 x86）：`AstroMan_*_x86-setup.exe`；便携版：`AstroMan_*_x64-portable.zip` / `_x86-portable.zip`
- Linux relay 服务端（最小离线包）：`astroman-relay.tar.gz`（含 relay 代码、安装 / 卸载 / 运维脚本、systemd 单元与五篇文档）
- 通用压测包（无界面施压节点，随 tag 自动打包并同步分发目录 `/app/astroman`）：
  - Linux x86_64：`astroman-agent-linux-x86_64.tar.gz`（版本化 `astroman-agent-<版本>-linux-x86_64.tar.gz`）
  - macOS（Apple Silicon / Intel 通用）：`astroman-agent-macos-universal.tar.gz`（版本化 `astroman-agent-<版本>-macos-universal.tar.gz`）
  - Windows x86_64：`astroman-agent-windows-x86_64.zip`（版本化 `astroman-agent-<版本>-windows-x86_64.zip`）
  - 均带 `.sha256` 与汇总 `manifest.json`；解压后直接 `./start.sh`（Windows 为 `start.bat`），完整命令与服务器发布配置见 [docs/deployment/agent-deployment.md](docs/deployment/agent-deployment.md)。

### macOS 安装（推荐一键脚本）

```bash
curl -fLO https://github.com/Wayward-GOU/AstroMan/releases/download/v2.0.4/install-macos.sh
bash install-macos.sh v2.0.4
```

> macOS dmg 为通用包，Intel 与 Apple Silicon 均无需单独下载；未公证应用首次打开拦截属正常，按 `docs/getting-started/compatibility.md` 处理。

### Windows 安装

双击安装，可选语言与安装目录，当前用户安装无需管理员权限；标准包缺 WebView2 时自动联网补齐，离线包无需联网。

### 升级说明

- 桌面端：正常覆盖安装即可，项目、历史、报告、环境变量、自动化套件与设置不受影响。
- 通用压测包与 relay：沿用原有安装 / 分发目录 `/app/astroman` 与 `AGENT_DIST_*` 配置；本版未改变主从协议与通用包格式。
- 本版为全新版本 v2.0.4，应用内更新会提示新版本；也可直接下载安装包覆盖安装。
- 完整说明见 [v2.0.4 发布说明](docs/release/release-v2.0.4.md)，历史版本见 [CHANGELOG](CHANGELOG.md)。