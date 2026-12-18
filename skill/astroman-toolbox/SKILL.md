---
name: astroman-toolbox
description: AstroMan 离线工具箱（9 分类 / 98 个工具）的开发规范。新增或修改工具、调整注册表与搜索、改收藏与最近使用、同步工具清单文档时使用。触发词：工具箱、离线工具、registry、ToolDef、ToolWorkbench、JSONPath、JWT 验签、TOTP、造数、数据工厂、脱敏、二维码、cURL、chmod。
---

# 离线工具箱

98 个工具、9 个分类，全部本机计算，不联网（IP 查询是唯一例外，走用户配置的网络）。所有实现必须有纯函数层，页面只负责交互。工具输入草稿用 `composables/useToolDraft.ts`（sessionStorage）按工具缓存，`ToolWorkbench` 与主要组件工具都已接入。

## 规模与分类（改数量先改这里，再改 `docs/guides/toolbox.md`）

| 分类 id | 名称 | 数量 |
|---|---|---|
| `json` | JSON | 24 |
| `format` | 格式化转换 | 2 |
| `crypto` | 加密编码 | 22 |
| `text` | 文本处理 | 14 |
| `calc` | 计算换算 | 10 |
| `dev` | 开发辅助 | 10 |
| `network` | 网络工具 | 7 |
| `qr` | 二维码 | 2 |
| `reference` | 查询手册 | 7 |

合计 **98**。核对方法（`id:` 同时匹配分类与工具，别被 107 这个数骗到）：

```bash
grep -o "id: '[a-z0-9-]*'" src/tools/registry.ts | sort -u | wc -l      # 107 = 98 工具 + 9 分类
grep -o "category: '[a-z]*'" src/tools/registry.ts | sort | uniq -c     # 每个分类的工具数
```

## 代码地图

| 位置 | 职责 |
|---|---|
| `src/tools/types.ts` | 契约：`ToolDef` / `ToolCategory` / `SimpleTool` / `ToolOption` |
| `src/tools/registry.ts` | `TOOLS` 数组、`TOOL_CATEGORIES`、`TOOL_MAP`、`searchTools()`、`toolsByCategory()` |
| `src/tools/<域>.ts` | 纯函数实现：`transforms` / `converters` / `crypto` / `encoding` / `calc` / `entity` / `devtools` / `network` / `netparse` / `jsonpath` / `jsondiff` / `schema` / `jwtverify` / `otp` / `mask` / `datagen` / `datafactory` / `idgen` / `qrcode` / `formatters` / `textbox` / `reference` / `curlcode` / `chmod` |
| `src/components/tools/` | 21 个复杂工具组件 + `ToolWorkbench.vue`（纯函数工具的通用外壳） |
| `src/views/Tools.vue` | 搜索、分类导航、收藏 / 最近使用、`?tool=<id>` 深链 |
| `src/stores/toolPrefs.ts` | 收藏（上限 20）与最近使用（上限 10），键 `astroman.tool.favorites` / `astroman.tool.recent` |
| `src/tools/__tests__/toolbox.spec.ts` | 73 条单测：JSONPath、diff、Schema、编码往返、脱敏、造数校验位、ULID、UA / HTTP 解析、TOTP 向量、JWT 验签、cURL 转代码、chmod，以及转换器 / 格式化 / MyBatis / Markdown 任务列表等回归 |
| `src/tools/__tests__/datafactory.spec.ts` | 12 条单测：数据工厂预设模板、固定字段保留、字段名自动填充、扩展占位符、批量手机号 / 身份证 / 银行卡、数组占位符、JSONL / CSV 与错误提示 |
| `src/tools/__tests__/jwt-sign.spec.ts` | 3 条单测：JWT 签发时保留显式 exp、自动补全 iat / exp 与错误提示 |
| `docs/guides/toolbox.md` | 面向用户的清单，按分类逐条列能力 |

## 两种接入方式

**纯函数工具**（当前 69 个）——`simple.run` 同步或异步返回字符串，由 `ToolWorkbench` 统一渲染：

```ts
{
  id: 'ua-parse',
  name: 'User-Agent 解析',
  category: 'network',
  desc: '识别浏览器、系统、设备、渲染引擎与 CPU 架构',
  keywords: ['user-agent', 'ua', '浏览器', '设备'],
  aliases: ['ua解析', 'useragent'],
  simple: {
    inputLabel: 'User-Agent',
    outputLabel: '解析结果',
    actionLabel: '解析',
    sample: 'Mozilla/5.0 ...',
    run: (input) => parseUserAgent(input),
  },
}
```

需要多个输入框时用 `simple.options`（`select` / `input` / `switch` / `number`，每项有 `key` / `label` / `default`，可给 `options` 枚举；`number` 可用 `min` / `max` / `step` 覆盖默认 1..4096）；`run(input, options)` 第二参即当前选项值。`ToolWorkbench` 自带输入 / 输出 / 选项按工具 id 的草稿缓存与 `Ctrl / ⌘ + Enter` 执行。

**组件工具**（当前 29 个）——需要文件、画布、多栏联动或自定义排版时用 `component: () => import('@/components/tools/XxxTool.vue')` 懒加载，`props` 传初始值。组件里也**不要**写业务算法，调 `src/tools/*.ts`。组件内用 `useToolDraft('<tool-id>', '<field>', 默认值)` 单独缓存每个输入（密钥 / Token 等敏感字段不落盘）。

### 数据工厂（`src/tools/datafactory.ts` + `components/tools/DataFactoryTool.vue`）

- 模板是 JSON；字符串外直接写占位符会被 `quoteBarePlaceholders()` 自动包引号，字符串内整串只有一个占位符时保留类型（`{{int:1,10}}` → 数字、`{{bool}}` → 布尔），混排时按字符串拼接
- 按字段名自动填充（默认开启，`FactoryOptions.autoFill` / UI 勾选「按字段名自动填充」）：空字符串或 `null` 字段会按字段名推断，如 `mobile` / `userPhone` → 手机号、`idCard` / `idCardNo` → 身份证、`bankCard` / `bankAccount` → 银行卡、`name` / `email` / `address` / `age` / `price` / `birthday` 等；规则表 `FIELD_TOKEN_RULES` 同时兼容中文与复数形式（`phones` 数组元素自动填手机号）；关闭时保持空字段原样
- 占位符：`name` / `phone` / `idcard` / `bankcard` / `email` / `address` / `province` / `city` / `region` / `company` / `uscc` / `ip` / `uuid` / `bool` / `int` / `float` / `string` / `enum` / `date` / `datetime` / `qq` / `postcode` / `mac` / `url` / `color` / `password` / `token` / `lat` / `lng` / `phones` / `idcards` / `bankcards` / `names` / `emails` / `array`；未知占位符必须抛错，不要静默返回空串；`{{float}}` 非法区间参数也要抛错
- 固定字段原样保留；证书 / 卡号 / 手机号复用 `datagen.ts` 的生成器，保证校验位真实有效（银行卡 19 位通过 Luhn）；批量数组用 `uniqueValues` 去重
- 输出 `json` / `jsonl` / `csv` 三种格式；预设（用户资料、订单固定字段、按字段名自动生成、批量手机号 / 身份证 / 银行卡等）定义在 `DATA_FACTORY_PRESETS`，占位符速查表在 `DATA_FACTORY_TOKENS`

## 新增一个工具

1. 在对应域文件写纯函数（签名明确、输入输出都是字符串 / 简单结构），复杂逻辑拆小函数便于测
2. 在 `registry.ts` 的 `TOOLS` 末尾按分类追加一条：`id`（kebab-case、全局唯一）、`name`、`category`、`desc`（一句话说清「做什么 + 输出什么」）、`keywords`、`aliases`
3. 选接入方式：能用一个输入框 + 一个按钮搞定就写 `simple`；否则在 `src/components/tools/` 建组件并 `component: () => import(...)`
4. 在 `toolbox.spec.ts` 补用例：正常路径、边界（空输入 / 超长 / 非法格式）、往返一致性（编码→解码）
5. 访问工具：分类导航 + 搜索 + `?tool=<id>` 深链
6. 同步 `docs/guides/toolbox.md` 的分类条目与首行总数；分类数量变了还要改本文顶部表格
7. 验证：

```bash
npx vitest run src/tools/__tests__/toolbox.spec.ts --pool=forks --poolOptions.forks.singleFork
npm run build
```

## 契约与坑

1. **`id` 与分类 id 共用一个正则空间**：统计时别把 9 个分类算成工具；新增 id 不能和分类 id 重名
2. **纯函数文件不许 import Vue**：`types.ts` 里的 `import type { Component }` 是唯一的类型依赖；`src/tools/*.ts` 一旦引运行时 Vue，vitest（node 环境）就跑不了
3. **搜索命中范围固定**：`name + desc + keywords + aliases + 分类名`，都转小写匹配。用户反馈「搜不到」时优先补 `aliases`，不要把关键词塞进 `name`
4. **收藏 / 最近使用走后端无关的 localStorage**：`useToolPrefsStore()` 统一维护，别在组件里自己读写
5. **大输入要留意响应式开销**：超长文本先截断或提示，别把几十 MB 的字符串塞进 `ref` 再反复计算；图片 / 文件类工具走 Tauri dialog 与后端命令
6. **二维码依赖 `qrcode` + `jsqr`**：生成与识别都在本机，别换成需要联网的 API
7. **文档与代码同步**：`docs/guides/toolbox.md` 的数量、分类与条目要和 `registry.ts` 一致；`CHANGELOG.md` 记新增工具时写清分类与总数变化（如「75 → 92」）
