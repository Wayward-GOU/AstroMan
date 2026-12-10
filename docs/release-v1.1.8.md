# AstroMan v1.1.8 发布说明

> 发布日期：2026-12-10
> 版本主题：计划迁移补全、多接口压测收口、报告口径统一、航仔工具扩容

## 本次新增

### 航仔：147 个工具与配套提示词

航仔从 130 个工具扩到 **147 个**（134 业务 + 12 工具箱 + `tool_search`），新增能力全部按「只读先查、写操作先确认」接入：

- 局域网在线设备（UDP/TCP 17803）：`cluster_presence_get` 查看设备名、地址、核数 / 内存 / 并发预算、忙闲与是否可邀请；`cluster_invite_device` 向指定设备发出一次性邀请；`cluster_discovered_masters` 补上发现监听状态。
- 并发预算：`stress_budget_get` 查看自动 / 手动预算与来源；`stress_budget_set` 按 auto 或 1000–100000 的手动上限调整；`stress_stop_all` 一次停止本机全部任务。
- Token 看板：`token_usage_summary` 汇总本机 WorkBuddy / Codex / Claude / CC Switch 代理 / 抓包观测的真实 token、请求与费用，按来源 / 模型 / 工作空间 / 天给出 TopN；`token_usage_clients` 返回数据源体检。只读本机日志，不做估算。
- 自动捕获：`capture_auto_get` 查看开关、范围（仅模型接口 / 全部流量）、PAC、端口、证书与上游代理；`capture_auto_set` 开关自动捕获。
- 报告曲线与导出：`report_interface_series` 读取按接口的每秒 QPS 曲线，`report_node_series` 读取按节点的 QPS / 并发 / P95 / 错误曲线，`report_export_xlsx` 导出 Excel。
- 数据池：`pool_columns_set` 改列（支持 `{from, name}` 重命名迁移）、`pool_item_toggle` 启停单条、`pool_health_refresh` 重算健康度。
- 计划：`plan_templates` 内置模板、`plan_duplicate` 复制计划、`plan_export` 导出计划 JSON（默认剔除敏感信息）。

提示词同步补充了功能地图、工具边界、写操作确认与 Token 看板 / 在线设备 / 自动捕获的教学口径；`tool_search` 增加设备、预算、Token 用量、曲线、Excel、模板、池列等检索别名。

### 计划导入导出与多接口压测

- 计划导出新增全部接口的 Headers / Params / Body / 认证结构（敏感值默认清空），导入时按「方法 + URL」在目标项目内复用或新建接口，多接口计划跨机器导入后不再指向旧 ID。
- 计划列表新增接口总数与仍可用接口数：多接口计划即使主接口被删除，只要还有可用接口就允许运行；全部缺失才禁用，并在选择器里提示缺失数量。
- 压测页刷新、报告回填、从计划创建分布式任务时都能恢复完整接口清单与权重；旧报告只记录归一后占比时按占比近似恢复并提示。
- 报告快照记录用户原始输入权重 `weightInput`，回填后再次运行不会把权重改成归一值。
- 集群限速按每节点各自生效：报告写入 `targetRpsScope / targetRpsNodes / targetRpsTotal`，达成率按「每节点目标 × 参与节点数」的合计值计算。

### 报告与导出

- 多接口报告的「按接口汇总」改用引擎按配置下标的终态统计 `interfaceStats`，同路径不同查询串不再混算；旧报告才回退 URL 归并并标注「仅供参考」。
- 经典 HTML 与 Excel 同步输出按接口汇总；节点 QPS 合计与报告 KPI 同口径（合并总请求 ÷ 墙钟窗口）。
- 报告时长在缺少起止时间时退回最后一条采样的相对秒，避免带宽按 1 秒折算被放大。
- 接口曲线图例带 `#序号`，接口重名也能区分。

### 数据池与集群

- 池切片新增加密能力标识 `poolCrypto`：节点表把「池数据加密下发」纳入新版判定，旧节点提示 Token / 账号将明文传输。
- per-VU 定位改为「全量下标决定起点 + 环形探测可用条目」：某节点本地把条目标失效时，同一全局 VU 在所有节点仍保持同一条身份；per-request / random 仍按可用条目紧凑轮换，401 换条只做整体平移。
- 集群切片报告容量按主节点下发的全局条目数展示，不再只显示本节点分片大小。

## 兼容与升级

- 数据库版本仍为 **v24**，无需手动迁移；启动时自动补齐缺失表 / 列。
- 主从协议仍为 **v2**，新增字段均为可选；旧从节点可继续参与，报告会标记接口终态统计或加密能力不完整。
- 旧报告、旧计划、旧数据池保持可读；旧计划未配置多接口时按单接口逻辑运行。

## 验证

- 前端：`npm run test`（含 AI 工具参数 / 写操作边界 / 报告导出用例）、`npx vue-tsc --noEmit`、`npm run build`。
- Rust：`cargo fmt --check`、`cargo clippy --lib --all-targets -- -D warnings`、`cargo test --lib`。
- 发布流水线：`release.yml` 在 tag 推送后构建 Windows x64 / x86 与 macOS universal，执行安全断言、SBOM、体积门禁与可选签名。

## 已知边界

- 自动捕获只接管 PAC 分流的模型接口域名，不改变其他流量的直连策略；恢复系统设置请关闭自动捕获或停止录制。
- Token 看板只覆盖本机可读日志，浏览器网页版、第三方中转与手机调用无法统计。
- 局域网邀请依赖双方都开启设备发现并放行 UDP / TCP 17803；跨网段与公网组网仍不在支持范围。
