"""在线注册表、邀请状态机与任务管理。

这里只保存"在线连接"这一层状态；设备静态信息（名称/核数等）在 Store 里，
agents.list 时由 server 合并两者，避免注册表依赖数据库。

注册表会被事件循环线程与运维面板线程同时读取（面板在独立线程里快照），
因此内部所有字典操作都在同一把 RLock 下完成；``send_event`` 只在校验阶段加锁，
真正写 socket 时不持锁，避免阻塞事件循环。
"""

import threading
from dataclasses import dataclass, field
from typing import Any, Dict, List, Optional, Tuple

from . import protocol
from .auth import new_token, token_hash
from .config import Limits
from .store import Store, now_ms

# 邀请默认有效期（协议约定 120 秒）
INVITE_TTL_SEC = 120
# 单台设备每小时最多收到的邀请次数（设备级冷却）
DEVICE_INVITES_PER_HOUR = 10


def _text(value: Any, default: str = "") -> str:
    if value is None:
        return default
    return str(value)


def _int(value: Any, default: int = 0) -> int:
    try:
        return int(value)
    except (TypeError, ValueError):
        return default


@dataclass
class DeviceConn:
    """一条在线 agent 控制连接。"""

    conn_id: str
    org_id: str
    device_id: str
    writer: Any
    state: str = "idle"
    allow_invite: bool = True
    current_job_id: Optional[str] = None
    host: Optional[dict] = None
    last_seen: int = 0
    rtt_ms: Optional[int] = None
    version: str = ""
    caps: List[str] = field(default_factory=list)

    def info(self) -> dict:
        """运行时状态快照（不含设备静态信息）。"""
        return {
            "deviceId": self.device_id,
            "orgId": self.org_id,
            "state": self.state,
            "allowInvite": bool(self.allow_invite),
            "currentJobId": self.current_job_id,
            "host": self.host,
            "lastSeen": self.last_seen,
            "rttMs": self.rtt_ms,
            "version": self.version,
        }


class DeviceRegistry:
    """在线设备连接注册表（事件循环线程与面板线程共享，内部加锁）。"""

    def __init__(self) -> None:
        self._lock = threading.RLock()
        self._by_conn = {}  # type: Dict[str, DeviceConn]
        self._by_device = {}  # type: Dict[Tuple[str, str], str]

    def register(self, conn: DeviceConn) -> None:
        """注册连接；同 (org, device) 的旧连接映射被顶替（不主动关闭）。"""
        with self._lock:
            previous = self._by_device.get((conn.org_id, conn.device_id))
            if previous and previous != conn.conn_id:
                self._by_conn.pop(previous, None)
            if conn.last_seen <= 0:
                conn.last_seen = now_ms()
            self._by_conn[conn.conn_id] = conn
            self._by_device[(conn.org_id, conn.device_id)] = conn.conn_id

    def unregister(self, conn_id: str) -> Optional[DeviceConn]:
        """注销连接，返回被移除的连接。"""
        with self._lock:
            conn = self._by_conn.pop(conn_id, None)
            if conn is None:
                return None
            key = (conn.org_id, conn.device_id)
            if self._by_device.get(key) == conn_id:
                self._by_device.pop(key, None)
            return conn

    def heartbeat(self, org_id: str, device_id: str, payload: dict) -> None:
        """按 (org_id, device_id) 刷新心跳字段。

        deviceId 只保证组织内唯一，必须带上组织一起定位，
        否则同名设备会互相覆盖状态，甚至跨组织伪造心跳。
        """
        payload = payload or {}
        with self._lock:
            conn = None
            for item in self._by_conn.values():
                if item.org_id == org_id and item.device_id == device_id:
                    conn = item
                    break
            if conn is None:
                return
            # 在线判定以服务端时钟为准：客户端时钟漂移/伪造不能延长或缩短在线状态
            conn.last_seen = now_ms()
            state = _text(payload.get("state"))[:32]
            if state:
                conn.state = state
            if "allowInvite" in payload:
                conn.allow_invite = bool(payload.get("allowInvite"))
            if "currentJobId" in payload:
                job_id = payload.get("currentJobId")
                conn.current_job_id = _text(job_id)[:128] or None
            if "host" in payload and isinstance(payload.get("host"), dict):
                conn.host = dict(payload["host"])
            if "rttMs" in payload:
                conn.rtt_ms = _int(payload.get("rttMs"))
            if "version" in payload:
                conn.version = _text(payload.get("version"))[:64]
            caps = payload.get("caps")
            if isinstance(caps, list):
                conn.caps = [str(item) for item in caps]

    def snapshot(self, org_id: str) -> List[dict]:
        """某组织的在线连接运行时快照。"""
        with self._lock:
            return [conn.info() for conn in self._by_conn.values() if conn.org_id == org_id]

    def get(self, org_id: str, device_id: str) -> Optional[DeviceConn]:
        with self._lock:
            conn_id = self._by_device.get((org_id, device_id))
            return self._by_conn.get(conn_id) if conn_id else None

    def by_device(self, device_id: str) -> Optional[DeviceConn]:
        """按 device_id 找连接（忽略组织，用于心跳）。"""
        with self._lock:
            for conn in self._by_conn.values():
                if conn.device_id == device_id:
                    return conn
            return None

    def all(self) -> List[DeviceConn]:
        with self._lock:
            return list(self._by_conn.values())

    def by_org(self, org_id: str) -> List[DeviceConn]:
        with self._lock:
            return [conn for conn in self._by_conn.values() if conn.org_id == org_id]

    def stale(self, ttl_ms: int = 10000, at_ms: Optional[int] = None) -> List[DeviceConn]:
        """返回心跳超时的连接（不修改注册表）。"""
        at = int(at_ms if at_ms is not None else now_ms())
        with self._lock:
            return [conn for conn in self._by_conn.values() if at - conn.last_seen > int(ttl_ms)]

    def mark_offline(self, ttl_ms: int = 10000) -> List[str]:
        """移除心跳超时连接，返回被移除的 conn_id 列表。"""
        removed = []
        for conn in self.stale(ttl_ms):
            if self.unregister(conn.conn_id) is not None:
                removed.append(conn.conn_id)
        return removed

    def count(self) -> int:
        with self._lock:
            return len(self._by_conn)

    def count_org(self, org_id: str) -> int:
        with self._lock:
            return sum(1 for conn in self._by_conn.values() if conn.org_id == org_id)

    async def send_event(self, org_id: str, device_id: str, event: dict) -> bool:
        """向指定设备推送一条消息；失败返回 False。"""
        conn = self.get(org_id, device_id)
        if conn is None:
            return False
        try:
            await protocol.write_message(conn.writer, event)
            return True
        except (ConnectionError, OSError, RuntimeError):
            return False


class InviteManager:
    """邀请状态机：idle → pending → accepted/rejected/timeout/cancelled。"""

    def __init__(
        self,
        store: Store,
        registry: DeviceRegistry,
        metrics: Any = None,
        audit: Any = None,
        limits: Any = None,
    ) -> None:
        self.store = store
        self.registry = registry
        self.metrics = metrics
        self.audit = audit
        self.limits = limits
        self.invite_ttl_sec = INVITE_TTL_SEC

    # ---- 内部工具 ----

    def _inc(self, name: str, value: int = 1, **labels: Any) -> None:
        action = getattr(self.metrics, "inc", None)
        if action is None:
            return
        try:
            action(name, value, **labels)
        except Exception:  # 指标失败不影响主流程
            pass

    def _write_audit(self, kind: str, **kwargs: Any) -> None:
        writer = getattr(self.audit, "write", None)
        try:
            if writer is not None:
                writer(kind, **kwargs)
            else:
                self.store.audit(kind, **kwargs)
        except Exception:  # 审计失败不影响主流程
            pass

    # ---- 对外接口 ----

    async def create(
        self, job_id: str, org_id: str, device_ids: List[str], payload: dict
    ) -> List[dict]:
        """批量创建邀请；逐台返回结果（pending / offline / busy / rejected / rate_limited）。"""
        results = []  # type: List[dict]
        now = now_ms()
        # 组织级邀请频率：超过后整批拒绝，避免一次点击打爆设备
        if self.limits is not None:
            recent = self.store.count_invites_since(org_id, now - 60_000)
            if recent >= int(getattr(self.limits, "invites_per_minute_per_org", 60)):
                self._inc("relay_invites_total", result="rate_limited")
                return [
                    {
                        "deviceId": _text(item).strip(),
                        "status": "rate_limited",
                        "message": "组织邀请频率超限，请稍后重试",
                    }
                    for item in device_ids
                ]
        for raw_id in device_ids:
            device_id = _text(raw_id).strip()
            if not device_id:
                results.append({"deviceId": "", "status": "invalid"})
                continue
            # 设备级冷却：同一台机器每小时最多收到固定次数邀请
            if self.limits is not None:
                device_recent = self.store.count_device_invites_since(
                    org_id, device_id, now - 3_600_000
                )
                if device_recent >= DEVICE_INVITES_PER_HOUR:
                    results.append(
                        {
                            "deviceId": device_id,
                            "status": "rate_limited",
                            "message": "该设备本小时邀请次数已达上限",
                        }
                    )
                    continue
            conn = self.registry.get(org_id, device_id)
            if conn is None:
                results.append({"deviceId": device_id, "status": "offline"})
                continue
            if not conn.allow_invite:
                results.append({"deviceId": device_id, "status": "rejected", "message": "设备已关闭允许邀请"})
                continue
            if conn.state == "busy" or conn.current_job_id:
                results.append({"deviceId": device_id, "status": "busy"})
                continue
            pending = self.store.pending_invite_for_device(org_id, device_id)
            if pending is not None:
                results.append(
                    {"deviceId": device_id, "status": "busy", "inviteId": pending["inviteId"]}
                )
                continue

            invite_id = protocol.new_id("iv")
            expires_at = now_ms() + self.invite_ttl_sec * 1000
            self.store.create_invite(invite_id, job_id, org_id, device_id, expires_at)
            conn.state = "consent_pending"
            conn.current_job_id = job_id

            event = {
                "type": "agent.events",
                "event": "invite",
                "inviteId": invite_id,
                "jobId": job_id,
                "expiresAt": expires_at,
                "serverTime": now_ms(),
                "job": payload or {},
            }
            sent = await self.registry.send_event(org_id, device_id, event)
            if not sent:
                # 推送失败：立即回收邀请
                self.store.update_invite(invite_id, "cancelled")
                conn.state = "idle"
                conn.current_job_id = None
                results.append({"deviceId": device_id, "status": "offline"})
                continue

            self._inc("relay_invites_total", result="sent")
            self._write_audit("invite.sent", org_id=org_id, device_id=device_id, job_id=job_id,
                              detail={"inviteId": invite_id})
            results.append({"deviceId": device_id, "inviteId": invite_id, "status": "pending"})
        return results

    async def respond(self, invite_id: str, org_id: str, device_id: str, accept: bool) -> dict:
        """设备回应邀请；非法时抛 ValueError（消息为错误标识）。"""
        invite = self.store.get_invite(invite_id)
        if invite is None:
            raise ValueError("invite_not_found")
        if invite["orgId"] != org_id or invite["deviceId"] != device_id:
            raise ValueError("invite_forbidden")
        if invite["status"] != "pending":
            raise ValueError("invite_not_pending")
        if invite["expiresAt"] <= now_ms():
            self.store.update_invite(invite_id, "timeout")
            self._release_device(org_id, device_id)
            raise ValueError("invite_expired")

        status = "accepted" if accept else "rejected"
        self.store.update_invite(invite_id, status)
        conn = self.registry.get(org_id, device_id)
        if conn is not None:
            if accept:
                conn.state = "invited"
                conn.current_job_id = invite["jobId"]
            else:
                conn.state = "idle"
                conn.current_job_id = None
        self._inc("relay_invites_total", result=status)
        self._write_audit(
            "invite.%s" % status, org_id=org_id, device_id=device_id, job_id=invite["jobId"],
            detail={"inviteId": invite_id},
        )
        record = dict(invite)
        record["status"] = status
        record["accepted"] = bool(accept)
        return record

    async def cancel_job(self, job_id: str) -> None:
        """取消任务下全部待处理邀请，并通知对应设备。"""
        for invite in self.store.list_invites(job_id):
            if invite["status"] != "pending":
                continue
            self.store.update_invite(invite["inviteId"], "cancelled")
            self._release_device(invite["orgId"], invite["deviceId"])
            await self.registry.send_event(
                invite["orgId"],
                invite["deviceId"],
                {
                    "type": "agent.events",
                    "event": "inviteCancelled",
                    "inviteId": invite["inviteId"],
                    "jobId": job_id,
                    "reason": "job_closed",
                    "serverTime": now_ms(),
                },
            )
            self._inc("relay_invites_total", result="cancelled")
            self._write_audit(
                "invite.cancelled", org_id=invite["orgId"], device_id=invite["deviceId"], job_id=job_id,
                detail={"inviteId": invite["inviteId"]},
            )

    def expire(self) -> List[str]:
        """把过期邀请置为 timeout，返回 invite_id 列表（通知由 server 负责）。"""
        expired = self.store.expire_invites()
        ids = []  # type: List[str]
        for invite in expired:
            ids.append(invite["inviteId"])
            self._release_device(invite["orgId"], invite["deviceId"])
            self._inc("relay_invites_total", result="timeout")
            self._write_audit(
                "invite.timeout",
                org_id=invite["orgId"],
                device_id=invite["deviceId"],
                job_id=invite["jobId"],
                detail={"inviteId": invite["inviteId"]},
            )
        return ids

    def _release_device(self, org_id: str, device_id: str) -> None:
        """邀请结束后把设备放回 idle（若它不在执行任务）。"""
        conn = self.registry.get(org_id, device_id)
        if conn is None:
            return
        if conn.state in ("invited", "consent_pending"):
            conn.state = "idle"
            conn.current_job_id = None

    def release_device(self, org_id: str, device_id: str) -> None:
        """接受邀请后发放票据失败时回滚设备状态，让设备可以重试。"""
        self._release_device(org_id, device_id)


class JobManager:
    """任务创建与关闭，附带组织级并发/日配额校验。"""

    def __init__(self, store: Store, limits: Limits) -> None:
        self.store = store
        self.limits = limits
        self.job_ttl_ms = 12 * 3600 * 1000

    def create(self, org_id: str, summary: dict) -> Tuple[str, str]:
        """创建任务，返回 (job_id, job_token)；超限抛 ValueError。"""
        # 先回收过期任务，避免主控崩溃遗留的历史任务长期占用并发配额
        self.store.expire_open_jobs(now_ms() - self.job_ttl_ms)
        open_jobs = self.store.count_open_jobs(org_id)
        if open_jobs >= self.limits.max_concurrent_jobs_per_org:
            raise ValueError("组织并发任务数超过上限 %d" % self.limits.max_concurrent_jobs_per_org)
        since = now_ms() - 86400 * 1000
        if self.store.count_jobs_since(org_id, since) >= self.limits.jobs_per_day_per_org:
            raise ValueError("组织每日任务数超过上限 %d" % self.limits.jobs_per_day_per_org)
        job_id = protocol.new_id("job")
        token = new_token(32)
        self.store.create_job(job_id, org_id, token_hash(token), summary or {})
        return job_id, token

    def close(self, job_id: str) -> None:
        self.store.close_job(job_id)

    def expire(self, now: Optional[int] = None) -> List[dict]:
        """关闭超过 TTL 仍未关闭的任务，避免主控崩溃后占满组织并发配额。"""
        at = int(now if now is not None else now_ms())
        return self.store.expire_open_jobs(at - self.job_ttl_ms)

    def get(self, job_id: str) -> Optional[dict]:
        return self.store.get_job(job_id)
