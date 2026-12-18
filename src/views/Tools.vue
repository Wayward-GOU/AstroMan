<script setup lang="ts">
import { computed, markRaw, onBeforeUnmount, onMounted, ref, shallowRef, watch, type Component } from 'vue'
import { useRoute } from 'vue-router'
import {
  ArrowLeftOutlined,
  ArrowRightOutlined,
  BookOutlined,
  CalculatorOutlined,
  CodeOutlined,
  FontColorsOutlined,
  GlobalOutlined,
  HistoryOutlined,
  LockOutlined,
  QrcodeOutlined,
  SafetyCertificateOutlined,
  SearchOutlined,
  StarFilled,
  StarOutlined,
  ToolOutlined,
} from '@ant-design/icons-vue'
import ToolWorkbench from '@/components/tools/ToolWorkbench.vue'
import PageHeader from '@/components/PageHeader.vue'
import { searchTools, TOOL_CATEGORIES, TOOLS, TOOL_MAP } from '@/tools/registry'
import { useToolPrefsStore } from '@/stores/toolPrefs'
import { usePageState } from '@/composables/usePageState'
import type { ToolCategoryId, ToolDef } from '@/tools/types'

defineOptions({ name: 'Tools' })

const keyword = usePageState('tools.keyword', '')
const activeCategory = usePageState<ToolCategoryId>('tools.category', 'json')
const activeToolId = usePageState<string | null>('tools.active', null)
const activeComponent = shallowRef<Component | null>(null)
const loading = ref(false)
const searchInputRef = ref<{ focus?: () => void } | null>(null)

const prefs = useToolPrefsStore()
const route = useRoute()

/** 支持从工作台等页面通过 ?tool=xxx 直接打开指定工具 */
function openFromRoute() {
  const id = typeof route.query.tool === 'string' ? route.query.tool : ''
  const tool = id ? TOOL_MAP.get(id) : null
  if (!tool) return
  keyword.value = ''
  activeCategory.value = tool.category
  activeToolId.value = tool.id
  prefs.markRecent(tool.id)
}

function onGlobalKeydown(event: KeyboardEvent) {
  if (event.key !== '/' || event.metaKey || event.ctrlKey || event.altKey) return
  if (activeToolId.value) return
  const target = event.target as HTMLElement | null
  if (target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.isContentEditable)) {
    return
  }
  event.preventDefault()
  searchInputRef.value?.focus?.()
}

onMounted(() => {
  window.addEventListener('keydown', onGlobalKeydown)
  openFromRoute()
})
onBeforeUnmount(() => window.removeEventListener('keydown', onGlobalKeydown))
watch(() => route.query.tool, openFromRoute)

const CATEGORY_ICONS: Record<ToolCategoryId, Component> = {
  json: CodeOutlined,
  format: FontColorsOutlined,
  crypto: LockOutlined,
  text: FontColorsOutlined,
  calc: CalculatorOutlined,
  dev: ToolOutlined,
  network: GlobalOutlined,
  qr: QrcodeOutlined,
  reference: BookOutlined,
}

const categoryCount = (id: ToolCategoryId) => TOOLS.filter((tool) => tool.category === id).length
const categoryName = (id: ToolCategoryId) => TOOL_CATEGORIES.find((item) => item.id === id)?.name ?? ''
const categoryHint = (id: ToolCategoryId) => TOOL_CATEGORIES.find((item) => item.id === id)?.hint ?? ''

const filtered = computed(() => {
  const list = keyword.value.trim() ? searchTools(keyword.value) : TOOLS
  if (keyword.value.trim()) return list
  return list.filter((tool) => tool.category === activeCategory.value)
})

const activeTool = computed<ToolDef | null>(() =>
  activeToolId.value ? TOOL_MAP.get(activeToolId.value) ?? null : null,
)

const activeCategoryName = computed(() => {
  if (keyword.value.trim() && !activeToolId.value) return '搜索结果'
  return categoryName(activeCategory.value)
})

const heroIcon = computed<Component>(() =>
  keyword.value.trim() ? SearchOutlined : CATEGORY_ICONS[activeCategory.value],
)
const heroClass = computed(() => (keyword.value.trim() ? 'cat-search' : `cat-${activeCategory.value}`))
const heroHint = computed(() =>
  keyword.value.trim()
    ? `在全部 ${TOOLS.length} 个工具中搜索名称、描述与别名`
    : categoryHint(activeCategory.value),
)

let loadSeq = 0
watch(
  activeTool,
  async (tool) => {
    const seq = ++loadSeq
    activeComponent.value = null
    if (!tool) {
      loading.value = false
      return
    }
    if (tool.simple) {
      loading.value = false
      activeComponent.value = markRaw(ToolWorkbench)
      return
    }
    if (!tool.component) {
      loading.value = false
      return
    }
    loading.value = true
    try {
      const module = await tool.component()
      if (seq !== loadSeq) return
      activeComponent.value = markRaw(module.default)
    } finally {
      if (seq === loadSeq) loading.value = false
    }
  },
  { immediate: true },
)

function selectCategory(id: ToolCategoryId) {
  activeCategory.value = id
  activeToolId.value = null
  keyword.value = ''
}

function openTool(tool: ToolDef) {
  activeToolId.value = tool.id
  prefs.markRecent(tool.id)
}

function backToList() {
  activeToolId.value = null
}

const componentProps = computed(() => {
  if (!activeTool.value) return {}
  if (activeTool.value.simple) return { tool: activeTool.value }
  return activeTool.value.props ?? {}
})

const componentKey = computed(() => activeTool.value?.id ?? '')
</script>

<template>
  <div class="page tools-page">
    <PageHeader
      eyebrow="Toolbox"
      title="工具箱"
      :subtitle="`${TOOLS.length} 个开发工具 · 9 大分类 · 全部在本机离线运行，输入内容不会离开这台电脑`"
    >
      <div class="search-wrap">
        <a-input
          ref="searchInputRef"
          v-model:value="keyword"
          class="tools-search"
          placeholder="搜索工具名称、关键字或别名，如 json / aes"
          allow-clear
        >
          <template #prefix><SearchOutlined /></template>
        </a-input>
        <kbd class="search-kbd" title="按 / 快速聚焦搜索">/</kbd>
      </div>
    </PageHeader>

    <div class="tools-layout">
      <aside class="tools-nav fm-card">
        <div class="nav-head">
          <span class="nav-head-title">工具分类</span>
          <span class="nav-head-meta">{{ TOOL_CATEGORIES.length }} 类 · {{ TOOLS.length }} 个</span>
        </div>

        <div class="nav-list">
          <button
            v-for="category in TOOL_CATEGORIES"
            :key="category.id"
            class="tools-nav-item"
            :class="{ active: !keyword && activeCategory === category.id }"
            @click="selectCategory(category.id)"
          >
            <span class="nav-icon-tile" :class="`cat-${category.id}`">
              <component :is="CATEGORY_ICONS[category.id]" />
            </span>
            <span class="tools-nav-text">
              <span class="tools-nav-name">{{ category.name }}</span>
              <span class="tools-nav-hint">{{ category.hint }}</span>
            </span>
            <span class="nav-count">{{ categoryCount(category.id) }}</span>
          </button>
        </div>

        <div class="nav-foot">
          <SafetyCertificateOutlined />
          <span>全部计算在本机完成，不会上传</span>
        </div>
      </aside>

      <main class="tools-main">
        <template v-if="activeTool">
          <div class="tool-head fm-card">
            <div class="tool-head-crumb">
              <a-button type="text" size="small" class="tools-back" @click="backToList">
                <ArrowLeftOutlined /> 工具列表
              </a-button>
              <span class="crumb-sep">/</span>
              <span class="crumb">{{ categoryName(activeTool.category) }}</span>
              <span class="crumb-sep">/</span>
              <span class="crumb-current">{{ activeTool.name }}</span>
              <a-button
                size="small"
                class="tools-fav"
                :class="{ on: prefs.isFavorite(activeTool.id) }"
                @click="prefs.toggleFavorite(activeTool.id)"
              >
                <StarFilled v-if="prefs.isFavorite(activeTool.id)" class="fav-on" />
                <StarOutlined v-else />
                {{ prefs.isFavorite(activeTool.id) ? '已收藏' : '收藏' }}
              </a-button>
            </div>

            <div class="tool-head-main">
              <span class="tool-head-icon" :class="`cat-${activeTool.category}`">
                <component :is="CATEGORY_ICONS[activeTool.category]" />
              </span>
              <div class="tools-detail-title">
                <h2>{{ activeTool.name }}</h2>
                <p>{{ activeTool.desc }}</p>
              </div>
              <span class="offline-pill">
                <SafetyCertificateOutlined /> 本地离线
              </span>
            </div>
          </div>

          <a-spin :spinning="loading">
            <component
              :is="activeComponent"
              v-if="activeComponent"
              :key="componentKey"
              v-bind="componentProps"
            />
            <div v-else-if="!loading" class="tools-empty fm-card">
              <div class="tools-empty-icon"><ToolOutlined /></div>
              <div class="tools-empty-title">该工具暂未提供界面</div>
            </div>
          </a-spin>
        </template>

        <template v-else>
          <div v-if="!keyword && (prefs.favorites.length || prefs.recent.length)" class="quick-panel fm-card">
            <div v-if="prefs.favorites.length" class="quick-row">
              <span class="quick-label"><StarFilled class="fav-on" /> 收藏</span>
              <div class="quick-list">
                <button
                  v-for="tool in prefs.favorites"
                  :key="tool.id"
                  class="quick-chip"
                  @click="openTool(tool)"
                >
                  {{ tool.name }}
                </button>
              </div>
            </div>
            <div v-if="prefs.recent.length" class="quick-row">
              <span class="quick-label"><HistoryOutlined /> 最近使用</span>
              <div class="quick-list">
                <button
                  v-for="tool in prefs.recent"
                  :key="tool.id"
                  class="quick-chip"
                  @click="openTool(tool)"
                >
                  {{ tool.name }}
                </button>
              </div>
              <button type="button" class="quick-clear" @click="prefs.clearRecent()">清空</button>
            </div>
          </div>

          <div class="category-hero">
            <span class="category-hero-icon" :class="heroClass">
              <component :is="heroIcon" />
            </span>
            <div class="category-hero-copy">
              <div class="category-hero-eyebrow">
                {{ keyword.trim() ? 'SEARCH RESULTS' : `TOOLBOX · ${activeCategory.toUpperCase()}` }}
              </div>
              <h2>{{ activeCategoryName }}</h2>
              <p>{{ heroHint }}</p>
            </div>
            <div class="category-hero-count">
              <b>{{ filtered.length }}</b>
              <span>{{ keyword.trim() ? '个匹配工具' : '个工具' }}</span>
            </div>
          </div>

          <div v-if="filtered.length" class="tools-grid">
            <div
              v-for="tool in filtered"
              :key="tool.id"
              class="tool-card"
              role="button"
              tabindex="0"
              @click="openTool(tool)"
              @keydown.enter="openTool(tool)"
            >
              <button
                class="tool-star"
                :class="{ on: prefs.isFavorite(tool.id) }"
                :title="prefs.isFavorite(tool.id) ? '取消收藏' : '收藏'"
                :aria-label="prefs.isFavorite(tool.id) ? '取消收藏' : '收藏'"
                @click.stop="prefs.toggleFavorite(tool.id)"
              >
                <StarFilled v-if="prefs.isFavorite(tool.id)" />
                <StarOutlined v-else />
              </button>

              <div class="tool-card-head">
                <span class="tool-card-icon" :class="`cat-${tool.category}`">
                  <component :is="CATEGORY_ICONS[tool.category]" />
                </span>
                <div class="tool-card-title">
                  <span class="tool-card-name" :title="tool.name">{{ tool.name }}</span>
                  <span class="tool-card-tag">{{ categoryName(tool.category) }}</span>
                </div>
              </div>

              <span class="tool-card-desc">{{ tool.desc }}</span>

              <div class="tool-card-foot">
                <span class="tool-card-open">打开工具 <ArrowRightOutlined /></span>
              </div>
            </div>
          </div>

          <div v-else class="tools-empty fm-card">
            <div class="tools-empty-icon"><SearchOutlined /></div>
            <div class="tools-empty-title">没有找到「{{ keyword }}」相关工具</div>
            <div class="tools-empty-desc">
              试试更短的关键字或按分类浏览；支持工具名称、描述与别名的模糊搜索。
            </div>
            <a-button type="primary" size="small" @click="keyword = ''">清空搜索</a-button>
          </div>
        </template>
      </main>
    </div>
  </div>
</template>

<style scoped>
.tools-page {
  display: flex;
  flex-direction: column;
}

/* ---------- 顶部搜索 ---------- */
.search-wrap {
  display: flex;
  align-items: center;
  gap: 6px;
}

.tools-search {
  width: 320px;
  max-width: 100%;
}

.search-kbd {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 22px;
  height: 22px;
  padding: 0 5px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface-alt);
  font-family: var(--fm-font-mono);
  font-size: 10px;
  color: var(--fm-muted);
}

/* ---------- 布局 ---------- */
.tools-layout {
  display: grid;
  grid-template-columns: 216px minmax(0, 1fr);
  gap: 14px;
  align-items: start;
}

/* ---------- 左侧分类栏 ---------- */
.tools-nav {
  position: sticky;
  top: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  background: var(--fm-surface);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-lg);
}

.nav-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 11px 12px 9px;
  border-bottom: 1px solid var(--fm-border);
}

.nav-head-title {
  font-size: 12px;
  font-weight: 600;
  color: var(--fm-text);
}

.nav-head-meta {
  font-family: var(--fm-font-mono);
  font-size: 9.5px;
  color: var(--fm-muted);
  white-space: nowrap;
}

.nav-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 6px;
}

.tools-nav-item {
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 7px 8px;
  border: 1px solid transparent;
  border-radius: var(--fm-radius);
  background: transparent;
  cursor: pointer;
  text-align: left;
  color: var(--fm-text-2);
  font-family: inherit;
  transition: background var(--fm-dur-fast) var(--fm-ease),
    color var(--fm-dur-fast) var(--fm-ease),
    border-color var(--fm-dur-fast) var(--fm-ease);
}

.tools-nav-item:hover {
  background: var(--fm-surface-alt);
}

.tools-nav-item.active {
  background: linear-gradient(
    135deg,
    var(--fm-primary-soft),
    color-mix(in srgb, var(--fm-primary-soft) 45%, var(--fm-surface))
  );
  border-color: color-mix(in srgb, var(--fm-primary) 38%, var(--fm-border));
  color: var(--fm-primary);
}

.nav-icon-tile {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  flex: none;
  border-radius: var(--fm-radius-sm);
  font-size: 13px;
  background: var(--fm-surface-alt);
  color: var(--fm-muted);
}

.tools-nav-item.active .nav-icon-tile {
  box-shadow: inset 0 0 0 1px color-mix(in srgb, currentColor 22%, transparent);
}

.tools-nav-text {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
  flex: 1;
}

.tools-nav-name {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--fm-text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.tools-nav-item.active .tools-nav-name {
  color: var(--fm-primary);
}

.tools-nav-hint {
  font-size: 10px;
  color: var(--fm-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.nav-count {
  flex: none;
  min-width: 20px;
  padding: 1px 5px;
  border-radius: var(--fm-radius-pill);
  background: var(--fm-surface-alt);
  font-family: var(--fm-font-mono);
  font-size: 9.5px;
  line-height: 15px;
  text-align: center;
  color: var(--fm-muted);
}

.tools-nav-item.active .nav-count {
  background: var(--fm-surface);
  color: var(--fm-primary);
}

.nav-foot {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 9px 12px;
  border-top: 1px solid var(--fm-border);
  background: var(--fm-surface-alt);
  font-size: 10px;
  line-height: 1.5;
  color: var(--fm-muted);
}

.nav-foot .anticon {
  color: var(--fm-success);
}

/* ---------- 右侧主区 ---------- */
.tools-main {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 12px;
}

/* 快捷访问：收藏 / 最近使用合并成一张卡 */
.quick-panel {
  display: flex;
  flex-direction: column;
  overflow: hidden;
  background: var(--fm-surface);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-lg);
}

.quick-row {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 12px;
  border-bottom: 1px solid var(--fm-border);
}

.quick-row:last-child {
  border-bottom: 0;
}

.quick-label {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  flex: none;
  font-size: 11.5px;
  color: var(--fm-muted);
  white-space: nowrap;
}

.quick-list {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  flex: 1;
  min-width: 0;
}

.quick-chip {
  padding: 2px 9px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-pill);
  background: var(--fm-surface-alt);
  font-family: inherit;
  font-size: 11.5px;
  line-height: 19px;
  color: var(--fm-text-2);
  cursor: pointer;
  transition: border-color var(--fm-dur-fast) var(--fm-ease),
    color var(--fm-dur-fast) var(--fm-ease),
    background var(--fm-dur-fast) var(--fm-ease);
}

.quick-chip:hover {
  border-color: var(--fm-primary);
  background: var(--fm-primary-soft);
  color: var(--fm-primary);
}

.quick-clear {
  flex: none;
  padding: 0;
  border: 0;
  background: transparent;
  font-family: inherit;
  font-size: 11px;
  color: var(--fm-muted);
  cursor: pointer;
}

.quick-clear:hover {
  color: var(--fm-danger);
}

.fav-on {
  color: var(--fm-brass);
}

/* 分类头图 */
.category-hero {
  display: flex;
  align-items: center;
  gap: 13px;
  padding: 13px 16px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-lg);
  background: linear-gradient(
    135deg,
    var(--fm-surface),
    color-mix(in srgb, var(--fm-surface-alt) 78%, var(--fm-surface))
  );
}

.category-hero-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 40px;
  height: 40px;
  flex: none;
  border-radius: var(--fm-radius);
  font-size: 18px;
}

.category-hero-copy {
  min-width: 0;
  flex: 1;
}

.category-hero-eyebrow {
  font-family: var(--fm-font-mono);
  font-size: 9px;
  letter-spacing: 0.16em;
  color: var(--fm-brass-text);
}

.category-hero-copy h2 {
  margin: 3px 0 2px;
  font-family: var(--fm-font-serif);
  font-size: 18px;
  font-weight: 600;
  letter-spacing: 0.02em;
  line-height: 1.3;
  color: var(--fm-text);
}

.category-hero-copy p {
  margin: 0;
  font-size: 11.5px;
  line-height: 1.6;
  color: var(--fm-muted);
}

.category-hero-count {
  flex: none;
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 1px;
  padding-left: 14px;
  border-left: 1px dashed var(--fm-border);
}

.category-hero-count b {
  font-family: var(--fm-font-mono);
  font-size: 20px;
  font-weight: 600;
  line-height: 1.1;
  color: var(--fm-text);
}

.category-hero-count span {
  font-size: 10px;
  color: var(--fm-muted);
  white-space: nowrap;
}

/* 工具卡片 */
.tools-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(248px, 1fr));
  gap: 10px;
}

.tool-card {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-height: 122px;
  padding: 13px 14px 10px;
  text-align: left;
  background: var(--fm-surface);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-lg);
  cursor: pointer;
  transition: border-color var(--fm-dur-fast) var(--fm-ease),
    background var(--fm-dur-fast) var(--fm-ease),
    transform var(--fm-dur-fast) var(--fm-ease);
}

.tool-card:hover {
  border-color: var(--fm-border-strong);
  background: linear-gradient(160deg, var(--fm-surface), var(--fm-surface-alt));
  transform: translateY(-1px);
}

.tool-card:focus-visible {
  border-color: var(--fm-primary);
}

.tool-star {
  position: absolute;
  top: 8px;
  right: 8px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  padding: 0;
  border: none;
  border-radius: var(--fm-radius-sm);
  background: transparent;
  color: var(--fm-muted);
  font-size: 12px;
  cursor: pointer;
  opacity: 0;
  transition: opacity 0.15s, color 0.15s, background 0.15s;
}

.tool-card:hover .tool-star,
.tool-star:focus-visible,
.tool-star.on {
  opacity: 1;
}

.tool-star:hover {
  color: var(--fm-brass);
  background: var(--fm-surface-alt);
}

.tool-star.on {
  color: var(--fm-brass);
}

.tool-card-head {
  display: flex;
  align-items: center;
  gap: 9px;
  min-width: 0;
  padding-right: 20px;
}

.tool-card-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 32px;
  height: 32px;
  flex: none;
  border-radius: var(--fm-radius);
  font-size: 14px;
  background: var(--fm-primary-soft);
  color: var(--fm-primary);
}

.tool-card-title {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
}

.tool-card-name {
  font-size: 13px;
  font-weight: 600;
  color: var(--fm-text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.tool-card-tag {
  font-size: 9.5px;
  color: var(--fm-muted);
  letter-spacing: 0.02em;
}

.tool-card-desc {
  flex: 1;
  font-size: 11.5px;
  line-height: 1.6;
  color: var(--fm-muted);
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}

.tool-card-foot {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  min-height: 16px;
}

.tool-card-open {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 10.5px;
  color: var(--fm-primary);
  opacity: 0;
  transform: translateX(-3px);
  transition: opacity var(--fm-dur-fast) var(--fm-ease),
    transform var(--fm-dur-fast) var(--fm-ease);
}

.tool-card:hover .tool-card-open,
.tool-card:focus-visible .tool-card-open {
  opacity: 1;
  transform: translateX(0);
}

/* 工具详情头部 */
.tool-head {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 10px 14px 13px;
  background: linear-gradient(
    135deg,
    var(--fm-surface),
    color-mix(in srgb, var(--fm-surface-alt) 70%, var(--fm-surface))
  );
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-lg);
}

.tool-head-crumb {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 5px;
  font-size: 11px;
  color: var(--fm-muted);
}

.tools-back {
  padding: 0 6px 0 0;
  color: var(--fm-muted);
}

.crumb-sep {
  color: var(--fm-border-strong);
  font-size: 10.5px;
}

.crumb-current {
  color: var(--fm-text-2);
  font-weight: 500;
}

.tools-fav {
  margin-left: auto;
  font-size: 11.5px;
  color: var(--fm-muted);
}

.tools-fav.on {
  color: var(--fm-brass-text);
  border-color: color-mix(in srgb, var(--fm-brass) 45%, var(--fm-border));
  background: color-mix(in srgb, var(--fm-brass) 10%, var(--fm-surface));
}

.tool-head-main {
  display: flex;
  align-items: flex-start;
  gap: 11px;
  min-width: 0;
}

.tool-head-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 38px;
  height: 38px;
  flex: none;
  border-radius: var(--fm-radius);
  font-size: 17px;
  background: var(--fm-primary-soft);
  color: var(--fm-primary);
}

.tools-detail-title {
  min-width: 0;
  flex: 1;
}

.tools-detail-title h2 {
  margin: 0 0 3px;
  font-family: var(--fm-font-serif);
  font-size: 17px;
  font-weight: 600;
  letter-spacing: 0.02em;
  color: var(--fm-text);
}

.tools-detail-title p {
  margin: 0;
  max-width: 720px;
  font-size: 11.5px;
  line-height: 1.65;
  color: var(--fm-muted);
}

.offline-pill {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  flex: none;
  padding: 2px 8px;
  border: 1px solid color-mix(in srgb, var(--fm-success) 30%, var(--fm-border));
  border-radius: var(--fm-radius-pill);
  background: var(--fm-success-soft);
  font-size: 10px;
  color: var(--fm-success);
  white-space: nowrap;
}

/* 空状态 */
.tools-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  padding: 54px 24px;
  text-align: center;
  background: var(--fm-surface);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-lg);
}

.tools-empty-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 46px;
  height: 46px;
  margin-bottom: 4px;
  border-radius: var(--fm-radius-pill);
  background: var(--fm-primary-soft);
  color: var(--fm-primary);
  font-size: 19px;
}

.tools-empty-title {
  font-size: 14px;
  font-weight: 600;
  color: var(--fm-text-2);
}

.tools-empty-desc {
  max-width: 380px;
  margin: 0 0 8px;
  font-size: 11.5px;
  line-height: 1.7;
  color: var(--fm-muted);
}

/* ---------- 分类色（复用图表令牌，随主题切换） ---------- */
.cat-json {
  background: color-mix(in srgb, var(--fm-chart-1) 13%, var(--fm-surface));
  color: var(--fm-chart-1);
}
.cat-format {
  background: color-mix(in srgb, var(--fm-chart-2) 13%, var(--fm-surface));
  color: var(--fm-chart-2);
}
.cat-crypto {
  background: color-mix(in srgb, var(--fm-chart-3) 14%, var(--fm-surface));
  color: var(--fm-chart-3);
}
.cat-text {
  background: color-mix(in srgb, var(--fm-chart-5) 13%, var(--fm-surface));
  color: var(--fm-chart-5);
}
.cat-calc {
  background: color-mix(in srgb, var(--fm-chart-6) 13%, var(--fm-surface));
  color: var(--fm-chart-6);
}
.cat-dev {
  background: color-mix(in srgb, var(--fm-chart-7) 13%, var(--fm-surface));
  color: var(--fm-chart-7);
}
.cat-network {
  background: color-mix(in srgb, var(--fm-chart-4) 12%, var(--fm-surface));
  color: var(--fm-chart-4);
}
.cat-qr,
.cat-reference {
  background: color-mix(in srgb, var(--fm-chart-8) 14%, var(--fm-surface));
  color: var(--fm-chart-8);
}
.cat-search {
  background: var(--fm-primary-soft);
  color: var(--fm-primary);
}

@media (max-width: 900px) {
  .tools-layout {
    grid-template-columns: minmax(0, 1fr);
  }

  .tools-nav {
    position: static;
  }

  .nav-list {
    flex-direction: row;
    overflow-x: auto;
    padding: 6px 8px;
  }

  .tools-nav-item {
    flex: none;
  }

  .tools-nav-hint,
  .nav-head,
  .nav-foot {
    display: none;
  }

  .tools-nav-name {
    white-space: nowrap;
  }

  .search-kbd {
    display: none;
  }

  .tool-head-main {
    flex-wrap: wrap;
  }

  .offline-pill {
    margin-left: 49px;
  }
}
</style>
