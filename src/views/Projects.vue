<script setup lang="ts">
import { computed, reactive, ref } from 'vue'
import { useRouter } from 'vue-router'
import { usePageActive } from '@/composables/usePageActive'

defineOptions({ name: 'Projects' })
import { message, Modal } from 'ant-design-vue'
import {
  ApiOutlined,
  ArrowRightOutlined,
  ClockCircleOutlined,
  DatabaseOutlined,
  DeleteOutlined,
  EditOutlined,
  ExperimentOutlined,
  FolderOpenOutlined,
  PlusOutlined,
  ReloadOutlined,
  SearchOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons-vue'
import PageHeader from '@/components/PageHeader.vue'
import { useProjectStore } from '@/stores/project'
import { usePageState } from '@/composables/usePageState'
import { formatDateTime } from '@/utils/datetime'
import * as api from '@/api'
import type { Project } from '@/types/models'

const router = useRouter()
const store = useProjectStore()
const loading = ref(true)
const keyword = usePageState('projects.keyword', '')

const projects = computed(() => {
  const text = keyword.value.trim().toLowerCase()
  if (!text) return store.projects
  return store.projects.filter(
    (item) =>
      item.name.toLowerCase().includes(text) ||
      (item.description ?? '').toLowerCase().includes(text),
  )
})

const latestUpdated = computed(() => {
  const list = store.projects
  if (!list.length) return '—'
  return formatDateTime(Math.max(...list.map((item) => item.updatedAt)))
})

const recentName = computed(() => {
  const list = [...store.projects].sort((a, b) => b.updatedAt - a.updatedAt)
  return list[0]?.name ?? '尚未创建项目'
})

const quickEntries = [
  {
    key: 'stress',
    title: '接口压测',
    desc: '单机并发、阶梯加压与 SLA 报告',
    icon: ThunderboltOutlined,
    path: '/stress',
  },
  {
    key: 'runner',
    title: '批量运行',
    desc: 'CSV / JSON 驱动批量回归',
    icon: ApiOutlined,
    path: '/runner',
  },
  {
    key: 'automation',
    title: '自动化测试',
    desc: '套件编排、断言、报告与 CI',
    icon: ExperimentOutlined,
    path: '/automation',
  },
  {
    key: 'pools',
    title: '数据池',
    desc: 'Token 与参数池统一管理',
    icon: DatabaseOutlined,
    path: '/pools',
  },
]

async function load() {
  loading.value = true
  try {
    await store.loadProjects()
  } catch (error) {
    message.error(String(error))
  } finally {
    loading.value = false
  }
}

/* ---------- 新建 / 编辑 ---------- */
const editor = reactive({
  open: false,
  saving: false,
  id: undefined as number | undefined,
  name: '',
  description: '',
})

function openCreate() {
  editor.open = true
  editor.id = undefined
  editor.name = ''
  editor.description = ''
}

function openEdit(project: Project) {
  editor.open = true
  editor.id = project.id
  editor.name = project.name
  editor.description = project.description ?? ''
}

async function saveProject() {
  const name = editor.name.trim()
  if (!name) {
    message.warning('请填写项目名称')
    return
  }
  editor.saving = true
  try {
    if (editor.id) {
      await api.projectUpdate(editor.id, name, editor.description.trim() || undefined)
      message.success('项目已更新')
    } else {
      await api.projectCreate(name, editor.description.trim() || undefined)
      message.success('项目已创建')
    }
    editor.open = false
    await load()
  } catch (error) {
    message.error(String(error))
  } finally {
    editor.saving = false
  }
}

function remove(project: Project) {
  Modal.confirm({
    title: `删除项目「${project.name}」？`,
    content: '项目下的集合、接口、环境、历史记录都会一起删除，且不可恢复。',
    okText: '删除',
    okType: 'danger',
    cancelText: '取消',
    async onOk() {
      try {
        await api.projectDelete(project.id)
        await load()
        message.success('项目已删除')
      } catch (error) {
        message.error(String(error))
      }
    },
  })
}

function enter(project: Project) {
  router.push(`/project/${project.id}`)
}

function pad2(value: number) {
  return String(value).padStart(2, '0')
}

usePageActive(() => {
  void load()
})
</script>

<template>
  <div class="page projects-page">
    <PageHeader
      eyebrow="Projects"
      title="项目管理"
      subtitle="按项目组织接口、环境与测试场景；进入项目后可管理集合与请求"
    >
      <a-input
        v-model:value="keyword"
        allow-clear
        placeholder="搜索项目名称或描述"
        class="search-input"
      >
        <template #prefix><SearchOutlined /></template>
      </a-input>
      <a-button :loading="loading" @click="load"><template #icon><ReloadOutlined /></template>刷新</a-button>
      <a-button type="primary" @click="openCreate"><template #icon><PlusOutlined /></template>新建项目</a-button>
    </PageHeader>

    <a-spin :spinning="loading">
      <section class="hero fm-card">
        <div class="hero-grid" aria-hidden="true" />
        <div class="hero-copy">
          <div class="hero-eyebrow">
            <span class="live-dot" />
            <span>Workspace</span>
            <span class="sep" />
            <span>本地工作区</span>
          </div>
          <h2>接口资产，按项目清晰组织</h2>
          <p>
            每个项目拥有独立的接口集合、环境变量、压测计划与自动化套件。数据全部保存在本机
            SQLite，无需登录，断网可用。
          </p>
          <div class="hero-stats">
            <div class="hero-stat">
              <span class="stat-label">项目总数</span>
              <b class="mono">{{ store.projects.length }}</b>
            </div>
            <div class="hero-stat">
              <span class="stat-label">当前展示</span>
              <b class="mono">{{ projects.length }}</b>
            </div>
            <div class="hero-stat wide">
              <span class="stat-label">最近更新</span>
              <b class="mono">{{ latestUpdated }}</b>
              <small :title="recentName">{{ recentName }}</small>
            </div>
          </div>
        </div>

        <div class="hero-steps">
          <div class="steps-caption">上手路径</div>
          <ol class="steps-list">
            <li>
              <span class="step-no">01</span>
              <div>
                <strong>进入项目</strong>
                <span>按集合整理接口与用例</span>
              </div>
            </li>
            <li>
              <span class="step-no">02</span>
              <div>
                <strong>配置环境</strong>
                <span>变量、密钥与环境脚本</span>
              </div>
            </li>
            <li>
              <span class="step-no">03</span>
              <div>
                <strong>验证与回归</strong>
                <span>压测、批量运行与自动化</span>
              </div>
            </li>
          </ol>
        </div>
      </section>

      <div class="section-head">
        <div class="section-heading">
          <span class="step-no">01</span>
          <h2>项目列表</h2>
        </div>
        <span class="section-meta">
          {{ keyword.trim() ? `匹配 ${projects.length} / ${store.projects.length} 个项目` : `共 ${store.projects.length} 个项目` }}
        </span>
      </div>

      <div v-if="projects.length" class="project-grid">
        <article
          v-for="(project, index) in projects"
          :key="project.id"
          class="fm-card project-card"
        >
          <span
            class="card-accent"
            :style="{ background: project.color || 'var(--fm-primary)' }"
            aria-hidden="true"
          />
          <div class="card-head">
            <div class="folder"><FolderOpenOutlined /></div>
            <div class="title-box">
              <div class="kicker mono">PROJECT {{ pad2(index + 1) }}</div>
              <div class="name" :title="project.name">{{ project.name }}</div>
            </div>
          </div>
          <div class="desc">{{ project.description || '暂无项目描述' }}</div>
          <div class="meta-row">
            <span><ClockCircleOutlined /> 更新于 {{ formatDateTime(project.updatedAt) }}</span>
          </div>
          <div class="card-foot">
            <a-button type="text" size="small" @click="openEdit(project)">
              <EditOutlined /> 编辑
            </a-button>
            <a-button
              type="text"
              size="small"
              danger
              title="删除项目"
              :aria-label="`删除项目 ${project.name}`"
              @click="remove(project)"
            >
              <DeleteOutlined />
            </a-button>
            <a-button type="primary" size="small" class="enter" @click="enter(project)">
              进入项目 <ArrowRightOutlined />
            </a-button>
          </div>
        </article>
        <button class="fm-card new-card" type="button" @click="openCreate">
          <span class="new-icon"><PlusOutlined /></span>
          <span class="new-title">新建项目</span>
          <span class="new-desc">创建一个独立工作区</span>
        </button>
      </div>

      <div v-else-if="!loading" class="fm-card empty">
        <div class="empty-icon"><FolderOpenOutlined /></div>
        <div class="empty-title">{{ keyword.trim() ? '没有匹配的项目' : '还没有项目' }}</div>
        <div class="empty-desc">
          {{
            keyword.trim()
              ? '换个关键词试试，或清空搜索查看全部项目。'
              : '新建一个项目，把接口、环境与自动化测试套件放在一起管理。'
          }}
        </div>
        <div class="empty-actions">
          <a-button v-if="keyword.trim()" @click="keyword = ''">清空搜索</a-button>
          <a-button type="primary" @click="openCreate"><PlusOutlined /> 新建项目</a-button>
        </div>
      </div>

      <div class="section-head">
        <div class="section-heading">
          <span class="step-no">02</span>
          <h2>进入项目后的常用能力</h2>
        </div>
        <span class="section-meta">压测、回归与参数池都在本地完成</span>
      </div>

      <div class="quick-grid">
        <button
          v-for="item in quickEntries"
          :key="item.key"
          type="button"
          class="fm-card quick-card"
          @click="router.push(item.path)"
        >
          <span class="quick-icon"><component :is="item.icon" /></span>
          <span class="quick-copy">
            <span class="quick-title">{{ item.title }}</span>
            <span class="quick-desc">{{ item.desc }}</span>
          </span>
          <ArrowRightOutlined class="quick-arrow" />
        </button>
      </div>
    </a-spin>

    <a-modal
      v-model:open="editor.open"
      :title="editor.id ? '编辑项目' : '新建项目'"
      :confirm-loading="editor.saving"
      ok-text="保存"
      cancel-text="取消"
      @ok="saveProject"
    >
      <a-form layout="vertical">
        <a-form-item label="项目名称" required>
          <a-input v-model:value="editor.name" placeholder="例如：订单服务" allow-clear @press-enter="saveProject" />
        </a-form-item>
        <a-form-item label="项目描述">
          <a-textarea v-model:value="editor.description" :rows="3" placeholder="可选，写一句项目用途" />
        </a-form-item>
      </a-form>
    </a-modal>
  </div>
</template>

<style scoped>
.search-input {
  width: 220px;
}

.hero {
  position: relative;
  display: grid;
  grid-template-columns: minmax(0, 1.5fr) minmax(260px, 0.9fr);
  gap: 24px;
  padding: 20px 22px;
  overflow: hidden;
  background: linear-gradient(135deg, var(--fm-surface), var(--fm-surface-alt));
}

.hero-grid {
  position: absolute;
  inset: 0;
  background-image: linear-gradient(color-mix(in srgb, var(--fm-border) 55%, transparent) 1px, transparent 1px),
    linear-gradient(90deg, color-mix(in srgb, var(--fm-border) 55%, transparent) 1px, transparent 1px);
  background-size: 28px 28px;
  mask-image: linear-gradient(120deg, color-mix(in srgb, var(--fm-text) 55%, transparent), transparent 68%);
  pointer-events: none;
}

.hero-copy,
.hero-steps {
  position: relative;
  min-width: 0;
}

.hero-eyebrow {
  display: flex;
  align-items: center;
  gap: 7px;
  font-family: var(--fm-font-mono);
  font-size: 9.5px;
  letter-spacing: 0.16em;
  text-transform: uppercase;
  color: var(--fm-brass-text);
}

.hero-eyebrow .sep {
  width: 3px;
  height: 3px;
  border-radius: var(--fm-radius-pill);
  background: var(--fm-border-strong);
}

.live-dot {
  width: 6px;
  height: 6px;
  border-radius: var(--fm-radius-pill);
  background: var(--fm-success);
  box-shadow: 0 0 0 3px var(--fm-success-soft);
}

.hero h2 {
  margin: 9px 0 6px;
  font-family: var(--fm-font-serif);
  font-size: 20px;
  font-weight: 600;
  letter-spacing: 0.03em;
  color: var(--fm-text);
}

.hero p {
  max-width: 560px;
  margin: 0;
  font-size: 12px;
  line-height: 1.75;
  color: var(--fm-muted);
}

.hero-stats {
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
  margin-top: 16px;
}

.hero-stat {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 104px;
  padding: 8px 12px;
  background: color-mix(in srgb, var(--fm-surface) 82%, transparent);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
}

.hero-stat.wide {
  flex: 1;
  min-width: 180px;
}

.stat-label {
  font-size: 10px;
  color: var(--fm-muted);
}

.hero-stat b {
  font-size: 17px;
  line-height: 1.2;
  font-weight: 600;
  color: var(--fm-text);
}

.hero-stat.wide b {
  font-size: 12px;
}

.hero-stat small {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 10px;
  color: var(--fm-muted);
}

.hero-steps {
  align-self: stretch;
  padding-left: 20px;
  border-left: 1px dashed var(--fm-border);
}

.steps-caption {
  margin-bottom: 10px;
  font-size: 10.5px;
  letter-spacing: 0.08em;
  color: var(--fm-muted);
}

.steps-list {
  display: flex;
  flex-direction: column;
  gap: 7px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.steps-list li {
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 7px 9px;
  background: color-mix(in srgb, var(--fm-surface) 72%, transparent);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
}

.steps-list li div {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
}

.steps-list strong {
  font-size: 11.5px;
  font-weight: 600;
  color: var(--fm-text);
}

.steps-list span:not(.step-no) {
  font-size: 10px;
  color: var(--fm-muted);
}

.step-no {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: none;
  min-width: 24px;
  height: 20px;
  padding: 0 5px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface-alt);
  font-family: var(--fm-font-mono);
  font-size: 9.5px;
  font-weight: 600;
  letter-spacing: 0.04em;
  color: var(--fm-brass-text);
}

.section-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin: 22px 0 12px;
}

.section-heading {
  display: flex;
  align-items: center;
  gap: 8px;
}

.section-heading h2 {
  margin: 0;
  font-size: 13px;
  font-weight: 600;
  color: var(--fm-text);
}

.section-meta {
  font-size: 11px;
  color: var(--fm-muted);
}

.project-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(300px, 1fr));
  gap: 12px;
}

.project-card {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 11px;
  padding: 16px 16px 13px;
  overflow: hidden;
  transition: border-color var(--fm-dur-fast) var(--fm-ease),
    background var(--fm-dur-fast) var(--fm-ease);
}

.project-card:hover {
  border-color: var(--fm-border-strong);
  background: linear-gradient(180deg, var(--fm-surface), color-mix(in srgb, var(--fm-surface-alt) 55%, var(--fm-surface)));
}

.card-accent {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  height: 2px;
  opacity: 0.85;
}

.card-head {
  display: flex;
  gap: 11px;
  align-items: center;
}

.folder {
  width: 36px;
  height: 36px;
  flex: none;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--fm-primary-soft);
  color: var(--fm-primary);
  font-size: 17px;
  border-radius: var(--fm-radius);
}

.title-box {
  min-width: 0;
  flex: 1;
}

.kicker {
  font-size: 9px;
  letter-spacing: 0.14em;
  color: var(--fm-brass-text);
}

.name {
  margin-top: 2px;
  font-size: 14px;
  font-weight: 600;
  color: var(--fm-text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.desc {
  flex: 1;
  min-height: 36px;
  font-size: 12px;
  color: var(--fm-muted);
  line-height: 1.7;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}

.meta-row {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 10.5px;
  color: var(--fm-muted);
}

.meta-row .anticon {
  margin-right: 3px;
}

.card-foot {
  display: flex;
  align-items: center;
  gap: 2px;
  border-top: 1px solid var(--fm-border);
  padding-top: 9px;
}

.card-foot .enter {
  margin-left: auto;
}

.new-card {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 5px;
  min-height: 168px;
  border: 1px dashed var(--fm-border-strong);
  background: color-mix(in srgb, var(--fm-surface) 40%, transparent);
  color: var(--fm-muted);
  cursor: pointer;
  font-family: inherit;
  transition: color var(--fm-dur-fast) var(--fm-ease),
    border-color var(--fm-dur-fast) var(--fm-ease),
    background var(--fm-dur-fast) var(--fm-ease);
}

.new-card:hover {
  color: var(--fm-primary);
  border-color: var(--fm-primary);
  background: var(--fm-primary-soft);
}

.new-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 34px;
  height: 34px;
  margin-bottom: 2px;
  border-radius: var(--fm-radius-pill);
  border: 1px solid currentColor;
  font-size: 14px;
}

.new-title {
  font-size: 12.5px;
  font-weight: 600;
}

.new-desc {
  font-size: 10.5px;
  color: var(--fm-muted);
}

.empty {
  padding: 56px 24px;
  text-align: center;
}

.empty-icon {
  width: 56px;
  height: 56px;
  margin: 0 auto 16px;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--fm-primary-soft);
  color: var(--fm-primary);
  font-size: 23px;
  border-radius: var(--fm-radius-pill);
}

.empty-title {
  font-size: 15px;
  font-weight: 600;
  margin-bottom: 8px;
}

.empty-desc {
  max-width: 420px;
  margin: 0 auto 18px;
  font-size: 12px;
  color: var(--fm-muted);
  line-height: 1.7;
}

.empty-actions {
  display: flex;
  justify-content: center;
  gap: 8px;
  flex-wrap: wrap;
}

.quick-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
  gap: 10px;
}

.quick-card {
  display: flex;
  align-items: center;
  gap: 11px;
  padding: 12px 14px;
  text-align: left;
  font-family: inherit;
  cursor: pointer;
  transition: border-color var(--fm-dur-fast) var(--fm-ease),
    background var(--fm-dur-fast) var(--fm-ease);
}

.quick-card:hover {
  border-color: var(--fm-border-strong);
  background: var(--fm-surface-alt);
}

.quick-icon {
  width: 34px;
  height: 34px;
  flex: none;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--fm-radius);
  background: var(--fm-primary-soft);
  color: var(--fm-primary);
  font-size: 15px;
}

.quick-copy {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  flex: 1;
}

.quick-title {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--fm-text);
}

.quick-desc {
  font-size: 10.5px;
  color: var(--fm-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.quick-arrow {
  flex: none;
  font-size: 11px;
  color: var(--fm-muted);
}

@media (max-width: 960px) {
  .hero {
    grid-template-columns: minmax(0, 1fr);
  }

  .hero-steps {
    padding-left: 0;
    padding-top: 16px;
    border-left: 0;
    border-top: 1px dashed var(--fm-border);
  }
}

@media (max-width: 760px) {
  .search-input {
    width: 180px;
  }
}
</style>
