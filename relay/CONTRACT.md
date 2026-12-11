# relay 实现契约 v1

> 本文件是 `relay/` 并行开发的唯一接口约定。实现代码前先读本文与 `docs/distributed-relay-enterprise-plan.md` 的 §3、§4、附录 A/D。

## 0. 硬约束

- Python **3.9+**，只用标准库，不引入任何第三方包。
- 全异步：`asyncio`；禁止在事件循环里做阻塞 IO（SQLite 写入除外，量小且短）。
- 代码注释使用中文；命名使用英文。
- 所有消息为 UTF-8 JSON，一行一条（NDJSON），行尾 `\n`。
- 时间统一毫秒时间戳（`int(time.time() * 1000)`）。
- 测试用 `unittest`，不依赖 pytest；测试端口用 `127.0.0.1:0` 让系统分配。
- 测试允许关闭 TLS（仅回环），生产必须开启 TLS。

## 1. 目录与文件归属

| 归属 | 文件 |
| --- | --- |
| Agent A（核心） | `relay/__init__.py`、`relay/__main__.py`、`relay/config.py`、`relay/protocol.py`、`relay/auth.py`、`relay/store.py`、`relay/registry.py`、`relay/server.py`、`relay/tests/test_auth.py`、`test_protocol.py`、`test_store.py`、`test_registry.py`、`test_server.py` |
| Agent B（隧道/面板） | `relay/tunnel.py`、`relay/admin.py`、`relay/admin.html`、`relay/metrics.py`、`relay/audit.py`、`relay/tests/test_tunnel.py`、`test_admin.py` |
| Agent C（工具/部署/文档） | `tools/relay_probe.py`、`deploy/astroman-relay.service`、`deploy/Dockerfile`、`deploy/relay.example.json`、`docs/relay-deployment.md`、`docs/relay-protocol.md` |
| 集成 | 主流程统一接线与修复 |

不要修改归属之外的文件。`relay/tests/__init__.py` 由主流程创建。

## 2. 配置（JSON）

```json
{
  "relayId": "relay-01",
  "listen": { "control": "0.0.0.0:443", "tunnel": "0.0.0.0:8443", "admin": "127.0.0.1:9443" },
  "tls": { "enabled": true, "cert": "/app/astroman/relay.crt", "key": "/app/astroman/relay.key", "minVersion": "tls1.2" },
  "adminToken": "change-me-32-bytes",
  "dataDir": "/app/astroman/data",
  "limits": {
    "maxOnlineAgentsPerOrg": 200,
    "maxNodesPerJob": 16,
    "maxConcurrentJobsPerOrg": 20,
    "invitesPerMinutePerOrg": 60,
    "jobsPerDayPerOrg": 200,
    "tunnelPairTimeoutSec": 30,
    "tunnelIdleTimeoutSec": 45,
    "controlIdleTimeoutSec": 45,
    "maxLineBytes": 1048576,
    "tunnelBufferBytes": 262144,
    "enrollTicketTtlHours": 24,
    "tunnelTicketTtlSec": 60,
    "controlMessagesPerSec": 50,
    "maxConnections": 1000,
    "maxTunnels": 512,
    "maxAuthFailuresPerMinute": 10,
    "masterJobGraceSec": 90
  }
}
```

`config.py` 需提供：

```python
@dataclass
class Limits:
    max_online_agents_per_org: int = 200
    max_nodes_per_job: int = 16
    max_concurrent_jobs_per_org: int = 20
    invites_per_minute_per_org: int = 60
    jobs_per_day_per_org: int = 200
    tunnel_pair_timeout_sec: int = 30
    tunnel_idle_timeout_sec: int = 45
    control_idle_timeout_sec: int = 45
    max_line_bytes: int = 1048576
    tunnel_buffer_bytes: int = 262144
    enroll_ticket_ttl_hours: int = 24
    tunnel_ticket_ttl_sec: int = 60
    control_messages_per_sec: int = 50

@dataclass
class TlsConfig:
    enabled: bool = True
    cert: str = ""
    key: str = ""
    min_version: str = "tls1.2"

@dataclass
class Config:
    relay_id: str
    control_addr: str
    tunnel_addr: str
    admin_addr: str
    admin_token: str
    data_dir: str
    tls: TlsConfig
    limits: Limits

    @classmethod
    def load(cls, path: str) -> "Config": ...
    def validate(self) -> None: ...
    def ssl_context(self) -> Optional[ssl.SSLContext]: ...
    def print_fingerprint(self) -> str: ...
```

校验规则：

- `adminToken` 至少 16 字符；生产建议 32。
- `tls.enabled=false` 时，control/tunnel/admin 地址必须是 `127.0.0.1` 或 `localhost`，否则报错。
- 证书/私钥文件必须存在且匹配；`print_fingerprint` 输出 `SHA-256(SPKI)` 十六进制（可用 `ssl.PEM_cert_to_DER_cert` + `cryptography` 不可用，因此 MVP 允许输出证书 DER 的 SHA-256，并在文档中说明口径）。

> 说明：标准库没有直接解析 SPKI 的 API。MVP 用"证书 DER 的 SHA-256"作为指纹，文档明确口径；后续可替换为 SPKI 解析。

## 3. 协议工具（protocol.py）

常量：

```python
PROTOCOL_VERSION = 1
MAX_LINE_BYTES = 1MB（默认，可被 config 覆盖）
```

函数：

```python
def now_ms() -> int
def new_id(prefix: str = "") -> str
async def read_message(reader, max_bytes: int) -> dict   # 超限抛 ProtocolError
async def write_message(writer, message: dict) -> None    # 自动补 \n + drain
def error(req_id, code, message, retryable=False) -> dict
def ok(req_id, message_type, payload=None) -> dict
```

异常：

```python
class ProtocolError(Exception):
    code: str
```

## 4. 认证（auth.py）

```python
def derive_org(org_key: bytes) -> tuple[str, bytes]   # (org_id, org_auth)
def org_id_from_key(org_key_text: str) -> str
def hash_secret(secret: bytes, salt: Optional[bytes] = None) -> tuple[bytes, bytes]
def verify_secret(secret: bytes, expected_hash: bytes, salt: bytes) -> bool
def new_token(nbytes: int = 32) -> str                 # urlsafe
def sha256_hex(data: bytes) -> str
def token_hash(token: str) -> bytes                    # sha256(token.encode())
def constant_time_eq(a: bytes, b: bytes) -> bool
```

- `org_id`：标准库无 HKDF，用 `hmac.new(b"astroman-org-id", org_key, sha256).digest()[:16]`，输出 **32 字符小写 hex**。
- `org_auth`：`hmac.new(b"astroman-org-auth", org_key, sha256).digest()`。
- 口令哈希：`hashlib.pbkdf2_hmac("sha256", secret, salt, 310000)`；salt 16 字节随机。
- 登记票据明文格式为 `<ticketId>.<secret>`，relay 只存 `sha256(明文)`；消费时必须校验 `ticketId` 与 `secret` 同时匹配。

## 5. 存储（store.py）

```python
class Store:
    def __init__(self, data_dir: str): ...
    def close(self) -> None

    # org
    def upsert_org(self, org_id: str, auth_hash: bytes, salt: bytes, master_name: str) -> None
    def get_org(self, org_id: str) -> Optional[dict]
    def set_org_status(self, org_id: str, status: str) -> None
    def update_org_auth(self, org_id: str, auth_hash: bytes, salt: bytes) -> None

    # 登记票据
    def create_tickets(self, org_id: str, count: int, ttl_sec: int, max_uses: int) -> list[dict]
    def list_tickets(self, org_id: str) -> list[dict]
    def consume_ticket(self, ticket_id: str, org_id: str) -> dict   # 抛 ValueError
    def revoke_ticket(self, ticket_id: str, org_id: str) -> None

    # 设备
    def upsert_device(self, org_id: str, device_id: str, token_hash: bytes,
                      name: str, labels: list[str], os_name: str, arch: str,
                      cores: int, mem_gb: float, budget: int) -> None
    def get_device(self, org_id: str, device_id: str) -> Optional[dict]
    def set_device_status(self, org_id: str, device_id: str, status: str) -> None
    def list_devices(self, org_id: str) -> list[dict]

    # 任务 / 邀请
    def create_job(self, job_id: str, org_id: str, token_hash: bytes, summary: dict) -> None
    def get_job(self, job_id: str) -> Optional[dict]
    def close_job(self, job_id: str) -> None
    def create_invite(self, invite_id: str, job_id: str, org_id: str, device_id: str, expires_at: int) -> None
    def update_invite(self, invite_id: str, status: str) -> None
    def list_invites(self, job_id: str) -> list[dict]

    # 审计
    def audit(self, kind: str, org_id: Optional[str] = None, device_id: Optional[str] = None,
              job_id: Optional[str] = None, detail: Optional[dict] = None) -> None
    def list_audit(self, limit: int = 200) -> list[dict]
```

- SQLite：`check_same_thread=False`，`threading.RLock` 保护；`PRAGMA journal_mode=WAL`。
- 存储 DDL 见企业方案附录 D，必须包含 `enroll_tickets`。
- 所有 token 只存 `sha256`。

## 6. 注册表（registry.py）

```python
@dataclass
class DeviceConn:
    conn_id: str
    org_id: str
    device_id: str
    writer: asyncio.StreamWriter
    state: str = "idle"
    allow_invite: bool = True
    current_job_id: Optional[str] = None
    host: Optional[dict] = None
    last_seen: int = 0
    rtt_ms: Optional[int] = None

class DeviceRegistry:
    def register(self, conn: DeviceConn) -> None
    def unregister(self, conn_id: str) -> None
    def heartbeat(self, device_id: str, payload: dict) -> None
    def snapshot(self, org_id: str) -> list[dict]
    def get(self, org_id: str, device_id: str) -> Optional[DeviceConn]
    def mark_offline(self, ttl_ms: int = 10_000) -> list[str]
    def count(self) -> int
    async def send_event(self, org_id: str, device_id: str, event: dict) -> bool

class InviteManager:
    def __init__(self, store: Store, registry: DeviceRegistry, metrics=None, audit=None): ...
    async def create(self, job_id: str, org_id: str, device_ids: list[str], payload: dict) -> list[dict]
    async def respond(self, invite_id: str, org_id: str, device_id: str, accept: bool) -> dict
    async def cancel_job(self, job_id: str) -> None
    def expire(self) -> list[str]

class JobManager:
    def __init__(self, store: Store, limits: Limits): ...
    def create(self, org_id: str, summary: dict) -> tuple[str, str]   # (job_id, job_token)
    def close(self, job_id: str) -> None
    def get(self, job_id: str) -> Optional[dict]
```

## 7. 服务器（server.py）

```python
class RelayServer:
    def __init__(self, config: Config, store: Store, registry: DeviceRegistry,
                 invites: InviteManager, jobs: JobManager,
                 tunnel_manager=None, admin_server=None, metrics=None, audit=None): ...
    async def start(self) -> None
    async def stop(self) -> None
    def bound_ports(self) -> dict
```

职责：

- 控制面：`asyncio.start_server(self._handle_control, host, port, ssl=ctx)`。
- 隧道面：`asyncio.start_server(self._handle_tunnel, host, port, ssl=ctx)`；把连接交给 `tunnel_manager.attach(...)`。
- `hello` 10 秒超时；控制空闲 45 秒；单行上限；单连接 50 条/秒（可用简单令牌桶）。
- 命令分发：`org.register`、`org.ticket.create`、`org.ticket.list`、`org.ticket.revoke`、`agent.enroll`、`agents.list`、`job.create`、`job.invite`、`job.cancel_invites`、`job.resume`、`job.close`、`invite.respond`、`agent.heartbeat`、`ping`。
- master 连接按 `org_id` 注册，用于推送 `master.events`。
- agent 连接按 `device_id` 注册，用于推送 `agent.events`。
- 所有请求带 `reqId`；响应带同一 `reqId`。
- reqId 幂等缓存**按连接隔离**（key = connId + reqId），避免把 A 组织的响应回放给 B 组织。
- 未识别消息返回 `error`，不崩溃。

**测试替身**：`RelayServer` 不直接 import `tunnel.py/admin.py`；通过构造参数注入。`test_server.py` 用 fake tunnel/admin。

## 8. 隧道（tunnel.py，Agent B）

```python
class TunnelManager:
    def __init__(self, pair_timeout_sec=30, idle_timeout_sec=45,
                 buffer_bytes=262144, metrics=None, audit=None): ...
    async def issue(self, tunnel_id: str, ttl_sec: int = 60) -> dict
    # 返回 {"master": "<ticket>", "agent": "<ticket>", "expiresAt": ms}
    async def attach(self, tunnel_id: str, role: str, ticket: str,
                     reader: asyncio.StreamReader, writer: asyncio.StreamWriter) -> bool
    def close(self, tunnel_id: str) -> None
    def count(self) -> int
    async def drain(self) -> None
```

- 两侧到齐后启动 `_splice`：双向 `read(65536)` → `write` → `drain`；任一侧关闭则关闭双方。
- ticket 一次性、`hmac.compare_digest`；过期拒绝。
- 握手头之后不要发送空行；实现读到 `role/tunnel/ticket` 三字段即结束，未被读取的空行会被拼进隧道成为脏数据。
- 配对超时关闭；空闲超时关闭。
- 可选调用 `metrics.inc/set` 与 `audit.write`（用 `getattr` 容错）。

## 9. 管理面板（admin.py，Agent B）

```python
class AdminServer:
    def __init__(self, addr: str, token: str, provider, tls: Optional[ssl.SSLContext] = None): ...
    def start(self) -> None
    def stop(self) -> None
```

- `provider` 提供：`overview()`、`orgs()`、`devices()`、`jobs()`、`audit(limit)`、`metrics_snapshot()`、`kill_job(job_id)`、`revoke_org(org_id)`、`offline_device(device_id)`。
- 路由：`GET /`（admin.html）、`GET /healthz`（免鉴权）、`GET /api/overview|orgs|devices|jobs|audit|metrics`、`POST /api/jobs/{id}/kill`、`/api/orgs/{id}/revoke`、`/api/devices/{id}/offline`。
- 鉴权：`Authorization: Bearer <token>`，常量时间比较；失败 401。
- 只读页面 + 破坏性操作二次确认（前端）。

## 10. 指标与审计（Agent B）

```python
class Metrics:
    def inc(self, name: str, value: int = 1, **labels) -> None
    def set(self, name: str, value, **labels) -> None
    def snapshot(self) -> dict

class AuditLog:
    def __init__(self, store: Store): ...
    def write(self, kind: str, org_id=None, device_id=None, job_id=None, detail=None) -> None
    def list(self, limit: int = 200) -> list[dict]
```

## 11. 测试约定

- 每个模块至少 3 个用例：正常、边界、错误。
- `test_server.py`：启动服务（TLS 关闭、回环）→ `org.register` → `org.ticket.create` → `agent.enroll` → `agent.heartbeat` → `agents.list`，断言设备出现。
- `test_tunnel.py`：两侧 attach → 互相收发字节 → 关闭。
- `test_admin.py`：启动面板 → 无 token 401 → 有 token 200。
- 运行：`python3 -m unittest discover -s relay/tests -v`。

## 12. 验收

- `python3 -m compileall relay tools` 通过。
- `python3 -m unittest discover -s relay/tests -v` 全绿。
- `tools/relay_probe.py --help` 可运行。
- 文档包含：部署、证书、端口、systemd、Docker、故障排查。
