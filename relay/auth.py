"""认证与密钥派生工具。

标准库没有 HKDF，这里用 HMAC-SHA256 加域分隔字符串实现等价的派生：
- org_id   = HMAC-SHA256("astroman-org-id",   org_key)[:16]  的十六进制表示（32 字符）
- org_auth = HMAC-SHA256("astroman-org-auth", org_key)        （32 字节）

组织口令只以 PBKDF2-HMAC-SHA256 哈希形式落库，所有 token 只存 SHA-256。
"""

import base64
import binascii
import hashlib
import hmac
import re
import secrets
from typing import Optional, Tuple

# 派生域分隔字符串（协议冻结，勿改）
ORG_ID_DOMAIN = b"astroman-org-id"
ORG_AUTH_DOMAIN = b"astroman-org-auth"

_HEX_RE = re.compile(r"[0-9a-fA-F]+")

# 口令哈希参数
PBKDF2_ITERATIONS = 310000
SALT_BYTES = 16


def derive_org(org_key: bytes) -> Tuple[str, bytes]:
    """由 32 字节组织密钥派生 (org_id, org_auth)。"""
    if not isinstance(org_key, (bytes, bytearray)) or len(org_key) == 0:
        raise ValueError("org_key 不能为空")
    key = bytes(org_key)
    org_id_bytes = hmac.new(ORG_ID_DOMAIN, key, hashlib.sha256).digest()[:16]
    org_auth = hmac.new(ORG_AUTH_DOMAIN, key, hashlib.sha256).digest()
    return org_id_bytes.hex(), org_auth


def parse_secret_text(text: str) -> bytes:
    """解析对端发来的二进制秘密文本。

    十六进制（纯 hex 字符）优先，其余按 urlsafe / 标准 base64 解析；两者都必须非空。
    """
    if text is None:
        raise ValueError("空值")
    value = str(text).strip()
    if not value:
        raise ValueError("空值")
    compact = value.replace(" ", "")
    if len(compact) >= 2 and len(compact) % 2 == 0 and _HEX_RE.fullmatch(compact):
        return bytes.fromhex(compact)
    standard = value.replace("-", "+").replace("_", "/").replace(" ", "")
    padded = standard + "=" * (-len(standard) % 4)
    try:
        data = base64.b64decode(padded.encode("ascii"), validate=True)
    except (ValueError, binascii.Error, UnicodeEncodeError):
        raise ValueError("无法解析的秘密编码")
    if not data:
        raise ValueError("无法解析的秘密编码")
    return data


def org_key_from_text(org_key_text: str) -> bytes:
    """把用户手里的组织密钥文本还原为字节。

    兼容三种展示形式：十六进制、base32（去掉分隔符与填充）、普通口令文本。
    """
    text = str(org_key_text or "").strip()
    if not text:
        raise ValueError("组织密钥不能为空")
    compact = text.replace("-", "").replace(" ", "").replace("_", "")
    if compact and len(compact) % 2 == 0:
        try:
            return bytes.fromhex(compact)
        except (ValueError, binascii.Error):
            pass
    padded = compact.upper() + "=" * (-len(compact) % 8)
    try:
        return base64.b32decode(padded, casefold=True)
    except (ValueError, binascii.Error):
        pass
    return text.encode("utf-8")


def org_id_from_key(org_key_text: str) -> str:
    """由组织密钥文本计算 org_id。"""
    return derive_org(org_key_from_text(org_key_text))[0]


def hash_secret(secret: bytes, salt: Optional[bytes] = None) -> Tuple[bytes, bytes]:
    """PBKDF2 口令哈希，返回 (hash, salt)。salt 缺省时随机生成 16 字节。"""
    if not isinstance(secret, (bytes, bytearray)):
        raise ValueError("secret 必须是 bytes")
    if salt is None:
        salt = secrets.token_bytes(SALT_BYTES)
    digest = hashlib.pbkdf2_hmac("sha256", bytes(secret), bytes(salt), PBKDF2_ITERATIONS)
    return digest, bytes(salt)


def verify_secret(secret: bytes, expected_hash: bytes, salt: bytes) -> bool:
    """常量时间校验口令哈希。"""
    if expected_hash is None or salt is None:
        return False
    computed, _ = hash_secret(secret, salt)
    return constant_time_eq(computed, bytes(expected_hash))


def new_token(nbytes: int = 32) -> str:
    """生成 urlsafe 随机 token（无填充）。"""
    return secrets.token_urlsafe(int(nbytes))


def sha256_hex(data: bytes) -> str:
    """SHA-256 十六进制小写。"""
    return hashlib.sha256(bytes(data)).hexdigest()


def token_hash(token: str) -> bytes:
    """token 的 SHA-256 摘要（落库与比较都用它）。"""
    if isinstance(token, str):
        raw = token.encode("utf-8")
    else:
        raw = bytes(token)
    return hashlib.sha256(raw).digest()


def constant_time_eq(a: bytes, b: bytes) -> bool:
    """常量时间比较，兼容 str/bytes 混用。"""
    left = a.encode("utf-8") if isinstance(a, str) else bytes(a)
    right = b.encode("utf-8") if isinstance(b, str) else bytes(b)
    return hmac.compare_digest(left, right)
