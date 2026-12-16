# 自动化测试与批量运行优化评估报告

日期：2026-12-16  
范围：`src/views/Automation.vue`、`src/views/Runner.vue`、相关前端工具与测试、`src-tauri/src/test_runner.rs` 执行规则核对

## 一、现状评估与发现的问题

### 自动化测试

| 问题 | 影响 | 本轮处理 |
|---|---|---|
| 执行链路不可视 | 用例顺序、依赖、数据集、重试、`failFast`、setup / teardown 只能从表格和原始 JSON 推断 | 新增「执行流程」页签与运行详情流程图 |
| 依赖配置错误只能在运行时暴露 | 依赖不存在、依赖被禁用、依赖排在当前用例之后时，用户运行后才发现用例被跳过 | 流程图建模时静态校验并在顶部告警 |
| 用例顺序无法在页面调整 | 后端已有 `testCaseReorder` 接口，但前端没有入口 | 用例行新增上移 / 下移并持久化 |
| 套件配置直接手写 JSON | 常用策略（`failFast`、Cookie 模式、套件总超时、Teardown 失败致命）字段名易写错，非法 JSON 无即时反馈 | 套件设置新增「常用执行策略」快捷项，与 JSON 双向同步，保留未识别字段；非法 JSON 禁用快捷项并提示 |
| 运行详情定位失败用例困难 | 长套件只能逐行看表格；断言明细虽已落库但详情页未展示 | 运行详情顶部展示带状态流程图（点击节点定位用例）；用例详情新增断言通过 / 失败列表 |
| 旧数据 `kind=http` 显示不一致 | 列表显示原始值，编辑表单选项只有 `request`，保存可能产生脏数据 | 统一归一为 `request`，并在流程图与列表兼容展示 |

核对后端 `SuiteConfig` 时还发现：`maxWorkers`、`retries`、`parallelRows`、`strictScripts` 字段可被解析，但当前 `test_runner.rs` 执行内核未消费这些字段（实际生效的是 `failFast`、`suiteTimeoutSec`、`teardownFailureFatal`、`defaultTimeoutMs`、`pythonTimeoutMs`、`cookieMode` 与用例级 `retries/retryOnFailure`）。本轮未在 UI 暴露未生效字段，避免误导用户。

### 批量运行（Runner）

| 问题 | 影响 | 本轮处理 |
|---|---|---|
| 运行中只有「当前 / 总数」文本 | 长任务缺少总体进度与实时耗时感知 | 新增进度条、实时计时、完成后总耗时展示 |
| 结果汇总缺少通过率与按接口拆解 | 多接口 × 多轮次时无法快速定位是哪个接口不稳定 | 汇总新增通过率；新增按接口聚合（通过数 / 平均耗时，失败高亮） |
| 失败结果混在完整列表中 | 失败重试时难以快速定位 | 新增「仅看失败」筛选与空状态文案 |
| 结果行没有详情 | 看不到完整断言列表、URL 与响应大小 | 新增单条执行详情弹窗与断言明细 |
| 无法在首次失败后终止 | 大量迭代时失败仍继续空跑 | 新增「遇到失败立即停止」选项与提示 |
| 运行中配置仍可修改 | 迭代次数、项目、环境等被中途改动会造成执行语义不明确 | 运行中禁用项目 / 环境 / 轮次 / 间隔 / 证书 / 失败策略配置 |

## 二、本轮落地内容

### 新增文件

- `src/utils/automationFlow.ts`：自动化流程图纯数据模型（配置解析与合并、模块类型归一、节点状态汇总、依赖 / 数据集 / 重试 / 跳过规则与风险告警），与后端 `test_runner.rs` 规则对齐。
- `src/components/automation/AutomationFlow.vue`：流程图组件，展示 `准备 → Setup → 用例序列 → Teardown → 产出`，支持设计态与运行态、紧凑模式、点击用例节点、悬停详情与状态图例；全部使用 `--fm-*` 主题令牌。
- `src/utils/__tests__/automationFlow.spec.ts`：新增 9 项单测，覆盖配置解析 / 合并、排序、依赖告警、数据集多行状态聚合、setup / teardown 结果读取、无启用用例告警与类型归一。
- `e2e/automation-flow.spec.ts`：新增 2 项 Playwright 用例，覆盖流程图展示与点击编辑、批量运行新增配置与统计区。

### 修改内容

- `src/views/Automation.vue`
  - 新增「执行流程」页签与套件工具栏「流程图」入口。
  - 用例表格新增搜索（名称 / 标签 / 依赖）、类型与启用状态筛选、序号列与上移 / 下移排序。
  - 运行详情抽屉新增紧凑版流程图（带运行状态、点击定位用例）与断言明细。
  - 套件设置新增「常用执行策略」快捷项（`failFast`、`cookieMode`、`suiteTimeoutSec`、`teardownFailureFatal`）。
  - 兼容并归一旧 `http` 用例类型。
- `src/views/Runner.vue`
  - 新增运行进度条、百分比、实时 / 总耗时、通过率、按接口聚合统计、仅看失败筛选、执行详情弹窗与断言明细。
  - 新增「遇到失败立即停止」选项；运行中禁用会改变执行语义的配置项。
  - 与上一轮页面保活联动：失活时暂停计时刷新，回到页面按真实开始时间补算。
- 文档同步：`docs/guides/automated-testing.md` 新增「编排与执行流程图」章节并修正章节编号；`docs/guides/features.md` 同步自动化测试与批量运行的新能力说明。
- 测试配置：`playwright.config.ts` 的 smoke project 纳入 `automation-flow.spec.ts`。

## 三、验证结果

- TypeScript：`npx vue-tsc --noEmit` 通过。
- 单元测试：`npx vitest run` 48 个测试文件、505 项全部通过（含新增 9 项流程图模型测试）。
- 生产构建：`npm run build` 成功。
- 样式 / 对比度门禁：`npm run ui:check` 通过，硬编码数量在基线内，24 套主题对比度达标。
- Playwright（smoke project）：11 项全部通过（6 项原有冒烟 + 3 项状态保留 + 2 项流程图与 Runner 新增用例）。

## 四、后续建议（本轮未改动）

1. **后端配置字段清理或落地**：`maxWorkers` / `retries` / `parallelRows` / `strictScripts` 目前只解析不生效，建议实现并行执行或从结构体与文档中移除；若实现 `maxWorkers`，流程图需增加并行分支 / 并发泳道展示。
2. **依赖编排增强**：可增加依赖环检测、自动补排依赖顺序、依赖变更影响提示；目前仅对不存在 / 禁用 / 靠后依赖给出告警。
3. **用例拖拽排序**：当前提供上移 / 下移，后续可接入拖拽排序并保持 `sortOrder` 持久化。
4. **批量运行结果沉淀**：结果目前仅保存在页面内存（保活缓存），建议落库支持历史回看、仅重跑失败项与 CSV / Excel 导出。
5. **自动化运行对比**：新增两次运行对比（新增失败 / 修复 / 耗时变化），并在流程图上标出回归用例。
6. **流程图导出**：支持将当前流程图导出为 PNG / SVG 放入测试报告，便于评审归档。

## 五、使用示例与航仔同步更新

### 使用示例
- `docs/guides/automated-testing.md` 新增 4 个可照做的示例：登录 → 下单依赖顺序与流程图排障、数据集驱动 + 重试 + failFast、Python 初始化 / 清理钩子、批量运行快速定位失败（进度 / 通过率 / 按接口统计 / 仅看失败 / 详情断言 / 失败即停）。
- 工作台「批量运行」「测试场景」引导步骤、示例卡片与 FAQ 同步更新：新增「流程图怎么看与依赖告警处理」「用例顺序与常用执行策略」「批量运行如何定位失败与失败即停」三条 FAQ，并更新航仔能力介绍。

### 航仔更新
- 新增只读工具 `test_suite_flow`：复用 `buildAutomationFlow` 输出配置、五段执行链路、用例节点（顺序 / 类型 / 启用 / 依赖 / 数据集 / 重试 / 状态）、统计与风险告警，可传 `runId` 叠加运行状态。
- 新增写工具 `test_case_reorder`：调整套件用例执行顺序，校验必须为该套件全部用例 id 的完整排列（缺项 / 重复 / 跨套件拒绝），纳入 `WRITE_TOOLS` 与确认卡；确认卡展示当前顺序与调整后顺序。
- 系统提示词 `hangzai_system_prompt.md` 更新：批量运行新能力、流程图入口与节点含义、依赖 / failFast / setup / teardown 执行规则、常用执行策略字段与后端未生效字段提示（不要承诺 `maxWorkers` / 套件级 `retries` 等）、教学示例要求；前端写操作规则补充 `test_case_reorder` 并补充工具检索提示。
- 批量运行「分析结果」提示词与调用参数补充通过率与按接口聚合统计。
- 文档与 skill 同步：AI 工具数更新为 150（137 业务 + 12 工具箱，测试域 24 个，`WRITE_TOOLS` 60 项），同步 `README.md`、`docs/guides/features.md`、`docs/guides/ai-agent.md`、`skill/astroman-ai`、`skill/astroman-automation`、`skill/astroman-overview`、`skill/README.md`。

### 本轮增量验证
- `npx vue-tsc --noEmit` 通过；`npx vitest run` 48 个测试文件、506 项全部通过（新增 1 项航仔工具注册 / 参数校验 / 写入判定测试）。
- `npm run build` 成功；`npm run ui:check` 通过；Playwright smoke project 11 项全部通过；`cargo test --manifest-path src-tauri/Cargo.toml --lib` 370 项通过、3 项忽略。
