#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""AstroMan relay 测试探测工具。

仅使用 Python 标准库（>= 3.9），面向 relay 部署前后的协议级联调与冒烟测试：
组织注册、登记票据、设备登记、心跳、设备池、任务邀请、邀请应答、隧道 echo。

协议细节见 docs/deployment/relay-protocol.md，接口契约见 relay/CONTRACT.md。

示例：
  # 组织注册，拿到 masterToken
  python3 tools/relay_probe.py org-register --url relay.example.com \\
      --org-key <BASE32_OR_HEX> --name master-01 --insecure

  # 生成 3 张 24 小时有效的登记票据
  python3 tools/relay_probe.py ticket-create --url relay.example.com \\
      --org-key <KEY> --count 3 --ttl 86400 --insecure

  # 设备登记
  python3 tools/relay_probe.py agent-enroll --url relay.example.com \\
      --org-id <ORG_ID> --ticket <TICKET> --insecure

  # 持续心跳
  python3 tools/relay_probe.py agent-heartbeat --url relay.example.com \\
      --token <DEVICE_TOKEN> --device-id <DEVICE_ID> --insecure

退出码：
  0  成功
  2  参数/输入错误
  3  连接、TLS 或读写超时
  4  协议帧不合法
  5  relay 返回错误（error 帧），错误码见输出
"""

from __future__ import annotations

import argparse
import asyncio
import base64
import binascii
import hashlib
import hmac
import json
import os
import platform
import ssl
import sys
import time
import uuid
from typing import Any, Dict, List, Optional, Sequence, Tuple

PROTOCOL_VERSION = 1
MAX_LINE_BYTES = 1024 * 1024
DEFAULT_CONTROL_PORT = 443
DEFAULT_TUNNEL_PORT = 8443
DEFAULT_TIMEOUT = 10.0
TUNNEL_MAGIC = "ASTROMAN-RELAY/1"

EXIT_OK = 0
EXIT_USAGE = 2
EXIT_CONNECT = 3
EXIT_PROTOCOL = 4
EXIT_REMOTE = 5

EXAMPLES = """\
示例：
  relay_probe.py org-register --url relay.example.com --org-key <BASE32/HEX> --name master-01
  relay_probe.py ticket-create --url relay.example.com --org-key <KEY> --count 3 --ttl 86400
  relay_probe.py agent-enroll --url relay.example.com --org-id <ORG_ID> --ticket <TICKET>
  relay_probe.py agent-heartbeat --url relay.example.com --token <DEVICE_TOKEN> --device-id <DEVICE_ID>
  relay_probe.py agents-list --url relay.example.com --token <MASTER_TOKEN>
  relay_probe.py invite --url relay.example.com --token <MASTER_TOKEN> --job-id <JOB_ID> --device-id <DEVICE_ID>
  relay_probe.py job-resume --url relay.example.com --token <MASTER_TOKEN> --job-id <JOB_ID> --device-id <DEVICE_ID>
  relay_probe.py respond --url relay.example.com --token <DEVICE_TOKEN> --invite-id <INVITE_ID> --accept
  relay_probe.py tunnel-echo --url relay.example.com --tunnel <TUNNEL_ID> --ticket <TICKET> \\
      --role master --text "hello"

自签证书场景加 --insecure 跳过校验，或 --cafile relay.crt 显式信任。
"""


class ProbeError(Exception):
    """探测工具的统一错误，携带协议错误码与进程退出码。"""

    def __init__(self, message: str, code: str = "E_PROBE",
                 exit_code: int = EXIT_PROTOCOL, retryable: bool = False) -> None:
        super().__init__(message)
        self.message = message
        self.code = code
        self.exit_code = exit_code
        self.retryable = retryable


# ---------------------------------------------------------------------------
# 基础工具
# ---------------------------------------------------------------------------

def now_ms() -> int:
    """毫秒时间戳，与 relay 全链路口径一致。"""
    return int(time.time() * 1000)


def new_req_id() -> str:
    """生成本次请求的 reqId，用于请求/响应关联与幂等重试。"""
    return "probe-" + uuid.uuid4().hex[:16]


def iso_utc(ms: Any) -> str:
    """把毫秒时间戳格式化为 UTC ISO 字符串，便于人读。"""
    try:
        value = float(ms)
    except (TypeError, ValueError):
        return "-"
    if value <= 0:
        return "-"
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(value / 1000.0))


def _log_frame(verbose: bool, direction: str, message: Any) -> None:
    """--verbose 时把收发帧打到 stderr，stdout 保持机器可读。"""
    if not verbose:
        return
    text = json.dumps(message, ensure_ascii=False, separators=(",", ":")) \
        if isinstance(message, (dict, list)) else str(message)
    print(f"[probe] {direction} {text}", file=sys.stderr)


def parse_endpoint(text: str, default_port: int) -> Tuple[str, int]:
    """解析 host[:port]，允许带 tls:// https:// 之类前缀，兼容 [IPv6]:port。"""
    raw = (text or "").strip()
    for scheme in ("tls://", "https://", "http://", "wss://", "ws://"):
        if raw.lower().startswith(scheme):
            raw = raw[len(scheme):]
            break
    raw = raw.split("/", 1)[0]
    if not raw:
        raise ProbeError("--url 不能为空", "E_USAGE", EXIT_USAGE)
    if raw.startswith("["):
        end = raw.find("]")
        if end < 0:
            raise ProbeError(f"无法解析 --url: {text}", "E_USAGE", EXIT_USAGE)
        host = raw[1:end]
        rest = raw[end + 1:]
        if rest.startswith(":"):
            try:
                return host, int(rest[1:])
            except ValueError:
                raise ProbeError(f"端口不合法: {rest[1:]}", "E_USAGE", EXIT_USAGE)
        return host, default_port
    if raw.count(":") == 1:
        host, port_text = raw.rsplit(":", 1)
        try:
            port = int(port_text)
        except ValueError:
            raise ProbeError(f"端口不合法: {port_text}", "E_USAGE", EXIT_USAGE)
        return host, port
    # 无端口（含未加中括号的 IPv6，按无端口处理）
    return raw, default_port


def decode_org_key(text: str) -> bytes:
    """解析组织密钥，接受无填充 Base32（推荐）或十六进制。"""
    raw = "".join((text or "").split())
    if not raw:
        raise ProbeError("--org-key 不能为空", "E_USAGE", EXIT_USAGE)
    compact = raw.replace("-", "").replace("_", "")
    # 十六进制优先：组织密钥 32B 对应 64 个 hex 字符，Base32 展示时通常含 G-Z
    if len(compact) % 2 == 0 and all(ch in "0123456789abcdefABCDEF" for ch in compact):
        try:
            return bytes.fromhex(compact)
        except ValueError:
            pass
    padded = compact.upper()
    padded += "=" * (-len(padded) % 8)
    try:
        return base64.b32decode(padded, casefold=True)
    except (binascii.Error, ValueError):
        raise ProbeError("--org-key 既不是合法 hex 也不是合法 Base32", "E_USAGE", EXIT_USAGE)


def derive_org(org_key: bytes) -> Tuple[str, bytes]:
    """按契约 §4 派生 (org_id, org_auth)，与 relay/auth.py 保持一致。

    标准库没有 HKDF，用 HMAC-SHA256 以固定 label 做等价派生：
      org_id   = hex(hmac(b"astroman-org-id",   org_key)[:16])   32 字符小写
      org_auth = hmac(b"astroman-org-auth", org_key)
    """
    org_id_bytes = hmac.new(b"astroman-org-id", org_key, hashlib.sha256).digest()[:16]
    org_id = org_id_bytes.hex()
    org_auth = hmac.new(b"astroman-org-auth", org_key, hashlib.sha256).digest()
    return org_id, org_auth


def read_org_key(text: str) -> bytes:
    """解析并校验组织密钥长度（契约要求 32 字节）。"""
    key = decode_org_key(text)
    if len(key) != 32:
        raise ProbeError(f"组织密钥应为 32 字节，实际 {len(key)} 字节", "E_USAGE", EXIT_USAGE)
    return key


def build_ssl_context(args: argparse.Namespace) -> ssl.SSLContext:
    """构造客户端 TLS 上下文：默认校验证书，--insecure 关闭，--cafile 显式信任。"""
    ctx = ssl.create_default_context()
    if getattr(args, "cafile", None):
        try:
            ctx.load_verify_locations(cafile=args.cafile)
        except (OSError, ssl.SSLError) as exc:
            raise ProbeError(f"加载 --cafile 失败: {exc}", "E_USAGE", EXIT_USAGE)
    if getattr(args, "insecure", False):
        ctx.check_hostname = False
        ctx.verify_mode = ssl.CERT_NONE
    ctx.minimum_version = ssl.TLSVersion.TLSv1_2
    return ctx


def format_error(exc: ProbeError) -> str:
    suffix = "（可重试）" if exc.retryable else ""
    return f"error[{exc.code}]: {exc.message}{suffix}"


# ---------------------------------------------------------------------------
# 控制面客户端：TLS + NDJSON
# ---------------------------------------------------------------------------

class RelayClient:
    """最小控制面客户端，只实现探测所需的请求/响应与事件收集。"""

    def __init__(self, args: argparse.Namespace, port: int) -> None:
        self.args = args
        self.host, self.port = parse_endpoint(args.url, port)
        self.timeout = float(args.timeout)
        self.reader: Optional[asyncio.StreamReader] = None
        self.writer: Optional[asyncio.StreamWriter] = None
        self.events: List[dict] = []

    async def __aenter__(self) -> "RelayClient":
        await self.connect()
        return self

    async def __aexit__(self, exc_type, exc, tb) -> None:
        await self.close()

    async def connect(self) -> None:
        kwargs: Dict[str, Any] = {}
        if self.args.tls:
            kwargs["ssl"] = build_ssl_context(self.args)
            kwargs["server_hostname"] = self.host
        try:
            self.reader, self.writer = await asyncio.wait_for(
                asyncio.open_connection(self.host, self.port, **kwargs),
                timeout=self.timeout,
            )
        except asyncio.TimeoutError:
            raise ProbeError(
                f"连接 {self.host}:{self.port} 超时（{self.timeout:g}s）",
                "E_TIMEOUT", EXIT_CONNECT,
            )
        except ssl.SSLError as exc:
            raise ProbeError(f"TLS 握手失败: {exc}", "E_TLS", EXIT_CONNECT)
        except OSError as exc:
            raise ProbeError(f"无法连接 {self.host}:{self.port}: {exc}", "E_CONNECT", EXIT_CONNECT)

    async def close(self) -> None:
        if self.writer is None:
            return
        try:
            self.writer.close()
            await asyncio.wait_for(self.writer.wait_closed(), timeout=2.0)
        except (OSError, asyncio.TimeoutError):
            pass
        finally:
            self.writer = None
            self.reader = None

    async def send(self, message: dict) -> None:
        if self.writer is None:
            raise ProbeError("连接尚未建立", "E_CONNECT", EXIT_CONNECT)
        data = (json.dumps(message, ensure_ascii=False, separators=(",", ":")) + "\n").encode("utf-8")
        if len(data) > MAX_LINE_BYTES:
            raise ProbeError("待发送帧超过 1MB 上限", "E_PROTOCOL", EXIT_PROTOCOL)
        _log_frame(self.args.verbose, "send", message)
        try:
            self.writer.write(data)
            await self.writer.drain()
        except (ConnectionError, OSError) as exc:
            raise ProbeError(f"发送失败: {exc}", "E_CONNECT", EXIT_CONNECT)

    async def recv(self) -> dict:
        if self.reader is None:
            raise ProbeError("连接尚未建立", "E_CONNECT", EXIT_CONNECT)
        try:
            line = await asyncio.wait_for(self.reader.readline(), timeout=self.timeout)
        except asyncio.TimeoutError:
            raise ProbeError("等待 relay 数据超时", "E_TIMEOUT", EXIT_CONNECT)
        except (ConnectionError, OSError) as exc:
            raise ProbeError(f"连接中断: {exc}", "E_CONNECT", EXIT_CONNECT)
        if not line:
            raise ProbeError("relay 关闭了连接", "E_CONNECT", EXIT_CONNECT)
        if len(line) > MAX_LINE_BYTES:
            raise ProbeError("收到超过 1MB 的帧，连接可能被滥用", "E_PROTOCOL", EXIT_PROTOCOL)
        try:
            message = json.loads(line.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError) as exc:
            raise ProbeError(f"无法解析 NDJSON 帧: {exc}", "E_PROTOCOL", EXIT_PROTOCOL)
        if not isinstance(message, dict) or "type" not in message:
            raise ProbeError("帧缺少 type 字段", "E_PROTOCOL", EXIT_PROTOCOL)
        _log_frame(self.args.verbose, "recv", message)
        return message

    async def request(self, message: dict, expected: Sequence[str] = ()) -> dict:
        """发送请求并等待同 reqId 的响应；事件帧收集到 self.events。"""
        req_id = message.get("reqId")
        await self.send(message)
        loop = asyncio.get_event_loop()
        deadline = loop.time() + self.timeout
        while True:
            if loop.time() > deadline:
                raise ProbeError("等待响应超时", "E_TIMEOUT", EXIT_CONNECT)
            incoming = await self.recv()
            mtype = incoming.get("type")
            if mtype == "error" and incoming.get("reqId") in (None, req_id):
                raise ProbeError(
                    str(incoming.get("message") or "relay 返回错误"),
                    str(incoming.get("code") or "E_INTERNAL"),
                    EXIT_REMOTE,
                    bool(incoming.get("retryable")),
                )
            if req_id is not None and incoming.get("reqId") == req_id:
                return incoming
            # 宽松兼容：部分实现可能不回填 reqId，但类型匹配且只有一条在途请求
            if mtype in expected and (req_id is None or incoming.get("reqId") is None):
                return incoming
            self.events.append(incoming)

    async def poll(self, window: float) -> List[dict]:
        """在 window 秒内尽量多收事件帧，超时返回已收到的部分。"""
        received: List[dict] = []
        loop = asyncio.get_event_loop()
        deadline = loop.time() + max(0.0, window)
        while True:
            remain = deadline - loop.time()
            if remain <= 0:
                return received
            try:
                message = await asyncio.wait_for(self.recv(), timeout=remain)
            except asyncio.TimeoutError:
                return received
            received.append(message)

    async def hello(self, role: str, token: str = "",
                    org_id: Optional[str] = None,
                    device_id: Optional[str] = None) -> dict:
        """发送 hello 并校验 welcome 的协议版本。"""
        message: Dict[str, Any] = {
            "type": "hello",
            "v": PROTOCOL_VERSION,
            "role": role,
            "token": token or "",
            "ts": now_ms(),
        }
        if org_id:
            message["orgId"] = org_id
        if device_id:
            message["deviceId"] = device_id
        welcome = await self.request(message, expected=("welcome",))
        if welcome.get("type") != "welcome":
            raise ProbeError(f"期望 welcome，收到 {welcome.get('type')}", "E_PROTOCOL", EXIT_PROTOCOL)
        remote_version = welcome.get("v", PROTOCOL_VERSION)
        try:
            version = int(remote_version)
        except (TypeError, ValueError):
            raise ProbeError(f"welcome 版本号非法: {remote_version!r}", "E_PROTOCOL", EXIT_PROTOCOL)
        if version != PROTOCOL_VERSION:
            raise ProbeError(
                f"relay 协议版本 {version} 与本工具 {PROTOCOL_VERSION} 不兼容，请升级",
                "E_VERSION", EXIT_PROTOCOL,
            )
        return welcome


# ---------------------------------------------------------------------------
# 输出
# ---------------------------------------------------------------------------

def emit(result: dict, args: argparse.Namespace, lines: Sequence[str]) -> None:
    """按 --json 或人读格式输出结果。"""
    if args.json:
        print(json.dumps(result, ensure_ascii=False, indent=2))
        return
    for line in lines:
        print(line)


def ticket_secret(item: Any) -> str:
    """从票据对象中取出明文票据串（relay 可能回字符串或对象）。"""
    if isinstance(item, str):
        return item
    if isinstance(item, dict):
        for key in ("ticket", "token", "value", "secret"):
            value = item.get(key)
            if isinstance(value, str) and value:
                return value
        return json.dumps(item, ensure_ascii=False, separators=(",", ":"))
    return str(item)


def render_tickets(tickets: Sequence[Any]) -> List[str]:
    """把票据列表渲染成可复制的行，保证明文票据完整可见。"""
    lines: List[str] = []
    for index, item in enumerate(tickets, start=1):
        secret = ticket_secret(item)
        if isinstance(item, dict):
            extra = []
            for key in ("ticketId", "maxUses", "expiresAt"):
                if key in item:
                    value = item[key]
                    if key == "expiresAt":
                        extra.append(f"{key}={value}({iso_utc(value)})")
                    else:
                        extra.append(f"{key}={value}")
            lines.append(f"{index}. {secret}")
            if extra:
                lines.append("   " + "  ".join(extra))
        else:
            lines.append(f"{index}. {secret}")
    return lines


def render_devices(devices: Sequence[dict]) -> List[str]:
    """设备池的人读表格。"""
    headers = ("DEVICE", "NAME", "STATE", "INVITE", "OS/ARCH", "CORES", "MEM_GB", "LAST_SEEN", "JOB")
    rows: List[Tuple[str, ...]] = []
    for dev in devices:
        if not isinstance(dev, dict):
            rows.append((str(dev), "", "", "", "", "", "", "", ""))
            continue
        rows.append((
            str(dev.get("deviceId") or dev.get("device_id") or "-"),
            str(dev.get("name") or "-"),
            str(dev.get("state") or "-"),
            "yes" if dev.get("allowInvite", dev.get("allow_invite", True)) else "no",
            f"{dev.get('os') or '-'}/{dev.get('arch') or '-'}",
            str(dev.get("cores", "-")),
            str(dev.get("memGb", dev.get("mem_gb", "-"))),
            iso_utc(dev.get("lastSeen", dev.get("last_seen"))),
            str(dev.get("currentJobId") or dev.get("current_job_id") or "-"),
        ))
    widths = [len(h) for h in headers]
    for row in rows:
        for i, cell in enumerate(row):
            widths[i] = max(widths[i], len(cell))

    def fmt(row: Sequence[str]) -> str:
        return "  ".join(cell.ljust(widths[i]) for i, cell in enumerate(row)).rstrip()

    return [fmt(headers)] + [fmt(row) for row in rows]


# ---------------------------------------------------------------------------
# 设备对象
# ---------------------------------------------------------------------------

def build_device(args: argparse.Namespace) -> dict:
    """按 §4.4 的设备字段构造 agent.enroll 的 device 对象。"""
    labels = list(getattr(args, "labels", None) or [])
    cores = getattr(args, "cores", None) or os.cpu_count() or 1
    mem_gb = getattr(args, "mem_gb", None)
    return {
        "deviceId": getattr(args, "device_id", None) or ("dev-" + uuid.uuid4().hex[:12]),
        "name": getattr(args, "device_name", None) or platform.node() or "probe-agent",
        "labels": labels,
        "os": getattr(args, "os", None) or platform.system().lower() or "unknown",
        "arch": getattr(args, "arch", None) or platform.machine() or "unknown",
        "cores": int(cores),
        "memGb": float(mem_gb) if mem_gb is not None else 0.0,
        "budget": int(getattr(args, "budget", 0) or 0),
    }


def heartbeat_payload(args: argparse.Namespace) -> dict:
    """构造 agent.heartbeat 帧；probe 不采集真实资源，host 字段给占位零值。"""
    cores = os.cpu_count() or 1
    return {
        "type": "agent.heartbeat",
        "reqId": new_req_id(),
        "ts": now_ms(),
        "state": args.state,
        "allowInvite": not args.deny_invite,
        "capacity": {"cores": cores, "memGb": 0.0},
        "host": {"cpuPct": 0.0, "memUsedMb": 0, "netKbps": 0},
    }


# ---------------------------------------------------------------------------
# 子命令实现
# ---------------------------------------------------------------------------

async def cmd_org_register(args: argparse.Namespace) -> int:
    org_key = read_org_key(args.org_key)
    derived_id, org_auth = derive_org(org_key)
    org_id = args.org_id or derived_id
    async with RelayClient(args, args.control_port) as client:
        welcome = await client.hello("master", org_id=org_id)
        response = await client.request(
            {
                "type": "org.register",
                "reqId": new_req_id(),
                "orgId": org_id,
                "orgAuth": org_auth.hex(),
                "masterName": args.name,
            },
            expected=("org.registered",),
        )
    result = {
        "relayId": welcome.get("relayId"),
        "orgId": org_id,
        "masterName": args.name,
        "masterToken": response.get("masterToken"),
        "role": response.get("role"),
        "expiresAt": response.get("expiresAt"),
    }
    lines = [
        f"relayId: {result['relayId'] or '-'}",
        f"orgId: {org_id}",
        f"masterName: {args.name}",
        f"role: {result['role'] or '-'}",
        f"expiresAt: {result['expiresAt']}({iso_utc(result['expiresAt'])})",
        f"masterToken: {result['masterToken'] or '-'}",
    ]
    if not result["masterToken"]:
        raise ProbeError("org.registered 未返回 masterToken", "E_PROTOCOL", EXIT_PROTOCOL)
    emit(result, args, lines)
    return EXIT_OK


async def cmd_ticket_create(args: argparse.Namespace) -> int:
    org_key = read_org_key(args.org_key)
    derived_id, org_auth = derive_org(org_key)
    org_id = args.org_id or derived_id
    async with RelayClient(args, args.control_port) as client:
        welcome = await client.hello("master", org_id=org_id)
        registration = await client.request(
            {
                "type": "org.register",
                "reqId": new_req_id(),
                "orgId": org_id,
                "orgAuth": org_auth.hex(),
                "masterName": args.name,
            },
            expected=("org.registered",),
        )
        if not registration.get("masterToken"):
            raise ProbeError("org.register 未返回 masterToken", "E_PROTOCOL", EXIT_PROTOCOL)
        response = await client.request(
            {
                "type": "org.ticket.create",
                "reqId": new_req_id(),
                "count": args.count,
                "ttlSec": args.ttl,
                "maxUses": args.max_uses,
            },
            expected=("org.ticket.created",),
        )
    tickets = response.get("tickets") or []
    result = {
        "relayId": welcome.get("relayId"),
        "orgId": org_id,
        "count": len(tickets),
        "ttlSec": args.ttl,
        "maxUses": args.max_uses,
        "tickets": tickets,
    }
    lines = [f"relayId: {result['relayId'] or '-'}", f"orgId: {org_id}",
             f"count: {len(tickets)}  ttlSec: {args.ttl}  maxUses: {args.max_uses}", "tickets:"]
    lines.extend(render_tickets(tickets))
    emit(result, args, lines)
    return EXIT_OK


async def cmd_agent_enroll(args: argparse.Namespace) -> int:
    device = build_device(args)
    async with RelayClient(args, args.control_port) as client:
        welcome = await client.hello("agent", org_id=args.org_id)
        response = await client.request(
            {
                "type": "agent.enroll",
                "reqId": new_req_id(),
                "orgId": args.org_id,
                "ticket": args.ticket,
                "device": device,
            },
            expected=("agent.enrolled",),
        )
    device_id = response.get("deviceId") or device["deviceId"]
    result = {
        "relayId": welcome.get("relayId"),
        "orgId": args.org_id,
        "deviceId": device_id,
        "deviceToken": response.get("deviceToken"),
        "expiresAt": response.get("expiresAt"),
    }
    if not result["deviceToken"]:
        raise ProbeError("agent.enrolled 未返回 deviceToken", "E_PROTOCOL", EXIT_PROTOCOL)
    lines = [
        f"relayId: {result['relayId'] or '-'}",
        f"orgId: {args.org_id}",
        f"deviceId: {device_id}",
        f"expiresAt: {result['expiresAt']}({iso_utc(result['expiresAt'])})",
        f"deviceToken: {result['deviceToken']}",
    ]
    emit(result, args, lines)
    return EXIT_OK


async def cmd_agent_heartbeat(args: argparse.Namespace) -> int:
    async with RelayClient(args, args.control_port) as client:
        welcome = await client.hello(
            "agent", token=args.token, org_id=args.org_id, device_id=args.device_id,
        )
        tick = 0
        while True:
            tick += 1
            payload = heartbeat_payload(args)
            await client.send(payload)
            events = await client.poll(min(1.0, args.timeout))
            if args.json:
                print(json.dumps({
                    "relayId": welcome.get("relayId"),
                    "tick": tick,
                    "ts": payload["ts"],
                    "state": payload["state"],
                    "events": events,
                }, ensure_ascii=False, separators=(",", ":")), flush=True)
            else:
                print(f"heartbeat #{tick} state={payload['state']} ts={payload['ts']} ({iso_utc(payload['ts'])})",
                      flush=True)
                for event in events:
                    print(f"  recv: {json.dumps(event, ensure_ascii=False, separators=(',', ':'))}",
                          flush=True)
            if args.once:
                return EXIT_OK
            await asyncio.sleep(max(0.1, args.interval))


async def cmd_agents_list(args: argparse.Namespace) -> int:
    filters: Dict[str, Any] = {}
    if args.state:
        filters["state"] = args.state
    if args.label:
        filters["labels"] = [args.label]
    message: Dict[str, Any] = {"type": "agents.list", "reqId": new_req_id()}
    if filters:
        message["filter"] = filters
    async with RelayClient(args, args.control_port) as client:
        welcome = await client.hello("master", token=args.token, org_id=args.org_id)
        response = await client.request(message, expected=("agents.list.result",))
    devices = response.get("devices") or []
    result = {
        "relayId": welcome.get("relayId"),
        "orgId": args.org_id,
        "count": len(devices),
        "devices": devices,
    }
    lines = [f"relayId: {result['relayId'] or '-'}", f"devices: {len(devices)}", ""]
    lines.extend(render_devices(devices))
    emit(result, args, lines)
    return EXIT_OK


async def cmd_job_create(args: argparse.Namespace) -> int:
    if args.summary:
        try:
            summary = json.loads(args.summary)
        except json.JSONDecodeError as exc:
            raise ProbeError(f"--summary 不是合法 JSON: {exc}", "E_USAGE", EXIT_USAGE)
        if not isinstance(summary, dict):
            raise ProbeError("--summary 必须是 JSON 对象", "E_USAGE", EXIT_USAGE)
    else:
        summary = {"name": args.name}
    async with RelayClient(args, args.control_port) as client:
        welcome = await client.hello("master", token=args.token, org_id=args.org_id)
        response = await client.request(
            {"type": "job.create", "reqId": new_req_id(), "summary": summary},
            expected=("job.created",),
        )
    result = {
        "relayId": welcome.get("relayId"),
        "jobId": response.get("jobId"),
        "jobToken": response.get("jobToken"),
        "expiresAt": response.get("expiresAt"),
    }
    lines = [
        f"relayId: {result['relayId'] or '-'}",
        f"jobId: {result['jobId'] or '-'}",
        f"expiresAt: {result['expiresAt']}({iso_utc(result['expiresAt'])})",
        f"jobToken: {result['jobToken'] or '-'}",
    ]
    emit(result, args, lines)
    return EXIT_OK


async def cmd_job_resume(args: argparse.Namespace) -> int:
    async with RelayClient(args, args.control_port) as client:
        welcome = await client.hello("master", token=args.token, org_id=args.org_id)
        response = await client.request(
            {
                "type": "job.resume",
                "reqId": new_req_id(),
                "jobId": args.job_id,
                "deviceId": args.device_id,
            },
            expected=("job.tunnel.ticket",),
        )
    result = {
        "relayId": welcome.get("relayId"),
        "jobId": response.get("jobId") or args.job_id,
        "deviceId": response.get("deviceId") or args.device_id,
        "tunnelId": response.get("tunnelId"),
        "role": response.get("role") or "master",
        "ticket": response.get("ticket"),
        "expiresAt": response.get("expiresAt"),
    }
    if not result["ticket"]:
        raise ProbeError("job.tunnel.ticket 未返回 tunnel ticket", "E_PROTOCOL", EXIT_PROTOCOL)
    lines = [
        f"relayId: {result['relayId'] or '-'}",
        f"jobId: {result['jobId']}  deviceId: {result['deviceId']}",
        f"tunnelId: {result['tunnelId'] or '-'}",
        f"role: {result['role']}",
        f"expiresAt: {result['expiresAt']}({iso_utc(result['expiresAt'])})",
        f"ticket: {result['ticket']}",
    ]
    emit(result, args, lines)
    return EXIT_OK


async def cmd_invite(args: argparse.Namespace) -> int:
    async with RelayClient(args, args.control_port) as client:
        await client.hello("master", token=args.token, org_id=args.org_id)
        response = await client.request(
            {
                "type": "job.invite",
                "reqId": new_req_id(),
                "jobId": args.job_id,
                "deviceIds": list(args.device_id),
            },
            expected=("invite.result",),
        )
    results = response.get("results") or []
    result = {
        "jobId": args.job_id,
        "count": len(results),
        "results": results,
        "events": client.events,
    }
    lines = [f"jobId: {args.job_id}", f"results: {len(results)}"]
    for item in results:
        if isinstance(item, dict):
            lines.append(
                f"  deviceId={item.get('deviceId') or item.get('device_id') or '-'} "
                f"status={item.get('status') or '-'} "
                f"inviteId={item.get('inviteId') or item.get('invite_id') or '-'}"
            )
        else:
            lines.append(f"  {item}")
    for event in client.events:
        lines.append(f"event: {json.dumps(event, ensure_ascii=False, separators=(',', ':'))}")
    emit(result, args, lines)
    return EXIT_OK


async def _keepalive_heartbeat(client: "RelayClient") -> None:
    """agent 连接空闲超过 10 秒会被 relay 移出设备池，等待事件期间需持续心跳。"""
    while True:
        try:
            await client.send({
                "type": "agent.heartbeat",
                "reqId": new_req_id(),
                "ts": now_ms(),
            })
        except ProbeError:
            return
        await asyncio.sleep(3.0)


async def cmd_respond(args: argparse.Namespace) -> int:
    if args.accept is None:
        raise ProbeError("必须指定 --accept 或 --reject", "E_USAGE", EXIT_USAGE)
    async with RelayClient(args, args.control_port) as client:
        await client.hello("agent", token=args.token, org_id=args.org_id, device_id=args.device_id)
        keepalive = asyncio.ensure_future(_keepalive_heartbeat(client))
        try:
            response = await client.request(
                {
                    "type": "invite.respond",
                    "reqId": new_req_id(),
                    "inviteId": args.invite_id,
                    "accept": bool(args.accept),
                },
                expected=("invite.responded",),
            )
            # 接受后 relay 可能异步推送 job.tunnel.ticket，等一小段时间收集
            if args.accept and args.wait > 0:
                client.events.extend(await client.poll(args.wait))
        finally:
            keepalive.cancel()
            try:
                await keepalive
            except asyncio.CancelledError:
                pass
    tunnel_id = response.get("tunnelId") or response.get("tunnel_id")
    tunnel_events = [e for e in client.events if e.get("type") == "job.tunnel.ticket"]
    result = {
        "inviteId": args.invite_id,
        "accepted": bool(args.accept),
        "tunnelId": tunnel_id,
        "tunnelTickets": tunnel_events,
        "events": client.events,
    }
    lines = [
        f"inviteId: {args.invite_id}",
        f"accepted: {bool(args.accept)}",
        f"tunnelId: {tunnel_id or '-'}",
    ]
    for event in tunnel_events:
        lines.append(f"tunnel ticket: {json.dumps(event, ensure_ascii=False, separators=(',', ':'))}")
    for event in client.events:
        lines.append(f"event: {json.dumps(event, ensure_ascii=False, separators=(',', ':'))}")
    emit(result, args, lines)
    return EXIT_OK


def read_tunnel_payload(args: argparse.Namespace) -> bytes:
    """取隧道要发送的字节：--text 优先，否则读 stdin（非 tty）。"""
    if args.text is not None:
        return args.text.encode("utf-8")
    if not sys.stdin.isatty():
        return sys.stdin.buffer.read()
    return b""


async def cmd_tunnel_echo(args: argparse.Namespace) -> int:
    host, port = parse_endpoint(args.url, args.tunnel_port)
    kwargs: Dict[str, Any] = {}
    if args.tls:
        kwargs["ssl"] = build_ssl_context(args)
        kwargs["server_hostname"] = host
    try:
        reader, writer = await asyncio.wait_for(
            asyncio.open_connection(host, port, **kwargs), timeout=args.timeout,
        )
    except asyncio.TimeoutError:
        raise ProbeError(f"连接隧道端口 {host}:{port} 超时", "E_TIMEOUT", EXIT_CONNECT)
    except ssl.SSLError as exc:
        raise ProbeError(f"隧道 TLS 握手失败: {exc}", "E_TLS", EXIT_CONNECT)
    except OSError as exc:
        raise ProbeError(f"无法连接隧道端口 {host}:{port}: {exc}", "E_CONNECT", EXIT_CONNECT)

    # 握手头固定 4 行，行尾 CRLF；不额外发送空行，避免空行被当作隧道载荷。
    header = (
        f"{TUNNEL_MAGIC}\r\n"
        f"role: {args.role}\r\n"
        f"tunnel: {args.tunnel}\r\n"
        f"ticket: {args.ticket}\r\n"
    ).encode("utf-8")
    payload = read_tunnel_payload(args)
    try:
        writer.write(header)
        if payload:
            writer.write(payload)
        await writer.drain()
    except (ConnectionError, OSError) as exc:
        raise ProbeError(f"隧道写入失败: {exc}", "E_TUNNEL", EXIT_REMOTE)

    received = bytearray()
    loop = asyncio.get_event_loop()
    deadline = loop.time() + args.timeout
    while True:
        remain = deadline - loop.time()
        if remain <= 0:
            break
        try:
            chunk = await asyncio.wait_for(reader.read(65536), timeout=remain)
        except asyncio.TimeoutError:
            break
        except (ConnectionError, OSError):
            break
        if not chunk:
            break
        received.extend(chunk)
    try:
        writer.close()
        await asyncio.wait_for(writer.wait_closed(), timeout=2.0)
    except (OSError, asyncio.TimeoutError):
        pass

    text: Optional[str]
    try:
        text = received.decode("utf-8")
    except UnicodeDecodeError:
        text = None
    result = {
        "role": args.role,
        "tunnelId": args.tunnel,
        "sentBytes": len(payload),
        "receivedBytes": len(received),
        "receivedText": text,
        "receivedBase64": base64.b64encode(bytes(received)).decode("ascii"),
    }
    if args.json:
        print(json.dumps(result, ensure_ascii=False, indent=2))
    else:
        print(f"role: {args.role}  tunnel: {args.tunnel}")
        print(f"sent: {len(payload)} bytes  received: {len(received)} bytes")
        if received:
            if text is not None:
                sys.stdout.write(text)
                if not text.endswith("\n"):
                    sys.stdout.write("\n")
            else:
                print("(binary) base64: " + result["receivedBase64"])
    if payload and not received:
        raise ProbeError("隧道已连接但未收到任何字节：可能未配对、ticket 无效或对端未启动",
                         "E_TUNNEL", EXIT_REMOTE)
    return EXIT_OK


# ---------------------------------------------------------------------------
# 参数与入口
# ---------------------------------------------------------------------------

def add_common_options(parser: argparse.ArgumentParser) -> None:
    """所有子命令共享的连接、TLS 与输出选项。"""
    parser.add_argument("--url", required=True,
                        help="relay 固定域名或 IP，可带端口（relay.example.com 或 relay.example.com:443）")
    parser.add_argument("--control-port", type=int, default=DEFAULT_CONTROL_PORT,
                        help=f"控制面端口，--url 未带端口时使用（默认 {DEFAULT_CONTROL_PORT}）")
    parser.add_argument("--tunnel-port", type=int, default=DEFAULT_TUNNEL_PORT,
                        help=f"隧道端口，--url 未带端口时使用（默认 {DEFAULT_TUNNEL_PORT}）")
    parser.add_argument("--tls", dest="tls", action="store_true", default=True,
                        help="启用 TLS（默认开启，生产必须开启）")
    parser.add_argument("--no-tls", dest="tls", action="store_false",
                        help="关闭 TLS，仅用于回环联调")
    parser.add_argument("--insecure", action="store_true",
                        help="不校验证书与域名（自签证书联调）")
    parser.add_argument("--cafile", default=None,
                        help="信任的自签证书/CA PEM 路径，用于严格校验")
    parser.add_argument("--timeout", type=float, default=DEFAULT_TIMEOUT,
                        help=f"连接与单次读写超时秒数（默认 {DEFAULT_TIMEOUT:g}）")
    parser.add_argument("--json", action="store_true", help="以 JSON 输出机器可读结果")
    parser.add_argument("--verbose", action="store_true", help="把收发的每一帧打印到 stderr")


def add_org_identity_options(parser: argparse.ArgumentParser) -> None:
    """组织密钥与组织 ID 相关选项。"""
    parser.add_argument("--org-key", required=True,
                        help="组织密钥，32 字节；接受无填充 Base32 或 hex")
    parser.add_argument("--org-id", default=None,
                        help="覆盖由组织密钥派生的 orgId（与 relay 实现对齐时使用）")


def add_master_name(parser: argparse.ArgumentParser) -> None:
    parser.add_argument("--name", default="probe-master", help="masterName，用于组织注册审计（默认 probe-master）")


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="relay_probe.py",
        description="AstroMan relay 测试探测工具：控制面 NDJSON 与隧道握手的最小客户端（仅标准库）。",
        epilog=EXAMPLES,
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    subparsers = parser.add_subparsers(dest="command", required=True, metavar="COMMAND")

    # org-register
    p = subparsers.add_parser(
        "org-register",
        help="组织注册，打印 masterToken",
        description="连接 relay，hello(role=master)，发送 org.register，打印 masterToken。",
    )
    add_common_options(p)
    add_org_identity_options(p)
    add_master_name(p)
    p.set_defaults(handler=cmd_org_register)

    # ticket-create
    p = subparsers.add_parser(
        "ticket-create",
        help="组织注册后创建登记票据",
        description="先 org.register 获取 masterToken，再 org.ticket.create 批量创建登记票据。",
    )
    add_common_options(p)
    add_org_identity_options(p)
    add_master_name(p)
    p.add_argument("--count", type=int, default=1, help="票据数量（默认 1）")
    p.add_argument("--ttl", type=int, default=86400, help="票据有效期秒数（默认 86400，即 24 小时）")
    p.add_argument("--max-uses", type=int, default=1, help="每张票据可用次数（默认 1，单次）")
    p.set_defaults(handler=cmd_ticket_create)

    # agent-enroll
    p = subparsers.add_parser(
        "agent-enroll",
        help="用登记票据换取 deviceToken",
        description="hello(role=agent) 后发送 agent.enroll，打印 deviceToken。",
    )
    add_common_options(p)
    p.add_argument("--org-id", required=True, help="组织 ID")
    p.add_argument("--ticket", required=True, help="登记票据明文")
    p.add_argument("--device-id", default=None, help="设备 ID（默认随机生成，建议固定以便复测）")
    p.add_argument("--device-name", default=None, help="设备显示名（默认主机名）")
    p.add_argument("--labels", nargs="*", default=None, help="设备标签，空格分隔")
    p.add_argument("--os", default=None, help="操作系统标识（默认自动探测）")
    p.add_argument("--arch", default=None, help="CPU 架构（默认自动探测）")
    p.add_argument("--cores", type=int, default=None, help="核数（默认 CPU 核数）")
    p.add_argument("--mem-gb", type=float, default=None, help="内存 GB（默认 0，probe 不采集）")
    p.add_argument("--budget", type=int, default=0, help="并发预算（默认 0）")
    p.set_defaults(handler=cmd_agent_enroll)

    # agent-heartbeat
    p = subparsers.add_parser(
        "agent-heartbeat",
        help="持续发送 agent.heartbeat",
        description="hello(role=agent) 后按间隔持续发送心跳；--once 只发一次。",
    )
    add_common_options(p)
    p.add_argument("--token", required=True, help="deviceToken")
    p.add_argument("--device-id", required=True, help="设备 ID")
    p.add_argument("--org-id", default=None, help="组织 ID（可选，relay 可从 token 识别）")
    p.add_argument("--state", default="idle", choices=("idle", "busy"), help="设备状态（默认 idle）")
    p.add_argument("--deny-invite", action="store_true", help="心跳中声明 allowInvite=false")
    p.add_argument("--interval", type=float, default=3.0, help="心跳间隔秒数（默认 3）")
    p.add_argument("--once", action="store_true", help="只发送一次心跳后退出")
    p.set_defaults(handler=cmd_agent_heartbeat)

    # agents-list
    p = subparsers.add_parser(
        "agents-list",
        help="查询组织设备池",
        description="hello(role=master) 后发送 agents.list，打印设备池。",
    )
    add_common_options(p)
    p.add_argument("--token", required=True, help="masterToken")
    p.add_argument("--org-id", default=None, help="组织 ID（可选）")
    p.add_argument("--state", default=None, help="按状态筛选：idle/busy/offline/invited")
    p.add_argument("--label", default=None, help="按标签筛选")
    p.set_defaults(handler=cmd_agents_list)

    # job-create（邀请前置，probe 额外提供）
    p = subparsers.add_parser(
        "job-create",
        help="创建任务（invite 前置）",
        description="hello(role=master) 后发送 job.create，打印 jobId 与 jobToken。",
    )
    add_common_options(p)
    p.add_argument("--token", required=True, help="masterToken")
    p.add_argument("--org-id", default=None, help="组织 ID（可选）")
    p.add_argument("--name", default="probe-job", help="任务名（默认 probe-job）")
    p.add_argument("--summary", default=None, help="任务摘要 JSON 字符串，覆盖 --name")
    p.set_defaults(handler=cmd_job_create)

    # job-resume（重建隧道，取 master 侧票据）
    p = subparsers.add_parser(
        "job-resume",
        help="重建隧道并取 master 侧票据",
        description="hello(role=master) 后发送 job.resume，打印 tunnelId 与 master 侧 tunnel ticket。",
    )
    add_common_options(p)
    p.add_argument("--token", required=True, help="masterToken")
    p.add_argument("--org-id", default=None, help="组织 ID（可选）")
    p.add_argument("--job-id", required=True, help="任务 ID")
    p.add_argument("--device-id", required=True, help="目标设备 ID")
    p.set_defaults(handler=cmd_job_resume)

    # invite
    p = subparsers.add_parser(
        "invite",
        help="向设备发起任务邀请",
        description="hello(role=master) 后发送 job.invite，打印每个设备的邀请结果。",
    )
    add_common_options(p)
    p.add_argument("--token", required=True, help="masterToken")
    p.add_argument("--org-id", default=None, help="组织 ID（可选）")
    p.add_argument("--job-id", required=True, help="任务 ID")
    p.add_argument("--device-id", action="append", required=True, metavar="DEVICE_ID",
                   help="目标设备 ID，可重复传入多个")
    p.set_defaults(handler=cmd_invite)

    # respond
    p = subparsers.add_parser(
        "respond",
        help="应答任务邀请",
        description="hello(role=agent) 后发送 invite.respond；接受时等待并打印隧道票据。",
    )
    add_common_options(p)
    p.add_argument("--token", required=True, help="deviceToken")
    p.add_argument("--device-id", default=None, help="设备 ID（可选，建议与登记时一致）")
    p.add_argument("--org-id", default=None, help="组织 ID（可选）")
    p.add_argument("--invite-id", required=True, help="邀请 ID")
    group = p.add_mutually_exclusive_group(required=True)
    group.add_argument("--accept", dest="accept", action="store_true", help="接受邀请")
    group.add_argument("--reject", dest="accept", action="store_false", help="拒绝邀请")
    p.set_defaults(accept=None)
    p.add_argument("--wait", type=float, default=3.0,
                   help="接受后等待隧道票据事件的秒数（默认 3）")
    p.set_defaults(handler=cmd_respond)

    # tunnel-echo
    p = subparsers.add_parser(
        "tunnel-echo",
        help="隧道握手与 echo 验证",
        description="连接隧道端口，发送 ASTROMAN-RELAY/1 握手头，把 stdin/--text 发过去并打印收到的字节。"
                    "注意：--url 若带端口，该端口即隧道端口；建议只写域名并使用 --tunnel-port。",
    )
    add_common_options(p)
    p.add_argument("--tunnel", required=True, help="tunnelId（来自 job.tunnel.ticket）")
    p.add_argument("--ticket", required=True, help="tunnel_ticket 明文")
    p.add_argument("--role", required=True, choices=("master", "agent"), help="本端角色")
    p.add_argument("--text", default=None,
                   help="要发送的文本；不给且 stdin 非终端时读取 stdin，否则只握手不发送")
    p.set_defaults(handler=cmd_tunnel_echo)

    return parser


async def dispatch(args: argparse.Namespace) -> int:
    return await args.handler(args)


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    if args.timeout <= 0:
        parser.error("--timeout 必须大于 0")
    if not args.tls:
        print("[probe] 警告：已关闭 TLS，仅允许用于回环联调", file=sys.stderr)
    try:
        return asyncio.run(dispatch(args))
    except ProbeError as exc:
        if args.json:
            print(json.dumps({
                "error": {
                    "code": exc.code,
                    "message": exc.message,
                    "retryable": exc.retryable,
                }
            }, ensure_ascii=False, indent=2))
        print(format_error(exc), file=sys.stderr)
        return exc.exit_code
    except KeyboardInterrupt:
        print("interrupted", file=sys.stderr)
        return 130


if __name__ == "__main__":
    sys.exit(main())
