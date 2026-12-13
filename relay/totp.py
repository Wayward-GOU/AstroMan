"""TOTP（RFC 6238）实现，只用标准库。

用于运维面板的二次因子：`relay.json` 配置 `adminTotpSecret` 后，登录面板必须
同时提供 admin token 与认证器 App 的 6 位动态码。密钥是 base32（RFC 4648），
可用 `python3 -m relay --gen-2fa` 生成。
"""

import base64
import hashlib
import hmac
import secrets
import struct
import threading
import time
from typing import Optional
from urllib.parse import quote

DIGITS = 6
PERIOD_SEC = 30
# 允许前后各 1 个时间窗，容忍客户端与服务器的时钟偏差
DEFAULT_WINDOW = 1
# base32 至少 16 个字符（10 字节 / 80 bit），避免过短的密钥
MIN_SECRET_CHARS = 16


def normalize_secret(secret: str) -> str:
    """规范化 base32 密钥：去空格/连字符、转大写、补足 padding；非法时抛 ValueError。"""
    text = "".join(str(secret or "").split()).replace("-", "").upper()
    text = text.rstrip("=")
    if len(text) < MIN_SECRET_CHARS:
        raise ValueError("TOTP 密钥至少需要 %d 个 base32 字符" % MIN_SECRET_CHARS)
    try:
        base64.b32decode(text + "=" * ((8 - len(text) % 8) % 8), casefold=True)
    except Exception:
        raise ValueError("TOTP 密钥不是合法的 base32 字符串")
    return text


def generate_secret(num_bytes: int = 20) -> str:
    """生成新的 base32 密钥（默认 160 bit，与常见认证器一致）。"""
    return base64.b32encode(secrets.token_bytes(num_bytes)).decode("ascii").rstrip("=")


def _code_at(secret: str, counter: int, digits: int = DIGITS) -> str:
    key = base64.b32decode(secret + "=" * ((8 - len(secret) % 8) % 8), casefold=True)
    digest = hmac.new(key, struct.pack(">Q", counter), hashlib.sha1).digest()
    offset = digest[-1] & 0x0F
    value = struct.unpack(">I", digest[offset : offset + 4])[0] & 0x7FFFFFFF
    return str(value % (10 ** digits)).zfill(digits)


def code_now(secret: str, at: Optional[float] = None, digits: int = DIGITS) -> str:
    """按当前时间生成动态码（测试与联调用）。"""
    normalized = normalize_secret(secret)
    timestamp = time.time() if at is None else float(at)
    return _code_at(normalized, int(timestamp // PERIOD_SEC), digits)


def verify_code(
    secret: str,
    code: str,
    at: Optional[float] = None,
    window: int = DEFAULT_WINDOW,
    digits: int = DIGITS,
) -> Optional[int]:
    """校验动态码，成功返回时间步；失败返回 None。"""
    text = "".join(str(code or "").split())
    if len(text) != digits or not text.isdigit():
        return None
    normalized = normalize_secret(secret)
    timestamp = time.time() if at is None else float(at)
    current = int(timestamp // PERIOD_SEC)
    for offset in range(-window, window + 1):
        step = current + offset
        if step < 0:
            continue
        if hmac.compare_digest(_code_at(normalized, step, digits), text):
            return step
    return None


def provisioning_uri(secret: str, account: str, issuer: str = "AstroMan Relay") -> str:
    """生成 otpauth:// URI，可手动录入认证器或转成二维码。"""
    label = quote("%s:%s" % (issuer, account or "admin"), safe="")
    query = "secret=%s&issuer=%s&algorithm=SHA1&digits=%d&period=%d" % (
        normalize_secret(secret),
        quote(issuer, safe=""),
        DIGITS,
        PERIOD_SEC,
    )
    return "otpauth://totp/%s?%s" % (label, query)


class TotpVerifier:
    """带防重放校验器：同一时间步的动态码只允许使用一次。

    面板进程内只保留最后接受的步数，relay 重启后重置（动态码本身 30 秒失效，
    重放窗口很短，重启丢失状态的影响可以接受）。
    """

    def __init__(self, secret: str, window: int = DEFAULT_WINDOW) -> None:
        self.secret = normalize_secret(secret)
        self.window = window
        self._lock = threading.Lock()
        self._last_step = None  # type: Optional[int]

    def verify(self, code: str, at: Optional[float] = None) -> bool:
        step = verify_code(self.secret, code, at=at, window=self.window)
        if step is None:
            return False
        with self._lock:
            if self._last_step is not None and step <= self._last_step:
                return False
            self._last_step = step
        return True
