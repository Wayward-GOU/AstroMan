"""relay 控制面（443）与隧道面（8443）服务器。

控制面：TLS + NDJSON，负责 hello/welcome、命令分发、事件推送与幂等缓存。
隧道面：只解析握手头，然后把连接交给注入的 tunnel_manager
（本模块不 import relay.tunnel / admin / metrics / audit，全部通过构造参数注入）。
"""

import asyncio
import contextlib
import hashlib
import logging
import secrets
from typing import Any, Dict, List, Optional, Set

from . import protocol
from .auth import (
    hash_secret,
    new_token,
    parse_secret_text,
    token_hash,
    verify_secret,
)
from .config import Config, format_peer, parse_addr
from .hoststats import HostStats
from .registry import DeviceConn, DeviceRegistry, InviteManager, JobManager
from .store import (
    AUDIT_RETENTION_DAYS,
    INVITE_RETENTION_DAYS,
    JOB_RETENTION_DAYS,
    Store,
    now_ms,
)

logger = logging.getLogger("relay.server")

# master 令牌有效期 12 小时（内存持有，relay 重启后靠 org.register 重建）
MASTER_TOKEN_TTL_MS = 12 * 3600 * 1000
# 设备令牌有效期 30 天（只用于回执展示，实际以落库 token 为准）
DEVICE_TOKEN_TTL_MS = 30 * 24 * 3600 * 1000
# 设备心跳 TTL
OFFLINE_TTL_MS = 10_000
# 心跳落库节流
HEARTBEAT_PERSIST_MS = 10_000
# 单次生成票据数量上限
MAX_TICKETS_PER_REQUEST = 64
# 同一 (任务, 设备) 隧道断线后最多自动续传次数
MAX_AUTO_RESUME = 3
# 面板趋势：采样间隔与保留窗口（内存环形缓冲，不落库）
HISTORY_SAMPLE_INTERVAL_MS = 5_000
HISTORY_WINDOW_MS = 15 * 60 * 1000
# 概览告警阈值：超过即在面板首屏给出告警条
HOST_CPU_ALERT_PCT = 90.0
HOST_MEM_ALERT_PCT = 90.0
HOST_DISK_ALERT_PCT = 85.0
# 面板票据页单次最多返回的票据数（按签发时间倒序）
MAX_ADMIN_TICKETS = 500


def _text(value: Any, default: str = "") -> str:
    if value is None:
        return default
    return str(value)


def _int(value: Any, default: int = 0) -> int:
    try:
        return int(value)
    except (TypeError, ValueError):
        return default


def _float(value: Any, default: float = 0.0) -> float:
    try:
        return float(value)
    except (TypeError, ValueError):
        return default


def _bool(value: Any, default: bool = False) -> bool:
    if value is None:
        return default
    if isinstance(value, str):
        return value.strip().lower() in ("1", "true", "yes", "on")
    return bool(value)


class _ControlConn:
    """一条控制连接。"""

    def __init__(self, conn_id: str, reader: Any, writer: Any, peer: Any, per_sec: int = 50) -> None:
        self.conn_id = conn_id
        self.reader = reader
        self.writer = writer
        self.peer = format_peer(peer)
        self.role = ""
        self.org_id = ""
        self.device_id = ""
        self.limiter = protocol.RateLimiter(per_sec)
        self.closed = False
        self.last_persist_ms = 0
        # 连接建立时间：面板组织页展示主控连接来源与在线时长
        self.since_ms = now_ms()
        # org.rotate 后要求重新 org.register，避免旧连接继续保留 master 权限
        self.requires_reregister = False

    async def send(self, message: dict) -> bool:
        """发送一条消息；失败返回 False 并标记连接不可用。"""
        if self.closed:
            return False
        try:
            await protocol.write_message(self.writer, message)
            return True
        except (ConnectionError, OSError, RuntimeError):
            self.closed = True
            return False

    def close(self) -> None:
        self.closed = True
        with contextlib.suppress(Exception):
            self.writer.close()


class RelayServer:
    """控制面 + 隧道面的编排者。"""

    def __init__(
        self,
        config: Config,
        store: Store,
        registry: DeviceRegistry,
        invites: InviteManager,
        jobs: JobManager,
        tunnel_manager: Any = None,
        admin_server: Any = None,
        metrics: Any = None,
        audit: Any = None,
    ) -> None:
        self.config = config
        self.store = store
        self.registry = registry
        self.invites = invites
        # 注意：任务管理器存私有命名的属性，避免与面板 provider 的 jobs() 方法重名
        # （同名会让 /api/jobs 拿到管理器实例而不是方法，面板任务页永远为空）
        self.job_manager = jobs
        self.tunnel_manager = tunnel_manager
        self.admin_server = admin_server
        self.metrics = metrics
        # 注意：审计对象存私有属性，避免与面板 provider 的 audit() 方法重名
        self._audit = audit

        self._servers = {}  # type: Dict[str, Any]
        self._conns = {}  # type: Dict[str, _ControlConn]
        self._masters = {}  # type: Dict[str, Dict[str, _ControlConn]]
        self._master_tokens = {}  # type: Dict[bytes, dict]
        self._job_tunnels = {}  # type: Dict[str, Set[str]]
        # tunnel_id → device_id：吊销设备或组织时据此关闭隧道
        self._tunnel_devices = {}  # type: Dict[str, str]
        # 隧道断线自动续传：记录上次看到的隧道状态与每 (任务, 设备) 已续传次数
        self._tunnel_states = {}  # type: Dict[str, str]
        self._resume_counts = {}  # type: Dict[tuple, int]
        self._resume_tasks = set()  # type: Set[Any]
        # 自动续传签出的隧道：未接通时多为任务已结束，不再当成加入失败提示
        self._auto_tunnels = set()  # type: Set[str]
        self._auth_failures = {}  # type: Dict[str, List[int]]
        # 新建组织的来源限速窗口：匿名建组织昂贵，不能无限调用
        self._org_creates = {}  # type: Dict[str, List[int]]
        self._tunnel_conns = 0
        self._req_cache = protocol.RequestCache(ttl_sec=protocol.REQ_CACHE_TTL_SEC)
        # 任务 TTL 清理节流：每 60 秒最多扫一次
        self._last_job_sweep = 0
        # 历史数据保留清理节流：每小时最多扫一次
        self._last_retention_sweep = 0
        # org_id → 最后一个 master 控制连接断开的时间（宽限期后回收任务）
        self._master_offline_at = {}  # type: Dict[str, int]
        self._janitor_task = None  # type: Optional[asyncio.Task]
        self._stopping = False
        # 面板短时趋势：每 5 秒一个采样点，保留 15 分钟（180 点），只存内存
        self._history = []  # type: List[dict]
        self._last_sample_at = 0
        self._started_at = now_ms()
        # 面板概览的主机自监控：CPU / 内存 / 网卡速率 / 数据目录磁盘（非 Linux 返回空值）
        self._host_stats = HostStats(disk_path=config.data_dir)
        # 事件循环引用：管理面板在独立线程里把破坏性操作调度回来执行
        self._loop = None  # type: Optional[asyncio.AbstractEventLoop]
        self._handlers = {
            "hello": self._cmd_hello,
            "org.register": self._cmd_org_register,
            "org.ticket.create": self._cmd_org_ticket_create,
            "org.ticket.list": self._cmd_org_ticket_list,
            "org.ticket.revoke": self._cmd_org_ticket_revoke,
            "org.rotate": self._cmd_org_rotate,
            "device.revoke": self._cmd_device_revoke,
            "org.kill": self._cmd_org_kill,
            "agent.enroll": self._cmd_agent_enroll,
            "agent.heartbeat": self._cmd_agent_heartbeat,
            "agents.list": self._cmd_agents_list,
            "job.create": self._cmd_job_create,
            "job.code.create": self._cmd_job_code_create,
            "job.code.revoke": self._cmd_job_code_revoke,
            "agent.claimJob": self._cmd_agent_claim_job,
            "job.invite": self._cmd_job_invite,
            "job.cancel_invites": self._cmd_job_cancel_invites,
            "job.resume": self._cmd_job_resume,
            "job.close": self._cmd_job_close,
            "invite.respond": self._cmd_invite_respond,
            "ping": self._cmd_ping,
        }

    # ------------------------------------------------------------------
    # 生命周期
    # ------------------------------------------------------------------

    async def start(self) -> None:
        """校验配置并启动控制面/隧道面（以及注入的面板）。"""
        self.config.validate()
        self._loop = asyncio.get_running_loop()
        # relay 重启后旧连接与隧道已全部丢失，遗留 open 任务无法继续，直接关闭释放配额
        for job in self.store.expire_open_jobs(now_ms() + 1):
            await self.invites.cancel_job(job["jobId"])
            self._cleanup_job_extras(job["orgId"], job["jobId"])
            self._write_audit(
                "job.closed",
                org_id=job["orgId"],
                job_id=job["jobId"],
                detail={"reason": "relay_restart"},
            )
        for invite in self.store.cancel_pending_invites():
            self._write_audit(
                "invite.cancelled",
                org_id=invite["orgId"],
                device_id=invite["deviceId"],
                job_id=invite["jobId"],
                detail={"inviteId": invite["inviteId"], "reason": "relay_restart"},
            )
        self._stopping = False
        context = self.config.ssl_context()
        extra = {}
        if context is not None:
            extra["ssl"] = context
            extra["ssl_handshake_timeout"] = 10.0
        read_limit = self.config.limits.max_line_bytes + 4096

        control_host, control_port = parse_addr(self.config.control_addr)
        self._servers["control"] = await asyncio.start_server(
            self._handle_control, control_host, control_port, limit=read_limit, **extra
        )
        tunnel_host, tunnel_port = parse_addr(self.config.tunnel_addr)
        self._servers["tunnel"] = await asyncio.start_server(
            self._handle_tunnel, tunnel_host, tunnel_port, limit=read_limit, **extra
        )
        if self.admin_server is not None:
            with contextlib.suppress(Exception):
                self.admin_server.start()
        self._janitor_task = asyncio.create_task(self._janitor_loop())
        ports = self.bound_ports()
        logger.info(
            "relay 已监听 relayId=%s ports=%s tls=%s",
            self.config.relay_id,
            ports,
            self.config.tls.enabled,
        )

    async def stop(self) -> None:
        """优雅退出：广播 draining → 停止监听 → 关闭连接 → 等待 handler 退出。"""
        self._stopping = True
        await self._broadcast_draining()
        # 1) 不再接受新连接
        for server in self._servers.values():
            server.close()
        # 2) 主动关闭全部控制连接，促使 handler 尽快退出（Python 3.12 的
        #    Server.wait_closed() 会等待所有活动连接结束，必须先关连接）
        for conn in list(self._conns.values()):
            conn.close()
        for group in list(self._masters.values()):
            for conn in list(group.values()):
                conn.close()
        for conn in self.registry.all():
            with contextlib.suppress(Exception):
                conn.writer.close()
        # 3) 等待监听器真正关闭
        for server in list(self._servers.values()):
            with contextlib.suppress(Exception):
                await asyncio.wait_for(server.wait_closed(), timeout=5.0)
        self._servers.clear()
        self._conns.clear()
        self._masters.clear()
        # 4) 收尾
        if self._janitor_task is not None:
            self._janitor_task.cancel()
            with contextlib.suppress(asyncio.CancelledError, Exception):
                await self._janitor_task
            self._janitor_task = None
        if self.admin_server is not None:
            with contextlib.suppress(Exception):
                self.admin_server.stop()
        # 面板已停，异步动作不再有调度入口
        self._loop = None
        drain = getattr(self.tunnel_manager, "drain", None)
        if drain is not None:
            with contextlib.suppress(Exception):
                result = drain()
                if asyncio.iscoroutine(result):
                    await result
        self._job_tunnels.clear()
        self._tunnel_devices.clear()
        self._tunnel_states.clear()
        self._resume_counts.clear()
        self._master_offline_at.clear()

    @property
    def loop(self) -> Optional[asyncio.AbstractEventLoop]:
        """管理面板线程用它把 provider 的 ``async def`` 动作调度回事件循环。"""
        loop = self._loop
        return loop if loop is not None and loop.is_running() else None

    def bound_ports(self) -> dict:
        """返回实际监听端口，便于测试用 127.0.0.1:0 取真实端口。"""
        ports = {}
        for name in ("control", "tunnel"):
            server = self._servers.get(name)
            if server is None or not server.sockets:
                continue
            with contextlib.suppress(Exception):
                ports[name] = server.sockets[0].getsockname()[1]
        if self.admin_server is not None:
            for attr in ("bound_port", "port"):
                port = getattr(self.admin_server, attr, None)
                if isinstance(port, int) and port > 0:
                    ports["admin"] = port
                    break
        return ports

    # ------------------------------------------------------------------
    # 控制面
    # ------------------------------------------------------------------

    async def _handle_control(self, reader: Any, writer: Any) -> None:
        if len(self._conns) >= self.config.limits.max_connections:
            self._inc("relay_connections_rejected_total")
            logger.warning("控制连接数已达上限 %d，拒绝新连接", self.config.limits.max_connections)
            with contextlib.suppress(Exception):
                writer.close()
                await writer.wait_closed()
            return
        peer = writer.get_extra_info("peername")
        conn = _ControlConn(
            protocol.new_id("c"),
            reader,
            writer,
            peer,
            per_sec=self.config.limits.control_messages_per_sec,
        )
        self._conns[conn.conn_id] = conn
        self._inc("relay_connections_active", set_value=self.registry.count() + 1)
        try:
            await self._control_session(conn)
        except asyncio.CancelledError:
            raise
        except Exception:
            logger.exception("控制连接异常 conn=%s peer=%s", conn.conn_id, conn.peer)
        finally:
            await self._cleanup_control(conn)
            self._conns.pop(conn.conn_id, None)
            with contextlib.suppress(Exception):
                writer.close()
                await writer.wait_closed()

    async def _control_session(self, conn: _ControlConn) -> None:
        hello = await self._read_hello(conn)
        if hello is None:
            return
        if not await conn.send(self._welcome()):
            return
        logger.info("控制连接就绪 conn=%s role=%s org=%s device=%s",
                    conn.conn_id, conn.role, conn.org_id, conn.device_id)

        idle = float(self.config.limits.control_idle_timeout_sec)
        while not self._stopping:
            try:
                message = await asyncio.wait_for(
                    protocol.read_message(conn.reader, self.config.limits.max_line_bytes),
                    timeout=idle,
                )
            except asyncio.TimeoutError:
                await conn.send(protocol.error(None, protocol.CODE_TIMEOUT, "控制连接空闲超时", retryable=True))
                return
            except protocol.ProtocolError as exc:
                await conn.send(protocol.error(None, exc.code, exc.message, exc.retryable))
                return
            if message is None:
                return
            if not conn.limiter.allow():
                self._inc("relay_control_ratelimited_total")
                await conn.send(
                    protocol.error(
                        message.get("reqId"), protocol.CODE_LIMIT, "控制消息频率超过上限", retryable=True
                    )
                )
                continue
            await self._dispatch(conn, message)

    async def _read_hello(self, conn: _ControlConn) -> Optional[dict]:
        """读取首条 hello 并完成身份绑定；失败返回 None。"""
        try:
            message = await asyncio.wait_for(
                protocol.read_message(conn.reader, self.config.limits.max_line_bytes),
                timeout=protocol.HELLO_TIMEOUT_SEC,
            )
        except asyncio.TimeoutError:
            await conn.send(protocol.error(None, protocol.CODE_TIMEOUT, "等待 hello 超时"))
            return None
        except protocol.ProtocolError as exc:
            await conn.send(protocol.error(None, exc.code, exc.message, exc.retryable))
            return None
        if message is None:
            return None
        if message.get("type") != "hello":
            await conn.send(protocol.error(message.get("reqId"), protocol.CODE_VERSION, "首条消息必须是 hello"))
            return None
        try:
            self._apply_hello(conn, message)
        except protocol.ProtocolError as exc:
            await conn.send(protocol.error(message.get("reqId"), exc.code, exc.message, exc.retryable))
            return None
        return message

    def _apply_hello(self, conn: _ControlConn, message: dict) -> None:
        """校验协议版本与身份，绑定连接。"""
        version = _int(message.get("v"), 0)
        if version != protocol.PROTOCOL_VERSION:
            raise protocol.ProtocolError(
                protocol.CODE_VERSION,
                "协议版本不兼容（服务端 v%d）" % protocol.PROTOCOL_VERSION,
                retryable=False,
            )
        role = _text(message.get("role")).strip()
        if role not in ("master", "agent"):
            raise protocol.ProtocolError(protocol.CODE_AUTH, "role 必须是 master 或 agent")
        conn.role = role
        token = _text(message.get("token")).strip()
        org_id = _text(message.get("orgId")).strip()
        if role == "master":
            if token:
                self._bind_master_token(conn, token, org_id)
        else:
            if token:
                self._bind_agent_token(conn, token)

    def _bind_master_token(self, conn: _ControlConn, token: str, org_id: str) -> None:
        record = self._master_tokens.get(token_hash(token))
        if record is None:
            self._auth_failed(conn)
            raise protocol.ProtocolError(protocol.CODE_AUTH, "master 令牌无效")
        if record["expiresAt"] <= now_ms():
            self._master_tokens.pop(token_hash(token), None)
            self._auth_failed(conn)
            raise protocol.ProtocolError(protocol.CODE_AUTH, "master 令牌已过期")
        if org_id and org_id != record["orgId"]:
            self._auth_failed(conn)
            raise protocol.ProtocolError(protocol.CODE_AUTH, "组织与令牌不匹配")
        org = self.store.get_org(record["orgId"])
        if org is None:
            self._auth_failed(conn)
            raise protocol.ProtocolError(protocol.CODE_AUTH, "组织不存在")
        if org["status"] != "active":
            raise protocol.ProtocolError(protocol.CODE_ORG_DISABLED, "组织已被停用")
        conn.org_id = record["orgId"]
        self._register_master(conn)

    def _bind_agent_token(self, conn: _ControlConn, token: str) -> None:
        device = self.store.find_device_by_token(token_hash(token))
        if device is None:
            self._auth_failed(conn)
            raise protocol.ProtocolError(protocol.CODE_AUTH, "设备令牌无效")
        if device["status"] != "active":
            self._auth_failed(conn)
            raise protocol.ProtocolError(protocol.CODE_AUTH, "设备已被吊销")
        org = self.store.get_org(device["orgId"])
        if org is None:
            self._auth_failed(conn)
            raise protocol.ProtocolError(protocol.CODE_AUTH, "组织不存在")
        if org["status"] != "active":
            raise protocol.ProtocolError(protocol.CODE_ORG_DISABLED, "组织已被停用")
        self._bind_device(conn, device["orgId"], device["deviceId"])

    def _bind_device(self, conn: _ControlConn, org_id: str, device_id: str) -> None:
        """把控制连接注册为在线设备连接（同 device 顶替旧连接）。"""
        conn.org_id = org_id
        conn.device_id = device_id
        previous = self.registry.get(org_id, device_id)
        if previous is not None and previous.conn_id != conn.conn_id:
            # 新连接顶替旧连接：旧连接的清理由它自己的 finally 完成
            with contextlib.suppress(Exception):
                previous.writer.close()
        self.registry.register(
            DeviceConn(
                conn_id=conn.conn_id,
                org_id=org_id,
                device_id=device_id,
                writer=conn.writer,
                state="idle",
                allow_invite=True,
                last_seen=now_ms(),
            )
        )
        conn.last_persist_ms = now_ms()
        self._write_audit("device.online", org_id=org_id, device_id=device_id, detail={"peer": conn.peer})
        self._inc("relay_agents_online")

    def _prune_master_tokens(self) -> None:
        """清理过期的 master 令牌（内存表）。"""
        at = now_ms()
        for key in [k for k, v in self._master_tokens.items() if v.get("expiresAt", 0) <= at]:
            self._master_tokens.pop(key, None)

    def _welcome(self) -> dict:
        limits = self.config.limits
        return {
            "type": "welcome",
            "v": protocol.PROTOCOL_VERSION,
            "relayId": self.config.relay_id,
            "serverTime": now_ms(),
            # 隧道面端口：客户端未显式配置时可直接采用，避免加入串里的端口与服务端不一致
            "tunnelPort": parse_addr(self.config.tunnel_addr)[1],
            "limits": {
                "maxNodesPerJob": limits.max_nodes_per_job,
                "maxOnlineAgentsPerOrg": limits.max_online_agents_per_org,
                "maxConcurrentJobsPerOrg": limits.max_concurrent_jobs_per_org,
                "controlMessagesPerSec": limits.control_messages_per_sec,
                "tunnelTicketTtlSec": limits.tunnel_ticket_ttl_sec,
            },
        }

    async def _cleanup_control(self, conn: _ControlConn) -> None:
        group = self._masters.get(conn.org_id)
        if group is not None:
            group.pop(conn.conn_id, None)
            if not group:
                self._masters.pop(conn.org_id, None)
                # 最后一个 master 断开：记录时间，宽限期后回收该组织任务
                if conn.role == "master" and conn.org_id:
                    self._master_offline_at.setdefault(conn.org_id, now_ms())
        removed = self.registry.unregister(conn.conn_id)
        if removed is None:
            return
        if self.registry.get(removed.org_id, removed.device_id) is not None:
            # 已被新连接顶替，不上报离线
            return
        self._write_audit("device.offline", org_id=removed.org_id, device_id=removed.device_id)
        self._inc("relay_agents_offline")
        await self._notify_masters(
            removed.org_id,
            {"type": "master.events", "event": "deviceOffline", "deviceId": removed.device_id, "ts": now_ms()},
        )

    # ------------------------------------------------------------------
    # 分发
    # ------------------------------------------------------------------

    async def _dispatch(self, conn: _ControlConn, message: dict) -> None:
        message_type = _text(message.get("type")).strip()
        req_id = message.get("reqId")
        if req_id is not None and not isinstance(req_id, str):
            req_id = str(req_id)
        # 幂等缓存按连接隔离：不同组织/不同连接使用相同 reqId 不能互相回放响应
        cache_key = "%s\x00%s" % (conn.conn_id, req_id) if req_id else ""
        if cache_key:
            cached = self._req_cache.get(cache_key)
            if cached is not None:
                await conn.send(cached)
                return

        handler = self._handlers.get(message_type)
        if handler is None:
            response = protocol.error(
                req_id, protocol.CODE_NOT_FOUND, "未识别的消息类型: %s" % (message_type or "<空>")
            )
        else:
            try:
                response = await handler(conn, message)
            except protocol.ProtocolError as exc:
                response = protocol.error(req_id, exc.code, exc.message, exc.retryable)
            except ValueError as exc:
                response = protocol.error(req_id, protocol.CODE_NOT_FOUND, str(exc))
            except Exception:
                logger.exception("处理消息失败 type=%s conn=%s", message_type, conn.conn_id)
                response = protocol.error(req_id, protocol.CODE_INTERNAL, "内部错误", retryable=True)
        if response is None:
            return
        if cache_key:
            self._req_cache.put(cache_key, response)
        await conn.send(response)

    # ---- 身份校验 ----

    def _require_master(self, conn: _ControlConn) -> dict:
        if conn.requires_reregister:
            raise protocol.ProtocolError(
                protocol.CODE_AUTH, "组织认证值已轮换，请重新 org.register"
            )
        if conn.role != "master" or not conn.org_id:
            raise protocol.ProtocolError(protocol.CODE_AUTH, "该命令需要 master 身份")
        org = self.store.get_org(conn.org_id)
        if org is None:
            raise protocol.ProtocolError(protocol.CODE_AUTH, "组织不存在")
        if org["status"] != "active":
            raise protocol.ProtocolError(protocol.CODE_ORG_DISABLED, "组织已被停用")
        return org

    def _auth_ip(self, conn: _ControlConn) -> str:
        peer = conn.peer or "unknown"
        return peer.rsplit(":", 1)[0] if ":" in peer else peer

    def _auth_guard(self, conn: _ControlConn) -> None:
        """同一来源一分钟内认证失败过多时直接拒绝，防暴力枚举。"""
        now = now_ms()
        key = self._auth_ip(conn)
        hits = [stamp for stamp in self._auth_failures.get(key, []) if now - stamp <= 60_000]
        self._auth_failures[key] = hits
        if len(hits) >= self.config.limits.max_auth_failures_per_minute:
            self._inc("relay_auth_ratelimited_total")
            raise protocol.ProtocolError(
                protocol.CODE_LIMIT, "认证失败次数过多，请稍后再试", retryable=True
            )

    def _guard_org_create(self, conn: _ControlConn) -> None:
        """同一来源新建组织的频率限制：PBKDF2 与落库都很贵，不能匿名无限调用。"""
        now = now_ms()
        key = self._auth_ip(conn)
        hits = [stamp for stamp in self._org_creates.get(key, []) if now - stamp <= 60_000]
        self._org_creates[key] = hits
        if len(hits) >= self.config.limits.max_org_creates_per_minute:
            self._inc("relay_org_create_ratelimited_total")
            raise protocol.ProtocolError(
                protocol.CODE_LIMIT, "新建组织过于频繁，请稍后再试", retryable=True
            )
        hits.append(now)

    def _auth_failed(self, conn: _ControlConn) -> None:
        key = self._auth_ip(conn)
        self._auth_failures.setdefault(key, []).append(now_ms())
        # 只保留最近一分钟，长期运行不会无限增长
        cutoff = now_ms() - 60_000
        self._auth_failures[key] = [
            stamp for stamp in self._auth_failures[key] if stamp >= cutoff
        ]

    def _require_agent(self, conn: _ControlConn) -> None:
        if conn.role != "agent" or not conn.org_id or not conn.device_id:
            raise protocol.ProtocolError(protocol.CODE_AUTH, "该命令需要已登记的 agent 身份")

    def _require_job(self, conn: _ControlConn, job_id: str) -> dict:
        job = self.job_manager.get(job_id)
        if job is None or job["orgId"] != conn.org_id:
            raise protocol.ProtocolError(protocol.CODE_NOT_FOUND, "任务不存在")
        return job

    # ---- hello ----

    async def _cmd_hello(self, conn: _ControlConn, message: dict) -> Optional[dict]:
        """允许客户端在 enroll 之后带 token 重新 hello 完成绑定。"""
        self._apply_hello(conn, message)
        return self._welcome()

    # ---- 组织 ----

    async def _cmd_org_register(self, conn: _ControlConn, message: dict) -> Optional[dict]:
        self._auth_guard(conn)
        org_id = _text(message.get("orgId")).strip()
        auth_text = _text(message.get("orgAuth")).strip()
        master_name = _text(message.get("masterName"), "master")[:128]
        if not org_id or not auth_text:
            raise protocol.ProtocolError(protocol.CODE_AUTH, "orgId 与 orgAuth 不能为空")
        try:
            org_auth = parse_secret_text(auth_text)
        except ValueError:
            raise protocol.ProtocolError(protocol.CODE_AUTH, "orgAuth 编码非法")

        org = self.store.get_org(org_id)
        created = False
        if org is None:
            # 匿名即可建组织：PBKDF2（数十万次迭代）放线程池，并按来源限速，
            # 避免少量连接就把事件循环与磁盘打满
            self._guard_org_create(conn)
            auth_hash, salt = await asyncio.to_thread(hash_secret, org_auth)
            self.store.upsert_org(org_id, auth_hash, salt, master_name)
            created = True
            self._write_audit("org.registered", org_id=org_id, detail={"masterName": master_name})
        else:
            if org["status"] != "active":
                raise protocol.ProtocolError(protocol.CODE_ORG_DISABLED, "组织已被停用")
            ok = await asyncio.to_thread(
                verify_secret, org_auth, org["authHash"], org["salt"]
            )
            if not ok:
                self._auth_failed(conn)
                self._write_audit("org.auth_failed", org_id=org_id, detail={"peer": conn.peer})
                self._inc("relay_auth_failed_total")
                raise protocol.ProtocolError(protocol.CODE_AUTH, "组织认证失败")

        token = new_token(32)
        expires_at = now_ms() + MASTER_TOKEN_TTL_MS
        self._prune_master_tokens()
        self._master_tokens[token_hash(token)] = {
            "orgId": org_id,
            "role": "owner",
            "expiresAt": expires_at,
            "masterName": master_name,
        }
        conn.role = "master"
        conn.org_id = org_id
        conn.requires_reregister = False
        self._register_master(conn)
        return protocol.ok(
            message.get("reqId"),
            "org.registered",
            {
                "orgId": org_id,
                "masterToken": token,
                "role": "owner",
                "expiresAt": expires_at,
                "created": created,
            },
        )

    async def _cmd_org_ticket_create(self, conn: _ControlConn, message: dict) -> Optional[dict]:
        self._require_master(conn)
        limits = self.config.limits
        count = _int(message.get("count"), 1)
        ttl_sec = _int(message.get("ttlSec"), limits.enroll_ticket_ttl_hours * 3600)
        max_uses = _int(message.get("maxUses"), 1)
        if count < 1 or count > MAX_TICKETS_PER_REQUEST:
            raise protocol.ProtocolError(
                protocol.CODE_LIMIT, "count 需在 1..%d" % MAX_TICKETS_PER_REQUEST
            )
        if max_uses < 1 or max_uses > 100:
            raise protocol.ProtocolError(protocol.CODE_LIMIT, "maxUses 需在 1..100")
        if ttl_sec < 60 or ttl_sec > 30 * 86400:
            raise protocol.ProtocolError(protocol.CODE_LIMIT, "ttlSec 需在 60..2592000")

        tickets = self.store.create_tickets(conn.org_id, count, ttl_sec, max_uses)
        self._write_audit(
            "ticket.created",
            org_id=conn.org_id,
            detail={"count": count, "maxUses": max_uses, "ttlSec": ttl_sec},
        )
        return protocol.ok(
            message.get("reqId"), "org.ticket.created", {"orgId": conn.org_id, "tickets": tickets}
        )

    async def _cmd_org_ticket_list(self, conn: _ControlConn, message: dict) -> Optional[dict]:
        """列出组织内登记票据；不返回明文。"""
        self._require_master(conn)
        tickets = self.store.list_tickets(conn.org_id)
        return protocol.ok(
            message.get("reqId"),
            "org.ticket.list.result",
            {"orgId": conn.org_id, "tickets": tickets},
        )

    async def _cmd_org_ticket_revoke(self, conn: _ControlConn, message: dict) -> Optional[dict]:
        self._require_master(conn)
        ticket_id = _text(message.get("ticketId")).strip()
        if not ticket_id:
            raise protocol.ProtocolError(protocol.CODE_NOT_FOUND, "ticketId 不能为空")
        try:
            self.store.revoke_ticket(ticket_id, conn.org_id)
        except ValueError:
            raise protocol.ProtocolError(protocol.CODE_NOT_FOUND, "票据不存在")
        self._write_audit("ticket.revoked", org_id=conn.org_id, detail={"ticketId": ticket_id})
        return protocol.ok(
            message.get("reqId"), "org.ticket.revoked", {"orgId": conn.org_id, "ticketId": ticket_id}
        )

    async def _cmd_org_rotate(self, conn: _ControlConn, message: dict) -> Optional[dict]:
        """只轮换 org_auth，保留 org_id 与已登记设备；旧 master token 全部失效。"""
        self._require_master(conn)
        auth_text = _text(message.get("orgAuth") or message.get("newOrgAuth")).strip()
        if not auth_text:
            raise protocol.ProtocolError(protocol.CODE_AUTH, "orgAuth 不能为空")
        try:
            org_auth = parse_secret_text(auth_text)
        except ValueError:
            raise protocol.ProtocolError(protocol.CODE_AUTH, "orgAuth 编码非法")
        # PBKDF2 是 CPU 密集调用（数十万次迭代），放线程池避免卡住事件循环，
        # 否则一次轮换就会让 64 个节点的转发与心跳同时顿住数百毫秒
        auth_hash, salt = await asyncio.to_thread(hash_secret, org_auth)
        self.store.update_org_auth(conn.org_id, auth_hash, salt)
        # 旧 master token 失效；当前连接也要求重新注册，避免继续保留权限
        for key, info in list(self._master_tokens.items()):
            if info.get("orgId") == conn.org_id:
                self._master_tokens.pop(key, None)
        conn.requires_reregister = True
        self._write_audit("org.rotated", org_id=conn.org_id)
        return protocol.ok(
            message.get("reqId"), "org.rotated", {"orgId": conn.org_id, "reRegister": True}
        )

    async def _cmd_device_revoke(self, conn: _ControlConn, message: dict) -> Optional[dict]:
        """吊销单台设备：立即断开在线连接，后续登记与邀请均拒绝。"""
        self._require_master(conn)
        device_id = _text(message.get("deviceId")).strip()
        if not device_id:
            raise protocol.ProtocolError(protocol.CODE_NOT_FOUND, "deviceId 不能为空")
        self.store.set_device_status(conn.org_id, device_id, "revoked")
        target = self.registry.get(conn.org_id, device_id)
        if target is not None:
            removed = self.registry.unregister(target.conn_id)
            if removed is not None:
                with contextlib.suppress(Exception):
                    removed.writer.close()
        # 吊销设备必须同时断开它的隧道，避免已吊销设备继续参与压测
        self._close_tunnels(
            [tunnel_id for tunnel_id, owner in self._tunnel_devices.items() if owner == device_id]
        )
        self._write_audit("device.revoked", org_id=conn.org_id, device_id=device_id)
        return protocol.ok(
            message.get("reqId"), "device.revoked", {"orgId": conn.org_id, "deviceId": device_id}
        )

    async def _cmd_org_kill(self, conn: _ControlConn, message: dict) -> Optional[dict]:
        """熔断组织：停用组织、断开全部 master/agent 连接与相关隧道。"""
        self._require_master(conn)
        org_id = conn.org_id
        self.store.set_org_status(org_id, "disabled")
        for target in list(self.registry.all()):
            if target.org_id != org_id:
                continue
            removed = self.registry.unregister(target.conn_id)
            if removed is not None:
                with contextlib.suppress(Exception):
                    removed.writer.close()
        for group in list(self._masters.get(org_id, {}).values()):
            if group is conn:
                # 保留当前连接，先把 org.killed 响应发回去
                continue
            group.close()
        self._masters.pop(org_id, None)
        for job_id in list(self._job_tunnels.keys()):
            job = self.job_manager.get(job_id)
            if job is not None and job.get("orgId") == org_id:
                self._close_tunnels(self._job_tunnels.pop(job_id, set()))
        # 熔断组织时关闭全部 open 任务，组织恢复后不会继续占用并发配额
        for job in self.store.close_org_open_jobs(org_id):
            await self.invites.cancel_job(job["jobId"])
            self._cleanup_job_extras(org_id, job["jobId"])
            self._write_audit(
                "job.closed",
                org_id=org_id,
                job_id=job["jobId"],
                detail={"reason": "org_killed"},
            )
        self._write_audit("org.killed", org_id=org_id)
        return protocol.ok(message.get("reqId"), "org.killed", {"orgId": org_id})

    # ---- 设备登记 / 心跳 / 列表 ----

    async def _cmd_agent_enroll(self, conn: _ControlConn, message: dict) -> Optional[dict]:
        self._auth_guard(conn)
        org_id = _text(message.get("orgId") or conn.org_id).strip()
        ticket = _text(message.get("ticket")).strip()
        device = message.get("device")
        if not isinstance(device, dict):
            device = {}
        if not org_id or not ticket:
            raise protocol.ProtocolError(protocol.CODE_AUTH, "orgId 与 ticket 不能为空")

        org = self.store.get_org(org_id)
        if org is None:
            raise protocol.ProtocolError(protocol.CODE_AUTH, "组织不存在")
        if org["status"] != "active":
            raise protocol.ProtocolError(protocol.CODE_ORG_DISABLED, "组织已被停用")

        device_id = _text(device.get("deviceId") or device.get("id")).strip()
        if not device_id:
            device_id = protocol.new_id("dev")
        if len(device_id) > 128:
            raise protocol.ProtocolError(protocol.CODE_PROTOCOL, "deviceId 不能超过 128 个字符")
        # 已吊销/停用的设备不允许靠一张新票据重新登记，否则吊销形同虚设
        existing = self.store.get_device(org_id, device_id)
        if existing is not None and existing["status"] != "active":
            self._auth_failed(conn)
            raise protocol.ProtocolError(
                protocol.CODE_AUTH, "设备已被吊销或停用，请联系组织管理员恢复"
            )
        live = self.registry.get(org_id, device_id)
        if live is not None:
            # 已在线设备不允许被另一条连接用票据顶替，避免身份抢占与互相踢线
            raise protocol.ProtocolError(
                protocol.CODE_BUSY, "该设备 ID 已被在线设备占用，请先断开旧连接"
            )
        online = self.registry.count_org(org_id)
        if online >= self.config.limits.max_online_agents_per_org:
            raise protocol.ProtocolError(
                protocol.CODE_LIMIT,
                "组织在线设备数超过上限 %d" % self.config.limits.max_online_agents_per_org,
            )

        # 校验都通过后再消费票据，避免把有效票据浪费在必然失败的登记上
        try:
            self.store.consume_ticket_token(org_id, ticket)
        except ValueError as exc:
            self._auth_failed(conn)
            raise protocol.ProtocolError(protocol.CODE_AUTH, "登记票据无效: %s" % exc)

        token = new_token(32)
        labels = device.get("labels")
        if not isinstance(labels, list):
            labels = []
        self.store.upsert_device(
            org_id=org_id,
            device_id=device_id,
            token_hash=token_hash(token),
            name=_text(device.get("name"), device_id)[:128],
            labels=[_text(item)[:32] for item in labels][:32],
            os_name=_text(device.get("os"))[:64],
            arch=_text(device.get("arch"))[:32],
            cores=_int(device.get("cores")),
            mem_gb=_float(device.get("memGb")),
            budget=_int(device.get("budget")),
            runtime=_text(device.get("runtime"), "desktop")[:16],
            trust_level=_text(device.get("trustLevel"), "owned")[:16],
            hardware_id=_text(device.get("hardwareId"))[:128],
            node_no=_text(device.get("nodeNo"))[:32],
        )
        conn.role = "agent"
        self._bind_device(conn, org_id, device_id)
        device_conn = self.registry.get(org_id, device_id)
        if device_conn is not None:
            device_conn.version = _text(device.get("version"))[:64]
            caps = device.get("caps")
            if isinstance(caps, list):
                device_conn.caps = [_text(item)[:32] for item in caps]
        self._write_audit("device.enrolled", org_id=org_id, device_id=device_id,
                          detail={"peer": conn.peer})
        return protocol.ok(
            message.get("reqId"),
            "agent.enrolled",
            {
                "orgId": org_id,
                "deviceId": device_id,
                "deviceToken": token,
                "expiresAt": now_ms() + DEVICE_TOKEN_TTL_MS,
            },
        )

    async def _cmd_agent_heartbeat(self, conn: _ControlConn, message: dict) -> Optional[dict]:
        self._require_agent(conn)
        self.registry.heartbeat(conn.org_id, conn.device_id, message)
        at = now_ms()
        if at - conn.last_persist_ms >= HEARTBEAT_PERSIST_MS:
            conn.last_persist_ms = at
            with contextlib.suppress(Exception):
                self.store.touch_device(conn.org_id, conn.device_id, at)
        if message.get("reqId"):
            return protocol.ok(message.get("reqId"), "agent.heartbeat.ack", {"serverTime": at})
        return None

    async def _cmd_agents_list(self, conn: _ControlConn, message: dict) -> Optional[dict]:
        self._require_master(conn)
        runtime = {item["deviceId"]: item for item in self.registry.snapshot(conn.org_id)}
        filter_ = message.get("filter")
        if not isinstance(filter_, dict):
            filter_ = {}
        want_labels = filter_.get("labels") if isinstance(filter_.get("labels"), list) else []
        want_state = _text(filter_.get("state")).strip()

        devices = []  # type: List[dict]
        for device in self.store.list_devices(conn.org_id):
            if device["status"] != "active":
                continue
            if want_labels and not set(_text(label) for label in want_labels).issubset(set(device["labels"])):
                continue
            live = runtime.get(device["deviceId"])
            merged = dict(device)
            merged.update(
                {
                    "online": live is not None,
                    "state": live["state"] if live else "offline",
                    "allowInvite": bool(live["allowInvite"]) if live else False,
                    "currentJobId": live["currentJobId"] if live else None,
                    "host": live["host"] if live else None,
                    "lastSeen": live["lastSeen"] if live else device["lastSeen"],
                    "rttMs": live["rttMs"] if live else None,
                    "version": live["version"] if live else "",
                }
            )
            if want_state and merged["state"] != want_state:
                continue
            devices.append(merged)
        return protocol.ok(
            message.get("reqId"),
            "agents.list.result",
            {"orgId": conn.org_id, "devices": devices, "serverTime": now_ms()},
        )

    # ---- 任务 / 邀请 ----

    async def _cmd_job_create(self, conn: _ControlConn, message: dict) -> Optional[dict]:
        self._require_master(conn)
        summary = message.get("summary")
        if not isinstance(summary, dict):
            summary = {}
        try:
            job_id, job_token = self.job_manager.create(conn.org_id, summary)
        except ValueError as exc:
            raise protocol.ProtocolError(protocol.CODE_LIMIT, str(exc))
        self._write_audit("job.created", org_id=conn.org_id, job_id=job_id,
                          detail={"name": _text(summary.get("name"))[:128]})
        return protocol.ok(
            message.get("reqId"),
            "job.created",
            {
                "jobId": job_id,
                "jobToken": job_token,
                "expiresAt": now_ms() + self.job_manager.job_ttl_ms,
                "limits": {"maxNodesPerJob": self.config.limits.max_nodes_per_job},
            },
        )

    # ---- 一次性任务码（临时设备 / 跑完即退） ----

    def _cleanup_job_extras(self, org_id: str, job_id: str) -> None:
        """任务结束清理该任务签发的临时设备与任务码。"""
        device_ids = self.store.cleanup_ephemeral_devices(job_id)
        for device_id in device_ids:
            self._write_audit(
                "device.cleaned",
                org_id=org_id,
                device_id=device_id,
                job_id=job_id,
                detail={"reason": "ephemeral_job_closed"},
            )

    async def _cmd_job_code_create(self, conn: _ControlConn, message: dict) -> Optional[dict]:
        self._require_master(conn)
        job_id = _text(message.get("jobId")).strip()
        if not job_id:
            raise protocol.ProtocolError(protocol.CODE_NOT_FOUND, "jobId 不能为空")
        self._require_job(conn, job_id)
        ttl = max(60, min(3600, _int(message.get("ttlSec"), 1800)))
        max_uses = max(1, min(10, _int(message.get("maxUses"), 1)))
        alphabet = "ABCDEFGHJKMNPQRSTUVWXYZ23456789"
        code = "".join(secrets.choice(alphabet) for _ in range(8))
        code_hash = hashlib.sha256(code.encode("utf-8")).digest()
        expires_at = now_ms() + ttl * 1000
        self.store.create_job_code(job_id, conn.org_id, code_hash, expires_at, max_uses)
        self._write_audit(
            "job.code.created",
            org_id=conn.org_id,
            job_id=job_id,
            detail={"maxUses": max_uses, "expiresAt": expires_at},
        )
        return protocol.ok(
            message.get("reqId"),
            "job.code.created",
            {"jobId": job_id, "code": code, "expiresAt": expires_at, "maxUses": max_uses},
        )

    async def _cmd_job_code_revoke(self, conn: _ControlConn, message: dict) -> Optional[dict]:
        self._require_master(conn)
        job_id = _text(message.get("jobId")).strip()
        if not job_id:
            raise protocol.ProtocolError(protocol.CODE_NOT_FOUND, "jobId 不能为空")
        self._require_job(conn, job_id)
        raw_code = _text(message.get("code")).strip().upper()
        code_hash = hashlib.sha256(raw_code.encode("utf-8")).digest() if raw_code else None
        revoked = self.store.revoke_job_codes(job_id, code_hash)
        self._write_audit(
            "job.code.revoked",
            org_id=conn.org_id,
            job_id=job_id,
            detail={"revoked": revoked},
        )
        return protocol.ok(
            message.get("reqId"),
            "job.code.revoked",
            {"jobId": job_id, "revoked": revoked},
        )

    async def _cmd_agent_claim_job(self, conn: _ControlConn, message: dict) -> Optional[dict]:
        """未登记 Agent 用一次性任务码加入任务：登记临时设备 → 自动接受 → 签发隧道。"""
        self._auth_guard(conn)
        code = _text(message.get("code")).strip().upper()
        if not code:
            raise protocol.ProtocolError(protocol.CODE_AUTH, "任务码不能为空")
        code_hash = hashlib.sha256(code.encode("utf-8")).digest()
        record = self.store.find_job_code(code_hash)
        if record is None or record.get("revoked"):
            self._auth_failed(conn)
            raise protocol.ProtocolError(protocol.CODE_AUTH, "任务码无效或已撤销")
        if int(record.get("expiresAt") or 0) <= now_ms():
            self._auth_failed(conn)
            raise protocol.ProtocolError(protocol.CODE_AUTH, "任务码已过期")
        job = self.job_manager.get(record["jobId"])
        if job is None or job.get("status") != "open":
            raise protocol.ProtocolError(protocol.CODE_NOT_FOUND, "任务已关闭，任务码失效")
        org_id = record["orgId"]
        org = self.store.get_org(org_id)
        if org is None:
            raise protocol.ProtocolError(protocol.CODE_AUTH, "组织不存在")
        if org["status"] != "active":
            raise protocol.ProtocolError(protocol.CODE_ORG_DISABLED, "组织已被停用")
        device = message.get("device")
        if not isinstance(device, dict):
            device = {}
        device_id = _text(device.get("deviceId") or device.get("id")).strip()
        if not device_id:
            device_id = protocol.new_id("dev")
        if len(device_id) > 128:
            raise protocol.ProtocolError(protocol.CODE_PROTOCOL, "deviceId 不能超过 128 个字符")
        existing = self.store.get_device(org_id, device_id)
        if existing is not None:
            if existing["status"] != "active":
                self._auth_failed(conn)
                raise protocol.ProtocolError(protocol.CODE_AUTH, "设备已被吊销或停用")
            # 任务码只能认领本任务的临时设备：禁止覆盖已有正式设备，
            # 否则原设备令牌会被替换，任务结束时还可能被当成临时设备清理。
            if not existing.get("ephemeral") or existing.get("ephemeralJob") != record["jobId"]:
                raise protocol.ProtocolError(protocol.CODE_AUTH, "设备号已被占用，请使用新的设备号")
            # 同一临时设备仍在线时不需要重新认领，避免把正在跑任务的连接顶掉
            if self.registry.get(org_id, device_id) is not None:
                raise protocol.ProtocolError(protocol.CODE_AUTH, "设备当前在线，无需重新认领")
        online = self.registry.count_org(org_id)
        if online >= self.config.limits.max_online_agents_per_org:
            raise protocol.ProtocolError(
                protocol.CODE_LIMIT,
                "组织在线设备数超过上限 %d" % self.config.limits.max_online_agents_per_org,
            )
        consumed = self.store.consume_job_code(code_hash)
        if consumed is None:
            self._auth_failed(conn)
            raise protocol.ProtocolError(protocol.CODE_AUTH, "任务码已使用或已过期")
        token = new_token(32)
        labels = device.get("labels")
        if not isinstance(labels, list):
            labels = []
        try:
            self.store.upsert_device(
                org_id=org_id,
                device_id=device_id,
                token_hash=token_hash(token),
                name=_text(device.get("name"), device_id)[:128],
                labels=[_text(item)[:32] for item in labels][:32],
                os_name=_text(device.get("os"))[:64],
                arch=_text(device.get("arch"))[:32],
                cores=_int(device.get("cores")),
                mem_gb=_float(device.get("memGb")),
                budget=_int(device.get("budget")),
                runtime=_text(device.get("runtime"), "headless")[:16],
                trust_level=_text(device.get("trustLevel"), "owned")[:16],
                hardware_id=_text(device.get("hardwareId"))[:128],
                node_no=_text(device.get("nodeNo"))[:32],
                ephemeral=1,
                ephemeral_job=record["jobId"],
            )
            conn.role = "agent"
            self._bind_device(conn, org_id, device_id)
            device_conn = self.registry.get(org_id, device_id)
            if device_conn is not None:
                device_conn.version = _text(device.get("version"))[:64]
                caps = device.get("caps")
                if isinstance(caps, list):
                    device_conn.caps = [_text(item)[:32] for item in caps]
            self._write_audit(
                "device.enrolled",
                org_id=org_id,
                device_id=device_id,
                job_id=record["jobId"],
                detail={"peer": conn.peer, "ephemeral": True, "taskCode": True},
            )
            self._write_audit(
                "job.code.claimed",
                org_id=org_id,
                device_id=device_id,
                job_id=record["jobId"],
                detail={"usedCount": consumed.get("usedCount")},
            )
            # 先通知主控授权设备，再签发隧道：主控按 inviteAccepted 把设备加入 relay 白名单
            await self._notify_masters(
                org_id,
                {
                    "type": "master.events",
                    "event": "inviteAccepted",
                    "jobId": record["jobId"],
                    "deviceId": device_id,
                    "inviteId": "task-code",
                    "claimed": True,
                    "ts": now_ms(),
                },
            )
            issued = await self._issue_tunnel(
                org_id, record["jobId"], device_id, push_master_ticket=True
            )
            if issued is None:
                raise protocol.ProtocolError(protocol.CODE_INTERNAL, "隧道服务不可用", retryable=True)
        except Exception:
            # 登记 / 隧道失败：回滚任务码和临时设备，避免“码被烧掉、设备留在库里”
            self.store.delete_ephemeral_device(org_id, device_id, record["jobId"])
            self.store.restore_job_code(code_hash)
            if self.registry.get(org_id, device_id) is not None:
                self.registry.unregister(conn.conn_id)
            conn.role = None
            conn.org_id = None
            conn.device_id = None
            raise
        return protocol.ok(
            message.get("reqId"),
            "agent.claimed",
            {
                "orgId": org_id,
                "deviceId": device_id,
                "deviceToken": token,
                "jobId": record["jobId"],
                "tunnelId": issued.get("tunnelId"),
                "expiresAt": issued.get("expiresAt"),
            },
        )

    async def _cmd_job_invite(self, conn: _ControlConn, message: dict) -> Optional[dict]:
        self._require_master(conn)
        job_id = _text(message.get("jobId")).strip()
        raw_ids = message.get("deviceIds")
        if not job_id:
            raise protocol.ProtocolError(protocol.CODE_NOT_FOUND, "jobId 不能为空")
        if not isinstance(raw_ids, list) or not raw_ids:
            raise protocol.ProtocolError(protocol.CODE_PROTOCOL, "deviceIds 必须是非空数组")
        # 去重：同一设备在一次请求里出现多次只算一台
        device_ids = [item for item in dict.fromkeys(_text(raw).strip() for raw in raw_ids) if item]
        if not device_ids:
            raise protocol.ProtocolError(protocol.CODE_PROTOCOL, "deviceIds 必须是非空数组")
        job = self._require_job(conn, job_id)
        if job.get("status") != "open":
            raise protocol.ProtocolError(protocol.CODE_NOT_FOUND, "任务已关闭，不能继续邀请")

        max_nodes = self.config.limits.max_nodes_per_job
        active = [
            invite
            for invite in self.store.list_invites(job_id)
            if invite["status"] in ("pending", "accepted")
        ]
        # 名额按「设备集合」统计：失败后重新邀请同一台设备，历史 accepted 记录
        # 不应再吃一个名额，否则重试几次就会误报「节点数超过上限」
        active_devices = {
            _text(invite.get("deviceId")).strip() for invite in active if invite.get("deviceId")
        }
        if len(active_devices | set(device_ids)) > max_nodes:
            raise protocol.ProtocolError(
                protocol.CODE_LIMIT, "单任务节点数超过上限 %d" % max_nodes
            )

        summary = job.get("summary") or {}
        payload = {
            "jobId": job_id,
            "orgId": conn.org_id,
            "masterName": _text(summary.get("masterName"), "master")[:128],
            "name": _text(summary.get("name"))[:128],
            "target": summary.get("target"),
            "concurrency": summary.get("concurrency"),
            "durationSec": summary.get("durationSec"),
            "sensitivePool": bool(summary.get("sensitivePool")),
            "expiresAt": now_ms() + 120000,
        }
        results = await self.invites.create(job_id, conn.org_id, device_ids, payload)
        return protocol.ok(
            message.get("reqId"), "invite.result", {"jobId": job_id, "results": results}
        )

    async def _cmd_job_cancel_invites(self, conn: _ControlConn, message: dict) -> Optional[dict]:
        self._require_master(conn)
        job_id = _text(message.get("jobId")).strip()
        if not job_id:
            raise protocol.ProtocolError(protocol.CODE_NOT_FOUND, "jobId 不能为空")
        job = self._require_job(conn, job_id)
        if job.get("status") != "open":
            raise protocol.ProtocolError(protocol.CODE_NOT_FOUND, "任务已关闭")
        pending = [invite for invite in self.store.list_invites(job_id) if invite["status"] == "pending"]
        await self.invites.cancel_job(job_id)
        await self._notify_masters(
            conn.org_id,
            {
                "type": "master.events",
                "event": "invitesCancelled",
                "jobId": job_id,
                "count": len(pending),
                "ts": now_ms(),
            },
        )
        return protocol.ok(
            message.get("reqId"),
            "job.invites.cancelled",
            {"jobId": job_id, "cancelled": len(pending)},
        )

    async def _cmd_job_resume(self, conn: _ControlConn, message: dict) -> Optional[dict]:
        self._require_master(conn)
        job_id = _text(message.get("jobId")).strip()
        device_id = _text(message.get("deviceId") or message.get("nodeId")).strip()
        if not job_id or not device_id:
            raise protocol.ProtocolError(protocol.CODE_NOT_FOUND, "jobId 与 deviceId 不能为空")
        job = self._require_job(conn, job_id)
        if job.get("status") != "open":
            raise protocol.ProtocolError(protocol.CODE_NOT_FOUND, "任务已关闭")
        if self.registry.get(conn.org_id, device_id) is None:
            raise protocol.ProtocolError(protocol.CODE_BUSY, "设备不在线", retryable=True)
        issued = await self._issue_tunnel(conn.org_id, job_id, device_id, push_master_ticket=False)
        if issued is None:
            raise protocol.ProtocolError(protocol.CODE_INTERNAL, "隧道服务不可用", retryable=True)
        return protocol.ok(message.get("reqId"), "job.tunnel.ticket", issued)

    async def _cmd_job_close(self, conn: _ControlConn, message: dict) -> Optional[dict]:
        self._require_master(conn)
        job_id = _text(message.get("jobId")).strip()
        if not job_id:
            raise protocol.ProtocolError(protocol.CODE_NOT_FOUND, "jobId 不能为空")
        self._require_job(conn, job_id)
        self.job_manager.close(job_id)
        await self.invites.cancel_job(job_id)
        self._close_tunnels(self._job_tunnels.pop(job_id, set()))
        self._cleanup_job_extras(conn.org_id, job_id)
        self._write_audit("job.closed", org_id=conn.org_id, job_id=job_id)
        await self._notify_masters(
            conn.org_id, {"type": "master.events", "event": "jobClosed", "jobId": job_id, "ts": now_ms()}
        )
        return protocol.ok(message.get("reqId"), "job.closed", {"jobId": job_id})

    async def _cmd_invite_respond(self, conn: _ControlConn, message: dict) -> Optional[dict]:
        self._require_agent(conn)
        invite_id = _text(message.get("inviteId")).strip()
        accept = _bool(message.get("accept"))
        if not invite_id:
            raise protocol.ProtocolError(protocol.CODE_NOT_FOUND, "inviteId 不能为空")
        pending = self.store.get_invite(invite_id)
        if pending is not None and pending["orgId"] == conn.org_id:
            job = self.job_manager.get(pending["jobId"])
            if job is None or job.get("status") != "open":
                raise protocol.ProtocolError(protocol.CODE_NOT_FOUND, "任务已关闭，邀请失效")
        try:
            invite = await self.invites.respond(invite_id, conn.org_id, conn.device_id, accept)
        except ValueError as exc:
            code = {
                "invite_expired": protocol.CODE_INVITE_EXPIRED,
                "invite_not_found": protocol.CODE_NOT_FOUND,
                "invite_forbidden": protocol.CODE_AUTH,
                "invite_not_pending": protocol.CODE_BUSY,
            }.get(str(exc), protocol.CODE_NOT_FOUND)
            raise protocol.ProtocolError(code, "邀请处理失败: %s" % exc, retryable=str(exc) == "invite_expired")

        job_id = invite["jobId"]
        payload = {
            "inviteId": invite_id,
            "jobId": job_id,
            "deviceId": conn.device_id,
            "status": invite["status"],
            "accepted": bool(accept),
        }
        if accept:
            try:
                issued = await self._issue_tunnel(conn.org_id, job_id, conn.device_id)
            except protocol.ProtocolError:
                # 票据发放失败（多为隧道配额打满）时把邀请退回待响应：
                # 否则会留下「已接受但没有隧道」的节点，既占名额又让主控一直干等
                self.store.update_invite(invite_id, "pending")
                self.invites.release_device(conn.org_id, conn.device_id)
                raise
            if issued is not None:
                payload["tunnelId"] = issued["tunnelId"]
                payload["expiresAt"] = issued["expiresAt"]
                payload["role"] = "agent"
        # 票据确认后才通知主控接受，避免主控收到「已接受」却永远等不到隧道
        await self._notify_masters(
            conn.org_id,
            {
                "type": "master.events",
                "event": "inviteAccepted" if accept else "inviteRejected",
                "jobId": job_id,
                "deviceId": conn.device_id,
                "inviteId": invite_id,
                "ts": now_ms(),
            },
        )
        return protocol.ok(message.get("reqId"), "invite.responded", payload)

    async def _cmd_ping(self, conn: _ControlConn, message: dict) -> Optional[dict]:
        at = now_ms()
        return protocol.ok(
            message.get("reqId"),
            "pong",
            {"ts": message.get("ts"), "serverTime": at, "relayId": self.config.relay_id},
        )

    # ------------------------------------------------------------------
    # 隧道
    # ------------------------------------------------------------------

    def _close_tunnels(self, tunnel_ids: Any) -> None:
        """关闭一组隧道并清理设备映射（幂等）。"""
        close = getattr(self.tunnel_manager, "close", None)
        for tunnel_id in list(tunnel_ids):
            self._tunnel_devices.pop(tunnel_id, None)
            self._auto_tunnels.discard(tunnel_id)
            if close is not None:
                with contextlib.suppress(Exception):
                    close(tunnel_id)

    async def _issue_tunnel(
        self,
        org_id: str,
        job_id: str,
        device_id: str,
        push_master_ticket: bool = True,
        auto: bool = False,
    ) -> Optional[dict]:
        """向 tunnel_manager 申请一侧票据，并推送 agent 侧票据。

        push_master_ticket=True 时同时把 master 侧票据推给所有 master 连接；
        job.resume 的响应本身携带 master 票据，可传 False 避免重复。
        auto=True 表示断线自动续传，不重置续传预算。
        """
        manager = self.tunnel_manager
        if manager is None:
            return None
        counter = getattr(manager, "count", None)
        if counter is not None and counter() >= self.config.limits.max_tunnels:
            raise protocol.ProtocolError(
                protocol.CODE_LIMIT, "relay 活跃隧道数已达上限", retryable=True
            )
        tunnel_id = protocol.new_id("tn")
        ttl = self.config.limits.tunnel_ticket_ttl_sec
        tickets = await manager.issue(tunnel_id, ttl_sec=ttl)
        if not isinstance(tickets, dict):
            return None
        expires_at = _int(tickets.get("expiresAt"), now_ms() + ttl * 1000)
        self._job_tunnels.setdefault(job_id, set()).add(tunnel_id)
        self._tunnel_devices[tunnel_id] = device_id
        # 非自动续传签发的票据代表一次新的加入，重置该设备的续传预算
        if not auto:
            self._resume_counts.pop((job_id, device_id), None)
        await self.registry.send_event(
            org_id,
            device_id,
            {
                "type": "job.tunnel.ticket",
                "tunnelId": tunnel_id,
                "role": "agent",
                "ticket": tickets.get("agent"),
                "expiresAt": expires_at,
                "jobId": job_id,
                "serverTime": now_ms(),
            },
        )
        await self._notify_masters(
            org_id,
            {
                "type": "master.events",
                "event": "tunnelIssued",
                "jobId": job_id,
                "deviceId": device_id,
                "tunnelId": tunnel_id,
                "expiresAt": expires_at,
            },
        )
        self._inc("relay_tunnels_issued_total")
        master_message = {
            "type": "job.tunnel.ticket",
            "tunnelId": tunnel_id,
            "role": "master",
            "ticket": tickets.get("master"),
            "expiresAt": expires_at,
            "jobId": job_id,
            "deviceId": device_id,
            "serverTime": now_ms(),
        }
        if push_master_ticket:
            await self._notify_masters(org_id, master_message)
        return {
            "tunnelId": tunnel_id,
            "role": "master",
            "ticket": tickets.get("master"),
            "expiresAt": expires_at,
            "jobId": job_id,
            "deviceId": device_id,
        }

    def _schedule_resume(self, org_id: Optional[str], job_id: str, device_id: str) -> None:
        """隧道断开后安排一次自动续传：每个 (任务, 设备) 最多 3 次。"""
        if not org_id:
            return
        key = (job_id, device_id)
        if self._resume_counts.get(key, 0) >= MAX_AUTO_RESUME:
            return
        task = asyncio.create_task(self._auto_resume(org_id, job_id, device_id))
        self._resume_tasks.add(task)
        task.add_done_callback(self._resume_tasks.discard)

    async def _auto_resume(self, org_id: str, job_id: str, device_id: str) -> None:
        key = (job_id, device_id)
        self._resume_counts[key] = self._resume_counts.get(key, 0) + 1
        # 稍等一拍：给对端先完成自己的清理，避免新票据和旧连接交错
        await asyncio.sleep(0.8)
        if self._stopping:
            return
        job = self.job_manager.get(job_id)
        if job is None or job.get("status") != "open":
            return
        # 主控不在了就没必要续签：避免施压机反复等待一张无人接的票据
        if not self._masters.get(org_id):
            return
        conn = self.registry.get(org_id, device_id)
        if conn is None:
            return
        # 任务正常结束后设备心跳会把 currentJobId 清空：此时不要再签发票据，
        # 否则主控会去连已释放的本地端口并弹出「隧道建立失败」
        if conn.current_job_id != job_id:
            return
        try:
            issued = await self._issue_tunnel(org_id, job_id, device_id, auto=True)
        except protocol.ProtocolError as error:
            logger.info(
                "自动续传跳过 org=%s job=%s device=%s：%s", org_id, job_id, device_id, error
            )
            return
        except Exception:
            logger.exception("自动续传失败")
            return
        if issued is None:
            return
        self._auto_tunnels.add(issued["tunnelId"])
        self._write_audit(
            "tunnel.resumed",
            org_id=org_id,
            job_id=job_id,
            device_id=device_id,
            detail={"tunnelId": issued.get("tunnelId"), "attempt": self._resume_counts[key]},
        )
        await self._notify_masters(
            org_id,
            {
                "type": "master.events",
                "event": "tunnelResumed",
                "jobId": job_id,
                "deviceId": device_id,
                "tunnelId": issued.get("tunnelId"),
                "ts": now_ms(),
            },
        )

    async def _handle_tunnel(self, reader: Any, writer: Any) -> None:
        """隧道面：解析握手头后把连接交给 tunnel_manager.attach。"""
        if self._tunnel_conns >= self.config.limits.max_connections:
            self._inc("relay_tunnel_rejected_total")
            logger.warning("隧道连接数已达上限，拒绝新连接")
            with contextlib.suppress(Exception):
                writer.close()
                await writer.wait_closed()
            return
        self._tunnel_conns += 1
        attached = False
        try:
            fields = await asyncio.wait_for(
                self._read_tunnel_handshake(reader),
                timeout=float(self.config.limits.tunnel_pair_timeout_sec),
            )
            if self.tunnel_manager is None:
                logger.warning("隧道面收到连接但未注入 tunnel_manager")
                return
            attached = bool(
                await self.tunnel_manager.attach(
                    _text(fields.get("tunnel")),
                    _text(fields.get("role")),
                    _text(fields.get("ticket")),
                    reader,
                    writer,
                )
            )
            if not attached:
                self._inc("relay_tunnel_rejected_total")
        except asyncio.TimeoutError:
            logger.info("隧道握手超时")
        except asyncio.IncompleteReadError:
            logger.info("隧道连接在握手阶段关闭")
        except Exception:
            logger.exception("隧道处理异常")
        finally:
            self._tunnel_conns = max(0, self._tunnel_conns - 1)
            if not attached:
                with contextlib.suppress(Exception):
                    writer.close()
                    await writer.wait_closed()

    @staticmethod
    async def _read_tunnel_handshake(reader: Any) -> dict:
        """读取 ASTROMAN-RELAY/1 握手头，返回 {role,tunnel,ticket}。"""
        first = await reader.readuntil(b"\n")
        if first.strip() != b"ASTROMAN-RELAY/1":
            raise protocol.ProtocolError(protocol.CODE_PROTOCOL, "隧道握手魔数不匹配")
        fields = {}  # type: Dict[str, str]
        for _ in range(8):
            line = await reader.readuntil(b"\n")
            text = line.strip()
            if not text:
                break
            key, _, value = text.decode("utf-8", "replace").partition(":")
            key = key.strip().lower()
            if key:
                fields[key] = value.strip()
            if {"role", "tunnel", "ticket"}.issubset(set(fields)):
                break
        if not {"role", "tunnel", "ticket"}.issubset(set(fields)):
            raise protocol.ProtocolError(protocol.CODE_PROTOCOL, "隧道握手字段缺失")
        return fields

    # ------------------------------------------------------------------
    # 事件推送
    # ------------------------------------------------------------------

    def _register_master(self, conn: _ControlConn) -> None:
        self._masters.setdefault(conn.org_id, {})[conn.conn_id] = conn
        self._master_offline_at.pop(conn.org_id, None)

    async def _notify_masters(self, org_id: str, message: dict) -> None:
        for conn in list(self._masters.get(org_id, {}).values()):
            await conn.send(message)

    async def _broadcast_draining(self) -> None:
        message = {"type": "relay.draining", "drainAt": now_ms(), "reason": "shutdown"}
        for group in list(self._masters.values()):
            for conn in list(group.values()):
                await conn.send(message)
        for conn in self.registry.all():
            await self.registry.send_event(conn.org_id, conn.device_id, message)

    # ------------------------------------------------------------------
    # 定时清理
    # ------------------------------------------------------------------

    async def _janitor_loop(self) -> None:
        while not self._stopping:
            try:
                await asyncio.sleep(1.0)
                await self._sweep_once()
            except asyncio.CancelledError:
                raise
            except Exception:
                logger.exception("定时清理异常")

    async def _sweep_once(self) -> None:
        at = now_ms()
        # 主控崩溃可能留下大量 open 任务，超过 TTL 后自动关闭并释放隧道
        if at - self._last_job_sweep >= 60_000:
            self._last_job_sweep = at
            for job in self.job_manager.expire(at):
                job_id = job["jobId"]
                org_id = job["orgId"]
                await self.invites.cancel_job(job_id)
                self._close_tunnels(self._job_tunnels.pop(job_id, set()))
                self._cleanup_job_extras(org_id, job_id)
                self._write_audit("job.expired", org_id=org_id, job_id=job_id)
                await self._notify_masters(
                    org_id,
                    {
                        "type": "master.events",
                        "event": "jobClosed",
                        "jobId": job_id,
                        "reason": "expired",
                        "ts": at,
                    },
                )
        # 主控全部离线超过宽限期：回收该组织 open 任务，避免主控崩溃后占满并发配额
        grace_ms = int(self.config.limits.master_job_grace_sec) * 1000
        for org_id, offline_at in list(self._master_offline_at.items()):
            if self._masters.get(org_id):
                self._master_offline_at.pop(org_id, None)
                continue
            if at - offline_at < grace_ms:
                continue
            self._master_offline_at.pop(org_id, None)
            for job in self.store.close_org_open_jobs(org_id):
                job_id = job["jobId"]
                await self.invites.cancel_job(job_id)
                self._close_tunnels(self._job_tunnels.pop(job_id, set()))
                self._cleanup_job_extras(org_id, job_id)
                self._write_audit(
                    "job.closed",
                    org_id=org_id,
                    job_id=job_id,
                    detail={"reason": "master_offline"},
                )
        # 隧道可能自行关闭（超时/对端断开），定期清掉不在 TunnelManager 里的映射；
        # 已经真正接通过（splicing）的隧道断开会自动续传一次新票据，覆盖短暂网络抖动。
        active = getattr(self.tunnel_manager, "active_ids", None)
        if callable(active):
            with contextlib.suppress(Exception):
                active_ids = set(active())
                stats_getter = getattr(self.tunnel_manager, "stats", None)
                stats = {}
                if callable(stats_getter):
                    with contextlib.suppress(Exception):
                        stats = stats_getter(active_ids) or {}
                for tunnel_id in active_ids:
                    state = (stats.get(tunnel_id) or {}).get("state")
                    if state:
                        self._tunnel_states[tunnel_id] = state
                # 本轮消失的隧道：曾接通才自动续传；没接通则把失败原因回报主控
                closed = [
                    tunnel_id
                    for tunnel_id in self._tunnel_states
                    if tunnel_id not in active_ids
                ]
                for tunnel_id in closed:
                    last_state = self._tunnel_states.pop(tunnel_id, None)
                    device_id = self._tunnel_devices.pop(tunnel_id, None)
                    job_id = None
                    for candidate, tunnels in list(self._job_tunnels.items()):
                        if tunnel_id in tunnels:
                            tunnels.discard(tunnel_id)
                            job_id = candidate
                            if not tunnels:
                                self._job_tunnels.pop(candidate, None)
                            break
                    if job_id is None or device_id is None:
                        continue
                    job = self.job_manager.get(job_id)
                    if job is None or job.get("status") != "open":
                        continue
                    org_id = job.get("orgId")
                    if not org_id:
                        continue
                    if last_state != "splicing":
                        # 自动续传签出的票据没接通：多半是任务已自然结束，静默回收
                        auto_resumed = tunnel_id in self._auto_tunnels
                        self._auto_tunnels.discard(tunnel_id)
                        if auto_resumed:
                            continue
                        # 设备已接受但两端隧道没接通：主控收不到任何反馈会一直干等，
                        # 这里显式回报，前端可提示失败原因并让用户重新邀请
                        await self._notify_masters(
                            org_id,
                            {
                                "type": "master.events",
                                "event": "tunnelClosed",
                                "jobId": job_id,
                                "deviceId": device_id,
                                "tunnelId": tunnel_id,
                                "reason": "not_spliced",
                                "ts": now_ms(),
                            },
                        )
                        continue
                    self._auto_tunnels.discard(tunnel_id)
                    self._schedule_resume(org_id, job_id, device_id)
                # 清理已经不在活跃集合里的设备映射（防止残留）
                self._tunnel_devices = {
                    tunnel_id: owner
                    for tunnel_id, owner in self._tunnel_devices.items()
                    if tunnel_id in active_ids
                }
        # 认证失败表按分钟清理，避免大量伪造来源把内存撑大
        cutoff = now_ms() - 60_000
        for key in list(self._auth_failures):
            kept = [stamp for stamp in self._auth_failures[key] if stamp >= cutoff]
            if kept:
                self._auth_failures[key] = kept
            else:
                self._auth_failures.pop(key, None)
        for key in list(self._org_creates):
            kept = [stamp for stamp in self._org_creates[key] if stamp >= cutoff]
            if kept:
                self._org_creates[key] = kept
            else:
                self._org_creates.pop(key, None)

        # 历史数据保留：每小时分批清理过期任务 / 邀请 / 审计，避免库无限增长
        if at - self._last_retention_sweep >= 3_600_000:
            self._last_retention_sweep = at
            day_ms = 86_400_000
            with contextlib.suppress(Exception):
                removed = self.store.purge_expired(
                    jobs_before_ms=at - JOB_RETENTION_DAYS * day_ms,
                    invites_before_ms=at - INVITE_RETENTION_DAYS * day_ms,
                    audit_before_ms=at - AUDIT_RETENTION_DAYS * day_ms,
                )
                if any(removed.values()):
                    logger.info("历史数据清理：%s", removed)

        for conn in self.registry.stale(OFFLINE_TTL_MS):
            if self.registry.unregister(conn.conn_id) is None:
                continue
            if self.registry.get(conn.org_id, conn.device_id) is not None:
                continue
            with contextlib.suppress(Exception):
                conn.writer.close()
            self._write_audit("device.offline", org_id=conn.org_id, device_id=conn.device_id,
                              detail={"reason": "heartbeat_timeout"})
            await self._notify_masters(
                conn.org_id,
                {
                    "type": "master.events",
                    "event": "deviceOffline",
                    "deviceId": conn.device_id,
                    "reason": "heartbeat_timeout",
                    "ts": now_ms(),
                },
            )

        for invite_id in self.invites.expire():
            invite = self.store.get_invite(invite_id)
            if invite is None:
                continue
            await self.registry.send_event(
                invite["orgId"],
                invite["deviceId"],
                {
                    "type": "agent.events",
                    "event": "inviteCancelled",
                    "inviteId": invite_id,
                    "jobId": invite["jobId"],
                    "reason": "timeout",
                    "serverTime": now_ms(),
                },
            )
            await self._notify_masters(
                invite["orgId"],
                {
                    "type": "master.events",
                    "event": "inviteTimeout",
                    "jobId": invite["jobId"],
                    "deviceId": invite["deviceId"],
                    "inviteId": invite_id,
                    "ts": now_ms(),
                },
            )
        self._req_cache.prune()
        self._inc("relay_agents_online", set_value=self.registry.count())
        self._record_sample()

    def _record_sample(self) -> None:
        """每 5 秒记录一次全局与单机资源快照，供面板 15 分钟趋势使用。"""
        at = now_ms()
        if at - self._last_sample_at < HISTORY_SAMPLE_INTERVAL_MS:
            return
        self._last_sample_at = at
        devices = {}
        for conn in self.registry.all():
            host = conn.host or {}
            devices["%s/%s" % (conn.org_id, conn.device_id)] = {
                "cpuPct": host.get("cpuPct"),
                "memUsedMb": host.get("memUsedMb"),
                "rttMs": conn.rtt_ms,
            }
        self._history.append(
            {
                "ts": at,
                "agentsOnline": self.registry.count(),
                "tunnels": self._tunnel_count(),
                "connections": len(self._masters) + self.registry.count(),
                "devices": devices,
            }
        )
        cutoff = at - HISTORY_WINDOW_MS
        while self._history and self._history[0]["ts"] < cutoff:
            self._history.pop(0)

    # ------------------------------------------------------------------
    # 指标 / 审计
    # ------------------------------------------------------------------

    def _inc(self, name: str, value: int = 1, set_value: Any = None, **labels: Any) -> None:
        if self.metrics is None:
            return
        try:
            if set_value is not None:
                setter = getattr(self.metrics, "set", None)
                if setter is not None:
                    setter(name, set_value, **labels)
                return
            action = getattr(self.metrics, "inc", None)
            if action is not None:
                action(name, value, **labels)
        except Exception:
            pass

    def _write_audit(
        self,
        kind: str,
        org_id: Optional[str] = None,
        device_id: Optional[str] = None,
        job_id: Optional[str] = None,
        detail: Optional[dict] = None,
    ) -> None:
        try:
            writer = getattr(self._audit, "write", None)
            if writer is not None:
                writer(kind, org_id=org_id, device_id=device_id, job_id=job_id, detail=detail)
            else:
                self.store.audit(kind, org_id=org_id, device_id=device_id, job_id=job_id, detail=detail)
        except Exception:
            logger.exception("写审计失败 kind=%s", kind)

    # ------------------------------------------------------------------
    # 面板 provider 接口（admin.py 通过构造参数拿到本对象）
    # ------------------------------------------------------------------

    def overview(self) -> dict:
        orgs = self.store.list_orgs()
        host = self._host_stats.snapshot()
        return {
            "relayId": self.config.relay_id,
            "orgs": len(orgs),
            "agentsOnline": self.registry.count(),
            "tunnels": self._tunnel_count(),
            "connections": len(self._masters) + self.registry.count(),
            "serverTime": now_ms(),
            "startedAt": self._started_at,
            "uptimeSec": max(0, (now_ms() - self._started_at) // 1000),
            "host": host,
            "limits": self.config.limits.to_dict(),
            "alerts": self._host_alerts(host),
        }

    def _host_alerts(self, host: dict) -> List[dict]:
        """概览首屏告警：relay 自身吃紧时先提示，避免把问题归到网络或客户端。"""
        alerts = []  # type: List[dict]

        def add(level: str, key: str, message: str) -> None:
            alerts.append({"level": level, "key": key, "message": message})

        cpu = host.get("cpuPct")
        if cpu is not None and cpu >= HOST_CPU_ALERT_PCT:
            add("warn", "host.cpu", "主机 CPU %.0f%%，握手与转发可能变慢" % cpu)
        total_mb = host.get("memTotalMb") or 0
        used_mb = host.get("memUsedMb") or 0
        if total_mb and used_mb * 100.0 / total_mb >= HOST_MEM_ALERT_PCT:
            add("warn", "host.mem", "主机内存已用 %.0f%%，接近上限" % (used_mb * 100.0 / total_mb))
        disk_pct = host.get("diskUsedPct")
        if disk_pct is not None and disk_pct >= HOST_DISK_ALERT_PCT:
            add(
                "error" if disk_pct >= 95.0 else "warn",
                "host.disk",
                "数据目录磁盘已用 %.0f%%，SQLite/WAL 可能写失败" % disk_pct,
            )
        return alerts

    def metrics_snapshot(self) -> dict:
        """面板 /api/metrics：注入 metrics 时返回计数器快照。"""
        getter = getattr(self.metrics, "snapshot", None)
        if getter is None:
            return {}
        try:
            return getter()
        except Exception:  # 指标失败不影响面板
            return {}

    def metrics_prometheus(self) -> str:
        """GET /metrics：Prometheus 文本格式；未注入 metrics 时返回空串。"""
        renderer = getattr(self.metrics, "render_prometheus", None)
        if renderer is None:
            return ""
        try:
            return renderer()
        except Exception:  # 指标渲染失败不影响抓取端其它实例
            logger.exception("渲染 Prometheus 指标失败")
            return ""

    def orgs(self) -> List[dict]:
        result = []
        for org in self.store.list_orgs():
            result.append(
                {
                    "orgId": org["orgId"],
                    "masterName": org["masterName"],
                    "status": org["status"],
                    "createdAt": org["createdAt"],
                    "updatedAt": org["updatedAt"],
                    "devices": len(self.store.list_devices(org["orgId"])),
                    "online": self.registry.count_org(org["orgId"]),
                }
            )
        return result

    def masters(self) -> List[dict]:
        """面板组织页：当前在线主控控制连接、来源 IP 与连接建立时间。

        面板跑在独立线程，这里只读 ``_masters`` 的快照（字典写操作由事件循环单线程完成，
        这里用 list() 复制，避免遍历时被修改）。
        """
        names = {org["orgId"]: org["masterName"] for org in self.store.list_orgs()}
        result = []  # type: List[dict]
        for org_id, group in list(self._masters.items()):
            for conn in list(group.values()):
                result.append(
                    {
                        "orgId": org_id,
                        "masterName": names.get(org_id, ""),
                        "connId": conn.conn_id,
                        "remote": conn.peer,
                        "role": conn.role,
                        "since": conn.since_ms,
                    }
                )
        result.sort(key=lambda item: (item["orgId"], item["since"]))
        return result

    def devices(self) -> List[dict]:
        result = []
        for org in self.store.list_orgs():
            runtime = {item["deviceId"]: item for item in self.registry.snapshot(org["orgId"])}
            for device in self.store.list_devices(org["orgId"]):
                live = runtime.get(device["deviceId"])
                merged = dict(device)
                merged.update(
                    {
                        "online": live is not None,
                        "state": live["state"] if live else "offline",
                        "currentJobId": live["currentJobId"] if live else None,
                        "lastSeen": live["lastSeen"] if live else device["lastSeen"],
                        # 实时资源与能力位：面板展示机器负载/版本/允许邀请依赖这些字段
                        "host": live.get("host") if live else None,
                        "rttMs": live.get("rttMs") if live else None,
                        "version": (live.get("version") if live else "") or "",
                        "allowInvite": bool(live.get("allowInvite")) if live else False,
                        "caps": list(live.get("caps") or []) if live else [],
                    }
                )
                result.append(merged)
        return result

    def history(self, window_sec: int = 900, device: str = "") -> dict:
        """面板趋势：全局在线/隧道曲线，或指定设备的资源曲线（内存数据，重启清空）。"""
        window = max(60, min(int(window_sec or 900), HISTORY_WINDOW_MS // 1000))
        cutoff = now_ms() - window * 1000
        samples = [item for item in self._history if item["ts"] >= cutoff]
        payload = {
            "windowSec": window,
            "intervalMs": HISTORY_SAMPLE_INTERVAL_MS,
            "samples": [
                {
                    "ts": item["ts"],
                    "agentsOnline": item["agentsOnline"],
                    "tunnels": item["tunnels"],
                    "connections": item["connections"],
                }
                for item in samples
            ],
            "device": None,
        }
        key = (device or "").strip()
        if key:
            series = []
            for item in samples:
                metrics = item["devices"].get(key)
                if metrics is None:
                    continue
                series.append({"ts": item["ts"], **metrics})
            payload["device"] = {"key": key, "samples": series}
        return payload

    def invite_stats(self) -> List[dict]:
        """按任务聚合邀请结果，面板任务页展示成功率与待处理数。"""
        return self.store.invite_counts()

    def tickets(self) -> List[dict]:
        """面板票据页：跨组织列出登记票据（不含明文与哈希），并给出可用状态。

        票据只增不删，按签发时间倒序只返回最近 ``MAX_ADMIN_TICKETS`` 张，
        避免长期运行后一次拉全量把面板拖慢。
        """
        at = now_ms()
        result = []  # type: List[dict]
        for org in self.store.list_orgs():
            for ticket in self.store.list_tickets(org["orgId"]):
                item = dict(ticket)
                item["masterName"] = org["masterName"]
                if item["revoked"]:
                    status = "revoked"
                elif item["used"] >= item["maxUses"]:
                    status = "exhausted"
                elif item["expiresAt"] <= at:
                    status = "expired"
                else:
                    status = "active"
                item["status"] = status
                result.append(item)
        result.sort(key=lambda item: item.get("createdAt") or 0, reverse=True)
        return result[:MAX_ADMIN_TICKETS]

    def tunnel_stats(self) -> List[dict]:
        """按任务聚合当前活跃隧道的双向字节数。"""
        getter = getattr(self.tunnel_manager, "stats", None)
        if getter is None:
            return []
        result = []
        for job_id, tunnel_ids in list(self._job_tunnels.items()):
            detail = getter(tunnel_ids) or {}
            bytes_in = sum(int(item.get("bytesIn") or 0) for item in detail.values())
            bytes_out = sum(int(item.get("bytesOut") or 0) for item in detail.values())
            result.append(
                {
                    "jobId": job_id,
                    "tunnels": len(detail),
                    "bytesIn": bytes_in,
                    "bytesOut": bytes_out,
                }
            )
        return result

    def jobs(self) -> List[dict]:
        return self.store.list_jobs()

    def audit(self, limit: int = 200) -> List[dict]:
        return self.store.list_audit(limit)

    def audit_search(
        self,
        limit: int = 200,
        before: Optional[int] = None,
        kind: str = "",
        org: str = "",
        device: str = "",
        job: str = "",
        q: str = "",
        since: Optional[int] = None,
        until: Optional[int] = None,
    ) -> dict:
        """面板审计页：服务端检索 + 游标分页，返回 {items, nextBefore, limit}。"""
        items, next_before = self.store.query_audit(
            limit=limit,
            before_id=before,
            kind=(kind or "").strip() or None,
            org_id=(org or "").strip() or None,
            device_id=(device or "").strip() or None,
            job_id=(job or "").strip() or None,
            since_ms=since,
            until_ms=until,
            keyword=(q or "").strip() or None,
        )
        return {
            "items": items,
            "nextBefore": next_before,
            "limit": max(1, min(1000, int(limit))),
        }

    async def kill_job(self, job_id: str) -> bool:
        job = self.store.get_job(job_id)
        if job is None:
            return False
        self.job_manager.close(job_id)
        await self.invites.cancel_job(job_id)
        self._close_tunnels(self._job_tunnels.pop(job_id, set()))
        self._cleanup_job_extras(job["orgId"], job_id)
        self._write_audit("job.killed", org_id=job["orgId"], job_id=job_id, detail={"source": "admin"})
        await self._notify_masters(
            job["orgId"], {"type": "master.events", "event": "jobClosed", "jobId": job_id, "ts": now_ms()}
        )
        return True

    async def revoke_org(self, org_id: str) -> bool:
        org = self.store.get_org(org_id)
        if org is None:
            return False
        self.store.set_org_status(org_id, "revoked")
        self._write_audit("org.revoked", org_id=org_id, detail={"source": "admin"})
        # 组织被吊销时同步关闭该组织全部隧道，避免已停用组织继续传输数据
        for job_id in list(self._job_tunnels.keys()):
            job = self.job_manager.get(job_id)
            if job is not None and job.get("orgId") == org_id:
                self._close_tunnels(self._job_tunnels.pop(job_id, set()))
        for job in self.store.close_org_open_jobs(org_id):
            await self.invites.cancel_job(job["jobId"])
            self._write_audit(
                "job.closed",
                org_id=org_id,
                job_id=job["jobId"],
                detail={"reason": "org_revoked"},
            )
        for conn in list(self._masters.get(org_id, {}).values()):
            await conn.send(
                {"type": "error", "code": protocol.CODE_ORG_DISABLED, "message": "组织已被吊销", "retryable": False}
            )
            conn.close()
        for conn in self.registry.by_org(org_id):
            self.registry.unregister(conn.conn_id)
            with contextlib.suppress(Exception):
                conn.writer.close()
        return True

    async def revoke_ticket(self, ticket_id: str) -> bool:
        """面板吊销登记票据：跨组织定位后置为 revoked，票据立即不可再登记。"""
        try:
            org_id = self.store.revoke_ticket_any(ticket_id)
        except ValueError:
            return False
        self._write_audit(
            "ticket.revoked",
            org_id=org_id,
            detail={"source": "admin", "ticketId": ticket_id},
        )
        return True

    async def revoke_tickets(self, ticket_ids: List[str]) -> dict:
        """面板批量吊销票据：逐个跨组织定位，返回成功与不存在的票据 ID。"""
        revoked = []  # type: List[str]
        missing = []  # type: List[str]
        for ticket_id in ticket_ids:
            try:
                org_id = self.store.revoke_ticket_any(ticket_id)
            except ValueError:
                missing.append(ticket_id)
                continue
            revoked.append(ticket_id)
            self._write_audit(
                "ticket.revoked",
                org_id=org_id,
                detail={"source": "admin", "ticketId": ticket_id, "batch": True},
            )
        return {"requested": len(ticket_ids), "revoked": revoked, "missing": missing}

    async def offline_device(self, device_id: str) -> bool:
        found = False
        for conn in list(self.registry.all()):
            if conn.device_id != device_id:
                continue
            found = True
            self.registry.unregister(conn.conn_id)
            with contextlib.suppress(Exception):
                conn.writer.close()
            self._write_audit(
                "device.offline", org_id=conn.org_id, device_id=device_id, detail={"source": "admin"}
            )
            await self._notify_masters(
                conn.org_id,
                {"type": "master.events", "event": "deviceOffline", "deviceId": device_id,
                 "reason": "admin", "ts": now_ms()},
            )
        return found

    def _tunnel_count(self) -> int:
        counter = getattr(self.tunnel_manager, "count", None)
        if counter is None:
            return 0
        with contextlib.suppress(Exception):
            return int(counter())
        return 0


# 供 server 之外的模块显式引用，避免重复常量
__all__ = ["RelayServer", "MASTER_TOKEN_TTL_MS", "DEVICE_TOKEN_TTL_MS"]
