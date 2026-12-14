"""NDJSON 控制协议工具：编解码、错误码、限速、幂等缓存。"""

import asyncio
import json
import time
import uuid
from typing import Any, Dict, Optional

# 协议版本（不兼容变更时提升）
PROTOCOL_VERSION = 1

# 单行上限（可被 config.limits.max_line_bytes 覆盖）
MAX_LINE_BYTES = 1024 * 1024

# 连接后完成 hello 的超时
HELLO_TIMEOUT_SEC = 10.0
# 控制连接空闲超时
CONTROL_IDLE_TIMEOUT_SEC = 45.0
# reqId 幂等缓存有效期（5 分钟）
REQ_CACHE_TTL_SEC = 300.0
# 单连接控制消息速率上限
MAX_MESSAGES_PER_SEC = 50

# 错误码（与附录 B 对齐；E_PROTOCOL 用于帧层错误）
CODE_AUTH = "E_AUTH"
CODE_ORG_DISABLED = "E_ORG_DISABLED"
CODE_LIMIT = "E_LIMIT"
CODE_NOT_FOUND = "E_NOT_FOUND"
CODE_BUSY = "E_BUSY"
CODE_VERSION = "E_VERSION"
CODE_TARGET_DENIED = "E_TARGET_DENIED"
CODE_INVITE_EXPIRED = "E_INVITE_EXPIRED"
CODE_TUNNEL_TICKET = "E_TUNNEL_TICKET"
CODE_TIMEOUT = "E_TIMEOUT"
CODE_INTERNAL = "E_INTERNAL"
CODE_PROTOCOL = "E_PROTOCOL"


class ProtocolError(Exception):
    """协议层异常，携带错误码与是否可重试。"""

    def __init__(self, code: str, message: str = "", retryable: bool = False):
        super().__init__(message or code)
        self.code = code
        self.message = message or code
        self.retryable = bool(retryable)


def now_ms() -> int:
    """毫秒时间戳。"""
    return int(time.time() * 1000)


def new_id(prefix: str = "") -> str:
    """生成短随机 id，可带前缀。"""
    suffix = uuid.uuid4().hex[:16]
    return "%s-%s" % (prefix, suffix) if prefix else suffix


async def read_message(reader: Any, max_bytes: int = MAX_LINE_BYTES) -> Optional[dict]:
    """读取一行 JSON 消息；对端关闭返回 None；超限/非法抛 ProtocolError。"""
    while True:
        try:
            line = await reader.readuntil(b"\n")
        except asyncio.IncompleteReadError as exc:
            if not exc.partial:
                return None
            raise ProtocolError(CODE_PROTOCOL, "消息未以换行结束即断开", retryable=True)
        except asyncio.LimitOverrunError:
            raise ProtocolError(CODE_PROTOCOL, "消息行超过长度上限 %d 字节" % max_bytes)
        except (ConnectionError, OSError) as exc:
            raise ProtocolError(CODE_PROTOCOL, "读取连接失败: %s" % exc, retryable=True)

        if len(line) - 1 > max_bytes:
            raise ProtocolError(CODE_PROTOCOL, "消息行超过长度上限 %d 字节" % max_bytes)

        raw = line[:-1]
        if raw.endswith(b"\r"):
            raw = raw[:-1]
        if not raw.strip():
            # 跳过空行
            continue
        try:
            text = raw.decode("utf-8")
        except UnicodeDecodeError:
            raise ProtocolError(CODE_PROTOCOL, "消息不是合法 UTF-8")
        try:
            message = json.loads(text)
        except ValueError:
            raise ProtocolError(CODE_PROTOCOL, "消息不是合法 JSON")
        if not isinstance(message, dict):
            raise ProtocolError(CODE_PROTOCOL, "消息必须是 JSON 对象")
        return message


def encode_message(message: dict) -> bytes:
    """把消息编码为一行 NDJSON 字节。"""
    if not isinstance(message, dict):
        raise ProtocolError(CODE_PROTOCOL, "只能发送 JSON 对象")
    body = json.dumps(message, ensure_ascii=False, separators=(",", ":"))
    return body.encode("utf-8") + b"\n"


async def write_message(writer: Any, message: dict) -> None:
    """写入一行 JSON 并 flush。"""
    writer.write(encode_message(message))
    await writer.drain()


def error(req_id: Optional[str], code: str, message: str, retryable: bool = False) -> dict:
    """构造错误响应。"""
    payload = {
        "type": "error",
        "code": code,
        "message": message,
        "retryable": bool(retryable),
    }
    if req_id:
        payload["reqId"] = req_id
    return payload


def ok(req_id: Optional[str], message_type: str, payload: Optional[dict] = None) -> dict:
    """构造成功响应；payload 的键直接并入消息体。"""
    message = {"type": message_type}
    if req_id:
        message["reqId"] = req_id
    if payload:
        message.update(payload)
    return message


class RateLimiter:
    """简单令牌桶：每秒补充 per_sec 个令牌，桶容量等于 per_sec。"""

    def __init__(self, per_sec: int = MAX_MESSAGES_PER_SEC):
        self.per_sec = max(1, int(per_sec))
        self._tokens = float(self.per_sec)
        self._last = time.monotonic()

    def allow(self, now: Optional[float] = None) -> bool:
        """尝试取一个令牌；不足则返回 False。"""
        current = time.monotonic() if now is None else float(now)
        elapsed = max(0.0, current - self._last)
        self._last = current
        self._tokens = min(float(self.per_sec), self._tokens + elapsed * self.per_sec)
        if self._tokens >= 1.0:
            self._tokens -= 1.0
            return True
        return False


class RequestCache:
    """reqId 幂等缓存：相同 reqId 直接回放首次响应。"""

    def __init__(self, ttl_sec: float = REQ_CACHE_TTL_SEC, max_entries: int = 4096):
        self.ttl_sec = float(ttl_sec)
        self.max_entries = int(max_entries)
        self._items = {}  # type: Dict[str, tuple]

    def get(self, req_id: str) -> Optional[dict]:
        if not req_id:
            return None
        item = self._items.get(req_id)
        if item is None:
            return None
        stored_at, response = item
        # 到期即失效（>=）：ttl=0 表示不缓存，避免依赖时钟粒度导致「立即取回」偶发命中
        if time.monotonic() - stored_at >= self.ttl_sec:
            self._items.pop(req_id, None)
            return None
        return response

    def put(self, req_id: str, response: dict) -> None:
        if not req_id:
            return
        self.prune()
        if len(self._items) >= self.max_entries:
            # 简单淘汰：丢弃最早的一半
            ordered = sorted(self._items.items(), key=lambda kv: kv[1][0])
            for key, _ in ordered[: max(1, len(ordered) // 2)]:
                self._items.pop(key, None)
        self._items[req_id] = (time.monotonic(), response)

    def prune(self) -> None:
        now = time.monotonic()
        # 与 get 保持同一到期口径（>=），ttl=0 时 put 进来的条目会被立即清掉
        for key in [k for k, v in self._items.items() if now - v[0] >= self.ttl_sec]:
            self._items.pop(key, None)

    def __len__(self) -> int:
        return len(self._items)
