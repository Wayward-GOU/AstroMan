"""relay JSON 配置加载、校验与 TLS 上下文构建。

配置字段使用 camelCase（与部署文档一致），Python 侧使用 snake_case。
"""

import base64
import hashlib
import json
import os
import ssl
from dataclasses import dataclass, field
from typing import Any, Dict, Optional, Tuple

from .totp import normalize_secret as normalize_totp_secret

LOOPBACK_HOSTS = ("127.0.0.1", "localhost", "::1")

TLS_VERSION_MAP = {
    "tls1.2": ssl.TLSVersion.TLSv1_2,
    "tls1.3": ssl.TLSVersion.TLSv1_3,
}


def parse_addr(addr: str) -> Tuple[str, int]:
    """解析 "host:port"；支持 "[::1]:443" 形式。"""
    text = str(addr or "").strip()
    if not text:
        raise ValueError("监听地址不能为空")
    if text.startswith("["):
        host, _, rest = text[1:].partition("]")
        if not rest.startswith(":"):
            raise ValueError("监听地址格式错误: %s" % addr)
        port_text = rest[1:]
    else:
        host, _, port_text = text.rpartition(":")
        if not host:
            raise ValueError("监听地址需要形如 host:port: %s" % addr)
    try:
        port = int(port_text)
    except ValueError:
        raise ValueError("监听端口非法: %s" % addr)
    if port < 0 or port > 65535:
        raise ValueError("监听端口越界: %s" % addr)
    return host.strip(), port


def format_peer(peer: Any) -> str:
    """把 peername 格式化为可读字符串。"""
    if isinstance(peer, (tuple, list)) and len(peer) >= 2:
        return "%s:%s" % (peer[0], peer[1])
    return str(peer or "unknown")


@dataclass
class Limits:
    """限额与协议参数（默认值即生产建议值）。"""

    max_online_agents_per_org: int = 200
    max_nodes_per_job: int = 64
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
    max_connections: int = 1000
    max_tunnels: int = 512
    max_auth_failures_per_minute: int = 10
    # 同一来源每分钟允许新建的组织数：匿名可建组织，必须限速防止打满 CPU/磁盘
    max_org_creates_per_minute: int = 5
    # 主控最后一个连接断开后，保留任务的宽限时间；超过后自动关闭该组织 open 任务
    master_job_grace_sec: int = 90

    @classmethod
    def from_dict(cls, data: Optional[dict]) -> "Limits":
        data = data or {}
        if not isinstance(data, dict):
            raise ValueError("limits 必须是 JSON 对象")
        mapping = {
            "maxOnlineAgentsPerOrg": "max_online_agents_per_org",
            "maxNodesPerJob": "max_nodes_per_job",
            "maxConcurrentJobsPerOrg": "max_concurrent_jobs_per_org",
            "invitesPerMinutePerOrg": "invites_per_minute_per_org",
            "jobsPerDayPerOrg": "jobs_per_day_per_org",
            "tunnelPairTimeoutSec": "tunnel_pair_timeout_sec",
            "tunnelIdleTimeoutSec": "tunnel_idle_timeout_sec",
            "controlIdleTimeoutSec": "control_idle_timeout_sec",
            "maxLineBytes": "max_line_bytes",
            "tunnelBufferBytes": "tunnel_buffer_bytes",
            "enrollTicketTtlHours": "enroll_ticket_ttl_hours",
            "tunnelTicketTtlSec": "tunnel_ticket_ttl_sec",
            "controlMessagesPerSec": "control_messages_per_sec",
            "maxConnections": "max_connections",
            "maxTunnels": "max_tunnels",
            "maxAuthFailuresPerMinute": "max_auth_failures_per_minute",
            "masterJobGraceSec": "master_job_grace_sec",
        }
        kwargs = {}
        for key, attr in mapping.items():
            if key in data and data[key] is not None:
                try:
                    kwargs[attr] = int(data[key])
                except (TypeError, ValueError):
                    raise ValueError("limits.%s 必须是整数" % key)
        return cls(**kwargs)

    def to_dict(self) -> dict:
        """导出为 camelCase，便于 welcome/面板展示。"""
        return {
            "maxOnlineAgentsPerOrg": self.max_online_agents_per_org,
            "maxNodesPerJob": self.max_nodes_per_job,
            "maxConcurrentJobsPerOrg": self.max_concurrent_jobs_per_org,
            "invitesPerMinutePerOrg": self.invites_per_minute_per_org,
            "jobsPerDayPerOrg": self.jobs_per_day_per_org,
            "tunnelPairTimeoutSec": self.tunnel_pair_timeout_sec,
            "tunnelIdleTimeoutSec": self.tunnel_idle_timeout_sec,
            "controlIdleTimeoutSec": self.control_idle_timeout_sec,
            "maxLineBytes": self.max_line_bytes,
            "tunnelBufferBytes": self.tunnel_buffer_bytes,
            "enrollTicketTtlHours": self.enroll_ticket_ttl_hours,
            "tunnelTicketTtlSec": self.tunnel_ticket_ttl_sec,
            "controlMessagesPerSec": self.control_messages_per_sec,
            "maxConnections": self.max_connections,
            "maxTunnels": self.max_tunnels,
            "maxAuthFailuresPerMinute": self.max_auth_failures_per_minute,
            "masterJobGraceSec": self.master_job_grace_sec,
        }


@dataclass
class TlsConfig:
    """TLS 配置。"""

    enabled: bool = True
    cert: str = ""
    key: str = ""
    min_version: str = "tls1.2"

    @classmethod
    def from_dict(cls, data: Optional[dict]) -> "TlsConfig":
        data = data or {}
        if not isinstance(data, dict):
            raise ValueError("tls 必须是 JSON 对象")
        return cls(
            enabled=bool(data.get("enabled", True)),
            cert=str(data.get("cert") or ""),
            key=str(data.get("key") or ""),
            min_version=str(data.get("minVersion") or "tls1.2").lower(),
        )


@dataclass
class Config:
    """relay 运行配置。"""

    relay_id: str
    control_addr: str
    tunnel_addr: str
    admin_addr: str
    admin_token: str
    data_dir: str
    # 面板令牌的绝对过期时间（毫秒）；为空表示长期有效（仅建议配合回环监听）
    admin_token_expires_at: Optional[int] = None
    # 面板二次因子：base32 TOTP 密钥；为空表示只校验 adminToken
    admin_totp_secret: str = ""
    # 面板会话有效期（秒）：登录后签发的短期凭据，到期需重新登录
    admin_session_ttl_sec: int = 12 * 3600
    # 面板会话空闲上限（秒）：超过该时长没有请求即失效；0 表示只受绝对有效期约束
    admin_session_idle_sec: int = 30 * 60
    tls: TlsConfig = field(default_factory=TlsConfig)
    limits: Limits = field(default_factory=Limits)

    @classmethod
    def load(cls, path: str) -> "Config":
        """从 JSON 文件加载配置；文件不存在时给出明确错误。"""
        if not os.path.isfile(path):
            raise FileNotFoundError(
                "找不到配置文件: %s（可用 --config 指定路径，或参考仓库 deploy/relay.example.json）" % path
            )
        try:
            with open(path, "r", encoding="utf-8") as handle:
                data = json.load(handle)
        except ValueError as exc:
            raise ValueError("配置文件不是合法 JSON: %s (%s)" % (path, exc))
        if not isinstance(data, dict):
            raise ValueError("配置文件根节点必须是 JSON 对象")
        return cls.from_dict(data)

    @classmethod
    def from_dict(cls, data: dict) -> "Config":
        """由字典构造配置。"""
        listen = data.get("listen") or {}
        if not isinstance(listen, dict):
            raise ValueError("listen 必须是 JSON 对象")
        expires_raw = data.get("adminTokenExpiresAt")
        if expires_raw in (None, "", 0):
            token_expires_at = None
        else:
            try:
                token_expires_at = int(expires_raw)
            except (TypeError, ValueError):
                raise ValueError("adminTokenExpiresAt 必须是毫秒时间戳")
        try:
            session_ttl_hours = int(data.get("adminSessionTtlHours", 12))
        except (TypeError, ValueError):
            raise ValueError("adminSessionTtlHours 必须是整数小时")
        try:
            session_idle_minutes = int(data.get("adminSessionIdleMinutes", 30))
        except (TypeError, ValueError):
            raise ValueError("adminSessionIdleMinutes 必须是整数分钟")
        if session_idle_minutes < 0 or session_idle_minutes > 1440:
            raise ValueError("adminSessionIdleMinutes 需在 0..1440 之间（0 表示不启用空闲超时）")
        return cls(
            relay_id=str(data.get("relayId") or "relay-01"),
            control_addr=str(listen.get("control") or "0.0.0.0:443"),
            tunnel_addr=str(listen.get("tunnel") or "0.0.0.0:8443"),
            admin_addr=str(listen.get("admin") or "127.0.0.1:9443"),
            admin_token=str(data.get("adminToken") or ""),
            data_dir=str(data.get("dataDir") or "./relay-data"),
            admin_token_expires_at=token_expires_at,
            admin_totp_secret=str(data.get("adminTotpSecret") or "").strip(),
            admin_session_ttl_sec=session_ttl_hours * 3600,
            admin_session_idle_sec=session_idle_minutes * 60,
            tls=TlsConfig.from_dict(data.get("tls")),
            limits=Limits.from_dict(data.get("limits")),
        )

    # ---- 校验 ----

    def validate(self) -> None:
        """校验配置；不合法时抛 ValueError / FileNotFoundError。"""
        if not self.relay_id.strip():
            raise ValueError("relayId 不能为空")
        if not self.data_dir.strip():
            raise ValueError("dataDir 不能为空")
        if len(self.admin_token) < 16:
            raise ValueError("adminToken 至少 16 字符（生产建议 32 字符）")
        if self.admin_token_expires_at is not None:
            if self.admin_token_expires_at <= 0:
                raise ValueError("adminTokenExpiresAt 必须是正整数毫秒时间戳")
        if self.admin_totp_secret:
            try:
                normalize_totp_secret(self.admin_totp_secret)
            except ValueError as exc:
                raise ValueError("adminTotpSecret 非法：%s" % exc)
        if self.admin_session_ttl_sec < 300 or self.admin_session_ttl_sec > 7 * 24 * 3600:
            raise ValueError("adminSessionTtlHours 需在 1..168 之间")
        for name in (
            "max_online_agents_per_org",
            "max_nodes_per_job",
            "max_concurrent_jobs_per_org",
            "tunnel_pair_timeout_sec",
            "tunnel_idle_timeout_sec",
            "control_idle_timeout_sec",
            "max_line_bytes",
            "tunnel_buffer_bytes",
            "tunnel_ticket_ttl_sec",
            "control_messages_per_sec",
            "max_connections",
            "max_tunnels",
            "max_auth_failures_per_minute",
            "master_job_grace_sec",
        ):
            if int(getattr(self.limits, name)) <= 0:
                raise ValueError("limits.%s 必须大于 0" % name)

        addresses = {
            "control": parse_addr(self.control_addr),
            "tunnel": parse_addr(self.tunnel_addr),
            "admin": parse_addr(self.admin_addr),
        }

        # 两个监听器绑定同一 host:port 会在启动时报一个难懂的 OSError，这里提前拦截
        seen = {}
        for name, addr in addresses.items():
            # 端口 0 表示让系统分配临时端口，多个监听器可以同时使用
            if addr[1] == 0:
                continue
            if addr in seen:
                raise ValueError(
                    "监听地址冲突：%s 与 %s 都是 %s:%s" % (seen[addr], name, addr[0], addr[1])
                )
            seen[addr] = name

        if not self.tls.enabled:
            for name, (host, _port) in addresses.items():
                if host not in LOOPBACK_HOSTS:
                    raise ValueError(
                        "tls.enabled=false 时只允许回环地址（127.0.0.1/localhost），%s 监听在 %s"
                        % (name, host)
                    )
            return

        if not self.tls.cert or not self.tls.key:
            raise ValueError("tls.enabled=true 时必须配置 tls.cert 与 tls.key")
        if self.tls.min_version not in TLS_VERSION_MAP:
            raise ValueError("tls.minVersion 只支持 tls1.2 / tls1.3")
        for label, path in (("cert", self.tls.cert), ("key", self.tls.key)):
            if not os.path.isfile(path):
                raise FileNotFoundError("TLS %s 文件不存在: %s" % (label, path))
        # load_cert_chain 会同时校验证书可解析、私钥可读、两者匹配
        self.ssl_context()

    # ---- TLS ----

    def ssl_context(self) -> Optional[ssl.SSLContext]:
        """构建服务端 SSLContext；TLS 关闭时返回 None。"""
        if not self.tls.enabled:
            return None
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.minimum_version = TLS_VERSION_MAP.get(self.tls.min_version, ssl.TLSVersion.TLSv1_2)
        context.options |= ssl.OP_NO_COMPRESSION
        context.load_cert_chain(self.tls.cert, self.tls.key)
        return context

    # ---- 证书指纹 ----

    def certificate_fingerprint(self) -> str:
        """证书 DER 的 SHA-256 指纹（冒号分隔大写十六进制）。

        口径说明：标准库没有解析 SPKI 的 API，MVP 用"证书 DER 的 SHA-256"，
        与文档中的 SHA-256(SPKI) 口径不同，切换证书/私钥对时必须重新确认指纹。
        """
        if not self.tls.cert:
            raise ValueError("未配置 TLS 证书")
        if not os.path.isfile(self.tls.cert):
            raise FileNotFoundError("TLS 证书文件不存在: %s" % self.tls.cert)
        with open(self.tls.cert, "r", encoding="ascii") as handle:
            pem = handle.read()
        # Python 3.10+ 返回 DER 字节；旧版本返回 base64 字符串，两种都兼容
        der = ssl.PEM_cert_to_DER_cert(pem)
        if isinstance(der, str):
            der = base64.b64decode(der)
        digest = hashlib.sha256(der).hexdigest().upper()
        return ":".join(digest[i : i + 2] for i in range(0, len(digest), 2))

    def print_fingerprint(self) -> str:
        """打印并返回指纹（口径：证书 DER 的 SHA-256）。"""
        fingerprint = self.certificate_fingerprint()
        text = "SHA-256(证书DER) = %s" % fingerprint
        print(text)
        return text

    def describe(self) -> Dict[str, Any]:
        """用于日志/--check 输出的摘要。"""
        return {
            "relayId": self.relay_id,
            "control": self.control_addr,
            "tunnel": self.tunnel_addr,
            "admin": self.admin_addr,
            "tlsEnabled": self.tls.enabled,
            "dataDir": self.data_dir,
        }
