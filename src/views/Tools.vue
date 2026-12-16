<script setup lang="ts">
import { computed, defineAsyncComponent, markRaw, onMounted, ref, shallowRef, watch, type Component } from 'vue'
import { useRoute } from 'vue-router'
import {
  ArrowLeftOutlined,
  BookOutlined,
  CalculatorOutlined,
  CodeOutlined,
  FontColorsOutlined,
  GlobalOutlined,
  HistoryOutlined,
  LockOutlined,
  QrcodeOutlined,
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

onMounted(openFromRoute)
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
  return TOOL_CATEGORIES.find((item) => item.id === activeCategory.value)?.name ?? ''
})

watch(
  activeTool,
  async (tool) => {
    activeComponent.value = null
    if (!tool) return
    if (tool.simple) {
      activeComponent.value = markRaw(ToolWorkbench)
      return
    }
    if (!tool.component) return
    loading.value = true
    try {
      const module = await tool.component()
      activeComponent.value = markRaw(module.default)
    } finally {
      loading.value = false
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
      :subtitle="`共 ${TOOLS.length} 个开发工具，全部在本机离线运行，输入内容不会离开这台电脑`"
    >
      <a-input
        v-model:value="keyword"
        class="tools-search"
        placeholder="搜索工具名称或关键字，例如：json、aes、时间戳"
        allow-clear
      >
        <template #prefix><SearchOutlined /></template>
      </a-input>
    </PageHeader>

    <div class="tools-layout">
      <aside class="tools-nav">
        <button
          v-for="category in TOOL_CATEGORIES"
          :key="category.id"
          class="tools-nav-item"
          :class="{ active: !keyword && activeCategory === category.id }"
          @click="selectCategory(category.id)"
        >
          <component :is="CATEGORY_ICONS[category.id]" class="tools-nav-icon" />
          <span class="tools-nav-text">
            <span class="tools-nav-name">{{ category.name }}</span>
            <span class="tools-nav-hint">{{ category.hint }}</span>
          </span>
          <span class="tools-nav-count">{{ categoryCount(category.id) }}</span>
        </button>
      </aside>

      <main class="tools-main">
        <template v-if="activeTool">
          <div class="tools-detail-head">
            <a-button type="text" size="small" class="tools-back" @click="backToList">
              <ArrowLeftOutlined /> 返回工具列表
            </a-button>
            <div class="tools-detail-title">
              <h2>
                {{ activeTool.name }}
                <a-button
                  type="text"
                  size="small"
                  class="tools-fav"
                  @click="prefs.toggleFavorite(activeTool.id)"
                >
                  <StarFilled v-if="prefs.isFavorite(activeTool.id)" class="fav-on" />
                  <StarOutlined v-else />
                  {{ prefs.isFavorite(activeTool.id) ? '已收藏' : '收藏' }}
                </a-button>
              </h2>
              <p>{{ activeTool.desc }}</p>
            </div>
          </div>
          <a-spin :spinning="loading">
            <component
              :is="activeComponent"
              v-if="activeComponent"
              :key="componentKey"
              v-bind="componentProps"
            />
            <div v-else-if="!loading" class="empty-hint">该工具暂未提供界面</div>
          </a-spin>
        </template>

        <template v-else>
          <div v-if="!keyword && prefs.favorites.length" class="tools-quick">
            <span class="tools-quick-label"><StarFilled class="fav-on" /> 收藏</span>
            <div class="tools-quick-list">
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

          <div v-if="!keyword && prefs.recent.length" class="tools-quick">
            <span class="tools-quick-label"><HistoryOutlined /> 最近使用</span>
            <div class="tools-quick-list">
              <button
                v-for="tool in prefs.recent"
                :key="tool.id"
                class="quick-chip"
                @click="openTool(tool)"
              >
                {{ tool.name }}
              </button>
            </div>
            <a-button type="link" size="small" class="tools-quick-clear" @click="prefs.clearRecent()">
              清空
            </a-button>
          </div>

          <div class="tools-section-head">
            <span class="tools-section-title">{{ activeCategoryName }}</span>
            <span class="tools-section-count">{{ filtered.length }} 个工具</span>
          </div>

          <div v-if="filtered.length" class="tools-grid">
            <div v-for="tool in filtered" :key="tool.id" class="tool-card" @click="openTool(tool)">
              <button
                class="tool-star"
                :class="{ on: prefs.isFavorite(tool.id) }"
                :title="prefs.isFavorite(tool.id) ? '取消收藏' : '收藏'"
                @click.stop="prefs.toggleFavorite(tool.id)"
              >
                <StarFilled v-if="prefs.isFavorite(tool.id)" />
                <StarOutlined v-else />
              </button>
              <span class="tool-card-tag">
                {{ TOOL_CATEGORIES.find((item) => item.id === tool.category)?.name }}
              </span>
              <span class="tool-card-name">{{ tool.name }}</span>
              <span class="tool-card-desc">{{ tool.desc }}</span>
            </div>
          </div>
          <div v-else class="empty-hint">
            没有匹配「{{ keyword }}」的工具，换个关键字试试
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

.tools-search {
  width: 340px;
  max-width: 100%;
}

.tools-layout {
  display: grid;
  grid-template-columns: 200px minmax(0, 1fr);
  gap: 16px;
  align-items: start;
}

.tools-nav {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding: 8px;
  background: var(--fm-surface);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
  position: sticky;
  top: 0;
}

.tools-nav-item {
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 8px 9px;
  border: none;
  background: transparent;
  border-radius: var(--fm-radius-sm);
  cursor: pointer;
  text-align: left;
  color: var(--fm-text-2);
  transition: background 0.15s, color 0.15s;
}

.tools-nav-item:hover {
  background: var(--fm-surface-alt);
}

.tools-nav-item.active {
  background: var(--fm-primary-soft);
  box-shadow: inset 2px 0 0 var(--fm-primary);
  color: var(--fm-primary);
}

.tools-nav-icon {
  font-size: 14px;
  flex-shrink: 0;
  color: var(--fm-muted);
}

.tools-nav-item.active .tools-nav-icon {
  color: var(--fm-primary);
}

.tools-nav-text {
  display: flex;
  flex-direction: column;
  min-width: 0;
  flex: 1;
}

.tools-nav-name {
  font-size: 13px;
  font-weight: 500;
}

.tools-nav-hint {
  font-size: 11px;
  color: var(--fm-muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.tools-nav-count {
  font-size: 11px;
  color: var(--fm-muted);
  font-variant-numeric: tabular-nums;
}

.tools-main {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.tools-section-head {
  display: flex;
  align-items: baseline;
  gap: 10px;
}

.tools-section-title {
  font-size: 14px;
  font-weight: 600;
  color: var(--fm-text);
}

.tools-section-count {
  font-size: 12px;
  color: var(--fm-muted);
}

.tools-quick {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  flex-wrap: wrap;
  padding: 9px 12px;
  background: var(--fm-surface);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
}

.tools-quick-label {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding-top: 3px;
  font-size: 12px;
  color: var(--fm-muted);
  white-space: nowrap;
}

.tools-quick-list {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  flex: 1;
  min-width: 0;
}

.quick-chip {
  padding: 3px 10px;
  font-size: 12px;
  color: var(--fm-text-2);
  background: var(--fm-surface-alt);
  border: 1px solid var(--fm-border);
  border-radius: 999px;
  cursor: pointer;
  transition: border-color 0.15s, color 0.15s;
}

.quick-chip:hover {
  color: var(--fm-primary);
  border-color: var(--fm-primary);
}

.tools-quick-clear {
  padding: 0;
  height: auto;
  font-size: 12px;
}

.fav-on {
  color: var(--fm-brass);
}

.tools-fav {
  margin-left: 8px;
  font-size: 12px;
  font-weight: 400;
  color: var(--fm-muted);
}

.tools-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
  gap: 10px;
}

.tool-card {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 5px;
  padding: 12px 14px;
  text-align: left;
  background: var(--fm-surface);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
  cursor: pointer;
  transition: border-color 0.15s, transform 0.15s;
}

.tool-star {
  position: absolute;
  top: 7px;
  right: 7px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  padding: 0;
  font-size: 12px;
  color: var(--fm-muted);
  background: transparent;
  border: none;
  border-radius: var(--fm-radius-sm);
  cursor: pointer;
  opacity: 0;
  transition: opacity 0.15s, color 0.15s, background 0.15s;
}

.tool-card:hover .tool-star,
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

.tool-card:hover {
  border-color: var(--fm-border-strong);
}

.tool-card-tag {
  font-size: 10px;
  color: var(--fm-muted);
  letter-spacing: 0.3px;
  text-transform: uppercase;
}

.tool-card-name {
  font-size: 13px;
  font-weight: 600;
  color: var(--fm-text);
}

.tool-card-desc {
  font-size: 12px;
  line-height: 1.55;
  color: var(--fm-muted);
}

.tools-detail-head {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.tools-back {
  align-self: flex-start;
  padding-left: 0;
  color: var(--fm-muted);
}

.tools-detail-title h2 {
  margin: 0 0 2px;
  font-size: 16px;
  font-weight: 600;
  color: var(--fm-text);
}

.tools-detail-title p {
  margin: 0;
  font-size: 12px;
  color: var(--fm-muted);
}

@media (max-width: 900px) {
  .tools-layout {
    grid-template-columns: minmax(0, 1fr);
  }

  .tools-nav {
    position: static;
    flex-direction: row;
    overflow-x: auto;
  }

  .tools-nav-item.active {
    box-shadow: inset 0 -2px 0 var(--fm-primary);
  }

  .tools-nav-text {
    display: none;
  }

  .tools-nav-count {
    display: none;
  }
}
</style>
