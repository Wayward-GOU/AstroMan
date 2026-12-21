<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { message } from 'ant-design-vue'
import { open, save } from '@tauri-apps/plugin-dialog'
import {
  DownOutlined,
  ImportOutlined,
  ExportOutlined,
  ApiOutlined,
  SafetyCertificateOutlined,
  GlobalOutlined,
  SettingOutlined,
} from '@ant-design/icons-vue'
import AiSparkIcon from '@/components/AiSparkIcon.vue'
import DocsPreviewDrawer from '@/components/DocsPreviewDrawer.vue'
import DocsSiteModal from '@/components/DocsSiteModal.vue'
import ContractPanelDrawer from '@/components/ContractPanelDrawer.vue'
import MockPanel from '@/components/MockPanel.vue'
import type { DocScope } from '@/types/docs'
import { useProjectStore } from '@/stores/project'
import { useAiAssistStore } from '@/stores/aiAssist'
import { projectAuditPrompt } from '@/utils/aiScenarios'
import * as api from '@/api'

/**
 * 项目工具栏：项目信息 + 项目级操作（AI 体检 / 导入 / 导出 / Mock / 契约 / 文档站 / 环境设置）。
 * 原来放在独立的项目详情页顶部，项目页并入请求工作区后，这里作为统一工作区的第一行。
 */
const props = defineProps<{
  projectId: number
  collectionCount: number
  requestCount: number
  environmentId?: number | null
}>()

const emit = defineEmits<{
  (e: 'changed'): void
  (e: 'import-curl'): void
}>()

const router = useRouter()
const store = useProjectStore()
const aiAssist = useAiAssistStore()

const project = computed(
  () =>
    store.projects.find((p) => p.id === props.projectId) ??
    (store.currentProject?.id === props.projectId ? store.currentProject : null),
)
const projectName = computed(() => project.value?.name || '项目')
const projectInitial = computed(() => projectName.value.trim().slice(0, 1).toUpperCase() || '项')

async function ensureProjects() {
  if (props.projectId && !store.projects.some((p) => p.id === props.projectId)) {
    try {
      await store.loadProjects()
    } catch {
      /* 项目列表加载失败时头部退回显示「项目」，不影响编辑区 */
    }
  }
}

onMounted(ensureProjects)
watch(
  () => props.projectId,
  () => {
    void ensureProjects()
  },
)

async function aiAudit() {
  try {
    const [items, tree] = await Promise.all([
      api.requestOptions(props.projectId),
      api.collectionTree(props.projectId),
    ])
    void aiAssist.show({
      title: '项目结构体检',
      prompt: projectAuditPrompt(projectName.value, tree, items),
      source: 'project',
      hint: `${items.length} 个接口 · ${tree.length} 个顶层集合`,
    })
  } catch (e) {
    message.error(String(e))
  }
}

const importingApi = ref(false)

/* ---------- 导入 ---------- */
async function importApiFile() {
  try {
    const path = await open({
      title: '导入 Postman / Apifox / HAR 数据',
      multiple: false,
      filters: [{ name: 'JSON / HAR 文件', extensions: ['json', 'har'] }],
    })
    if (!path) return
    importingApi.value = true
    await api.apiImport(path, props.projectId)
    emit('changed')
    message.success('接口已导入到当前项目')
    if (String(path).toLowerCase().endsWith('.har')) {
      message.info('HAR 中 Authorization / Cookie 已默认停用，上传文件字段与 base64 请求体未导入', 6)
    }
  } catch (e) {
    message.error(String(e))
  } finally {
    importingApi.value = false
  }
}

async function importOpenapiFile() {
  try {
    const path = await open({
      title: '导入 OpenAPI / Swagger 文档',
      multiple: false,
      filters: [{ name: 'OpenAPI JSON', extensions: ['json'] }],
    })
    if (!path) return
    importingApi.value = true
    const project = await api.openapiImport(path, props.projectId)
    emit('changed')
    message.success(`已按 tag 导入到项目「${project.name}」`)
  } catch (e) {
    message.error(String(e))
  } finally {
    importingApi.value = false
  }
}

async function importBruno() {
  try {
    const path = await open({
      title: '选择 Bruno 工作目录（包含 .bru 文件）',
      directory: true,
      multiple: false,
    })
    if (!path) return
    importingApi.value = true
    const project = await api.brunoImport(String(path), props.projectId)
    emit('changed')
    message.success(`已从 Bruno 目录导入到项目「${project.name}」`)
  } catch (e) {
    message.error(String(e))
  } finally {
    importingApi.value = false
  }
}

const openapiUrlOpen = ref(false)
const openapiUrlBusy = ref(false)
const openapiUrlForm = ref({ url: '', token: '', save: true })

function openOpenapiUrl() {
  openapiUrlForm.value = { url: '', token: '', save: true }
  openapiUrlOpen.value = true
}

async function submitOpenapiUrl() {
  const form = openapiUrlForm.value
  const url = form.url.trim()
  if (!url) {
    message.warning('请填写 OpenAPI / Swagger JSON 地址')
    return
  }
  const token = form.token.trim()
  const headers = token
    ? [
        {
          key: 'Authorization',
          value: /^Bearer\s/i.test(token) ? token : `Bearer ${token}`,
          enabled: true,
        },
      ]
    : []
  openapiUrlBusy.value = true
  try {
    const project = await api.openapiImportUrl({
      url,
      headers,
      projectId: props.projectId,
      save: form.save,
    })
    emit('changed')
    openapiUrlOpen.value = false
    message.success(`已从 URL 导入到项目「${project.name}」`)
  } catch (e) {
    message.error(String(e))
  } finally {
    openapiUrlBusy.value = false
  }
}

function onImportMenu({ key }: { key: string | number }) {
  if (importingApi.value) return
  if (key === 'curl') emit('import-curl')
  else if (key === 'postman') void importApiFile()
  else if (key === 'openapi') void importOpenapiFile()
  else if (key === 'bruno') void importBruno()
  else if (key === 'openapi-url') openOpenapiUrl()
}

/* ---------- 导出 ---------- */
const docsOpen = ref(false)
const docsScope = ref<DocScope>('project')
const docsTargetId = ref(0)

function openDocs(scope: DocScope, targetId: number) {
  docsScope.value = scope
  docsTargetId.value = targetId
  docsOpen.value = true
}

async function exportProject() {
  const safeName = (projectName.value || 'astroman-project').replace(/[\\/:*?"<>|]/g, '_')
  try {
    const path = await save({
      title: '导出项目 JSON',
      defaultPath: `${safeName}.astroman.json`,
      filters: [{ name: 'AstroMan 项目文件', extensions: ['json'] }],
    })
    if (!path) return
    await api.projectExport(props.projectId, path)
    message.success('项目已导出，可通过「导入项目」恢复')
  } catch (e) {
    message.error(String(e))
  }
}

async function exportOpenapi() {
  const safeName = (projectName.value || 'openapi').replace(/[\\/:*?"<>|]/g, '_')
  try {
    const path = await save({
      title: '导出 OpenAPI 3.0',
      defaultPath: `${safeName}.openapi.json`,
      filters: [{ name: 'OpenAPI JSON', extensions: ['json'] }],
    })
    if (!path) return
    await api.openapiExport(props.projectId, path)
    message.success('已导出 OpenAPI 3.0 文档，可导入 Apifox / Swagger 等工具')
  } catch (e) {
    message.error(String(e))
  }
}

async function exportPostman() {
  const safeName = (projectName.value || 'collection').replace(/[\\/:*?"<>|]/g, '_')
  try {
    const path = await save({
      title: '导出 Postman Collection v2.1',
      defaultPath: `${safeName}.postman_collection.json`,
      filters: [{ name: 'Postman Collection', extensions: ['json'] }],
    })
    if (!path) return
    const report = await api.postmanExport(props.projectId, path)
    message.success(
      `已导出 ${report.collections} 个集合 / ${report.requests} 个请求` +
        (report.skipped.length
          ? `；${report.skipped.length} 项需手工补：${report.skipped.slice(0, 3).join('、')}`
          : ''),
    )
  } catch (e) {
    message.error(String(e))
  }
}

function onExportMenu({ key }: { key: string | number }) {
  if (key === 'project') void exportProject()
  else if (key === 'openapi') void exportOpenapi()
  else if (key === 'postman') void exportPostman()
  else if (key === 'docs') openDocs('project', props.projectId)
}

/* ---------- 契约 / 文档站 / Mock ---------- */
const contractOpen = ref(false)
const docsSiteOpen = ref(false)
const mockOpen = ref(false)
</script>

<template>
  <header class="project-bar">
    <div class="bar-left">
      <span
        class="project-avatar"
        :style="{ background: project?.color || 'var(--fm-primary)' }"
      >
        {{ projectInitial }}
      </span>
      <div class="project-title">
        <div class="project-name-line">
          <span class="name">{{ projectName }}</span>
          <span class="project-stats">{{ collectionCount }} 个集合 · {{ requestCount }} 个接口</span>
        </div>
        <span class="desc">{{ project?.description || '本地项目' }}</span>
      </div>
    </div>

    <div class="actions">
      <a-button size="small" @click="aiAudit">
        <template #icon><AiSparkIcon /></template>
        AI 体检
      </a-button>
      <a-dropdown :trigger="['click']" :disabled="importingApi">
        <a-button size="small" :loading="importingApi">
          <template #icon><ImportOutlined /></template>
          导入
          <DownOutlined class="caret" />
        </a-button>
        <template #overlay>
          <a-menu @click="onImportMenu">
            <a-menu-item key="curl">cURL 命令</a-menu-item>
            <a-menu-item key="postman">Postman / Apifox / Insomnia / HAR</a-menu-item>
            <a-menu-item key="openapi">OpenAPI / Swagger 文件</a-menu-item>
            <a-menu-item key="openapi-url">OpenAPI / Swagger URL</a-menu-item>
            <a-menu-item key="bruno">Bruno 目录</a-menu-item>
          </a-menu>
        </template>
      </a-dropdown>
      <a-dropdown :trigger="['click']">
        <a-button size="small">
          <template #icon><ExportOutlined /></template>
          导出
          <DownOutlined class="caret" />
        </a-button>
        <template #overlay>
          <a-menu @click="onExportMenu">
            <a-menu-item key="project">项目 JSON</a-menu-item>
            <a-menu-item key="postman">Postman Collection v2.1</a-menu-item>
            <a-menu-item key="openapi">OpenAPI 3.0</a-menu-item>
            <a-menu-item key="docs">接口文档（预览后导出）</a-menu-item>
          </a-menu>
        </template>
      </a-dropdown>
      <a-button size="small" @click="mockOpen = true">
        <template #icon><ApiOutlined /></template>
        Mock
      </a-button>
      <a-button size="small" @click="contractOpen = true">
        <template #icon><SafetyCertificateOutlined /></template>
        契约
      </a-button>
      <a-button size="small" @click="docsSiteOpen = true">
        <template #icon><GlobalOutlined /></template>
        文档站
      </a-button>
      <a-tooltip title="管理环境变量、密钥与脚本">
        <a-button
          size="small"
          class="icon-action"
          aria-label="管理环境"
          @click="router.push(`/environment/${projectId}`)"
        >
          <template #icon><SettingOutlined /></template>
        </a-button>
      </a-tooltip>
    </div>

    <DocsPreviewDrawer
      v-model:open="docsOpen"
      :scope="docsScope"
      :target-id="docsTargetId"
      :project-id="projectId"
      :project-name="projectName"
      :default-environment-id="environmentId ?? null"
    />

    <ContractPanelDrawer
      v-model:open="contractOpen"
      :project-id="projectId"
      :project-name="projectName"
    />

    <DocsSiteModal
      v-model:open="docsSiteOpen"
      :project-id="projectId"
      :project-name="projectName"
      :environment-id="environmentId ?? null"
    />

    <MockPanel
      v-model:open="mockOpen"
      :project-id="projectId"
      :project-name="projectName"
    />

    <a-modal
      v-model:open="openapiUrlOpen"
      title="从 URL 导入 OpenAPI / Swagger"
      width="560px"
      :confirm-loading="openapiUrlBusy"
      ok-text="拉取并导入"
      cancel-text="取消"
      @ok="submitOpenapiUrl"
    >
      <a-form layout="vertical" style="margin-top: 12px">
        <a-form-item label="JSON 地址" required>
          <a-input v-model:value="openapiUrlForm.url" placeholder="https://example.com/openapi.json" />
        </a-form-item>
        <a-form-item label="访问令牌（可选）">
          <a-input-password
            v-model:value="openapiUrlForm.token"
            placeholder="Bearer Token；留空表示匿名访问"
            autocomplete="off"
          />
        </a-form-item>
        <a-form-item>
          <a-checkbox v-model:checked="openapiUrlForm.save">保存来源，便于以后刷新</a-checkbox>
        </a-form-item>
        <div class="url-tip">仅支持 JSON；YAML 文档请先转换为 JSON。</div>
      </a-form>
    </a-modal>
  </header>
</template>

<style scoped>
.project-bar {
  height: 54px;
  padding: 0 14px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
  flex: none;
  border-bottom: 1px solid var(--fm-border);
  background: var(--fm-surface);
}

.bar-left {
  display: flex;
  align-items: center;
  gap: 9px;
  min-width: 0;
}

.project-avatar {
  width: 28px;
  height: 28px;
  flex: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--fm-radius);
  color: var(--fm-on-accent);
  font-family: var(--fm-font-serif);
  font-size: 13px;
  font-weight: 600;
  letter-spacing: 0.02em;
}

.project-title {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
}

.project-name-line {
  display: flex;
  align-items: center;
  gap: 9px;
  min-width: 0;
}

.name {
  font-size: 14px;
  font-weight: 600;
  color: var(--fm-text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.project-stats {
  flex: none;
  padding-left: 9px;
  border-left: 1px solid var(--fm-border);
  font-family: var(--fm-font-mono);
  font-size: 10px;
  color: var(--fm-muted);
  white-space: nowrap;
}

.desc {
  font-size: 10.5px;
  color: var(--fm-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 440px;
}

.actions {
  display: flex;
  gap: 6px;
  align-items: center;
  flex: none;
}

.icon-action {
  width: 28px;
  padding: 0;
}

.caret {
  margin-left: 2px;
  font-size: 10px;
  opacity: 0.65;
}

.url-tip {
  padding: 10px 12px;
  border-radius: var(--fm-radius);
  background: var(--fm-primary-soft);
  border: 1px solid var(--fm-border);
  font-size: 12px;
  line-height: 1.7;
  color: var(--fm-text-2);
}
</style>