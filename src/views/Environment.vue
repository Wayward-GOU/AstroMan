<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { onBeforeRouteUpdate, useRoute, useRouter } from 'vue-router'
import { message, Modal } from 'ant-design-vue'
import { PlusOutlined, CheckCircleOutlined, EyeInvisibleOutlined, EyeOutlined } from '@ant-design/icons-vue'
import AiSparkIcon from '@/components/AiSparkIcon.vue'
import PageHeader from '@/components/PageHeader.vue'
import { useAiAssistStore } from '@/stores/aiAssist'
import { envAuditPrompt } from '@/utils/aiScenarios'
import * as api from '@/api'
import type { Environment, EnvVariable } from '@/types/models'

defineOptions({ name: 'Environment' })

const route = useRoute()
const router = useRouter()
const projectId = computed(() => Number(route.params.projectId))

const environments = ref<Environment[]>([])
const currentId = ref<number | null>(null)
const variables = ref<EnvVariable[]>([])
const saving = ref(false)
const createOpen = ref(false)
const newName = ref('')
const showSecret = ref<Record<number, boolean>>({})
const envScript = ref('')
const scriptSaving = ref(false)

const current = computed(() => environments.value.find((e) => e.id === currentId.value) ?? null)

const aiAssist = useAiAssistStore()

function aiAudit() {
  if (!current.value) {
    message.warning('先选择一个环境')
    return
  }
  void aiAssist.show({
    title: '环境变量体检',
    prompt: envAuditPrompt(current.value, variables.value),
    source: 'environment',
    hint: `${current.value.name} · ${variables.value.length} 个变量 · 密钥值不会发送明文`,
  })
}

/* ---------- 未保存检测与离开保护 ---------- */
const savedVarsSnapshot = ref('')
const savedScriptSnapshot = ref('')
const unsavedOpen = ref(false)
let unsavedResolve: ((choice: 'save' | 'discard' | 'cancel') => void) | null = null

function varsSnapshot() {
  return JSON.stringify(
    variables.value.map((item) => ({ key: item.key, value: item.value, isSecret: item.isSecret })),
  )
}

const dirty = computed(
  () =>
    Boolean(currentId.value) &&
    (savedVarsSnapshot.value !== varsSnapshot() || savedScriptSnapshot.value !== envScript.value),
)

function askUnsaved(): Promise<'save' | 'discard' | 'cancel'> {
  unsavedOpen.value = true
  return new Promise((resolve) => {
    unsavedResolve = resolve
  })
}

function answerUnsaved(choice: 'save' | 'discard' | 'cancel') {
  unsavedOpen.value = false
  const resolve = unsavedResolve
  unsavedResolve = null
  resolve?.(choice)
}

async function resolveUnsaved(): Promise<boolean> {
  if (!dirty.value) return true
  const choice = await askUnsaved()
  if (choice === 'cancel') return false
  if (choice === 'save') return await saveAll()
  return true
}

onMounted(() => {
  void load()
})

// 环境页被 keep-alive 缓存，切到其他页面时 route.params 也会变化；
// 只有当前确实停留在环境页且项目 id 发生变化时才重新加载
let loadedProjectId = projectId.value
watch(
  () => (route.name === 'environment' ? projectId.value : null),
  (id) => {
    if (!id || id === loadedProjectId) return
    loadedProjectId = id
    currentId.value = null
    variables.value = []
    envScript.value = ''
    savedVarsSnapshot.value = ''
    savedScriptSnapshot.value = ''
    void load()
  },
)

// 页面本身被 keep-alive 缓存，切走再回来草稿仍在；仅在切换项目（同路由参数变化）时提示保存
onBeforeRouteUpdate(async () => await resolveUnsaved())

async function load() {
  try {
    environments.value = await api.envList(projectId.value)
    if (!environments.value.length) {
      currentId.value = null
      variables.value = []
      envScript.value = ''
      savedVarsSnapshot.value = ''
      savedScriptSnapshot.value = ''
      return
    }
    const keep = environments.value.find((item) => item.id === currentId.value)
    const target = keep ?? environments.value.find((e) => e.isActive) ?? environments.value[0]
    applySelect(target.id)
  } catch (e) {
    message.error(String(e))
  }
}

/** 直接切换编辑目标（不做未保存检查，供加载与保存流程内部使用） */
function applySelect(id: number | null) {
  currentId.value = id
  const env = environments.value.find((e) => e.id === id)
  variables.value = (env?.variables ?? []).map((v) => ({ ...v }))
  envScript.value = env?.script ?? ''
  showSecret.value = {}
  savedVarsSnapshot.value = varsSnapshot()
  savedScriptSnapshot.value = envScript.value
}

async function select(id: number) {
  if (id === currentId.value) return
  if (!(await resolveUnsaved())) return
  applySelect(id)
}

async function saveEnvScript(): Promise<boolean> {
  if (!currentId.value) return false
  scriptSaving.value = true
  try {
    await api.envScriptSave(currentId.value, envScript.value)
    const env = environments.value.find((e) => e.id === currentId.value)
    if (env) env.script = envScript.value
    savedScriptSnapshot.value = envScript.value
    message.success('环境脚本已保存')
    return true
  } catch (e) {
    message.error(String(e))
    return false
  } finally {
    scriptSaving.value = false
  }
}

function addVariable() {
  variables.value.push({ key: '', value: '', isSecret: false, sortOrder: variables.value.length })
}

function removeVariable(index: number) {
  variables.value.splice(index, 1)
}

async function saveVariables(): Promise<boolean> {
  if (!currentId.value) return false
  saving.value = true
  try {
    const payload = variables.value.map((v, i) => ({ ...v, sortOrder: i }))
    await api.envVarSave(currentId.value, payload)
    const env = environments.value.find((e) => e.id === currentId.value)
    if (env) env.variables = payload.map((item) => ({ ...item }))
    savedVarsSnapshot.value = varsSnapshot()
    message.success('变量已保存')
    return true
  } catch (e) {
    message.error(String(e))
    return false
  } finally {
    saving.value = false
  }
}

/** 离开或切换环境前一次性保存变量与脚本；任一失败则阻止继续 */
async function saveAll(): Promise<boolean> {
  if (savedVarsSnapshot.value !== varsSnapshot()) {
    if (!(await saveVariables())) return false
  }
  if (savedScriptSnapshot.value !== envScript.value) {
    if (!(await saveEnvScript())) return false
  }
  return true
}

async function createEnv() {
  const name = newName.value.trim()
  if (!name) {
    message.warning('请填写环境名称')
    return
  }
  try {
    await api.envCreate(projectId.value, name)
    createOpen.value = false
    newName.value = ''
    await load()
    message.success('已创建')
  } catch (e) {
    message.error(String(e))
  }
}

async function activate(id: number) {
  try {
    await api.envActivate(projectId.value, id)
    await load()
    applySelect(id)
    message.success('已切换当前环境')
  } catch (e) {
    message.error(String(e))
  }
}

async function toggleProd(env: Environment) {
  try {
    await api.envSetProd(env.id, !env.isProd)
    await load()
    message.success(env.isProd ? '已取消生产标记' : '已标记为生产：AI 发请求会强制确认')
  } catch (e) {
    message.error(String(e))
  }
}

function removeEnv(env: Environment) {
  Modal.confirm({
    title: `删除环境「${env.name}」？`,
    content: '该环境下的变量会一并删除。',
    okText: '删除',
    okType: 'danger',
    cancelText: '取消',
    async onOk() {
      await api.envDelete(env.id)
      await load()
    },
  })
}
</script>

<template>
  <div class="page">
    <PageHeader
      eyebrow="Environment"
      title="环境变量"
      subtitle="请求里的 {{变量名}} 会被替换成当前环境变量、环境脚本或内置变量的值"
    >
      <a-tag v-if="dirty" color="warning">有未保存修改</a-tag>
      <a-button :disabled="!current" @click="aiAudit">
        <template #icon><AiSparkIcon /></template>
        AI 体检
      </a-button>
      <a-button @click="router.push(`/project/${projectId}`)">返回项目</a-button>
      <a-button type="primary" @click="createOpen = true">
        <template #icon><PlusOutlined /></template>
        新建环境
      </a-button>
    </PageHeader>

    <div class="layout">
      <div class="env-list fm-card">
        <div class="pane-head">环境</div>
        <div
          v-for="env in environments"
          :key="env.id"
          class="env-item"
          :class="{ active: env.id === currentId }"
          @click="select(env.id)"
        >
          <div class="env-name">
            <span class="env-dot" :class="{ on: env.isActive }" />
            <span class="env-text">{{ env.name }}</span>
            <span v-if="env.isProd" class="prod-pill">生产</span>
            <CheckCircleOutlined v-if="env.isActive" class="active-icon" />
          </div>
          <div class="env-op-row">
            <a v-if="!env.isActive" @click.stop="activate(env.id)">设为当前</a>
            <a @click.stop="toggleProd(env)">{{ env.isProd ? '取消生产' : '标记为生产' }}</a>
            <a class="danger" @click.stop="removeEnv(env)">删除</a>
          </div>
        </div>
        <div v-if="!environments.length" class="env-empty">
          <div class="env-empty-desc">还没有环境</div>
          <a-button size="small" type="primary" ghost @click="createOpen = true">新建环境</a-button>
        </div>
      </div>

      <div class="var-pane fm-card">
        <div class="pane-head">
          <div class="pane-title">
            {{ current ? `${current.name} 的变量` : '请选择环境' }}
            <span v-if="current?.isActive" class="active-pill">当前环境</span>
          </div>
          <div class="pane-actions">
            <a-button size="small" :disabled="!current" @click="addVariable">
              <template #icon><PlusOutlined /></template>
              添加变量
            </a-button>
            <a-button size="small" type="primary" :loading="saving" :disabled="!current" @click="saveVariables">
              保存
            </a-button>
          </div>
        </div>
        <div class="var-body">
          <div v-if="variables.length" class="var-head">
            <span class="c-key">变量名</span>
            <span class="c-value">值</span>
            <span class="c-secret">密文</span>
            <span class="c-op" />
          </div>
          <div v-for="(v, i) in variables" :key="i" class="var-row">
            <a-input v-model:value="v.key" class="c-key mono" size="small" placeholder="例如 base_url" />
            <div class="c-value value-wrap">
              <a-input
                v-model:value="v.value"
                class="mono"
                size="small"
                :type="v.isSecret && !showSecret[i] ? 'password' : 'text'"
                placeholder="变量值"
              />
              <a
                v-if="v.isSecret"
                class="eye"
                :title="showSecret[i] ? '隐藏密钥' : '显示密钥'"
                @click="showSecret[i] = !showSecret[i]"
              >
                <EyeInvisibleOutlined v-if="showSecret[i]" />
                <EyeOutlined v-else />
              </a>
            </div>
            <a-checkbox v-model:checked="v.isSecret" class="c-secret" />
            <a class="c-op danger" @click="removeVariable(i)">删除</a>
          </div>
          <div v-if="!variables.length" class="var-empty">
            <div class="var-empty-icon">｛｝</div>
            <div class="var-empty-title">该环境还没有变量</div>
            <div class="var-empty-desc">
              建议先添加 <span class="mono tag" v-pre>{{base_url}}</span>，然后在请求 URL 里用
              <span class="mono tag" v-pre>{{base_url}}</span> 引用
            </div>
            <a-button type="primary" ghost size="small" @click="addVariable">添加第一个变量</a-button>
          </div>
        </div>
      </div>
    </div>

    <div class="fm-card script-card">
      <div class="script-head">
        <div>
          <div class="hint-title">环境脚本</div>
          <div class="hint-sub">
            每次发送请求前执行，可用 <span class="mono" v-pre>vars.set('key', value)</span> 赋值，请求里用
            <span class="mono" v-pre>{{key}}</span> 引用；也可读取 <span class="mono" v-pre>request</span>、
            <span class="mono" v-pre>env</span>、<span class="mono" v-pre>rsa.publicEncrypt(明文, 公钥)</span>、
            <span class="mono" v-pre>cipher</span>（aes / des / 3des / md5 / sha1 / sha256 / hmac / base64 / hex）与
            <span class="mono" v-pre>console</span>。
          </div>
        </div>
        <a-button size="small" type="primary" :loading="scriptSaving" :disabled="!current" @click="saveEnvScript">
          保存脚本
        </a-button>
      </div>
      <a-textarea
        v-model:value="envScript"
        class="mono script-input"
        :rows="7"
        :disabled="!current"
        placeholder="vars.set('trace_id', 'trace-' + Date.now())&#10;vars.set('nonce', Math.random().toString(36).slice(2, 10))"
      />
    </div>

    <div class="fm-card hint-card">
      <div class="hint-head">
        <div class="hint-title">变量与脚本说明</div>
        <div class="hint-sub">
          变量优先级：运行时变量（脚本 <span class="mono" v-pre>vars.set</span>）&gt; 环境变量 &gt; 内置变量；
          所有内置变量都支持 Postman 的 <span class="mono" v-pre>$</span> 前缀（如 <span class="mono" v-pre>{{$uuid}}</span>），
          可用于 URL、Params、Headers、Auth 与 Body；脚本里请用 <span class="mono" v-pre>vars</span> / <span class="mono" v-pre>env</span> 读取
        </div>
      </div>
      <div class="hint-groups">
        <div class="hint-group">
          <div class="hint-group-title">时间类</div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>{{timestamp}}</span>
            <span class="hint-desc" v-pre>毫秒时间戳；{{timestampMs}} 等价，也支持 Postman 写法 {{$timestamp}}</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>{{timestampSec}}</span>
            <span class="hint-desc">秒级时间戳，常用于签名时间戳字段</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>{{isoTime}}</span>
            <span class="hint-desc" v-pre>ISO 8601，如 2026-10-26T20:30:00.123+08:00；{{isoTimestamp}} 等价</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>{{datetime}}</span>
            <span class="hint-desc" v-pre>2026-10-26 20:30:00；{{now}} 等价</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>{{date}}</span>
            <span class="hint-desc" v-pre>日期 2026-10-26；{{today}} 等价</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>{{time}}</span>
            <span class="hint-desc">时间 20:30:00</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>{{yyyyMMdd}}</span>
            <span class="hint-desc">紧凑日期 20261026</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>{{yyyyMMddHHmmss}}</span>
            <span class="hint-desc">紧凑时间 20261026203000</span>
          </div>
        </div>

        <div class="hint-group">
          <div class="hint-group-title">随机类</div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>{{uuid}}</span>
            <span class="hint-desc" v-pre>{{guid}} 等价；{{uuidNoDash}} / {{uuidSimple}} 为无短横线版本</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>{{randomInt(1,100)}}</span>
            <span class="hint-desc" v-pre>区间随机整数；{{randomInt(100)}} 单参数时为 0 到该值</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>{{randomFloat(1,10,2)}}</span>
            <span class="hint-desc">区间随机小数，第三个参数为小数位</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>{{randomString(8)}}</span>
            <span class="hint-desc" v-pre>随机字母数字；字符集可选 alnum / alpha / num / hex / lower / upper，如 {{randomString(8, upper)}}</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>{{randomHex(16)}}</span>
            <span class="hint-desc">指定长度十六进制串</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>{{randomNumber(6)}}</span>
            <span class="hint-desc">指定长度纯数字串，适合验证码、订单号</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>{{randomBool}}</span>
            <span class="hint-desc">随机 true / false</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>{{randomEmail}}</span>
            <span class="hint-desc" v-pre>随机邮箱；另有 {{randomPhone}}、{{randomIPv4}}</span>
          </div>
        </div>

        <div class="hint-group">
          <div class="hint-group-title">变量读取与赋值</div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>vars.set('key', value)</span>
            <span class="hint-desc" v-pre>写入运行时变量，请求里用 {{key}} 引用；优先级高于环境变量与内置变量</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>vars.get / has / unset / all</span>
            <span class="hint-desc">读取、判断、删除变量，all() 返回合并后的全部变量</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>env.KEY</span>
            <span class="hint-desc">只读读取当前环境变量，修改请用 vars.set</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>{{base_url}}</span>
            <span class="hint-desc">引用当前环境变量；未定义的变量会原样保留，便于排查</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>{{trace_id}}</span>
            <span class="hint-desc" v-pre>引用环境脚本 vars.set 生成的运行时变量</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>{{last_title}}</span>
            <span class="hint-desc">引用后置脚本从响应中提取的值</span>
          </div>
        </div>

        <div class="hint-group">
          <div class="hint-group-title">脚本内置对象</div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>request</span>
            <span class="hint-desc">前置 / 环境脚本可修改 method、url、headers、params、body；修改后立即用于本次请求</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>response</span>
            <span class="hint-desc">后置脚本读取 status、statusText、headers、body、durationMs、sizeBytes、truncated、error</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>response.text() / json()</span>
            <span class="hint-desc">取原始文本或解析 JSON；响应体不是合法 JSON 时会给出明确报错</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>console.log / info / debug / warn / error</span>
            <span class="hint-desc">输出会显示在脚本日志区，便于调试签名与变量</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>test(name, fn) / assert(cond, msg)</span>
            <span class="hint-desc">后置脚本断言，结果显示在「测试结果」中</span>
          </div>
        </div>

        <div class="hint-group">
          <div class="hint-group-title">加解密与编码</div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>cipher.aes.encrypt / decrypt</span>
            <span class="hint-desc">默认 CBC + PKCS7、输出 Base64；选项 mode / iv / ivFormat / keyFormat / padding / output / input</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>cipher.des / tripleDes</span>
            <span class="hint-desc">DES 密钥 8 字节，3DES 密钥 24 字节，用法同 aes</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>cipher.md5 / sha1 / sha256</span>
            <span class="hint-desc">摘要，默认 hex，第二个参数传 base64 可切换输出</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>cipher.hmacSha256(text, key)</span>
            <span class="hint-desc">HMAC 签名，另有 hmacSha1，常用于接口鉴权</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>cipher.base64 / cipher.hex</span>
            <span class="hint-desc">encode / decode 编解码</span>
          </div>
          <div class="hint-item">
            <span class="hint-key mono" v-pre>rsa.publicEncrypt(明文, 公钥)</span>
            <span class="hint-desc">PKCS#1 v1.5 公钥加密，返回 Base64</span>
          </div>
        </div>

        <div class="hint-group wide">
          <div class="hint-group-title">常用配方</div>
          <pre class="mono hint-code" v-pre>// 环境脚本：生成签名所需的 ts / nonce / sign
const ts = String(Date.now())
const nonce = Math.random().toString(36).slice(2, 10)
vars.set('ts', ts)
vars.set('nonce', nonce)
vars.set('sign', cipher.hmacSha256(`${ts}${nonce}`, 'your-secret'))</pre>
          <pre class="mono hint-code" v-pre>// 前置脚本：AES-CBC 加密参数，再写回请求
const enc = cipher.aes.encrypt('13800000000', '0123456789abcdef', {
  iv: 'abcdef0123456789',
  output: 'base64',
})
vars.set('mobile', enc)</pre>
          <pre class="mono hint-code" v-pre>// 前置脚本：RSA 加密密码（公钥放环境变量）
vars.set('pwd', rsa.publicEncrypt('123456', env.RSA_PUBLIC_KEY))</pre>
          <pre class="mono hint-code" v-pre>// 后置脚本：提取 token 并断言
const data = response.json()
vars.set('token', data.data?.token ?? '')
test('status = 200', () => assert(response.status === 200))
test('业务码为 0', () => assert(data.code === 0, `code=${data.code}`))</pre>
        </div>
      </div>
    </div>

    <a-modal v-model:open="createOpen" title="新建环境" ok-text="创建" cancel-text="取消" @ok="createEnv">
      <a-input
        v-model:value="newName"
        placeholder="例如：开发 / 测试 / 生产"
        style="margin-top: 12px"
        @press-enter="createEnv"
      />
    </a-modal>

    <a-modal
      v-model:open="unsavedOpen"
      title="有未保存的修改"
      :footer="null"
      :mask-closable="false"
      @cancel="answerUnsaved('cancel')"
    >
      <p class="unsaved-tip">当前环境的变量或脚本还没有保存，请选择处理方式：</p>
      <div class="unsaved-actions">
        <a-button @click="answerUnsaved('cancel')">继续编辑</a-button>
        <a-button danger @click="answerUnsaved('discard')">放弃修改</a-button>
        <a-button type="primary" @click="answerUnsaved('save')">保存并继续</a-button>
      </div>
    </a-modal>
  </div>
</template>

<style scoped>
.unsaved-tip {
  margin: 0 0 16px;
  font-size: 12.5px;
  color: var(--fm-text-2);
}

.unsaved-actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}

.layout {
  display: flex;
  gap: 16px;
  min-height: 420px;
  align-items: stretch;
}

.env-list {
  width: 268px;
  flex-shrink: 0;
  overflow: hidden;
}

.pane-head {
  height: 48px;
  padding: 0 14px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  border-bottom: 1px solid var(--fm-border);
  font-size: 13px;
  font-weight: 600;
}

.env-item {
  padding: 11px 14px;
  border-bottom: 1px solid var(--fm-border);
  cursor: pointer;
  transition: background 0.14s;
}

.env-item:hover {
  background: var(--fm-surface-alt);
}

.env-item.active {
  background: var(--fm-primary-soft);
  box-shadow: inset 2px 0 0 var(--fm-primary);
}

.env-name {
  display: flex;
  align-items: center;
  gap: 7px;
}

.env-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--fm-border-strong);
  flex-shrink: 0;
}

.env-dot.on {
  background: var(--fm-success);
}

.env-text {
  font-size: 13px;
  font-weight: 500;
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.active-icon {
  color: var(--fm-success);
  font-size: 12px;
}

.env-op-row {
  display: flex;
  gap: 12px;
  margin-top: 5px;
  padding-left: 14px;
  font-size: 11px;
  opacity: 0;
  transition: opacity 0.14s;
}

.env-item:hover .env-op-row {
  opacity: 1;
}

.danger {
  color: var(--fm-danger);
}

.env-empty {
  padding: 34px 16px;
  text-align: center;
}

.env-empty-desc {
  font-size: 12px;
  color: var(--fm-muted);
  margin-bottom: 10px;
}

.var-pane {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
}

.pane-title {
  display: flex;
  align-items: center;
  gap: 8px;
}

.active-pill {
  font-size: 9px;
  font-weight: 500;
  color: var(--fm-success);
  background: var(--fm-success-soft);
  padding: 1px 8px;
  border-radius: 999px;
}

.prod-pill {
  font-size: 9px;
  font-weight: 500;
  color: var(--fm-danger);
  background: var(--fm-danger-soft);
  padding: 1px 6px;
  border-radius: 999px;
}

.pane-actions {
  display: flex;
  gap: 8px;
}

.var-body {
  padding: 16px;
  flex: 1;
}

.var-head,
.var-row {
  display: flex;
  align-items: center;
  gap: 10px;
}

.var-head {
  font-size: 11px;
  color: var(--fm-muted);
  padding: 0 2px 7px;
}

.var-row {
  margin-bottom: 8px;
}

.c-key {
  width: 32%;
}

.c-value {
  flex: 1;
}

.value-wrap {
  display: flex;
  align-items: center;
  gap: 8px;
}

.eye {
  display: inline-flex;
  align-items: center;
  font-size: 16px;
  color: var(--fm-muted);
  cursor: pointer;
  transition: color 0.14s;
}

.eye:hover {
  color: var(--fm-primary);
}

.c-secret {
  width: 48px;
  text-align: center;
}

.c-op {
  width: 32px;
  text-align: center;
  font-size: 11px;
  cursor: pointer;
}

.var-empty {
  padding: 60px 20px;
  text-align: center;
}

.var-empty-icon {
  width: 48px;
  height: 48px;
  margin: 0 auto 14px;
  border-radius: var(--fm-radius);
  background: var(--fm-surface-alt);
  color: var(--fm-muted);
  font-size: 20px;
  display: flex;
  align-items: center;
  justify-content: center;
}

.var-empty-title {
  font-size: 13px;
  font-weight: 600;
  color: var(--fm-text-2);
}

.var-empty-desc {
  max-width: 380px;
  margin: 6px auto 16px;
  font-size: 11px;
  line-height: 1.8;
  color: var(--fm-muted);
}

.tag {
  padding: 1px 6px;
  border-radius: var(--fm-radius-sm);
  background: var(--fm-primary-soft);
  color: var(--fm-primary);
  font-size: 10px;
}

.script-card,
.hint-card {
  margin-top: 16px;
  padding: 16px 20px;
}

.script-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 16px;
  margin-bottom: 10px;
}

.script-input {
  font-size: 12px;
  line-height: 1.7;
}

.hint-title {
  font-size: 12px;
  font-weight: 600;
  color: var(--fm-text-2);
  margin-bottom: 12px;
}

.script-head .hint-title {
  margin-bottom: 4px;
}

.hint-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 16px;
  flex-wrap: wrap;
  margin-bottom: 14px;
}

.hint-head .hint-title {
  margin-bottom: 0;
}

.hint-sub {
  font-size: 11.5px;
  color: var(--fm-muted);
  line-height: 1.7;
}

.hint-groups {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(260px, 1fr));
  gap: 18px 28px;
}

.hint-group {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.hint-group.wide {
  grid-column: 1 / -1;
}

.hint-group.wide .hint-code {
  margin-top: 0;
}

.hint-group-title {
  font-size: 12px;
  font-weight: 600;
  color: var(--fm-text-2);
  padding-bottom: 6px;
  border-bottom: 1px dashed var(--fm-border);
}

.hint-code {
  margin: 2px 0 0;
  padding: 8px 10px;
  background: var(--fm-code-bg);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-sm);
  font-size: 11px;
  line-height: 1.6;
  color: var(--fm-text-2);
  white-space: pre-wrap;
  word-break: break-all;
}

.hint-item {
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.hint-key {
  font-size: 11px;
  color: var(--fm-primary);
}

.hint-desc {
  font-size: 11px;
  color: var(--fm-muted);
}
</style>
