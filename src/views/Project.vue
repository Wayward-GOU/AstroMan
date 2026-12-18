<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

defineOptions({ name: 'Project' })
import { message, Modal } from 'ant-design-vue'
import { open, save } from '@tauri-apps/plugin-dialog'
import {
  ArrowLeftOutlined,
  ArrowRightOutlined,
  PlusOutlined,
  FolderOutlined,
  FolderOpenOutlined,
  SettingOutlined,
  FileTextOutlined,
  EditOutlined,
  DeleteOutlined,
  CopyOutlined,
  ImportOutlined,
  ExportOutlined,
  SearchOutlined,
  DownOutlined,
  SafetyCertificateOutlined,
  GlobalOutlined,
  ApiOutlined,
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
import { MAX_REQUEST_TABS, useTabsStore } from '@/stores/tabs'
import { formatDateTime } from '@/utils/datetime'
import {
  PROJECT_PAGE_THRESHOLD,
  pageOfIndex,
  projectPagination,
} from '@/utils/tablePaging'
import { buildCurl } from '@/utils/curl'
import {
  forgetLastRequest,
  readLastRequest,
  rememberLastRequest,
  type LastRequestMemory,
} from '@/utils/lastRequest'
import * as api from '@/api'
import type { CollectionNode, RequestSearchHit, RequestSummary } from '@/types/models'
import { copyToClipboard } from '@/utils/clipboard'
import { usePageState } from '@/composables/usePageState'

interface TreeNode {
  key: string
  title: string
  children?: TreeNode[]
  raw: CollectionNode
}

const route = useRoute()
const router = useRouter()
const store = useProjectStore()
const tabs = useTabsStore()

const projectId = computed(() => Number(route.params.id))
const selectedKeys = ref<string[]>([])
const selectedCollection = computed(() => {
  if (!selectedKeys.value.length) return null
  return findNode(store.tree, Number(selectedKeys.value[0]))
})
const requests = ref<RequestSummary[]>([])
const loadingRequests = ref(false)
const expandedKeys = ref<string[]>([])
const tableWrap = ref<HTMLElement | null>(null)
/** 上次打开的接口：返回项目页时自动定位到它的集合并高亮 */
const lastRequest = ref<LastRequestMemory | null>(null)
/** 集合筛选关键词（仅过滤左侧树，不影响右侧接口搜索） */
const collectionKeyword = ref('')
/** 全项目接口概览：用于集合计数、顶部统计与方法分布 */
const allRequests = ref<RequestSearchHit[]>([])

const aiAssist = useAiAssistStore()

async function aiAudit() {
  try {
    const items = await api.requestOptions(projectId.value)
    void aiAssist.show({
      title: '项目结构体检',
      prompt: projectAuditPrompt(store.currentProject?.name ?? '当前项目', store.tree, items),
      source: 'project',
      hint: `${items.length} 个接口 · ${store.tree.length} 个顶层集合`,
    })
  } catch (e) {
    message.error(String(e))
  }
}

const keyword = usePageState('project.keyword', '')
const searchHits = ref<RequestSearchHit[]>([])
const searching = ref(false)
const searchMode = computed(() => keyword.value.trim().length > 0)
const displayRows = computed<Array<RequestSummary | RequestSearchHit>>(() =>
  searchMode.value ? searchHits.value : requests.value,
)

/** 接口数超过阈值才分页；用户可手动全部展开（P-03） */
const currentPage = usePageState('project.page', 1)
const showAllRows = usePageState('project.show-all', false)
const pagination = computed(() => {
  const base = projectPagination(displayRows.value.length, showAllRows.value)
  if (!base) return false
  return {
    ...base,
    current: currentPage.value,
    onChange: (page: number) => {
      currentPage.value = page
    },
  }
})
const pageCount = computed(() => {
  const info = pagination.value
  if (!info) return 1
  return Math.max(1, Math.ceil(displayRows.value.length / info.pageSize))
})
const displayPage = computed(() => Math.min(Math.max(1, currentPage.value), pageCount.value))
const KNOWN_METHODS = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'HEAD', 'OPTIONS']
function methodClass(method?: string): string {
  const upper = (method || 'GET').toUpperCase()
  return `method-${KNOWN_METHODS.includes(upper) ? upper : 'OPTIONS'}`
}
const pagedRows = computed<Array<RequestSummary | RequestSearchHit>>(() => {
  const info = pagination.value
  if (!info) return displayRows.value
  const page = Math.min(Math.max(1, currentPage.value), pageCount.value)
  const start = (page - 1) * info.pageSize
  return displayRows.value.slice(start, start + info.pageSize)
})
watch(
  () => displayRows.value.length,
  () => {
    currentPage.value = 1
  },
)
watch(pageCount, (count) => {
  if (currentPage.value > count) currentPage.value = count
})

let searchTimer: number | undefined
watch(keyword, (value) => {
  if (searchTimer) window.clearTimeout(searchTimer)
  if (!value.trim()) {
    searchHits.value = []
    searching.value = false
    return
  }
  searching.value = true
  searchTimer = window.setTimeout(() => runSearch(), 220)
})

async function runSearch() {
  const word = keyword.value.trim()
  if (!word) return
  currentPage.value = 1
  showAllRows.value = false
  searching.value = true
  try {
    searchHits.value = await api.requestSearch(projectId.value, word)
  } catch (e) {
    message.error(String(e))
  } finally {
    searching.value = false
  }
}

function clearSearch() {
  keyword.value = ''
}

const collectionModalOpen = ref(false)
const collectionName = ref('')
const collectionParent = ref<CollectionNode | null>(null)
const editingCollection = ref<CollectionNode | null>(null)

function findNode(nodes: CollectionNode[], id: number): CollectionNode | null {
  for (const n of nodes) {
    if (n.id === id) return n
    const found = findNode(n.children, id)
    if (found) return found
  }
  return null
}

function toTreeData(nodes: CollectionNode[]): TreeNode[] {
  return nodes.map((n) => ({
    key: String(n.id),
    title: n.name,
    raw: n,
    children: n.children.length ? toTreeData(n.children) : undefined,
  }))
}

function filterTreeNodes(nodes: CollectionNode[], word: string): TreeNode[] {
  const result: TreeNode[] = []
  for (const node of nodes) {
    if (node.name.toLowerCase().includes(word)) {
      result.push({
        key: String(node.id),
        title: node.name,
        raw: node,
        children: node.children.length ? toTreeData(node.children) : undefined,
      })
      continue
    }
    const children = filterTreeNodes(node.children, word)
    if (children.length) {
      result.push({ key: String(node.id), title: node.name, raw: node, children })
    }
  }
  return result
}

function collectTreeKeys(nodes: TreeNode[]): string[] {
  const keys: string[] = []
  const walk = (list: TreeNode[]) => {
    for (const node of list) {
      if (node.children?.length) {
        keys.push(node.key)
        walk(node.children)
      }
    }
  }
  walk(nodes)
  return keys
}

const treeData = computed(() => toTreeData(store.tree))
const filteredTreeData = computed(() => {
  const word = collectionKeyword.value.trim().toLowerCase()
  return word ? filterTreeNodes(store.tree, word) : treeData.value
})
const treeExpandedKeys = computed(() =>
  collectionKeyword.value.trim() ? collectTreeKeys(filteredTreeData.value) : expandedKeys.value,
)
const collectionDirectCounts = computed(() => {
  const map = new Map<number, number>()
  allRequests.value.forEach((item) => {
    map.set(item.collectionId, (map.get(item.collectionId) ?? 0) + 1)
  })
  return map
})
const collectionCountMap = computed(() => {
  const map = new Map<number, number>()
  const visit = (node: CollectionNode): number => {
    let total = collectionDirectCounts.value.get(node.id) ?? 0
    node.children.forEach((child) => {
      total += visit(child)
    })
    map.set(node.id, total)
    return total
  }
  store.tree.forEach(visit)
  return map
})
function collectionRequestCount(node: CollectionNode): number {
  return collectionCountMap.value.get(node.id) ?? 0
}
const collectionCount = computed(() => {
  const count = (nodes: CollectionNode[]): number =>
    nodes.reduce((sum, node) => sum + 1 + count(node.children), 0)
  return count(store.tree)
})
const totalRequests = computed(() => allRequests.value.length)
const projectInitial = computed(() => (store.currentProject?.name || '项').trim().slice(0, 1).toUpperCase())
const selectedPath = computed(() => {
  if (!selectedCollection.value) return []
  const walk = (nodes: CollectionNode[], path: CollectionNode[]): CollectionNode[] | null => {
    for (const node of nodes) {
      if (node.id === selectedCollection.value!.id) return path
      const found = walk(node.children, [...path, node])
      if (found) return found
    }
    return null
  }
  return walk(store.tree, []) ?? []
})
const methodSummary = computed(() => {
  if (searchMode.value) return []
  const counts = new Map<string, number>()
  requests.value.forEach((item) => {
    const method = (item.method || 'GET').toUpperCase()
    counts.set(method, (counts.get(method) ?? 0) + 1)
  })
  const order = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'HEAD', 'OPTIONS']
  return [...counts.entries()]
    .map(([method, count]) => ({ method, count }))
    .sort((a, b) => {
      const ai = order.indexOf(a.method)
      const bi = order.indexOf(b.method)
      return (ai < 0 ? 99 : ai) - (bi < 0 ? 99 : bi) || a.method.localeCompare(b.method)
    })
})
const lastUpdatedText = computed(() => {
  if (searchMode.value || !requests.value.length) return ''
  const latest = Math.max(...requests.value.map((item) => item.updatedAt || 0))
  return latest ? fmtTime(latest) : ''
})

async function refreshRequestStats() {
  try {
    const list = await api.requestOptions(projectId.value)
    allRequests.value = Array.isArray(list) ? list : []
  } catch {
    // 统计只用于展示数量与方法分布，失败时不影响主流程
  }
}

async function enterProjectPage() {
  tabs.ensureProject(projectId.value)
  try {
    await store.openProject(projectId.value)
    store.syncActiveEnvironment()
    void refreshRequestStats()
    await restoreSelection()
    if (keyword.value.trim()) void runSearch()
  } catch (e) {
    message.error(String(e))
  }
}

onMounted(enterProjectPage)

// 同路由切换不同项目（/project/1 → /project/2）时重新加载
let loadedProjectId = projectId.value
watch(
  () => (route.name === 'project' ? projectId.value : null),
  (id) => {
    if (!id || id === loadedProjectId) return
    loadedProjectId = id
    void enterProjectPage()
  },
)

function ancestorsOf(nodes: CollectionNode[], id: number, path: number[] = []): number[] | null {
  for (const node of nodes) {
    if (node.id === id) return path
    const found = ancestorsOf(node.children, id, [...path, node.id])
    if (found) return found
  }
  return null
}

/** 优先恢复上次打开的接口，其次选第一个集合 */
async function restoreSelection() {
  if (!store.tree.length) return
  const memory = readLastRequest(projectId.value)
  lastRequest.value = memory
  if (memory && findNode(store.tree, memory.collectionId)) {
    selectedKeys.value = [String(memory.collectionId)]
    expandedKeys.value = (ancestorsOf(store.tree, memory.collectionId) ?? []).map(String)
    await loadRequests(memory.collectionId)
    if (requests.value.some((item) => item.id === memory.id)) {
      await scrollToRequest(memory.id)
      return
    }
    // 接口已被删除或移出该集合，记忆作废
    lastRequest.value = null
    forgetLastRequest(projectId.value, memory.id)
    return
  }
  if (memory) forgetLastRequest(projectId.value, memory.id)
  const first = store.tree[0]
  selectedKeys.value = [String(first.id)]
  expandedKeys.value = (ancestorsOf(store.tree, first.id) ?? []).map(String)
  await loadRequests(first.id)
}

async function scrollToRequest(id: number) {
  // 分页时先切到目标行所在页，否则 DOM 里根本找不到这一行
  const index = displayRows.value.findIndex((row) => row.id === id)
  const page = projectPagination(displayRows.value.length, showAllRows.value)
  if (index >= 0 && page) currentPage.value = pageOfIndex(index, page.pageSize)
  await nextTick()
  const row = tableWrap.value?.querySelector<HTMLElement>(`[data-row-key="${id}"]`)
  row?.scrollIntoView({ block: 'nearest' })
}

function onExpand(keys: Array<string | number>) {
  expandedKeys.value = keys.map(String)
}

async function onSelect(keys: Array<string | number>) {
  const key = keys[0]
  if (key === undefined) return
  selectedKeys.value = [String(key)]
  currentPage.value = 1
  showAllRows.value = false
  await loadRequests(Number(key))
}

async function loadRequests(collectionId: number) {
  currentPage.value = 1
  loadingRequests.value = true
  try {
    requests.value = await api.requestList(collectionId)
  } catch (e) {
    message.error(String(e))
  } finally {
    loadingRequests.value = false
  }
}

async function addCollection(parent?: CollectionNode | null) {
  collectionParent.value = parent ?? null
  editingCollection.value = null
  collectionName.value = ''
  collectionModalOpen.value = true
}

function renameCollection(node: CollectionNode) {
  collectionParent.value = null
  editingCollection.value = node
  collectionName.value = node.name
  collectionModalOpen.value = true
}

async function submitCollection() {
  const name = collectionName.value.trim()
  if (!name) {
    message.warning('名称不能为空')
    return
  }
  try {
    if (editingCollection.value) {
      await api.collectionRename(editingCollection.value.id, name)
    } else {
      await api.collectionCreate(projectId.value, collectionParent.value?.id ?? null, name)
    }
    collectionModalOpen.value = false
    await store.refreshTree(projectId.value)
    message.success(editingCollection.value ? '已重命名' : '已创建')
  } catch (e) {
    message.error(String(e))
  }
}

function deleteCollection(node: CollectionNode) {
  Modal.confirm({
    title: `删除集合「${node.name}」？`,
    content: '集合下的请求会一并删除。',
    okText: '删除',
    okType: 'danger',
    cancelText: '取消',
    async onOk() {
      await api.collectionDelete(node.id)
      await store.refreshTree(projectId.value)
      requests.value = []
      selectedKeys.value = []
      void refreshRequestStats()
      if (lastRequest.value && subtreeHas(node, lastRequest.value.collectionId)) {
        lastRequest.value = null
        forgetLastRequest(projectId.value)
      }
    },
  })
}

function subtreeHas(node: CollectionNode, id: number) {
  return node.id === id || !!findNode(node.children, id)
}

async function addRequest(collection: CollectionNode) {
  const payload = {
    collectionId: collection.id,
    name: '新建请求',
    method: 'GET',
    url: '{{base_url}}/',
    headers: [],
    params: [],
    bodyType: 'none',
    body: '',
    preScript: '',
    postScript: '',
    assertions: '',
  }
  try {
    const saved = await api.requestSave(payload)
    await loadRequests(collection.id)
    void refreshRequestStats()
    openRequestTab(saved.id!, {
      collectionId: collection.id,
      name: payload.name,
      method: payload.method,
    })
  } catch (e) {
    message.error(String(e))
  }
}

function openRequestTab(
  id: number,
  meta?: { collectionId?: number; name?: string; method?: string },
) {
  tabs.ensureProject(projectId.value)
  if (!tabs.canOpen(id)) {
    message.warning(`最多同时打开 ${MAX_REQUEST_TABS} 个接口，请先关闭部分标签`)
    return
  }
  rememberLastRequest(projectId.value, { id, ...meta })
  lastRequest.value = readLastRequest(projectId.value)
  router.push({ name: 'request', params: { id }, query: { projectId: projectId.value } })
}

function openRequest(row: RequestSummary | RequestSearchHit) {
  openRequestTab(row.id, {
    collectionId: row.collectionId,
    name: row.name,
    method: row.method,
  })
}

async function copyRowCurl(row: RequestSummary | RequestSearchHit) {
  try {
    const detail = await api.requestGet(row.id)
    await copyToClipboard(
      buildCurl(detail, store.activeEnvironment?.variables),
    )
    message.success(`已复制「${row.name}」的 cURL`)
  } catch (e) {
    message.error(String(e))
  }
}

function deleteRequest(row: RequestSummary | RequestSearchHit) {
  Modal.confirm({
    title: `删除请求「${row.name}」？`,
    content: '该请求及其配置将被永久删除，无法恢复。',
    okText: '删除',
    okType: 'danger',
    cancelText: '取消',
    async onOk() {
      await api.requestDelete(row.id)
      tabs.ensureProject(projectId.value)
      tabs.close(row.id)
      if (lastRequest.value?.id === row.id) {
        lastRequest.value = null
        forgetLastRequest(projectId.value, row.id)
      }
      message.success('已删除请求')
      if (searchMode.value) await runSearch()
      else if (selectedKeys.value.length) await loadRequests(Number(selectedKeys.value[0]))
      void refreshRequestStats()
    },
  })
}

function switchEnv(value: number) {
  api
    .envActivate(projectId.value, value)
    .then(() => store.refreshEnvironments(projectId.value))
    .then(() => store.syncActiveEnvironment())
    .catch((e) => message.error(String(e)))
}

const curlOpen = ref(false)
const curlText = ref('')
const curlLoading = ref(false)
const curlTarget = ref<number | null>(null)

const collectionOptions = computed(() => {
  const options: { label: string; value: number }[] = []
  const walk = (nodes: CollectionNode[], depth: number) => {
    for (const node of nodes) {
      options.push({ label: `${'　'.repeat(depth)}${node.name}`, value: node.id })
      walk(node.children, depth + 1)
    }
  }
  walk(store.tree, 0)
  return options
})

function openCurl() {
  curlText.value = ''
  curlTarget.value = selectedCollection.value?.id ?? null
  curlOpen.value = true
}

async function submitCurl() {
  if (!curlText.value.trim()) {
    message.warning('请先粘贴 cURL 命令')
    return
  }
  curlLoading.value = true
  try {
    const parsed = await api.curlParse(curlText.value)
    let collectionId = curlTarget.value
    if (!collectionId) {
      const created = await api.collectionCreate(projectId.value, null, 'cURL 导入')
      collectionId = created.id
      await store.refreshTree(projectId.value)
      selectedKeys.value = [String(collectionId)]
    }
    const saved = await api.requestSave({
      collectionId,
      name: parsed.name,
      method: parsed.method,
      url: parsed.url,
      headers: parsed.headers,
      params: parsed.params,
      bodyType: parsed.bodyType,
      body: parsed.body,
      preScript: '',
      postScript: '',
      assertions: '',
    })
    curlOpen.value = false
    if (parsed.warnings.length) {
      message.warning(parsed.warnings.join('；'))
    }
    await loadRequests(collectionId)
    void refreshRequestStats()
    message.success('已导入请求')
    openRequestTab(saved.id!, {
      collectionId,
      name: parsed.name,
      method: parsed.method,
    })
  } catch (e) {
    message.error(String(e))
  } finally {
    curlLoading.value = false
  }
}

async function exportProject() {
  const safeName = (store.currentProject?.name || 'astroman-project').replace(/[\\/:*?"<>|]/g, '_')
  try {
    const path = await save({
      title: '导出项目 JSON',
      defaultPath: `${safeName}.astroman.json`,
      filters: [{ name: 'AstroMan 项目文件', extensions: ['json'] }],
    })
    if (!path) return
    await api.projectExport(projectId.value, path)
    message.success('项目已导出，可通过「导入项目」恢复')
  } catch (e) {
    message.error(String(e))
  }
}

const importingApi = ref(false)

/* ---------- 接口文档导出 ---------- */
const docsOpen = ref(false)
const docsScope = ref<DocScope>('project')
const docsTargetId = ref(0)

function openDocs(scope: DocScope, targetId: number) {
  docsScope.value = scope
  docsTargetId.value = targetId
  docsOpen.value = true
}

/* ---------- 契约基线 ---------- */
const contractOpen = ref(false)

/* ---------- 只读文档站 ---------- */
const docsSiteOpen = ref(false)

/* ---------- 拖拽排序 ---------- */
const dragCollectionId = ref<number | null>(null)
const dragRequestId = ref<number | null>(null)

function siblingsOf(node: CollectionNode): CollectionNode[] {
  if (!node.parentId) return store.tree
  return findNode(store.tree, node.parentId)?.children ?? []
}

function onCollectionDragStart(node: CollectionNode) {
  dragCollectionId.value = node.id
}

async function onCollectionDrop(target: CollectionNode) {
  const sourceId = dragCollectionId.value
  dragCollectionId.value = null
  if (!sourceId || sourceId === target.id) return
  const source = findNode(store.tree, sourceId)
  if (!source) return
  if ((source.parentId ?? null) !== (target.parentId ?? null)) {
    message.warning('暂只支持同级集合排序')
    return
  }
  const ids = siblingsOf(target).map((item) => item.id)
  const from = ids.indexOf(sourceId)
  const to = ids.indexOf(target.id)
  if (from < 0 || to < 0) return
  ids.splice(to, 0, ids.splice(from, 1)[0])
  try {
    await api.collectionReorder(projectId.value, target.parentId ?? null, ids)
    await store.refreshTree(projectId.value)
  } catch (e) {
    message.error(String(e))
  }
}

function onRequestDragStart(record: RequestSummary) {
  dragRequestId.value = record.id
}

async function onRequestDrop(target: RequestSummary) {
  const sourceId = dragRequestId.value
  dragRequestId.value = null
  if (!sourceId || sourceId === target.id || searchMode.value) return
  const collectionId = selectedCollection.value?.id ?? target.collectionId
  const ids = requests.value.map((item) => item.id)
  const from = ids.indexOf(sourceId)
  const to = ids.indexOf(target.id)
  if (from < 0 || to < 0) return
  ids.splice(to, 0, ids.splice(from, 1)[0])
  try {
    await api.requestReorder(collectionId, ids)
    await loadRequests(collectionId)
  } catch (e) {
    message.error(String(e))
  }
}

async function exportOpenapi() {
  const safeName = (store.currentProject?.name || 'openapi').replace(/[\\/:*?"<>|]/g, '_')
  try {
    const path = await save({
      title: '导出 OpenAPI 3.0',
      defaultPath: `${safeName}.openapi.json`,
      filters: [{ name: 'OpenAPI JSON', extensions: ['json'] }],
    })
    if (!path) return
    await api.openapiExport(projectId.value, path)
    message.success('已导出 OpenAPI 3.0 文档，可导入 Apifox / Swagger 等工具')
  } catch (e) {
    message.error(String(e))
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
    const project = await api.openapiImport(path, projectId.value)
    await store.refreshTree(project.id)
    void refreshRequestStats()
    requests.value = []
    selectedKeys.value = []
    if (store.tree.length) {
      selectedKeys.value = [String(store.tree[0].id)]
      await loadRequests(store.tree[0].id)
    }
    message.success(`已按 tag 导入到项目「${project.name}」`)
  } catch (e) {
    message.error(String(e))
  } finally {
    importingApi.value = false
  }
}

async function importApiFile() {
  try {
    const path = await open({
      title: '导入 Postman / Apifox / HAR 数据',
      multiple: false,
      filters: [{ name: 'JSON / HAR 文件', extensions: ['json', 'har'] }],
    })
    if (!path) return
    importingApi.value = true
    await api.apiImport(path, projectId.value)
    await store.refreshTree(projectId.value)
    await store.refreshEnvironments(projectId.value)
    store.syncActiveEnvironment()
    void refreshRequestStats()
    requests.value = []
    selectedKeys.value = []
    if (store.tree.length) {
      selectedKeys.value = [String(store.tree[0].id)]
      await loadRequests(store.tree[0].id)
    }
    message.success('接口已导入到当前项目')
    if (path.toLowerCase().endsWith('.har')) {
      message.info('HAR 中 Authorization / Cookie 已默认停用，上传文件字段与 base64 请求体未导入', 6)
    }
  } catch (e) {
    message.error(String(e))
  } finally {
    importingApi.value = false
  }
}

const mockOpen = ref(false)

/* ---------- W2：导入导出补齐（G-07） ---------- */
const openapiUrlOpen = ref(false)
const openapiUrlBusy = ref(false)
const openapiUrlForm = ref({ url: '', token: '', save: true })

async function importBruno() {
  try {
    const path = await open({
      title: '选择 Bruno 工作目录（包含 .bru 文件）',
      directory: true,
      multiple: false,
    })
    if (!path) return
    importingApi.value = true
    const project = await api.brunoImport(String(path), projectId.value)
    await store.refreshTree(project.id)
    void refreshRequestStats()
    requests.value = []
    selectedKeys.value = []
    if (store.tree.length) {
      selectedKeys.value = [String(store.tree[0].id)]
      await loadRequests(store.tree[0].id)
    }
    message.success(`已从 Bruno 目录导入到项目「${project.name}」`)
  } catch (e) {
    message.error(String(e))
  } finally {
    importingApi.value = false
  }
}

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
    ? [{ key: 'Authorization', value: /^Bearer\s/i.test(token) ? token : `Bearer ${token}`, enabled: true }]
    : []
  openapiUrlBusy.value = true
  try {
    const project = await api.openapiImportUrl({
      url,
      headers,
      projectId: projectId.value,
      save: form.save,
    })
    await store.refreshTree(project.id)
    void refreshRequestStats()
    requests.value = []
    selectedKeys.value = []
    if (store.tree.length) {
      selectedKeys.value = [String(store.tree[0].id)]
      await loadRequests(store.tree[0].id)
    }
    openapiUrlOpen.value = false
    message.success(`已从 URL 导入到项目「${project.name}」`)
  } catch (e) {
    message.error(String(e))
  } finally {
    openapiUrlBusy.value = false
  }
}

async function exportPostman() {
  const safeName = (store.currentProject?.name || 'collection').replace(/[\\/:*?"<>|]/g, '_')
  try {
    const path = await save({
      title: '导出 Postman Collection v2.1',
      defaultPath: `${safeName}.postman_collection.json`,
      filters: [{ name: 'Postman Collection', extensions: ['json'] }],
    })
    if (!path) return
    const report = await api.postmanExport(projectId.value, path)
    message.success(
      `已导出 ${report.collections} 个集合 / ${report.requests} 个请求` +
        (report.skipped.length ? `；${report.skipped.length} 项需手工补：${report.skipped.slice(0, 3).join('、')}` : ''),
    )
  } catch (e) {
    message.error(String(e))
  }
}

function onImportMenu({ key }: { key: string | number }) {
  if (importingApi.value) return
  if (key === 'curl') openCurl()
  else if (key === 'postman') void importApiFile()
  else if (key === 'openapi') void importOpenapiFile()
  else if (key === 'bruno') void importBruno()
  else if (key === 'openapi-url') openOpenapiUrl()
}

function onExportMenu({ key }: { key: string | number }) {
  if (key === 'project') void exportProject()
  else if (key === 'openapi') void exportOpenapi()
  else if (key === 'postman') void exportPostman()
  else if (key === 'docs') openDocs('project', projectId.value)
}

function handleRequestDragStart(record: RequestSummary | RequestSearchHit) {
  if (searchMode.value) return
  onRequestDragStart(record as RequestSummary)
}

function handleRequestDrop(record: RequestSummary | RequestSearchHit) {
  if (searchMode.value) return
  void onRequestDrop(record as RequestSummary)
}

function fmtTime(ts: number) {
  return formatDateTime(ts)
}
</script>

<template>
  <div class="project-page">
    <header class="topbar">
      <div class="topbar-left">
        <a-button type="text" size="small" class="back-btn" @click="router.push('/')">
          <template #icon><ArrowLeftOutlined /></template>
          工作台
        </a-button>
        <span class="crumb-sep">/</span>
        <span
          class="project-avatar"
          :style="{ background: store.currentProject?.color || 'var(--fm-primary)' }"
        >
          {{ projectInitial }}
        </span>
        <div class="project-title">
          <div class="project-name-line">
            <span class="name">{{ store.currentProject?.name || '项目' }}</span>
            <span class="project-stats">{{ collectionCount }} 个集合 · {{ totalRequests }} 个接口</span>
          </div>
          <span class="desc">{{ store.currentProject?.description || '本地项目' }}</span>
        </div>
      </div>

      <div class="actions">
        <div class="env-picker">
          <GlobalOutlined class="env-icon" />
          <a-select
            :value="store.activeEnvironment?.id"
            size="small"
            :bordered="false"
            class="env-select"
            placeholder="选择环境"
            @change="(v: number) => switchEnv(v)"
          >
            <a-select-option v-for="env in store.environments" :key="env.id" :value="env.id">
              {{ env.name }}
            </a-select-option>
          </a-select>
        </div>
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
        <span class="action-sep" />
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
    </header>

    <div class="body">
      <aside class="tree-pane fm-card">
        <div class="pane-head">
          <div class="pane-heading">
            <span class="pane-head-icon"><FolderOpenOutlined /></span>
            <span class="pane-title">集合</span>
            <span class="pane-count">{{ collectionCount }}</span>
          </div>
          <a-tooltip title="新建根集合">
            <a-button
              type="text"
              size="small"
              class="add-btn"
              aria-label="新建根集合"
              @click="addCollection(null)"
            >
              <template #icon><PlusOutlined /></template>
            </a-button>
          </a-tooltip>
        </div>

        <div class="tree-search">
          <a-input
            v-model:value="collectionKeyword"
            size="small"
            allow-clear
            placeholder="筛选集合"
          >
            <template #prefix><SearchOutlined /></template>
          </a-input>
        </div>

        <div class="tree-wrap scroll-y">
          <a-tree
            v-if="filteredTreeData.length"
            :tree-data="filteredTreeData"
            :selected-keys="selectedKeys"
            :expanded-keys="treeExpandedKeys"
            block-node
            @select="onSelect"
            @expand="onExpand"
          >
            <template #title="node">
              <div
                class="tree-node"
                :class="{ active: selectedKeys.includes((node as TreeNode).key) }"
                draggable="true"
                @dragstart.stop="onCollectionDragStart((node as TreeNode).raw)"
                @dragover.prevent.stop
                @drop.stop="onCollectionDrop((node as TreeNode).raw)"
              >
                <component
                  :is="treeExpandedKeys.includes((node as TreeNode).key) ? FolderOpenOutlined : FolderOutlined"
                  class="folder"
                />
                <span class="node-title" :title="(node as TreeNode).title">
                  {{ (node as TreeNode).title }}
                </span>
                <span
                  v-if="collectionRequestCount((node as TreeNode).raw)"
                  class="node-count"
                  :title="`${collectionRequestCount((node as TreeNode).raw)} 个接口`"
                >
                  {{ collectionRequestCount((node as TreeNode).raw) }}
                </span>
                <span class="node-ops" @click.stop>
                  <a-tooltip title="集合文档">
                    <button
                      type="button"
                      class="op-btn"
                      aria-label="集合文档"
                      @click="openDocs('collection', (node as TreeNode).raw.id)"
                    >
                      <FileTextOutlined />
                    </button>
                  </a-tooltip>
                  <a-tooltip title="新建子集合">
                    <button
                      type="button"
                      class="op-btn"
                      aria-label="新建子集合"
                      @click="addCollection((node as TreeNode).raw)"
                    >
                      <PlusOutlined />
                    </button>
                  </a-tooltip>
                  <a-tooltip title="重命名">
                    <button
                      type="button"
                      class="op-btn"
                      aria-label="重命名集合"
                      @click="renameCollection((node as TreeNode).raw)"
                    >
                      <EditOutlined />
                    </button>
                  </a-tooltip>
                  <a-tooltip title="删除集合">
                    <button
                      type="button"
                      class="op-btn danger"
                      aria-label="删除集合"
                      @click="deleteCollection((node as TreeNode).raw)"
                    >
                      <DeleteOutlined />
                    </button>
                  </a-tooltip>
                </span>
              </div>
            </template>
          </a-tree>
          <div v-else class="tree-empty">
            <div class="tree-empty-icon"><FolderOpenOutlined /></div>
            <div class="tree-empty-desc">
              {{
                collectionKeyword.trim()
                  ? `没有匹配「${collectionKeyword.trim()}」的集合`
                  : '还没有集合'
              }}
            </div>
            <a-button v-if="collectionKeyword.trim()" size="small" @click="collectionKeyword = ''">
              清空筛选
            </a-button>
            <a-button v-else size="small" type="primary" ghost @click="addCollection(null)">
              新建集合
            </a-button>
          </div>
        </div>

        <div class="tree-foot">
          <span>拖拽调整同级顺序</span>
          <span class="tree-foot-count">{{ collectionCount }} 个集合</span>
        </div>
      </aside>

      <section class="list-pane fm-card">
        <div class="content-head">
          <div class="head-main">
            <div class="crumb-line">
              <span class="crumb">项目</span>
              <span class="crumb-sep">/</span>
              <template v-if="searchMode">
                <span class="crumb-current">项目搜索</span>
              </template>
              <template v-else-if="selectedCollection">
                <template v-for="item in selectedPath" :key="item.id">
                  <span class="crumb">{{ item.name }}</span>
                  <span class="crumb-sep">/</span>
                </template>
                <span class="crumb-current">{{ selectedCollection.name }}</span>
              </template>
              <span v-else class="crumb-current">尚未选择集合</span>
            </div>

            <div class="title-row">
              <h1 class="collection-title">
                {{ searchMode ? '项目搜索' : selectedCollection ? selectedCollection.name : '选择集合' }}
              </h1>
              <span v-if="searchMode" class="count-pill">
                {{ searching ? '搜索中…' : `${searchHits.length} 个结果` }}
              </span>
              <span v-else-if="selectedCollection" class="count-pill">
                {{ requests.length }} 个接口
              </span>
            </div>

            <div class="head-sub">
              <template v-if="searchMode">
                <span>搜索范围：当前项目全部集合</span>
                <button type="button" class="link-btn" @click="clearSearch">清空搜索</button>
              </template>
              <template v-else-if="selectedCollection">
                <span
                  v-for="item in methodSummary"
                  :key="item.method"
                  class="method-tag method-mini"
                  :class="methodClass(item.method)"
                >
                  {{ item.method }} · {{ item.count }}
                </span>
                <span v-if="lastUpdatedText" class="head-updated">最近更新 {{ lastUpdatedText }}</span>
                <span v-if="!requests.length" class="head-updated">暂无接口</span>
              </template>
              <span v-else>从左侧选择一个集合，查看其中的接口</span>
            </div>
          </div>

          <div class="list-actions">
            <a-button
              v-if="displayRows.length > PROJECT_PAGE_THRESHOLD"
              type="link"
              size="small"
              :title="showAllRows ? '恢复每页 50 条' : '一次渲染全部接口，低配机器可能卡顿'"
              @click="showAllRows = !showAllRows"
            >
              {{ showAllRows ? '分页显示' : '全部展开' }}
            </a-button>
            <a-input
              v-model:value="keyword"
              class="search-input"
              size="small"
              allow-clear
              placeholder="搜索本项目接口"
              @press-enter="runSearch"
            >
              <template #prefix><SearchOutlined class="search-icon" /></template>
            </a-input>
            <a-button
              v-if="!searchMode"
              type="primary"
              size="small"
              :disabled="!selectedCollection"
              @click="selectedCollection && addRequest(selectedCollection)"
            >
              <template #icon><PlusOutlined /></template>
              新建请求
            </a-button>
          </div>
        </div>

        <a-spin :spinning="loadingRequests || searching" class="list-spin">
          <div ref="tableWrap" class="list-scroll scroll-y">
            <div v-if="pagedRows.length" class="req-table" :class="{ 'with-collection': searchMode }">
              <div class="req-head">
                <span class="head-method">方法</span>
                <span class="head-name">接口名称</span>
                <span v-if="searchMode" class="head-collection">所在集合</span>
                <span class="head-url">请求地址</span>
                <span class="head-updated">更新时间</span>
                <span class="head-ops">操作</span>
              </div>
              <div
                v-for="record in pagedRows"
                :key="record.id"
                class="req-row"
                :class="{ selected: lastRequest && lastRequest.id === record.id }"
                :data-row-key="record.id"
                :draggable="!searchMode"
                @click="openRequest(record)"
                @dragstart="handleRequestDragStart(record)"
                @dragover.prevent
                @drop.prevent="handleRequestDrop(record)"
              >
                <span class="cell-method">
                  <span class="method-tag" :class="methodClass(record.method)">
                    {{ (record.method || 'GET').toUpperCase() }}
                  </span>
                </span>
                <span class="cell-name">
                  <span class="req-label" :title="record.name">{{ record.name }}</span>
                  <span
                    v-if="lastRequest && lastRequest.id === record.id"
                    class="last-badge"
                    title="上次打开的接口"
                  >
                    上次
                  </span>
                </span>
                <span v-if="searchMode" class="cell-collection">
                  <span class="collection-pill" :title="(record as RequestSearchHit).collectionName">
                    {{ (record as RequestSearchHit).collectionName }}
                  </span>
                </span>
                <span class="cell-url mono" :title="record.url">{{ record.url || '—' }}</span>
                <span class="cell-updated">{{ fmtTime(record.updatedAt) }}</span>
                <span class="cell-ops" @click.stop>
                  <a-tooltip title="复制为 cURL">
                    <button
                      type="button"
                      class="row-icon-btn"
                      aria-label="复制为 cURL"
                      @click="copyRowCurl(record)"
                    >
                      <CopyOutlined />
                    </button>
                  </a-tooltip>
                  <a-tooltip title="删除接口">
                    <button
                      type="button"
                      class="row-icon-btn danger"
                      aria-label="删除接口"
                      @click="deleteRequest(record)"
                    >
                      <DeleteOutlined />
                    </button>
                  </a-tooltip>
                  <ArrowRightOutlined class="row-open" />
                </span>
              </div>
            </div>

            <div v-else class="list-empty">
              <div class="list-empty-icon">
                <SearchOutlined v-if="searchMode" />
                <FileTextOutlined v-else />
              </div>
              <div class="list-empty-title">
                <template v-if="searchMode">
                  {{ searching ? '正在搜索…' : `没有匹配「${keyword.trim()}」的接口` }}
                </template>
                <template v-else>
                  {{ selectedCollection ? '该集合下还没有请求' : '从左侧选择一个集合' }}
                </template>
              </div>
              <div class="list-empty-desc">
                <template v-if="searchMode">
                  搜索范围是当前项目的全部集合，可尝试接口名称、路径或关键字
                </template>
                <template v-else>
                  {{
                    selectedCollection
                      ? '点击右上角「新建请求」，填写 URL 后即可发送或压测'
                      : '集合用于对请求分组，一个项目可以有多个集合'
                  }}
                </template>
              </div>
              <div class="list-empty-actions">
                <a-button v-if="searchMode" @click="clearSearch">清空搜索</a-button>
                <a-button
                  v-else-if="selectedCollection"
                  type="primary"
                  @click="addRequest(selectedCollection)"
                >
                  <template #icon><PlusOutlined /></template>
                  新建请求
                </a-button>
              </div>
            </div>
          </div>

          <div v-if="pagination && displayRows.length" class="list-foot">
            <span>第 {{ displayPage }} / {{ pageCount }} 页 · 共 {{ displayRows.length }} 个接口</span>
            <a-pagination
              :current="displayPage"
              :page-size="pagination.pageSize"
              :total="displayRows.length"
              :show-size-changer="false"
              size="small"
              @change="(p: number) => (currentPage = p)"
            />
          </div>
        </a-spin>
      </section>
    </div>

    <a-modal
      v-model:open="curlOpen"
      title="从 cURL 导入请求"
      width="640px"
      :confirm-loading="curlLoading"
      ok-text="导入"
      cancel-text="取消"
      @ok="submitCurl"
    >
      <div class="curl-tip">
        把浏览器开发者工具或 Postman 里复制的 cURL 命令粘贴进来，会自动解析出方法、URL、Header 和 Body。
      </div>
      <a-form layout="vertical" style="margin-top: 12px">
        <a-form-item label="导入到集合">
          <a-select
            v-model:value="curlTarget"
            :options="collectionOptions"
            allow-clear
            placeholder="不选则自动创建「cURL 导入」集合"
          />
        </a-form-item>
        <a-form-item label="cURL 命令">
          <a-textarea
            v-model:value="curlText"
            class="mono"
            :rows="10"
            placeholder="curl -X POST https://api.example.com/users -H Content-Type:application/json -d {...}"
          />
        </a-form-item>
      </a-form>
    </a-modal>

    <a-modal
      v-model:open="collectionModalOpen"
      :title="editingCollection ? '重命名集合' : '新建集合'"
      ok-text="保存"
      cancel-text="取消"
      @ok="submitCollection"
    >
      <a-input
        v-model:value="collectionName"
        placeholder="集合名称，例如：用户接口"
        style="margin-top: 12px"
        @press-enter="submitCollection"
      />
    </a-modal>

    <DocsPreviewDrawer
      v-model:open="docsOpen"
      :scope="docsScope"
      :target-id="docsTargetId"
      :project-id="projectId"
      :project-name="store.currentProject?.name"
      :default-environment-id="store.activeEnvironment?.id ?? null"
    />

    <ContractPanelDrawer
      v-model:open="contractOpen"
      :project-id="projectId"
      :project-name="store.currentProject?.name"
    />

    <DocsSiteModal
      v-model:open="docsSiteOpen"
      :project-id="projectId"
      :project-name="store.currentProject?.name"
      :environment-id="store.activeEnvironment?.id ?? null"
    />

    <MockPanel
      v-model:open="mockOpen"
      :project-id="projectId"
      :project-name="store.currentProject?.name"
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
        <div class="curl-tip">仅支持 JSON；YAML 文档请先转换为 JSON。</div>
      </a-form>
    </a-modal>
  </div>
</template>

<style scoped>
.project-page {
  height: 100%;
  display: flex;
  flex-direction: column;
}

/* ---------- 顶部项目栏 ---------- */
.topbar {
  height: 58px;
  padding: 0 18px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
  flex: none;
  border-bottom: 1px solid var(--fm-border);
  background: color-mix(in srgb, var(--fm-surface) 92%, transparent);
  backdrop-filter: blur(8px);
}

.topbar-left {
  display: flex;
  align-items: center;
  gap: 9px;
  min-width: 0;
}

.back-btn {
  color: var(--fm-text-2);
  padding: 0 6px;
}

.crumb-sep {
  color: var(--fm-border-strong);
  font-size: 12px;
  flex: none;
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

.env-picker {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  height: 28px;
  padding: 0 4px 0 8px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
  background: var(--fm-surface-alt);
}

.env-icon {
  flex: none;
  font-size: 12px;
  color: var(--fm-primary);
}

.env-select {
  width: 132px;
  font-size: 12px;
}

.env-select :deep(.ant-select-selector) {
  height: 26px !important;
  padding: 0 4px !important;
  background: transparent !important;
}

.env-select :deep(.ant-select-selection-item) {
  line-height: 24px !important;
  font-size: 12px;
}

.action-sep {
  width: 1px;
  height: 18px;
  margin: 0 2px;
  background: var(--fm-border);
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

.curl-tip {
  padding: 10px 12px;
  border-radius: var(--fm-radius);
  background: var(--fm-primary-soft);
  border: 1px solid var(--fm-border);
  font-size: 12px;
  line-height: 1.7;
  color: var(--fm-text-2);
}

/* ---------- 主体两栏 ---------- */
.body {
  flex: 1;
  min-height: 0;
  display: flex;
  gap: 12px;
  padding: 12px;
  overflow-x: auto;
}

/* ---------- 左侧集合树 ---------- */
.tree-pane {
  width: 264px;
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  min-height: 0;
  overflow: hidden;
}

.pane-head {
  height: 46px;
  padding: 0 10px 0 12px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex: none;
  border-bottom: 1px solid var(--fm-border);
}

.pane-heading {
  display: flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
}

.pane-head-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 24px;
  height: 24px;
  flex: none;
  border-radius: var(--fm-radius-sm);
  background: var(--fm-primary-soft);
  color: var(--fm-primary);
  font-size: 12px;
}

.pane-title {
  font-size: 13px;
  font-weight: 600;
  color: var(--fm-text);
}

.pane-count {
  padding: 1px 6px;
  border-radius: var(--fm-radius-pill);
  background: var(--fm-surface-alt);
  font-family: var(--fm-font-mono);
  font-size: 10px;
  color: var(--fm-muted);
}

.add-btn {
  color: var(--fm-muted);
}

.tree-search {
  flex: none;
  padding: 9px 10px 7px;
}

.tree-search :deep(.ant-input-prefix) {
  margin-right: 4px;
  color: var(--fm-muted);
}

.tree-wrap {
  flex: 1;
  min-height: 0;
  padding: 2px 6px 8px;
  overflow-y: auto;
}

.tree-wrap :deep(.ant-tree) {
  background: transparent;
  color: var(--fm-text-2);
  font-size: 12.5px;
}

.tree-wrap :deep(.ant-tree-treenode) {
  width: 100%;
  padding: 1px 0;
}

.tree-wrap :deep(.ant-tree-node-content-wrapper) {
  min-height: 30px;
  line-height: 30px;
  padding: 0 !important;
  border-radius: var(--fm-radius-sm);
  transition: background var(--fm-dur-fast) var(--fm-ease);
}

.tree-wrap :deep(.ant-tree-node-content-wrapper:hover) {
  background: var(--fm-surface-alt);
}

.tree-wrap :deep(.ant-tree-node-content-wrapper.ant-tree-node-selected) {
  background: var(--fm-primary-soft) !important;
}

.tree-wrap :deep(.ant-tree-switcher) {
  width: 18px;
  line-height: 30px;
  color: var(--fm-muted);
}

.tree-node {
  display: flex;
  align-items: center;
  gap: 6px;
  width: 100%;
  min-height: 30px;
  padding: 0 7px 0 2px;
  box-sizing: border-box;
  font-size: 12.5px;
}

.tree-node.active {
  color: var(--fm-primary);
  font-weight: 600;
}

.folder {
  color: var(--fm-muted);
  font-size: 12px;
  flex-shrink: 0;
}

.tree-node.active .folder {
  color: var(--fm-primary);
}

.node-title {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.node-count {
  flex: none;
  padding: 0 5px;
  border-radius: var(--fm-radius-pill);
  background: var(--fm-surface-alt);
  font-family: var(--fm-font-mono);
  font-size: 9.5px;
  line-height: 16px;
  color: var(--fm-muted);
}

.tree-node.active .node-count {
  background: color-mix(in srgb, var(--fm-primary) 14%, var(--fm-surface));
  color: var(--fm-primary);
}

.node-ops {
  display: none;
  align-items: center;
  gap: 1px;
  flex: none;
}

.tree-node:hover .node-ops,
.tree-node:focus-within .node-ops {
  display: inline-flex;
}

.tree-node:hover .node-count,
.tree-node:focus-within .node-count {
  display: none;
}

.op-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 21px;
  height: 21px;
  padding: 0;
  border: 0;
  border-radius: var(--fm-radius-sm);
  background: transparent;
  color: var(--fm-muted);
  font-size: 11px;
  cursor: pointer;
  transition: background var(--fm-dur-fast) var(--fm-ease),
    color var(--fm-dur-fast) var(--fm-ease);
}

.op-btn:hover {
  color: var(--fm-primary);
  background: var(--fm-surface);
}

.op-btn.danger:hover {
  color: var(--fm-danger);
  background: var(--fm-danger-soft);
}

.tree-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 7px;
  padding: 34px 12px;
  text-align: center;
}

.tree-empty-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 38px;
  height: 38px;
  border-radius: var(--fm-radius-pill);
  background: var(--fm-primary-soft);
  color: var(--fm-primary);
  font-size: 16px;
}

.tree-empty-desc {
  font-size: 11.5px;
  line-height: 1.6;
  color: var(--fm-muted);
  overflow-wrap: anywhere;
}

.tree-foot {
  flex: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 8px 12px;
  border-top: 1px solid var(--fm-border);
  background: var(--fm-surface-alt);
  font-size: 10px;
  color: var(--fm-muted);
}

.tree-foot-count {
  font-family: var(--fm-font-mono);
  white-space: nowrap;
}

/* ---------- 右侧接口列表 ---------- */
.list-pane {
  flex: 1 1 480px;
  min-width: 400px;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.content-head {
  flex: none;
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 14px;
  padding: 12px 14px 10px;
  border-bottom: 1px solid var(--fm-border);
  background: linear-gradient(180deg, var(--fm-surface), color-mix(in srgb, var(--fm-surface-alt) 45%, var(--fm-surface)));
}

.head-main {
  min-width: 0;
  flex: 1;
}

.crumb-line {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 5px;
  font-size: 10.5px;
  color: var(--fm-muted);
}

.crumb-line .crumb-sep {
  font-size: 10px;
}

.crumb-current {
  color: var(--fm-text-2);
  font-weight: 500;
}

.title-row {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  margin-top: 3px;
}

.collection-title {
  margin: 0;
  font-family: var(--fm-font-serif);
  font-size: 18px;
  font-weight: 600;
  letter-spacing: 0.02em;
  line-height: 1.3;
  color: var(--fm-text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.count-pill {
  flex: none;
  padding: 1px 8px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-pill);
  background: var(--fm-surface-alt);
  font-size: 10px;
  color: var(--fm-muted);
  white-space: nowrap;
}

.head-sub {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 5px 7px;
  margin-top: 7px;
  font-size: 10.5px;
  color: var(--fm-muted);
  min-height: 20px;
}

.method-tag.method-mini {
  min-width: 0;
  height: 18px;
  padding: 0 7px;
  font-size: 9.5px;
}

.head-updated {
  white-space: nowrap;
}

.link-btn {
  padding: 0;
  border: 0;
  background: transparent;
  font-family: inherit;
  font-size: 10.5px;
  color: var(--fm-primary);
  cursor: pointer;
}

.link-btn:hover {
  text-decoration: underline;
}

.list-actions {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  justify-content: flex-end;
  flex: none;
  max-width: 54%;
}

.search-input {
  width: 190px;
}

.search-input :deep(.ant-input-prefix) {
  margin-right: 4px;
}

.search-icon {
  color: var(--fm-muted);
  font-size: 12px;
}

.list-spin {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.list-spin :deep(.ant-spin-nested-loading) {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.list-spin :deep(.ant-spin-container) {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.list-scroll {
  flex: 1;
  min-height: 0;
  overflow: auto;
}

.req-table {
  min-width: 620px;
}

.req-table.with-collection {
  min-width: 760px;
}

.req-head,
.req-row {
  display: grid;
  grid-template-columns: 80px minmax(150px, 1.15fr) minmax(180px, 1.7fr) 148px 78px;
  align-items: center;
  gap: 10px;
  padding: 0 14px;
}

.req-table.with-collection .req-head,
.req-table.with-collection .req-row {
  grid-template-columns: 80px minmax(140px, 1.1fr) 112px minmax(160px, 1.5fr) 140px 78px;
}

.req-head {
  position: sticky;
  top: 0;
  z-index: 2;
  height: 34px;
  background: var(--fm-surface-alt);
  border-bottom: 1px solid var(--fm-border);
  font-size: 10px;
  font-weight: 600;
  color: var(--fm-muted);
  letter-spacing: 0.02em;
}

.req-head > span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.head-ops {
  text-align: right;
}

.req-row {
  min-height: 42px;
  border-bottom: 1px solid var(--fm-border);
  cursor: pointer;
  transition: background var(--fm-dur-fast) var(--fm-ease);
}

.req-row:last-child {
  border-bottom: 0;
}

.req-row:hover {
  background: color-mix(in srgb, var(--fm-surface-alt) 70%, transparent);
}

.req-row.selected {
  background: var(--fm-primary-soft);
  box-shadow: inset 2px 0 0 var(--fm-primary);
}

.req-row.selected:hover {
  background: var(--fm-primary-soft);
}

.cell-method {
  display: flex;
  align-items: center;
}

.cell-method .method-tag {
  min-width: 58px;
}

.cell-name {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.req-label {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 12.5px;
  font-weight: 500;
  color: var(--fm-text);
}

.req-row:hover .req-label {
  color: var(--fm-primary);
}

.last-badge {
  flex-shrink: 0;
  padding: 1px 6px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-pill);
  background: var(--fm-surface);
  color: var(--fm-primary);
  font-size: 9.5px;
  line-height: 15px;
}

.cell-collection {
  min-width: 0;
}

.collection-pill {
  display: inline-block;
  max-width: 100%;
  padding: 1px 7px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface-alt);
  font-size: 10.5px;
  color: var(--fm-text-2);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.cell-url {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 10.5px;
  color: var(--fm-muted);
}

.cell-updated {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 10.5px;
  color: var(--fm-muted);
  font-variant-numeric: tabular-nums;
}

.cell-ops {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 2px;
}

.row-icon-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 24px;
  height: 24px;
  padding: 0;
  border: 0;
  border-radius: var(--fm-radius-sm);
  background: transparent;
  color: var(--fm-muted);
  font-size: 12px;
  cursor: pointer;
  opacity: 0;
  transition: opacity var(--fm-dur-fast) var(--fm-ease),
    color var(--fm-dur-fast) var(--fm-ease),
    background var(--fm-dur-fast) var(--fm-ease);
}

.req-row:hover .row-icon-btn,
.req-row.selected .row-icon-btn,
.row-icon-btn:focus-visible {
  opacity: 1;
}

.row-icon-btn:hover {
  color: var(--fm-primary);
  background: var(--fm-surface);
}

.row-icon-btn.danger:hover {
  color: var(--fm-danger);
  background: var(--fm-danger-soft);
}

.row-open {
  font-size: 10px;
  color: var(--fm-muted);
  opacity: 0;
  transform: translateX(-3px);
  transition: opacity var(--fm-dur-fast) var(--fm-ease),
    transform var(--fm-dur-fast) var(--fm-ease);
}

.req-row:hover .row-open {
  opacity: 1;
  transform: translateX(0);
}

.list-foot {
  flex: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  flex-wrap: wrap;
  padding: 8px 14px;
  border-top: 1px solid var(--fm-border);
  background: var(--fm-surface-alt);
  font-size: 10.5px;
  color: var(--fm-muted);
}

.list-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  padding: 68px 24px;
  text-align: center;
}

.list-empty-icon {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 46px;
  height: 46px;
  margin-bottom: 13px;
  border-radius: var(--fm-radius-pill);
  background: var(--fm-primary-soft);
  color: var(--fm-primary);
  font-size: 19px;
}

.list-empty-title {
  font-size: 14px;
  font-weight: 600;
  color: var(--fm-text-2);
}

.list-empty-desc {
  margin: 6px auto 15px;
  max-width: 380px;
  font-size: 11.5px;
  line-height: 1.7;
  color: var(--fm-muted);
}

.list-empty-actions {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
  justify-content: center;
}

@media (max-width: 1180px) {
  .project-stats {
    display: none;
  }

  .desc {
    max-width: 260px;
  }

  .tree-pane {
    width: 224px;
  }

  .search-input {
    width: 160px;
  }
}

@media (max-width: 1080px) {
  .topbar {
    padding: 0 14px;
  }

  .actions :deep(.ant-btn) {
    padding: 0 8px;
  }

  .env-select {
    width: 112px;
  }

  .list-actions {
    max-width: none;
  }
}

@media (max-width: 900px) {
  .topbar {
    height: auto;
    min-height: 58px;
    padding: 9px 14px;
    flex-wrap: wrap;
    gap: 8px;
  }

  .actions {
    flex-wrap: wrap;
  }

  .body {
    flex-direction: column;
    padding: 10px;
    overflow-x: hidden;
  }

  .tree-pane {
    width: 100%;
    max-height: 220px;
  }

  .tree-foot {
    display: none;
  }

  .list-pane {
    flex: 1;
    min-width: 0;
    min-height: 320px;
  }

  .content-head {
    flex-direction: column;
    gap: 10px;
  }

  .list-actions {
    width: 100%;
    justify-content: flex-start;
  }

  .search-input {
    width: 160px;
  }
}
</style>
