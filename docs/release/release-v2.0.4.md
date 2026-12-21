# AstroMan v2.0.4 发布说明

- 发布日期：2026-12-21
- 主题：界面设计全面重构、项目与请求工作区合并、25 套主题适配
- 配套文档：[完整功能清单](../guides/features.md)、[路线图](../guides/roadmap.md)、[开发与打包](../development/development.md)、[通用压测包部署](../deployment/agent-deployment.md)

## 1. 视觉体系与主题

- **棱镜玻璃 → 专业扁平**：新增「棱镜」主题与统一设计令牌（`src/design/glassTokens.ts`、`src/design/glass.css`、`src/design/motion.css`），先以柔光画布、卡片顶左高光棱、彩光底影与内圆角嵌套构建玻璃质感；再按 Postman / Apifox 的开发者工具定位整体收敛为中性灰画布、纯色卡片、1px 描边与扁平控件，去除糖果色与「框中框」。
- **25 套主题全量适配**：保留原有 24 套主题并新增 `prism`，全部主题由同一套令牌派生界面色；亮色主题使用浅色侧栏、深色主题保持深色侧栏，选中态以主色浅底 + 主色文字表达。设置页改为主题缩略图卡片，切换后即时生效并持久化。
- **动效体系**：1 秒棱镜开屏（`PrismSplash.vue`）、滑块水滴张力（`src/design/droplet.ts`）、详情 0.2 秒原位缩放、跨区域水滴飞行轨迹、数据呼吸弹性与任务完成微光反馈；统一尊重 `prefers-reduced-motion` 与页面动效开关。
- **页面重做**：
  - 请求编辑页：请求栏合并为单一容器，输入框 / 选择器透明无框，去除嵌套边框；方法、环境等切换使用扁平胶囊；请求 / 响应面板统一为细描边纯色卡片。
  - 批量运行页：改为运行控制台布局，顶部展示运行状态与进度环 / 结果环，中部为配置区（环境、数据集、迭代、延迟等），下方为执行结果与详情查看。
  - 工作台、设置页、航仔挂件与开屏同步切换为新令牌与扁平控件，修掉旧版残留的硬编码颜色与投影。

## 2. 项目详情页与请求工作区合并

- **统一入口**：`/project/:id` 与 `/request/:id?projectId=` 由同一个工作区组件承接。进入项目时顶部显示项目工具栏，左侧显示接口树：
  - 有选中接口：右侧显示请求编辑区（标签栏、请求栏、请求 / 响应面板、运行历史）；
  - 无选中接口：右侧显示空态引导，提供「新建接口」与「导入接口文件」入口。
- **项目工具栏（`ProjectToolbar.vue`）**：项目名称 / 描述 / 集合与接口统计、AI 体检、导入菜单（cURL、Postman / Apifox / HAR、OpenAPI / Swagger、Bruno 目录、OpenAPI URL）、导出菜单（项目 JSON、OpenAPI、Postman、接口文档）、Mock、契约检查、文档站与环境设置。
- **侧栏接口树**：
  - Apifox 风格多层嵌套文件树，按集合层级展示接口；展开状态按项目写入 `localStorage`；
  - 搜索接口 / 集合时，命中集合会展示整棵子树；
  - 目录悬停 `+` 新建接口；集合行「更多」支持新建子集合、重命名、删除集合（级联删除子集合与接口并关闭受影响标签）；接口行「更多」支持删除接口；
  - 侧栏顶部 `+` 菜单：新建接口 / 新建集合 / 从 cURL 导入；导入菜单支持 Postman / Apifox / HAR 文件、OpenAPI / Swagger 文件、Bruno 目录与 cURL 命令。
- **旧页面移除**：`src/views/Project.vue` 已删除，原项目页独有的集合管理、导入导出、AI 体检、Mock / 契约 / 文档站等能力全部并入统一工作区。
- **行为细节与修复**：
  - 进入 `/project/:id` 时自动恢复该项目上次打开的接口标签（优先当前激活标签，否则第一个仍存在的标签）；关闭最后一个标签或删除当前接口后回到空态引导；
  - 修复组件被 keep-alive 缓存时同实例切换项目导致侧栏接口列表串项目的问题（监听项目变化 + 请求令牌丢弃旧响应），并同步刷新项目环境与当前环境选择；
  - 修复直接进入项目工作区时环境列表沿用上一个项目缓存的问题；
  - 空态标题不再重复项目名，避免与顶部项目工具栏信息重复。

## 3. 工程、CI 与文档

- **版本与发布**：
  - 版本统一为 `2.0.4`（`package.json`、`package-lock.json`、`tauri.conf.json`、`Cargo.toml` 与五个 workspace crate、`Cargo.lock`）；
  - `.github/release-body.md` 仅保留 v2.0.4 本次新增与改动，移除历史版本正文；历史版本统一看 `CHANGELOG.md` 与 `docs/release/`；
  - `.github/workflows/release.yml` 的 `preflight` 增加前端测试、样式门禁（`npm run ui:check`）、构建（`npm run build`）以及发布说明第一行与发布说明文件（`docs/release/release-<tag>.md`）存在性校验；通过后创建 / 更新 Latest Release，再并行构建 Windows / macOS 桌面端与三端通用压测包、生成 manifest 并可选分发。
- **文档**：同步更新 `README.md`、`CHANGELOG.md`、`docs/README.md`、`docs/guides/features.md`、`docs/guides/roadmap.md`，新增本发布说明。
- **验证结果**：
  - `npx vue-tsc --noEmit`：通过；
  - `npm test`：50 个测试文件 / 555 条用例全部通过；
  - `npm run ui:check`：硬编码样式门禁在基线内、全主题对比度通过；
  - `npm run build`：通过；
  - Playwright smoke E2E：18 条全部通过（含 `/project/1` 接口文档预览导出与 Mock Server 启停）；
  - `node scripts/sync-version.mjs`：全部版本文件一致；
  - 临时 UI 预览已核验：项目空态、选中接口后的编辑态、关闭最后标签回到空态、集合「更多」菜单与重新进入项目自动恢复上次标签。

## 4. 兼容性与升级说明

- 数据库结构、压测协议（主从协议 v4）与 relay 控制协议保持不变；旧项目、历史、报告、自动化套件、环境与设置升级后可直接使用。
- 原有 24 套主题全部保留并接入新界面令牌；用户已保存的主题选择与页面状态继续生效。
- 桌面端正常覆盖安装即可；通用压测包与 relay 沿用原有 `/app/astroman` 分发目录与 `AGENT_DIST_*` 配置。
- 历史版本说明见 [CHANGELOG](../../CHANGELOG.md) 与 [v2.0.3 发布说明](release-v2.0.3.md)。