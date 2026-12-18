AstroMan v2.0.3（2026-12-18）— 前端体验全面升级：项目管理与工具箱改版、页面状态保留、请求 Body JSON 智能容错，离线工具箱扩充到 98 个工具。

### 本次新增与改动

**界面与交互升级**
- 项目管理页与离线工具箱页对齐 Postman / Apifox 风格重做：项目概览、工具分类导航、自定义接口列表与工具卡片、`/` 快捷键搜索、最近使用与收藏快捷面板，保留原有快捷操作与深链。
- 批量运行、自动化测试、抓包、数据池、压测计划、报告列表、历史记录、AI 用量与日志等页面统一视觉与信息层级；自动化测试新增执行流程图、用例上移 / 下移排序与依赖风险提示。
- 新增统一脚本输出面板与日志查看器：环境 / 前置 / 后置日志、断言结果与运行时变量集中展示，请求未发出时也能看到脚本错误；批量运行与运行详情共用同一套展示。
- 页面状态保留：路由级 keep-alive 配合会话缓存持久化筛选、分页、选中项、表单草稿与工具箱输入，切换页面、切换工具或返回列表后内容仍在；页面失活时暂停定时器与轮询。

**请求 Body JSON 智能容错**
- 宽松解析新增缺少逗号（每行一个属性 / 数组元素自动补逗号）、中文无引号属性名、无引号字符串值、NBSP / 零宽字符等特殊空白、非标准数字（`.5` / `+1` / `1.` / `0x10` / 前导零）与 Python 字面量（`True` / `False` / `None`）；逗号写在下一行按合法 JSON 处理。
- 19 位大整数用占位符保护后原样保留，格式化不再丢精度。
- JSON 编辑实时体检：显示「JSON 合法 / 可自动修复 / 语法错误」状态胶囊，宽松模式可一键「立即修复」，语法错误展示具体原因与行列并支持定位标红；Worker 异常 / 超时自动退回主线程重试。

**离线工具箱（9 分类 98 个工具）**
- 新增「数据工厂」：按 JSON 模板批量造数，固定字段保留；空字段可按字段名自动生成手机号、身份证、银行卡、姓名、邮箱、地址等；支持占位符、批量数组与 JSON / JSON Lines / CSV 输出。
- 新增 cURL 转代码（Fetch / Axios / Python requests / Go net/http）、chmod 权限换算（八进制 / rwx / 符号表达式与特殊位）、JSON 生成 Python dataclass / Kotlin data class / Swift Codable。
- 修复 RC4、人民币大写、进制转换、颜色、日期 ISO 解析、XML / YAML / CSV、MyBatis、代码格式化、Markdown 任务列表、二维码、文件哈希与工作台异步竞态等一批缺陷；工具箱输入按工具缓存。

**移除与精简**
- 移除「Token 看板」页面、相关 AI 工具、抓包侧 LLM 记账及对应后端命令与类型。

**文档与测试**
- 文档目录按用途重组（入门 / 指南 / 部署 / 开发 / 设计 / 报告 / 发布）并新增索引；README、CHANGELOG、路线图与 skills 同步到 v2.0.3。
- 前端 50 个测试文件 / 555 条用例、Playwright smoke 18 条全部通过；`vue-tsc`、`ui:check`、`build` 通过；`release.yml` 新增发布说明版本校验并在创建 / 更新 Release 时标记为 Latest。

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
curl -fLO https://github.com/Wayward-GOU/AstroMan/releases/download/v2.0.3/install-macos.sh
bash install-macos.sh v2.0.3
```

> macOS dmg 为通用包，Intel 与 Apple Silicon 均无需单独下载；未公证应用首次打开拦截属正常，按 `docs/getting-started/compatibility.md` 处理。

### Windows 安装

双击安装，可选语言与安装目录，当前用户安装无需管理员权限；标准包缺 WebView2 时自动联网补齐，离线包无需联网。

### 升级说明

- 桌面端：正常覆盖安装即可，项目、历史、报告、环境变量、自动化套件与设置不受影响。
- 通用压测包与 relay：沿用原有安装 / 分发目录 `/app/astroman` 与 `AGENT_DIST_*` 配置；本版未改变主从协议与通用包格式。
- 本版为全新版本 v2.0.3，应用内更新会提示新版本；也可直接下载安装包覆盖安装。
- 完整说明见 [v2.0.3 发布说明](docs/release/release-v2.0.3.md)，历史版本见 [CHANGELOG](CHANGELOG.md)。
