<script setup lang="ts">
import { computed } from 'vue'
import { isDangerousTool, testCaseKindLabel, toolLabel, validateToolArgs } from '@/utils/aiTools'

const props = defineProps<{
  tool: string
  args: Record<string, unknown>
  description: string
  /** 导出类工具：目标文件是否已存在 */
  overwrite?: boolean
  path?: string
  /** 压测计划等需要人话预览的工具 */
  planText?: string
}>()

const labelMap: Record<string, string> = {
  projectId: '项目',
  collectionId: '集合',
  requestId: '接口',
  envId: '环境',
  id: '对象',
  name: '名称',
  title: '标题',
  method: '方法',
  url: '地址',
  path: '路径',
  concurrent: '并发数',
  durationSec: '时长（秒）',
  rampUpSec: '爬坡（秒）',
  thinkTimeMs: '思考时间（毫秒）',
  targetRps: '目标 QPS',
  protocol: 'HTTP 协议',
  autoSaturation: '自动饱和',
  stages: '加压阶段',
  totalConcurrent: '总并发',
  perNodeConcurrent: '每节点并发',
  jobId: '集群任务',
  recordDetail: '明细记录（full/sample/off/auto）',
  rounds: '轮数',
  limit: '条数上限',
  page: '页码',
  pageSize: '每页条数',
  format: '格式',
  mode: '模式',
  script: '脚本',
  body: '请求体',
  headers: '请求头',
  params: '查询参数',
  variables: '变量',
  removeKeys: '删除的变量',
  preScript: '前置脚本',
  postScript: '后置脚本',
  assertions: '断言',
  slaP95: 'P95 阈值（毫秒）',
  slaP99: 'P99 阈值（毫秒）',
  slaErrorRate: '错误率阈值（%）',
  slaMinRps: '最低 QPS',
  success: '仅看成功请求',
  requestIds: '请求 ID 列表',
  suiteId: '测试套件',
  runId: '运行记录',
  datasetId: '数据集',
  kind: '类型',
  tags: '标签',
  config: '套件配置',
  dependsOn: '依赖用例',
  failFast: '失败即停',
  vars: '临时变量',
  secrets: '临时密钥',
  formats: '报告格式',
  setupScript: '前置脚本',
  teardownScript: '后置脚本',
  mainScript: '主脚本',
  content: '内容',
  port: '端口',
  bindAddr: '监听地址',
  sslHosts: '解密域名',
  ignorePatterns: '忽略规则',
  captureStatic: '抓取静态资源',
  upstreamProxy: '上游代理',
  onConflict: '同名冲突策略',
  artifactId: '附件',
  ids: '流量 ID 列表',
  requests: '请求列表',
  keyword: '关键字',
  host: '域名',
  status: '状态码',
  rowCount: '数据行数',
}

/** 预览值：短参数直接展示，长参数（如整条 cURL、大 Body）完整保留并单独滚动 */
interface PreviewValue {
  text: string
  /** 超长内容：用可滚动的代码块完整展示，不做截断 */
  long: boolean
  /** 字符数，用于告诉用户「这里就是全文」 */
  size: number
}

function display(value: unknown): PreviewValue {
  if (value === null || value === undefined) return { text: '—', long: false, size: 0 }
  // 布尔参数写成「是 / 否」，避免整张表里混着 true / false 的机器值
  if (typeof value === 'boolean') return { text: value ? '是' : '否', long: false, size: 0 }
  if (typeof value === 'string') {
    const text = value.trim()
    if (!text) return { text: '（空）', long: false, size: 0 }
    const long = text.length > 400 || text.includes('\n')
    return { text, long, size: text.length }
  }
  if (typeof value === 'object') {
    try {
      const text = JSON.stringify(value, null, 2)
      return { text, long: text.length > 400, size: text.length }
    } catch {
      return { text: String(value), long: false, size: 0 }
    }
  }
  return { text: String(value), long: false, size: 0 }
}

/** 参数名的中文标签；`id` 在测试域要指明是套件还是用例 */
function rowLabel(key: string): string {
  if (key === 'id' && props.tool.startsWith('test_suite')) return '测试套件'
  if (key === 'id' && props.tool.startsWith('test_case')) return '测试用例'
  if (key === 'id' && props.tool.startsWith('test_dataset')) return '数据集'
  if (key === 'id' && props.tool.startsWith('capture')) return '抓包流量'
  return labelMap[key] ?? key
}

const rows = computed(() =>
  Object.entries(props.args ?? {})
    .filter(([, value]) => value !== undefined && value !== null && value !== '')
    .map(([key, value]) => ({
      key,
      label: rowLabel(key),
      // 用例类型是机器值（request / python / stress），卡上按中文名展示
      value: display(key === 'kind' ? testCaseKindLabel(value) || value : value),
    })),
)

const targets = computed(() => {
  const args = props.args ?? {}
  const list: string[] = []
  const push = (value: unknown, label: string) => {
    if (value !== undefined && value !== null && value !== '') list.push(`${label} #${value}`)
  }
  push(args.projectId, '项目')
  push(args.collectionId, '集合')
  push(args.requestId, '接口')
  push(args.envId, '环境')
  push(args.suiteId, '测试套件')
  push(args.runId, '运行记录')
  push(args.datasetId, '数据集')
  push(args.artifactId, '附件')
  push(args.jobId, '集群任务')
  // test_* 的删除 / 修改只传 id，按工具前缀说清它是什么对象
  push(
    args.id,
    props.tool.startsWith('test_suite')
      ? '测试套件'
      : props.tool.startsWith('test_case')
        ? '测试用例'
        : props.tool.startsWith('test_dataset')
          ? '数据集'
          : props.tool.startsWith('capture')
            ? '抓包流量'
            : '对象',
  )
  if (Array.isArray(args.requests)) list.push(`批量请求 ${args.requests.length} 个`)
  if (typeof args.path === 'string' && args.path.trim()) list.push(`文件 ${args.path}`)
  return list.length ? [...new Set(list)] : ['本机数据']
})

const level = computed(() => {
  if (props.overwrite || isDangerousTool(props.tool)) return { text: '高', tone: 'danger' }
  return { text: '中', tone: 'warn' }
})

const risk = computed(() => {
  if (props.overwrite) {
    return `目标文件已存在：确认后原内容会被覆盖，无法撤销。`
  }
  if (isDangerousTool(props.tool)) {
    return '该操作会删除 / 覆盖本机数据或立即开始真实执行，确认后无法撤销。'
  }
  return '该操作会写入本机数据，可在执行后继续修改。'
})

const precheck = computed(() => {
  const invalid = validateToolArgs(props.tool, props.args ?? {})
  if (invalid) return { ok: false, text: `参数校验未通过：${invalid}` }
  if (typeof props.path === 'string' && props.path) {
    return props.overwrite
      ? { ok: false, text: `目标文件已存在：${props.path}` }
      : { ok: true, text: `目标文件不存在，将新建：${props.path}` }
  }
  return { ok: true, text: '参数校验通过，可以执行' }
})
</script>

<template>
  <div class="confirm-card">
    <section class="row">
      <div class="label">任务</div>
      <div class="value">
        <strong>{{ toolLabel(tool) }}</strong>
        <span class="tool-id">{{ tool }}</span>
      </div>
    </section>

    <section class="row">
      <div class="label">影响对象</div>
      <div class="value">
        <span v-for="item in targets" :key="item" class="chip">{{ item }}</span>
      </div>
    </section>

    <section v-if="planText" class="row">
      <div class="label">计划</div>
      <pre class="plan">{{ planText }}</pre>
    </section>

    <section class="row">
      <div class="label">参数</div>
      <div class="value">
        <div v-if="rows.length" class="params">
          <div
            v-for="row in rows"
            :key="row.key"
            class="param-row"
            :class="{ stacked: row.value.long }"
          >
            <div class="param-key">{{ row.label }}</div>
            <div class="param-val">
              <template v-if="row.value.long">
                <div class="long-meta">{{ row.value.size }} 字符 · 全文如下（可滚动查看）</div>
                <pre class="long-value">{{ row.value.text }}</pre>
              </template>
              <template v-else>{{ row.value.text }}</template>
            </div>
          </div>
        </div>
        <span v-else class="muted">无额外参数</span>
      </div>
    </section>

    <section class="row">
      <div class="label">风险</div>
      <div class="value">
        <span class="risk" :class="level.tone">风险 {{ level.text }}</span>
        <span>{{ risk }}</span>
      </div>
    </section>

    <section class="row">
      <div class="label">预检</div>
      <div class="value">
        <span class="precheck" :class="precheck.ok ? 'ok' : 'bad'">
          {{ precheck.ok ? '通过' : '注意' }}
        </span>
        <span>{{ precheck.text }}</span>
      </div>
    </section>

    <p class="foot">{{ description }}确认后才会真正写入本机数据；取消则不做任何改动。</p>
  </div>
</template>

<style scoped>
.confirm-card {
  display: flex;
  flex-direction: column;
  gap: 10px;
  font-size: 12.5px;
  color: var(--fm-text);
  line-height: 1.7;
}

.row {
  display: flex;
  gap: 10px;
}

.label {
  flex: 0 0 64px;
  color: var(--fm-muted);
  font-size: 12px;
}

.value {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}

.tool-id {
  margin-left: 6px;
  font-family: 'JetBrains Mono', Consolas, monospace;
  font-size: 11px;
  color: var(--fm-muted);
}

.chip {
  padding: 1px 8px;
  border-radius: 4px;
  background: var(--fm-fill);
  border: 1px solid var(--fm-border);
  font-size: 11.5px;
}

.params {
  width: 100%;
  border-collapse: collapse;
  background: var(--fm-fill);
  border: 1px solid var(--fm-border);
  border-radius: 6px;
  overflow: hidden;
  display: block;
}

.plan {
  flex: 1;
  margin: 0;
  padding: 6px 8px;
  background: var(--fm-fill);
  border: 1px solid var(--fm-border);
  border-radius: 6px;
  font-family: 'JetBrains Mono', Consolas, monospace;
  font-size: 11.5px;
  line-height: 1.7;
  white-space: pre-wrap;
  word-break: break-all;
}

.param-row {
  display: flex;
  gap: 10px;
  padding: 4px 8px;
  border-bottom: 1px solid var(--fm-border);
}

.param-row:last-child {
  border-bottom: none;
}

/* 长参数改成上下排布，让代码块占满整行宽度，读起来更像原文 */
.param-row.stacked {
  flex-direction: column;
  gap: 4px;
  padding: 6px 8px;
}

.param-key {
  flex: 0 0 30%;
  color: var(--fm-muted);
  white-space: nowrap;
  font-size: 11.5px;
}

.param-val {
  flex: 1;
  min-width: 0;
  font-family: 'JetBrains Mono', Consolas, monospace;
  font-size: 11.5px;
  word-break: break-all;
}

/* 长参数（整条 cURL、大 Body）：完整展示，超长时在块内滚动，不做截断 */
.long-meta {
  margin-bottom: 3px;
  font-family: 'Segoe UI', 'Microsoft YaHei', sans-serif;
  font-size: 10.5px;
  color: var(--fm-muted);
}

.long-value {
  max-height: 200px;
  overflow: auto;
  margin: 0;
  padding: 6px 8px;
  border: 1px solid var(--fm-border);
  border-radius: 6px;
  background: var(--fm-surface);
  font-family: 'JetBrains Mono', Consolas, monospace;
  font-size: 11px;
  line-height: 1.65;
  white-space: pre-wrap;
  word-break: break-all;
  overscroll-behavior: contain;
}

.risk,
.precheck {
  padding: 0 6px;
  border-radius: 3px;
  font-size: 11.5px;
  border: 1px solid transparent;
}

.risk.danger,
.precheck.bad {
  color: #d4380d;
  background: #fff2e8;
  border-color: #ffbb96;
}

.risk.warn {
  color: #d46b08;
  background: #fff7e6;
  border-color: #ffd591;
}

.precheck.ok {
  color: #237804;
  background: #f6ffed;
  border-color: #b7eb8f;
}

.muted {
  color: var(--fm-muted);
}

.foot {
  margin: 0;
  padding-top: 6px;
  border-top: 1px dashed var(--fm-border);
  color: var(--fm-muted);
  font-size: 11.5px;
}
</style>
