"""管理面板：ThreadingHTTPServer + 内嵌 admin.html。

路由（见 relay/CONTRACT.md §9）：

- ``GET /``            内嵌静态页（无需鉴权，页面内再输入 token）
- ``GET /healthz``     存活探针（免鉴权）
- ``GET /metrics``     Prometheus 文本指标（接受长期令牌，或登录后的会话令牌）
- ``POST /api/session`` 登录：``{"token": "...", "code": "123456"}``
  （配置 ``adminTotpSecret`` 时必须带动态码），返回短期会话令牌
- ``POST /api/logout`` 注销当前会话令牌
- ``GET /api/session`` 当前会话信息（类型、到期时间、是否启用二次因子）
- ``GET /api/overview|orgs|devices|jobs|audit|tickets|masters``
  （``/api/audit`` 支持 ``limit/before/kind/org/device/job/q/since/until`` 服务端检索）
- ``POST /api/jobs/{id}/kill``、``/api/orgs/{id}/revoke``、``/api/devices/{id}/offline``、
  ``/api/tickets/{id}/revoke``、``/api/tickets/revoke``（批量，请求体 ``{"ids": [...]}``）

鉴权分两层：``adminToken`` 是长期凭据（可配置绝对过期时间），用于登录与
Prometheus 抓取；登录成功后签发内存里的短期会话令牌（默认 12 小时），面板后续
请求都用它。配置 ``adminTotpSecret`` 后，除 ``/metrics`` 外的面板 API 不再接受
长期令牌，必须先用 token + TOTP 动态码换会话，避免拿到 token 就绕过二次因子。

provider 为注入对象，按契约方法名调用；方法缺失时列表类接口返回空数据、
破坏性操作返回 501，绝不让面板线程崩溃。provider 的方法允许是 ``async def``：
面板跑在独立线程，这里会通过 ``run_coroutine_threadsafe`` 调度到 provider 暴露的
事件循环（``provider.loop``）上执行并同步等待结果。
"""

from __future__ import annotations

import asyncio
import dataclasses
import hashlib
import hmac
import inspect
import json
import logging
import os
import re
import secrets
import ssl
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any, Optional, Tuple
from urllib.parse import parse_qs, unquote, urlparse

from .totp import TotpVerifier

_LOG = logging.getLogger(__name__)

_MODULE_DIR = os.path.dirname(os.path.abspath(__file__))
_HTML_PATH = os.path.join(_MODULE_DIR, "admin.html")

_DEFAULT_AUDIT_LIMIT = 200
_MAX_AUDIT_LIMIT = 1000
_DEFAULT_ADMIN_PORT = 9443
# 面板只读接口没有请求体：拒绝超大 Content-Length，避免恶意分配内存
_MAX_BODY_BYTES = 64 * 1024
# 批量撤销票据单次上限：面板一次最多勾选的数量
_MAX_BATCH_TICKETS = 100
# 单 IP 认证失败限速：60 秒内超过 10 次直接 429
_AUTH_WINDOW_SEC = 60.0
_AUTH_MAX_FAILURES = 10
_AUTH_LOCK = threading.Lock()
_AUTH_FAILURES = {}  # type: dict[str, list[float]]
# 失败记录只在内存里：超过上限时清理过期 IP，避免被随机来源撑大
_AUTH_MAX_IPS = 512
# provider 的异步动作需要等事件循环执行完；超时即认为动作卡住
_ADMIN_CALL_TIMEOUT_SEC = 10.0
# 面板会话默认 12 小时；到点后必须重新登录（内存存储，relay 重启即失效）
_DEFAULT_SESSION_TTL_SEC = 12 * 3600
# 会话空闲上限：默认 30 分钟无请求即失效，0 表示只受绝对有效期约束
_DEFAULT_SESSION_IDLE_SEC = 30 * 60
# 会话最多保留数量：防止无限登录把内存撑大
_MAX_SESSIONS = 256
# 过期会话保留的宽限：期间继续返回 session_expired，避免面板多个并发请求
# 在第一次清理后把「过期」误报成「令牌无效」并触发失败限速
_SESSION_GRACE_MS = 5 * 60 * 1000

_SESSION_LOCK = threading.Lock()
_SESSIONS = {}  # type: dict[str, dict]


def _now_ms() -> int:
    return int(time.time() * 1000)


def _token_digest(token: str) -> str:
    return hashlib.sha256(token.encode("utf-8")).hexdigest()


def _prune_sessions(now: int) -> None:
    """清理过期超过宽限期的会话；调用方需持有 _SESSION_LOCK。"""
    for key in [
        k for k, item in _SESSIONS.items()
        if item["expiresAt"] + _SESSION_GRACE_MS <= now
    ]:
        _SESSIONS.pop(key, None)


def _session_create(ttl_sec: int, remote: str, idle_sec: int = 0) -> dict:
    """签发短期会话令牌；返回明文 token 与到期时间。

    ``idle_sec > 0`` 时同时启用空闲超时：浏览器关闭后不再有请求，
    会话最多保留该时长，避免旧令牌在内存里一直有效到绝对到期。
    """
    now = _now_ms()
    token = secrets.token_urlsafe(32)
    expires_at = now + max(1, int(ttl_sec)) * 1000
    with _SESSION_LOCK:
        _prune_sessions(now)
        if len(_SESSIONS) >= _MAX_SESSIONS:
            # 超限时丢弃最早到期的一个，避免登录接口被刷爆内存
            oldest = min(_SESSIONS.items(), key=lambda item: item[1]["expiresAt"])
            _SESSIONS.pop(oldest[0], None)
        _SESSIONS[_token_digest(token)] = {
            "expiresAt": expires_at,
            "createdAt": now,
            "lastSeenAt": now,
            "idleMs": max(0, int(idle_sec)) * 1000,
            "remote": remote,
        }
    return {"token": token, "expiresAt": expires_at, "ttlSec": max(1, int(ttl_sec))}


def _session_lookup(token: str, now: int, remote: Optional[str] = None) -> Any:
    """按会话令牌查记录：返回记录、``expired`` / ``idle`` / ``remote_changed`` 或 None。

    过期记录在宽限期内保留，让同一令牌的并发请求都得到 ``session_expired``，
    而不是第一次清理后变成 ``unauthorized``。
    来源地址与会话签发时不符时返回 ``remote_changed``：令牌被复制到其他主机时
    必须重新登录（反向代理场景下来源 IP 固定，不会误伤）。
    空闲超过会话设置的空闲上限时返回 ``idle``；每次命中都会刷新活跃时间。
    """
    key = _token_digest(token)
    with _SESSION_LOCK:
        item = _SESSIONS.get(key)
        if item is None:
            return None
        if item["expiresAt"] <= now:
            return "expired"
        recorded = item.get("remote")
        if remote is not None and recorded and recorded != remote:
            return "remote_changed"
        idle_ms = int(item.get("idleMs") or 0)
        last_seen = int(item.get("lastSeenAt") or item["createdAt"])
        if idle_ms > 0 and now - last_seen >= idle_ms:
            return "idle"
        item["lastSeenAt"] = now
        return dict(item)


def _session_revoke(token: str) -> bool:
    with _SESSION_LOCK:
        return _SESSIONS.pop(_token_digest(token), None) is not None


def _session_count() -> int:
    now = _now_ms()
    with _SESSION_LOCK:
        _prune_sessions(now)
        return len(_SESSIONS)



async def _await_result(awaitable: Any) -> Any:
    """把 provider 返回的协程包装成可跨线程调度的协程。"""
    return await awaitable

# 面板是单文件内联页面：只允许自身资源与内联样式/脚本，禁止被嵌套
_SECURITY_HEADERS = {
    "X-Content-Type-Options": "nosniff",
    "X-Frame-Options": "DENY",
    "Referrer-Policy": "no-referrer",
    "Permissions-Policy": "camera=(), microphone=(), geolocation=()",
    "Content-Security-Policy": (
        "default-src 'self'; script-src 'self' 'unsafe-inline'; "
        "style-src 'self' 'unsafe-inline'; img-src 'self' data:; "
        "connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"
    ),
}

# 鉴权失败原因 → (错误码, 提示)；错误码同时用于面板前端区分「过期 / 需登录」
_AUTH_ERRORS = {
    "unauthorized": ("unauthorized", "缺少或无效的 Bearer token"),
    "token_expired": ("token_expired", "面板令牌已过期，请更新 relay.json 的 adminToken"),
    "session_required": (
        "session_required",
        "已启用二次因子，请先用 admin token 与动态码登录获取会话令牌",
    ),
    "session_expired": ("session_expired", "会话已过期，请重新登录"),
    "session_idle": ("session_expired", "会话空闲过久，请重新登录"),
    "session_remote_changed": (
        "session_remote_changed",
        "会话来源地址已变化，请重新登录",
    ),
}


def _auth_recent(ip: str) -> list:
    """返回该 IP 在窗口内的失败时间戳，并顺手清理过期记录。"""
    now = time.time()
    with _AUTH_LOCK:
        stamps = [item for item in _AUTH_FAILURES.get(ip, []) if now - item < _AUTH_WINDOW_SEC]
        if stamps:
            _AUTH_FAILURES[ip] = stamps
        else:
            _AUTH_FAILURES.pop(ip, None)
    return stamps


def _auth_blocked(ip: str) -> bool:
    return len(_auth_recent(ip)) >= _AUTH_MAX_FAILURES


def _auth_record_failure(ip: str) -> None:
    now = time.time()
    with _AUTH_LOCK:
        stamps = [item for item in _AUTH_FAILURES.get(ip, []) if now - item < _AUTH_WINDOW_SEC]
        stamps.append(now)
        _AUTH_FAILURES[ip] = stamps[-_AUTH_MAX_FAILURES:]
        if len(_AUTH_FAILURES) > _AUTH_MAX_IPS:
            expired = [
                key for key, item in _AUTH_FAILURES.items()
                if not item or now - item[-1] >= _AUTH_WINDOW_SEC
            ]
            for key in expired:
                _AUTH_FAILURES.pop(key, None)
            # 仍然超限说明是大量随机来源在刷：只淘汰最早失败的一半，
            # 不能整表清空（清空等于让所有正在被限速的来源立刻解封）
            if len(_AUTH_FAILURES) > _AUTH_MAX_IPS:
                ordered = sorted(
                    _AUTH_FAILURES.items(),
                    key=lambda item: item[1][-1] if item[1] else 0.0,
                )
                overflow = len(ordered) - _AUTH_MAX_IPS
                for key, _stamps in ordered[: max(overflow, 1)]:
                    _AUTH_FAILURES.pop(key, None)


def _auth_clear(ip: str) -> None:
    with _AUTH_LOCK:
        _AUTH_FAILURES.pop(ip, None)


def _invoke(provider: Any, name: str, *args: Any, **kwargs: Any) -> Any:
    """调用 provider 方法；异步方法调度到 provider.loop 上并同步等结果。

    调用方会先用 ``callable`` 判断方法是否存在；这里再兜一层。awaitable 但没有
    可用事件循环时抛 RuntimeError，由调用方转成 500，避免把未 await 的协程当结果返回。
    """
    handler = getattr(provider, name, None)
    if not callable(handler):
        raise AttributeError("provider 缺少方法 %s" % name)
    result = handler(*args, **kwargs)
    if not inspect.isawaitable(result):
        return result
    loop = getattr(provider, "loop", None)
    if loop is None or not loop.is_running():
        if inspect.iscoroutine(result):
            result.close()
        raise RuntimeError("provider.%s 是异步接口，但 relay 事件循环不可用" % name)
    future = asyncio.run_coroutine_threadsafe(_await_result(result), loop)
    try:
        return future.result(timeout=_ADMIN_CALL_TIMEOUT_SEC)
    except Exception:
        future.cancel()
        raise


# GET 路由 → provider 方法
_GET_ROUTES = {
    "/api/overview": "overview",
    "/api/orgs": "orgs",
    "/api/devices": "devices",
    "/api/jobs": "jobs",
    "/api/audit": "audit",
    "/api/metrics": "metrics_snapshot",
    "/api/history": "history",
    "/api/invites": "invite_stats",
    "/api/tunnel-stats": "tunnel_stats",
    "/api/tickets": "tickets",
    "/api/masters": "masters",
}

# POST 路由：正则 → provider 方法
_POST_ROUTES = (
    (re.compile(r"^/api/jobs/([^/]+)/kill$"), "kill_job"),
    (re.compile(r"^/api/orgs/([^/]+)/revoke$"), "revoke_org"),
    (re.compile(r"^/api/devices/([^/]+)/offline$"), "offline_device"),
    (re.compile(r"^/api/tickets/([^/]+)/revoke$"), "revoke_ticket"),
)


def _load_index_html() -> bytes:
    """读取同目录 admin.html；缺失时返回最小占位页。"""
    try:
        with open(_HTML_PATH, "rb") as handle:
            return handle.read()
    except OSError as exc:
        _LOG.warning("加载 admin.html 失败: %s", exc)
        return (
            '<!doctype html><meta charset="utf-8">'
            "<title>AstroMan Relay</title>"
            "<p>admin.html 缺失，请检查安装包完整性。</p>"
        ).encode("utf-8")


_INDEX_HTML = _load_index_html()


def _jsonable(value: Any, depth: int = 0) -> Any:
    """把 provider 返回值转成可 JSON 序列化的结构（容错处理）。"""
    if depth > 8:
        return str(value)
    if value is None or isinstance(value, (str, int, float, bool)):
        return value
    if isinstance(value, dict):
        return {str(key): _jsonable(item, depth + 1) for key, item in value.items()}
    if isinstance(value, (list, tuple, set, frozenset)):
        return [_jsonable(item, depth + 1) for item in value]
    if dataclasses.is_dataclass(value) and not isinstance(value, type):
        return _jsonable(dataclasses.asdict(value), depth + 1)
    if isinstance(value, bytes):
        return value.decode("utf-8", "replace")
    return str(value)


def _split_addr(addr: str) -> Tuple[str, int]:
    """解析 ``host:port``，支持 ``[::1]:9443``。"""
    text = (addr or "").strip()
    if not text:
        return "127.0.0.1", _DEFAULT_ADMIN_PORT
    if text.startswith("["):
        host, _, rest = text[1:].partition("]")
        port_text = rest.lstrip(":")
        return host, int(port_text) if port_text else _DEFAULT_ADMIN_PORT
    host, sep, port_text = text.rpartition(":")
    if not sep:
        return text, _DEFAULT_ADMIN_PORT
    return (host or "0.0.0.0"), int(port_text)


def _audit_limit(query: str) -> int:
    """从查询串取 limit，默认 200，范围 1..1000。"""
    try:
        values = parse_qs(query).get("limit") or []
        limit = int(values[0]) if values else _DEFAULT_AUDIT_LIMIT
    except (TypeError, ValueError):
        limit = _DEFAULT_AUDIT_LIMIT
    return max(1, min(_MAX_AUDIT_LIMIT, limit))


def _audit_query(query: str) -> dict:
    """解析审计检索参数：游标、事件类型、组织/设备/任务与关键字。"""
    params = parse_qs(query)

    def one(key: str) -> str:
        values = params.get(key) or []
        return (values[0] if values else "").strip()

    def number(key: str) -> Optional[int]:
        text = one(key)
        if not text:
            return None
        try:
            return int(text)
        except ValueError:
            return None

    return {
        "limit": _audit_limit(query),
        "before": number("before"),
        "kind": one("kind"),
        "org": one("org"),
        "device": one("device"),
        "job": one("job"),
        "q": one("q"),
        "since": number("since"),
        "until": number("until"),
    }


class _AdminRequestHandler(BaseHTTPRequestHandler):
    server_version = "AstroManRelayAdmin/1.0"
    protocol_version = "HTTP/1.1"
    # 单连接 socket 读写超时：keep-alive 空闲连接与慢速 header 攻击都会在 30s 后回收，
    # 避免每个空转连接长期占住一个 handler 线程（ThreadingHTTPServer 每连接一线程）
    timeout = 30

    # 由 AdminServer 在生成处理器子类时注入
    admin_token = ""
    provider: Any = None
    # 长期令牌的绝对过期时间（毫秒），None 表示不过期
    token_expires_at = None  # type: Optional[int]
    # 二次因子校验器；None 表示未启用
    totp_verifier = None  # type: Optional[TotpVerifier]
    # 登录后会话令牌的有效期（秒）
    session_ttl_sec = _DEFAULT_SESSION_TTL_SEC
    # 会话空闲上限（秒）：0 表示不启用空闲超时
    session_idle_sec = _DEFAULT_SESSION_IDLE_SEC

    def __init__(self, *args: Any, **kwargs: Any) -> None:
        self._auth_kind = ""
        self._auth_expires_at = None  # type: Optional[int]
        super().__init__(*args, **kwargs)

    # ------------------------------------------------------------ 基础覆盖

    def log_message(self, fmt: str, *args: Any) -> None:  # noqa: D102 - 覆盖父类
        _LOG.debug("%s - %s", self.address_string(), fmt % args)

    def do_GET(self) -> None:  # noqa: N802 - BaseHTTPRequestHandler 约定
        self._dispatch("GET")

    def do_HEAD(self) -> None:  # noqa: N802
        self._dispatch("HEAD")

    def do_POST(self) -> None:  # noqa: N802
        self._dispatch("POST")

    # ------------------------------------------------------------ 分发

    def _dispatch(self, method: str) -> None:
        try:
            parsed = urlparse(self.path)
            path = parsed.path or "/"
            if len(path) > 1:
                path = path.rstrip("/") or "/"
            if method == "POST":
                body = self._read_body()
                if body is None:
                    return

            if path == "/healthz":
                self._send_json(200, {"ok": True, "ts": int(time.time() * 1000)})
                return
            if path == "/" and method in ("GET", "HEAD"):
                self._send_bytes(200, _INDEX_HTML, "text/html; charset=utf-8")
                return
            ip = self._client_ip()
            if _auth_blocked(ip):
                _LOG.warning("管理面板认证失败过多，暂时拒绝 ip=%s", ip)
                self._send_json(
                    429,
                    {"error": "too_many_attempts", "message": "认证失败过多，请稍后再试"},
                    extra_headers={"Retry-After": str(int(_AUTH_WINDOW_SEC))},
                )
                return
            if path == "/api/session" and method == "POST":
                # 登录接口本身不接受 Bearer：用请求体里的 token + 动态码换会话
                self._handle_login(body if method == "POST" else b"", ip)
                return
            kind, expires_at, reason = self._authenticate(path)
            if kind is None:
                # 只有「令牌无效」计入暴力尝试；会话过期 / 需登录 / 令牌过期是正常状态，
                # 否则面板自动刷新时会并发打 401，把合法用户误锁成 429
                if reason == "unauthorized":
                    _auth_record_failure(ip)
                error, message = _AUTH_ERRORS.get(
                    reason or "", _AUTH_ERRORS["unauthorized"]
                )
                self._send_json(401, {"error": error, "message": message})
                return
            _auth_clear(ip)
            self._auth_kind = kind
            self._auth_expires_at = expires_at
            if path == "/api/logout" and method == "POST":
                self._handle_logout()
                return
            if path == "/metrics" and method in ("GET", "HEAD"):
                self._handle_metrics()
                return
            if method in ("GET", "HEAD"):
                self._handle_get(path, parsed.query)
            else:
                self._handle_post(path, body if method == "POST" else b"")
        except (BrokenPipeError, ConnectionResetError):
            return
        except Exception as exc:  # noqa: BLE001 - 面板线程不允许崩溃
            _LOG.exception("管理面板处理请求失败: %s", exc)
            self._safe_send_json(
                500, {"error": "internal", "message": str(exc)}
            )

    def _handle_get(self, path: str, query: str) -> None:
        if path == "/api/session":
            self._send_session_info()
            return
        method_name = _GET_ROUTES.get(path)
        if method_name is None:
            self._send_json(404, {"error": "not_found", "path": path})
            return

        args: Tuple[Any, ...] = ()
        kwargs = {}  # type: dict
        if method_name == "audit":
            filters = _audit_query(query)
            if callable(getattr(self.provider, "audit_search", None)):
                # 新版 provider：服务端分页与检索，返回 {items, nextBefore}
                method_name = "audit_search"
                kwargs = filters
            else:
                args = (filters["limit"],)
        elif method_name == "history":
            params = parse_qs(query)
            try:
                window = int((params.get("window") or ["900"])[0])
            except (TypeError, ValueError):
                window = 900
            device = (params.get("device") or [""])[0]
            args = (window, device)

        handler = getattr(self.provider, method_name, None)
        if not callable(handler):
            # provider 缺少该能力：返回空数据而不是报错
            self._send_json(200, {} if method_name == "overview" else [])
            return

        try:
            payload = _invoke(self.provider, method_name, *args, **kwargs)
        except Exception as exc:  # noqa: BLE001
            _LOG.warning("provider.%s 调用失败: %s", method_name, exc)
            self._send_json(500, {"error": "provider_error", "message": str(exc)})
            return
        self._send_json(200, payload)

    def _handle_metrics(self) -> None:
        """Prometheus 文本指标：抓取端用 Bearer token 鉴权（见 docs/deployment/relay-deployment.md）。"""
        handler = getattr(self.provider, "metrics_prometheus", None)
        if not callable(handler):
            text = ""
        else:
            try:
                text = _invoke(self.provider, "metrics_prometheus")
            except Exception as exc:  # noqa: BLE001
                _LOG.warning("provider.metrics_prometheus 调用失败: %s", exc)
                self._send_json(500, {"error": "provider_error", "message": str(exc)})
                return
        if not isinstance(text, str):
            text = ""
        if text and not text.endswith("\n"):
            text += "\n"
        self._send_bytes(
            200, text.encode("utf-8"), "text/plain; version=0.0.4; charset=utf-8"
        )

    def _handle_post(self, path: str, body: bytes) -> None:
        if path == "/api/tickets/revoke":
            self._handle_batch_revoke(body)
            return
        for pattern, method_name in _POST_ROUTES:
            match = pattern.match(path)
            if match is None:
                continue
            target_id = unquote(match.group(1))
            handler = getattr(self.provider, method_name, None)
            if not callable(handler):
                self._send_json(501, {"error": "unsupported", "method": method_name})
                return
            try:
                result = _invoke(self.provider, method_name, target_id)
            except Exception as exc:  # noqa: BLE001
                _LOG.warning("provider.%s 调用失败: %s", method_name, exc)
                self._send_json(
                    500, {"error": "provider_error", "message": str(exc)}
                )
                return
            if result is False:
                # provider 用 False 表示目标不存在（任务已关、设备已离线、票据已删）
                self._send_json(
                    404,
                    {
                        "error": "not_found",
                        "action": method_name,
                        "target": target_id,
                        "message": "目标不存在或状态已变化",
                    },
                )
                return
            self._send_json(
                200,
                {
                    "ok": True,
                    "action": method_name,
                    "target": target_id,
                    "result": result,
                },
            )
            return
        self._send_json(404, {"error": "not_found", "path": path})

    def _handle_batch_revoke(self, body: bytes) -> None:
        """批量吊销票据：请求体 ``{"ids": ["tk-1", ...]}``，单次最多 100 张。"""
        try:
            payload = json.loads(body.decode("utf-8") or "{}")
        except (UnicodeDecodeError, ValueError):
            self._send_json(400, {"error": "bad_request", "message": "请求体不是合法 JSON"})
            return
        ids = payload.get("ids") if isinstance(payload, dict) else None
        if not isinstance(ids, list) or not ids:
            self._send_json(400, {"error": "bad_request", "message": "ids 需为非空数组"})
            return
        cleaned = []  # type: list
        for item in ids:
            if not isinstance(item, str) or not item.strip():
                self._send_json(
                    400, {"error": "bad_request", "message": "ids 只能包含非空字符串"}
                )
                return
            cleaned.append(item.strip())
        # 去重但保留顺序：重复 ID 不应占用批量额度
        unique = list(dict.fromkeys(cleaned))
        if len(unique) > _MAX_BATCH_TICKETS:
            self._send_json(
                400,
                {
                    "error": "bad_request",
                    "message": "单次最多撤销 %d 张票据" % _MAX_BATCH_TICKETS,
                },
            )
            return
        handler = getattr(self.provider, "revoke_tickets", None)
        if not callable(handler):
            self._send_json(501, {"error": "unsupported", "method": "revoke_tickets"})
            return
        try:
            result = _invoke(self.provider, "revoke_tickets", unique)
        except Exception as exc:  # noqa: BLE001
            _LOG.warning("provider.revoke_tickets 调用失败: %s", exc)
            self._send_json(500, {"error": "provider_error", "message": str(exc)})
            return
        self._send_json(200, {"ok": True, "action": "revoke_tickets", "result": result})

    # ------------------------------------------------------------ 鉴权与响应

    def _bearer(self) -> str:
        header = self.headers.get("Authorization", "") if self.headers else ""
        if not header.lower().startswith("bearer "):
            return ""
        return header[7:].strip()

    def _long_token_expired(self, now: int) -> bool:
        return self.token_expires_at is not None and now >= int(self.token_expires_at)

    def _authenticate(self, path: str) -> Tuple[Optional[str], Optional[int], str]:
        """校验 Bearer：返回 (类型, 到期时间, 失败原因)。

        类型为 ``static``（长期令牌）或 ``session``（登录后的会话令牌）。
        启用二次因子后，长期令牌只保留 ``/metrics`` 抓取用途。
        """
        supplied = self._bearer()
        if not supplied:
            return None, None, "unauthorized"
        now = _now_ms()
        expected = self.admin_token or ""
        if expected and hmac.compare_digest(
            supplied.encode("utf-8"), expected.encode("utf-8")
        ):
            if self._long_token_expired(now):
                return None, None, "token_expired"
            if self.totp_verifier is not None and path != "/metrics":
                return None, None, "session_required"
            return "static", self.token_expires_at, ""
        record = _session_lookup(supplied, now, self._client_ip())
        if record == "expired":
            return None, None, "session_expired"
        if record == "idle":
            return None, None, "session_idle"
        if record == "remote_changed":
            # 不计入失败限速：这通常不是猜令牌，而是令牌被复制或 NAT 出口变化
            _LOG.warning("面板会话来源地址变化，拒绝使用 ip=%s", self._client_ip())
            return None, None, "session_remote_changed"
        if record is None:
            return None, None, "unauthorized"
        return "session", record["expiresAt"], ""

    def _handle_login(self, body: bytes, ip: str) -> None:
        """登录：校验长期令牌与（可选的）TOTP 动态码，签发短期会话令牌。"""
        if not body.strip():
            self._send_json(400, {"error": "bad_request", "message": "请求体不能为空"})
            return
        try:
            payload = json.loads(body.decode("utf-8"))
        except (UnicodeDecodeError, ValueError):
            self._send_json(400, {"error": "bad_request", "message": "请求体不是合法 JSON"})
            return
        if not isinstance(payload, dict):
            self._send_json(400, {"error": "bad_request", "message": "请求体必须是 JSON 对象"})
            return
        token = payload.get("token")
        code = payload.get("code")
        token = token if isinstance(token, str) else ""
        code = code if isinstance(code, str) else ""
        now = _now_ms()
        expected = self.admin_token or ""
        if not expected or not hmac.compare_digest(
            token.encode("utf-8"), expected.encode("utf-8")
        ):
            _auth_record_failure(ip)
            _LOG.warning("面板登录失败（令牌无效） ip=%s", ip)
            self._send_json(
                401,
                {"error": "unauthorized", "message": "admin token 不正确"},
            )
            return
        if self._long_token_expired(now):
            _auth_record_failure(ip)
            _LOG.warning("面板登录失败（令牌过期） ip=%s", ip)
            self._send_json(
                401,
                {"error": "token_expired", "message": "面板令牌已过期，请更新 relay.json 的 adminToken"},
            )
            return
        verifier = self.totp_verifier
        if verifier is not None:
            if not code.strip():
                _auth_record_failure(ip)
                self._send_json(
                    401, {"error": "code_required", "message": "需要认证器 App 的 6 位动态码"}
                )
                return
            if not verifier.verify(code):
                _auth_record_failure(ip)
                _LOG.warning("面板登录失败（动态码无效或重复） ip=%s", ip)
                self._send_json(
                    401,
                    {"error": "code_invalid", "message": "动态码无效、已过期或已被使用"},
                )
                return
        _auth_clear(ip)
        session = _session_create(self.session_ttl_sec, ip, self.session_idle_sec)
        _LOG.info("面板登录成功 ip=%s totp=%s", ip, verifier is not None)
        self._send_json(
            200,
            {
                "ok": True,
                "token": session["token"],
                "expiresAt": session["expiresAt"],
                "ttlSec": session["ttlSec"],
                "totp": verifier is not None,
                "tokenExpiresAt": self.token_expires_at,
            },
        )

    def _handle_logout(self) -> None:
        token = self._bearer()
        revoked = _session_revoke(token) if token else False
        self._send_json(200, {"ok": True, "revoked": revoked})

    def _send_session_info(self) -> None:
        """当前登录状态：面板据此展示会话到期时间与二次因子是否启用。"""
        self._send_json(
            200,
            {
                "authenticated": True,
                "kind": self._auth_kind,
                "expiresAt": self._auth_expires_at,
                "ttlSec": self.session_ttl_sec,
                "idleSec": self.session_idle_sec,
                "totp": self.totp_verifier is not None,
                "tokenExpiresAt": self.token_expires_at,
                "sessions": _session_count(),
            },
        )

    def _client_ip(self) -> str:
        try:
            return str(self.client_address[0])
        except (IndexError, TypeError):
            return "unknown"

    def _read_body(self) -> Optional[bytes]:
        """读取 POST 请求体；超过上限直接 413 并返回 None。"""
        try:
            length = int(self.headers.get("Content-Length") or 0)
        except (TypeError, ValueError):
            length = 0
        if length > _MAX_BODY_BYTES:
            self._send_json(
                413,
                {"error": "payload_too_large", "message": "请求体超过面板允许的大小"},
            )
            return None
        if length <= 0:
            return b""
        try:
            return self.rfile.read(length)
        except OSError:
            return b""

    def _send_json(
        self, status: int, payload: Any, extra_headers: Optional[dict] = None
    ) -> None:
        body = json.dumps(_jsonable(payload), ensure_ascii=False).encode("utf-8")
        self._send_bytes(status, body, "application/json; charset=utf-8", extra_headers)

    def _safe_send_json(self, status: int, payload: Any) -> None:
        try:
            self._send_json(status, payload)
        except Exception:  # noqa: BLE001 - 响应已发出或连接已断开
            pass

    def _send_bytes(
        self,
        status: int,
        body: bytes,
        content_type: str,
        extra_headers: Optional[dict] = None,
    ) -> None:
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        for name, value in _SECURITY_HEADERS.items():
            self.send_header(name, value)
        for name, value in (extra_headers or {}).items():
            self.send_header(str(name), str(value))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)


class AdminServer:
    def __init__(
        self,
        addr: str,
        token: str,
        provider: Any,
        tls: Optional[ssl.SSLContext] = None,
        token_expires_at: Optional[int] = None,
        totp_secret: str = "",
        session_ttl_sec: int = _DEFAULT_SESSION_TTL_SEC,
        session_idle_sec: int = _DEFAULT_SESSION_IDLE_SEC,
    ) -> None:
        self.addr = addr
        self.token = token or ""
        self.provider = provider
        self.tls = tls
        self.token_expires_at = token_expires_at
        self.session_ttl_sec = max(1, int(session_ttl_sec or _DEFAULT_SESSION_TTL_SEC))
        # 0 表示不启用空闲超时；负数按 0 处理
        self.session_idle_sec = max(0, int(session_idle_sec or 0))
        # 密钥非法时直接报错：宁可启动失败，也不要留下「以为开了二次因子」的错误配置
        self.totp_verifier = TotpVerifier(totp_secret) if totp_secret.strip() else None
        self._httpd: Optional[ThreadingHTTPServer] = None
        self._thread: Optional[threading.Thread] = None

    # ------------------------------------------------------------ 生命周期

    def start(self) -> None:
        """启动面板（后台线程），重复调用无副作用。"""
        if self._httpd is not None:
            return
        host, port = _split_addr(self.addr)
        handler_cls = type(
            "BoundAdminHandler",
            (_AdminRequestHandler,),
            {
                "admin_token": self.token,
                "provider": self.provider,
                "token_expires_at": self.token_expires_at,
                "totp_verifier": self.totp_verifier,
                "session_ttl_sec": self.session_ttl_sec,
                "session_idle_sec": self.session_idle_sec,
            },
        )
        httpd = ThreadingHTTPServer((host, port), handler_cls)
        httpd.daemon_threads = True
        if self.tls is not None:
            httpd.socket = self.tls.wrap_socket(httpd.socket, server_side=True)
        self._httpd = httpd
        thread = threading.Thread(
            target=httpd.serve_forever, name="relay-admin", daemon=True
        )
        self._thread = thread
        thread.start()
        _LOG.info("管理面板已启动: %s", self.bound_addr)

    def stop(self) -> None:
        """停止面板并回收线程。"""
        httpd = self._httpd
        thread = self._thread
        self._httpd = None
        self._thread = None
        if httpd is not None:
            try:
                httpd.shutdown()
            except Exception:  # noqa: BLE001
                pass
            try:
                httpd.server_close()
            except Exception:  # noqa: BLE001
                pass
        if thread is not None and thread.is_alive():
            thread.join(timeout=5)

    # ------------------------------------------------------------ 只读属性

    @property
    def bound_port(self) -> int:
        """实际监听端口（addr 使用 :0 时由系统分配）。"""
        httpd = self._httpd
        if httpd is None:
            return 0
        try:
            return int(httpd.server_address[1])
        except (IndexError, TypeError, ValueError):
            return 0

    @property
    def bound_addr(self) -> str:
        httpd = self._httpd
        if httpd is None:
            return self.addr
        try:
            host, port = httpd.server_address[0], httpd.server_address[1]
        except (IndexError, TypeError, ValueError):
            return self.addr
        return "%s:%s" % (host, port)
