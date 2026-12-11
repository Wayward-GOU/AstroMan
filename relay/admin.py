"""管理面板：ThreadingHTTPServer + 内嵌 admin.html。

路由（见 relay/CONTRACT.md §9）：

- ``GET /``            内嵌静态页（无需鉴权，页面内再输入 token）
- ``GET /healthz``     存活探针（免鉴权）
- ``GET /api/overview|orgs|devices|jobs|audit``
- ``POST /api/jobs/{id}/kill``、``/api/orgs/{id}/revoke``、``/api/devices/{id}/offline``

provider 为注入对象，按契约方法名调用；方法缺失时列表类接口返回空数据、
破坏性操作返回 501，绝不让面板线程崩溃。
"""

from __future__ import annotations

import dataclasses
import hmac
import json
import logging
import os
import re
import ssl
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any, Optional, Tuple
from urllib.parse import parse_qs, unquote, urlparse

_LOG = logging.getLogger(__name__)

_MODULE_DIR = os.path.dirname(os.path.abspath(__file__))
_HTML_PATH = os.path.join(_MODULE_DIR, "admin.html")

_DEFAULT_AUDIT_LIMIT = 200
_MAX_AUDIT_LIMIT = 1000
_DEFAULT_ADMIN_PORT = 9443
# 面板只读接口没有请求体：拒绝超大 Content-Length，避免恶意分配内存
_MAX_BODY_BYTES = 64 * 1024
# 单 IP 认证失败限速：60 秒内超过 10 次直接 429
_AUTH_WINDOW_SEC = 60.0
_AUTH_MAX_FAILURES = 10
_AUTH_LOCK = threading.Lock()
_AUTH_FAILURES = {}  # type: dict[str, list[float]]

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


def _auth_clear(ip: str) -> None:
    with _AUTH_LOCK:
        _AUTH_FAILURES.pop(ip, None)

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
}

# POST 路由：正则 → provider 方法
_POST_ROUTES = (
    (re.compile(r"^/api/jobs/([^/]+)/kill$"), "kill_job"),
    (re.compile(r"^/api/orgs/([^/]+)/revoke$"), "revoke_org"),
    (re.compile(r"^/api/devices/([^/]+)/offline$"), "offline_device"),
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


class _AdminRequestHandler(BaseHTTPRequestHandler):
    server_version = "AstroManRelayAdmin/1.0"
    protocol_version = "HTTP/1.1"

    # 由 AdminServer 在生成处理器子类时注入
    admin_token = ""
    provider: Any = None

    # ------------------------------------------------------------ 基础覆盖

    def log_message(self, fmt: str, *args: Any) -> None:  # noqa: D102 - 覆盖父类
        _LOG.debug("%s - %s", self.address_string(), fmt % args)

    def do_GET(self) -> None:  # noqa: N802 - BaseHTTPRequestHandler 约定
        self._dispatch("GET")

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
                if not self._discard_body():
                    return

            if path == "/healthz":
                self._send_json(200, {"ok": True, "ts": int(time.time() * 1000)})
                return
            if path == "/" and method == "GET":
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
            if not self._authorized():
                _auth_record_failure(ip)
                self._send_json(
                    401,
                    {"error": "unauthorized", "message": "缺少或无效的 Bearer token"},
                )
                return
            _auth_clear(ip)
            if method == "GET":
                self._handle_get(path, parsed.query)
            else:
                self._handle_post(path)
        except (BrokenPipeError, ConnectionResetError):
            return
        except Exception as exc:  # noqa: BLE001 - 面板线程不允许崩溃
            _LOG.exception("管理面板处理请求失败: %s", exc)
            self._safe_send_json(
                500, {"error": "internal", "message": str(exc)}
            )

    def _handle_get(self, path: str, query: str) -> None:
        method_name = _GET_ROUTES.get(path)
        if method_name is None:
            self._send_json(404, {"error": "not_found", "path": path})
            return

        args: Tuple[Any, ...] = ()
        if method_name == "audit":
            args = (_audit_limit(query),)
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
            payload = handler(*args)
        except Exception as exc:  # noqa: BLE001
            _LOG.warning("provider.%s 调用失败: %s", method_name, exc)
            self._send_json(500, {"error": "provider_error", "message": str(exc)})
            return
        self._send_json(200, payload)

    def _handle_post(self, path: str) -> None:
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
                result = handler(target_id)
            except Exception as exc:  # noqa: BLE001
                _LOG.warning("provider.%s 调用失败: %s", method_name, exc)
                self._send_json(
                    500, {"error": "provider_error", "message": str(exc)}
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

    # ------------------------------------------------------------ 鉴权与响应

    def _authorized(self) -> bool:
        expected = self.admin_token or ""
        if not expected:
            # 未配置 token 时一律拒绝，避免误开放
            return False
        header = self.headers.get("Authorization", "") if self.headers else ""
        if not header.lower().startswith("bearer "):
            return False
        supplied = header[7:].strip()
        return hmac.compare_digest(
            supplied.encode("utf-8"), expected.encode("utf-8")
        )

    def _client_ip(self) -> str:
        try:
            return str(self.client_address[0])
        except (IndexError, TypeError):
            return "unknown"

    def _discard_body(self) -> bool:
        """读取并丢弃 POST 请求体；超过上限直接 413 并返回 False。"""
        try:
            length = int(self.headers.get("Content-Length") or 0)
        except (TypeError, ValueError):
            length = 0
        if length > _MAX_BODY_BYTES:
            self._send_json(
                413,
                {"error": "payload_too_large", "message": "请求体超过面板允许的大小"},
            )
            return False
        if length > 0:
            try:
                self.rfile.read(length)
            except OSError:
                pass
        return True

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
    ) -> None:
        self.addr = addr
        self.token = token or ""
        self.provider = provider
        self.tls = tls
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
            {"admin_token": self.token, "provider": self.provider},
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
