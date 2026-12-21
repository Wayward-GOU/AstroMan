# AstroMan 文档索引

这里按用途汇总项目文档。业务代码相关约定见 [skill/](../skill/)，版本变更见 [CHANGELOG](../CHANGELOG.md)。

## 入门

| 文档 | 内容 |
| --- | --- |
| [快速开始](getting-started/quick-start.md) | 安装后第一个请求、环境变量、脚本、压测、AI |
| [系统兼容性与安装](getting-started/compatibility.md) | Windows / macOS 下限、安装包差异、兼容矩阵、长稳回归 |
| [常见问题](getting-started/faq.md) | 安装、构建、数据恢复、AI 与脚本 FAQ |

## 功能指南

| 文档 | 内容 |
| --- | --- |
| [完整功能清单](guides/features.md) | 按当前代码逐项列出的能力 |
| [抓包](guides/capture.md) | 本机 / 手机 HTTPS 抓包、根证书、断点改包、Map Local / Remote、弱网、HAR / ZIP 导出与改参重发 |
| [脚本 API 与加密示例](guides/script-api.md) | 前后置脚本对象、内置变量、加密示例 |
| [压测与报告](guides/load-testing.md) | 压测配置、指标、SLA、数据池轮换语义、变量来源、报告导出与对比 |
| [自动化测试](guides/automated-testing.md) | 测试场景、Python 钩子、压测门禁、套件包与 CLI / CI |
| [离线工具箱](guides/toolbox.md) | 9 大类 98 个工具清单 |
| [航仔 AI Agent](guides/ai-agent.md) | 模型接入、工具、安全、预算与会话 |
| [路线图](guides/roadmap.md) | 已交付能力与规划中方向 |

## 部署与运维

| 文档 | 内容 |
| --- | --- |
| [企业部署与交付](deployment/enterprise.md) | 数据目录、policy.json、更新渠道与灰度、代码签名、离线安装、诊断包 |
| [通用压测包部署与操作](deployment/agent-deployment.md) | astroman-agent 下载即启动、各终端命令、Release 自动打包与 `/app/astroman` 分发 |
| [公网 relay 部署与运维](deployment/relay-deployment.md) | relay 服务端部署、证书指纹、配置、备份恢复、升级 drain、故障排查 |
| [公网联网操作说明（用户指导书）](deployment/relay-online-operation-guide.md) | 从部署到出报告的七步全流程：主控连接、施压机接入、同意、隧道与排障 |
| [relay 控制与隧道协议](deployment/relay-protocol.md) | 消息目录、字段、错误码、测试向量与握手时序 |
| [relay 安全基线与运维检查表](deployment/relay-security.md) | 安全默认值、端口与防火墙、密钥与证书、面板加固、备份与事件处置 |
| [relay 完整操作手册](deployment/relay-operations-manual.md) | 部署脚本、主控/施压机接入、日常运维、实机验证与修复记录 |
| [relay 服务端说明](../relay/README.md) | relay 模块入口（代码旁文档） |
| [relay 协议契约](../relay/CONTRACT.md) | relay 服务端与主控侧的实现契约 |

## 开发

| 文档 | 内容 |
| --- | --- |
| [开发与打包](development/development.md) | 环境要求、开发启动、安装包构建、代码约定、测试与质量门禁 |
| [项目规范 skills](../skill/astroman-overview/SKILL.md) | 前端 / 后端 / 测试 / 抓包 / 压测 / 发布等模块级规范 |
| [AI 评测说明](../evals/ai/README.md) | 航仔工具调用评测集与运行方式 |

## 设计文档

当前仍具参考价值的设计与方案：

| 文档 | 内容 |
| --- | --- |
| [分布式压测优化清单与功能设计](design/cluster-optimization-plan.md) | 集群侧优化清单与已落地项：从机资源采集、任务历史、采样节流、时钟复测 |
| [分布式压测跨网调度与 Linux 调度端](design/cluster-wan-plan.md) | 跨网段调度与 Linux 调度端技术方案 |
| [分布式压测公网调度：企业级设计](design/distributed-relay-enterprise-plan.md) | relay 架构、任务邀请、隧道与安全设计 |
| [relay 企业级验收审计与整改](design/relay-enterprise-audit-plan.md) | 审计问题与整改清单 |
| [通用压测包技术设计](design/agent-universal-package-tech-plan.md) | astroman-agent 打包、分发与运行设计 |
| [记事本与待办 · 技术设计](design/notes-design.md) | 类型、视图、快速记录、提醒规则、截图识别与附件 |
| [数据池自定义列 + Excel 导入](design/pool-custom-columns-excel-import.md) | 池列定义、模板导入与分配策略 |
| [v1.1.2 技术方案](design/v1.1.2-tech-plan.md) | 分布式二期、参数池 / Token 池等版本方案 |

已实现的历史技术方案与评估报告归档在 [design/archive/](design/archive/README.md)，仅作追溯，不代表当前实现。

## 报告

| 文档 | 内容 |
| --- | --- |
| [自动化测试与批量运行优化评估报告](reports/automation-runner-optimization-report.md) | 批量运行与自动化测试优化评估、实施结果与验证数据 |

## 版本发布说明

各版本发布说明位于 [release/](release/)，当前最新为 [v2.0.4](release/release-v2.0.4.md)。

## 资源

| 文件 | 用途 |
| --- | --- |
| [social-preview.png](assets/social-preview.png) | 仓库与 README 预览图 |
| [sample-stress-report.html](assets/sample-stress-report.html) | 压测报告示例（由 `scripts/gen-sample-report.mts` 生成） |
| [update-manifest.example.json](assets/update-manifest.example.json) | 更新清单示例 |
| [release-body.md](../.github/release-body.md) | GitHub Release 说明模板 |

## 文档约定

- 现行文档按用途放在 `getting-started/`、`guides/`、`deployment/`、`development/`、`design/`、`reports/`、`release/`、`assets/` 下，不再在 `docs/` 根目录平铺。
- 已实现的历史技术方案统一改名放入 `design/archive/`，新方案如果后续落地完成，也按此归档。
- 模块内文档（`relay/`、`evals/ai/`、`skill/`、`deploy/agent/package/README.txt`）保留在模块目录就近维护，在本索引中给出入口。
- 新增或移动文档后，同步更新本索引与 [根 README](../README.md) 的文档入口，并检查链接有效性。
