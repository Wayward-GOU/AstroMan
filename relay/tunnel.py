"""隧道管理：票据签发、双端配对、字节拼接、背压与超时。

- ``issue`` 为一次隧道签发两侧一次性票据（master / agent）；
- ``attach`` 校验票据与角色后接管两侧连接；
- 两侧到齐后启动双向拼接，任一侧关闭即关闭双方；
- 配对超时、空闲超时、写缓冲持续超限都会主动断开。

本模块不解析隧道内容，也不记录 payload，只统计字节数。
metrics / audit 为可选注入对象，通过 ``getattr`` 容错调用。
"""

from __future__ import annotations

import asyncio
import hmac
import secrets
import time
from dataclasses import dataclass, field
from typing import Any, Dict, Optional, Set, Tuple

# 单次读取字节数（契约规定 read(65536)）
_READ_CHUNK = 65536

# 写缓冲持续超限的最长时间（秒），超过则断开连接
_BUFFER_STALL_LIMIT_SEC = 30.0

# drain() 等待在途任务的默认上限（秒）
_DRAIN_TIMEOUT_SEC = 10.0

# 合法角色
_ROLES = ("master", "agent")


def _now_ms() -> int:
    """毫秒时间戳，与服务端各模块口径一致。"""
    return int(time.time() * 1000)


def _close_writer(writer: Any) -> None:
    """尽力关闭 writer，忽略重复关闭等异常。"""
    if writer is None:
        return
    try:
        writer.close()
    except Exception:  # noqa: BLE001 - 关闭失败无需上抛
        pass


def _write_buffer_size(writer: Any) -> int:
    """取写缓冲字节数；取不到时返回 0。"""
    transport = getattr(writer, "transport", None)
    if transport is None:
        return 0
    try:
        return int(transport.get_write_buffer_size())
    except Exception:  # noqa: BLE001 - 传输层实现差异
        return 0


@dataclass
class _TunnelEntry:
    """一条隧道的运行时状态。"""

    tunnel_id: str
    expires_at: int
    pair_deadline: int
    tickets: Dict[str, Optional[str]]
    sides: Dict[str, Tuple[asyncio.StreamReader, asyncio.StreamWriter]] = field(
        default_factory=dict
    )
    state: str = "pending"  # pending → splicing → closed
    created_at: int = 0
    paired_at: Optional[int] = None
    closed_at: Optional[int] = None
    bytes_master_to_agent: int = 0
    bytes_agent_to_master: int = 0
    watchdog: Optional["asyncio.Task"] = None
    splice: Optional["asyncio.Task"] = None


class TunnelManager:
    def __init__(
        self,
        pair_timeout_sec: float = 30,
        idle_timeout_sec: float = 45,
        buffer_bytes: int = 262144,
        metrics: Any = None,
        audit: Any = None,
    ) -> None:
        self.pair_timeout_sec = float(pair_timeout_sec)
        self.idle_timeout_sec = float(idle_timeout_sec)
        self.buffer_bytes = int(buffer_bytes)
        self.metrics = metrics
        self.audit = audit
        self._tunnels: Dict[str, _TunnelEntry] = {}
        self._tasks: Set["asyncio.Task"] = set()
        self._draining = False

    # ------------------------------------------------------------ 指标与审计

    def _inc(self, name: str, value: int = 1, **labels: Any) -> None:
        fn = getattr(self.metrics, "inc", None)
        if not callable(fn):
            return
        try:
            fn(name, value, **labels)
        except Exception:  # noqa: BLE001 - 指标失败不影响主流程
            pass

    def _set(self, name: str, value: Any, **labels: Any) -> None:
        fn = getattr(self.metrics, "set", None)
        if not callable(fn):
            return
        try:
            fn(name, value, **labels)
        except Exception:  # noqa: BLE001
            pass

    def _audit(
        self,
        kind: str,
        org_id: Optional[str] = None,
        device_id: Optional[str] = None,
        job_id: Optional[str] = None,
        detail: Optional[dict] = None,
    ) -> None:
        fn = getattr(self.audit, "write", None)
        if not callable(fn):
            return
        try:
            fn(
                kind,
                org_id=org_id,
                device_id=device_id,
                job_id=job_id,
                detail=detail,
            )
        except Exception:  # noqa: BLE001
            pass

    # ------------------------------------------------------------ 任务管理

    def _spawn(self, coro: Any) -> "asyncio.Task":
        """把协程注册为任务，统一由 drain() 收尾。"""
        task = asyncio.ensure_future(coro)
        self._tasks.add(task)
        task.add_done_callback(self._tasks.discard)
        return task

    # ------------------------------------------------------------ 对外接口

    async def issue(self, tunnel_id: str, ttl_sec: int = 60) -> dict:
        """签发隧道票据，返回 ``{"master", "agent", "expiresAt"}``。"""
        if self._draining:
            raise RuntimeError("隧道管理器正在退出，拒绝签发新票据")
        if not tunnel_id:
            raise ValueError("tunnel_id 不能为空")

        ttl_sec = max(1, int(ttl_sec))
        now = _now_ms()
        expires_at = now + ttl_sec * 1000
        pair_deadline = min(expires_at, now + int(self.pair_timeout_sec * 1000))

        # 同一 id 重复签发时先关闭旧隧道，避免状态串线
        if tunnel_id in self._tunnels:
            self.close(tunnel_id)

        tickets: Dict[str, Optional[str]] = {
            "master": secrets.token_urlsafe(32),
            "agent": secrets.token_urlsafe(32),
        }
        entry = _TunnelEntry(
            tunnel_id=tunnel_id,
            expires_at=expires_at,
            pair_deadline=pair_deadline,
            tickets=dict(tickets),
            created_at=now,
        )
        self._tunnels[tunnel_id] = entry
        entry.watchdog = self._spawn(self._pair_watchdog(entry))

        self._inc("tunnel.issued")
        self._set("tunnel.active", len(self._tunnels))
        self._audit(
            "tunnel.issue",
            detail={"tunnelId": tunnel_id, "expiresAt": expires_at},
        )
        return {
            "master": tickets["master"],
            "agent": tickets["agent"],
            "expiresAt": expires_at,
        }

    async def attach(
        self,
        tunnel_id: str,
        role: str,
        ticket: str,
        reader: asyncio.StreamReader,
        writer: asyncio.StreamWriter,
    ) -> bool:
        """接管一侧连接。返回 False 表示拒绝，此时连接已被关闭。"""
        if self._draining:
            return self._reject(tunnel_id, role, writer, "draining")
        if role not in _ROLES:
            return self._reject(tunnel_id, role, writer, "role")

        entry = self._tunnels.get(tunnel_id)
        if entry is None:
            return self._reject(tunnel_id, role, writer, "unknown")

        now = _now_ms()
        if now > entry.expires_at:
            return self._reject(tunnel_id, role, writer, "expired")
        if role in entry.sides:
            return self._reject(tunnel_id, role, writer, "duplicate")

        expected = entry.tickets.get(role)
        if not expected:
            return self._reject(tunnel_id, role, writer, "used")
        if not hmac.compare_digest(
            str(ticket or "").encode("utf-8"), expected.encode("utf-8")
        ):
            return self._reject(tunnel_id, role, writer, "ticket")

        # 票据一次性：消费后立即失效
        entry.tickets[role] = None
        entry.sides[role] = (reader, writer)
        self._inc("tunnel.attach", role=role)
        self._audit(
            "tunnel.attach",
            detail={"tunnelId": tunnel_id, "role": role},
        )

        if len(entry.sides) == len(_ROLES):
            entry.state = "splicing"
            entry.paired_at = now
            if entry.watchdog is not None:
                entry.watchdog.cancel()
                entry.watchdog = None
            entry.splice = self._spawn(self._run_splice(entry))
            self._inc("tunnel.paired")
            self._audit(
                "tunnel.opened",
                detail={"tunnelId": tunnel_id, "pairedAt": now},
            )
        self._set("tunnel.active", len(self._tunnels))
        return True

    def close(self, tunnel_id: str) -> None:
        """主动关闭一条隧道（同步、幂等）。"""
        entry = self._tunnels.get(tunnel_id)
        if entry is None:
            return
        self._close_entry(entry, "closed_by_caller")

    def count(self) -> int:
        """当前未关闭的隧道数（含待配对）。"""
        return len(self._tunnels)

    def active_ids(self) -> Set[str]:
        """当前未关闭的隧道 ID 集合（供服务端清理设备映射）。"""
        return set(self._tunnels.keys())

    def stats(self, tunnel_ids: Any = None) -> Dict[str, dict]:
        """按隧道 ID 返回状态与双向字节数；tunnel_ids=None 表示全部。"""
        selected = None if tunnel_ids is None else set(tunnel_ids)
        result = {}
        for tunnel_id, entry in self._tunnels.items():
            if selected is not None and tunnel_id not in selected:
                continue
            result[tunnel_id] = {
                "state": entry.state,
                "bytesIn": int(entry.bytes_master_to_agent),
                "bytesOut": int(entry.bytes_agent_to_master),
                "createdAt": entry.created_at,
                "pairedAt": entry.paired_at,
            }
        return result

    async def drain(self) -> None:
        """优雅退出：停止签发，关闭全部隧道并等待在途任务。"""
        self._draining = True
        for tunnel_id in list(self._tunnels):
            self.close(tunnel_id)

        pending = [task for task in self._tasks if not task.done()]
        if pending:
            await asyncio.wait(pending, timeout=_DRAIN_TIMEOUT_SEC)

        remaining = [task for task in self._tasks if not task.done()]
        for task in remaining:
            task.cancel()
        if remaining:
            await asyncio.gather(*remaining, return_exceptions=True)
        self._tasks.clear()
        self._set("tunnel.active", 0)

    # ------------------------------------------------------------ 内部实现

    def _reject(
        self,
        tunnel_id: str,
        role: str,
        writer: asyncio.StreamWriter,
        reason: str,
    ) -> bool:
        """拒绝一次附着：关闭连接、记指标与审计，并返回 False。"""
        _close_writer(writer)
        self._inc("tunnel.reject", reason=reason)
        self._audit(
            "tunnel.reject",
            detail={"tunnelId": tunnel_id, "role": role, "reason": reason},
        )
        return False

    async def _pair_watchdog(self, entry: _TunnelEntry) -> None:
        """配对超时看门狗：到点仍未双方到齐则关闭隧道。"""
        delay = max(0.0, (entry.pair_deadline - _now_ms()) / 1000.0)
        await asyncio.sleep(delay)
        if self._tunnels.get(entry.tunnel_id) is not entry:
            return
        if entry.state != "pending":
            return
        reason = "ticket_expired" if _now_ms() >= entry.expires_at else "pair_timeout"
        self._inc("tunnel.timeout", reason=reason)
        self._close_entry(entry, reason)

    async def _run_splice(self, entry: _TunnelEntry) -> None:
        """等待任一方向结束，然后关闭双方。"""
        master = entry.sides.get("master")
        agent = entry.sides.get("agent")
        if master is None or agent is None:
            self._close_entry(entry, "missing_side")
            return

        upstream = self._spawn(self._pump(entry, "master", master, agent))
        downstream = self._spawn(self._pump(entry, "agent", agent, master))
        try:
            await asyncio.wait(
                {upstream, downstream}, return_when=asyncio.FIRST_COMPLETED
            )
        except asyncio.CancelledError:
            raise
        finally:
            for task in (upstream, downstream):
                if not task.done():
                    task.cancel()
            self._close_entry(entry, "closed")

    async def _pump(
        self,
        entry: _TunnelEntry,
        role: str,
        src: Tuple[asyncio.StreamReader, asyncio.StreamWriter],
        dst: Tuple[asyncio.StreamReader, asyncio.StreamWriter],
    ) -> None:
        """单向搬运：read → write → drain，带空闲超时与背压保护。"""
        src_reader = src[0]
        dst_writer = dst[1]
        direction = "master_to_agent" if role == "master" else "agent_to_master"
        stalled_since: Optional[float] = None

        while True:
            try:
                data = await asyncio.wait_for(
                    src_reader.read(_READ_CHUNK), timeout=self.idle_timeout_sec
                )
            except asyncio.TimeoutError:
                self._inc("tunnel.idle_timeout", role=role)
                return
            except (ConnectionError, OSError):
                return
            except asyncio.CancelledError:
                raise

            if not data:
                return
            try:
                dst_writer.write(data)
                # 先看写缓冲再 drain：对端不读时 drain 会永久挂起，缓冲判定永远轮不到
                if _write_buffer_size(dst_writer) > self.buffer_bytes:
                    if stalled_since is None:
                        stalled_since = time.monotonic()
                    elif time.monotonic() - stalled_since > _BUFFER_STALL_LIMIT_SEC:
                        self._inc("tunnel.buffer_stall", direction=direction)
                        return
                else:
                    stalled_since = None
                await asyncio.wait_for(dst_writer.drain(), timeout=self.idle_timeout_sec)
            except asyncio.TimeoutError:
                # 对端零窗口：给 drain 一个硬上限，避免整条隧道永久挂住且不回收
                self._inc("tunnel.buffer_stall", direction=direction)
                return
            except (ConnectionError, OSError):
                return
            except asyncio.CancelledError:
                raise

            if role == "master":
                entry.bytes_master_to_agent += len(data)
            else:
                entry.bytes_agent_to_master += len(data)
            self._inc("tunnel.bytes", len(data), direction=direction)

    def _close_entry(self, entry: _TunnelEntry, reason: str) -> None:
        """关闭一条隧道：关闭两侧连接、取消任务、记指标与审计。"""
        if entry.state == "closed" and entry.closed_at is not None:
            return
        entry.state = "closed"
        entry.closed_at = _now_ms()

        for side in entry.sides.values():
            _close_writer(side[1])

        current = asyncio.current_task() if _has_running_loop() else None
        for task in (entry.watchdog, entry.splice):
            if task is not None and not task.done() and task is not current:
                task.cancel()

        removed = self._tunnels.pop(entry.tunnel_id, None)
        if removed is not entry:
            return

        self._set("tunnel.active", len(self._tunnels))
        self._inc("tunnel.closed", reason=reason)
        self._audit(
            "tunnel.closed",
            detail={
                "tunnelId": entry.tunnel_id,
                "reason": reason,
                "bytesMasterToAgent": entry.bytes_master_to_agent,
                "bytesAgentToMaster": entry.bytes_agent_to_master,
            },
        )


def _has_running_loop() -> bool:
    """是否处于事件循环中（close 可能在无 loop 的收尾路径调用）。"""
    try:
        asyncio.get_running_loop()
    except RuntimeError:
        return False
    return True
