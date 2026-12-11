"""TunnelManager 集成测试：本机回环起两对 asyncio server 模拟隧道两侧。"""

from __future__ import annotations

import asyncio
import unittest

from relay.tunnel import TunnelManager

_TIMEOUT = 10.0


async def _wait_until(predicate, timeout: float = 5.0, interval: float = 0.02):
    """轮询等待条件成立，返回最终结果。"""
    loop = asyncio.get_running_loop()
    deadline = loop.time() + timeout
    while loop.time() < deadline:
        if predicate():
            return True
        await asyncio.sleep(interval)
    return predicate()


async def _connect(port: int):
    return await asyncio.open_connection("127.0.0.1", port)


class _FakeMetrics:
    def __init__(self):
        self.incs = []
        self.sets = []

    def inc(self, name, value=1, **labels):
        self.incs.append((name, value, labels))

    def set(self, name, value, **labels):
        self.sets.append((name, value, labels))

    def names(self):
        return {item[0] for item in self.incs} | {item[0] for item in self.sets}


class _FakeAudit:
    def __init__(self):
        self.rows = []

    def write(self, kind, org_id=None, device_id=None, job_id=None, detail=None):
        self.rows.append((kind, org_id, device_id, job_id, detail))

    def kinds(self):
        return [row[0] for row in self.rows]


class _SideServer:
    """模拟隧道一侧：接受连接后把流交给 TunnelManager.attach。"""

    def __init__(self, manager: TunnelManager, tunnel_id: str, role: str, ticket: str):
        self.manager = manager
        self.tunnel_id = tunnel_id
        self.role = role
        self.ticket = ticket
        self.port = 0
        self.accepted = None
        self._server = None
        self._accepted_event = None
        self._release = None

    async def start(self) -> "_SideServer":
        self._accepted_event = asyncio.Event()
        self._release = asyncio.Event()
        self._server = await asyncio.start_server(self._handle, "127.0.0.1", 0)
        self.port = self._server.sockets[0].getsockname()[1]
        return self

    async def _handle(self, reader, writer) -> None:
        self.accepted = await self.manager.attach(
            self.tunnel_id, self.role, self.ticket, reader, writer
        )
        self._accepted_event.set()
        # 等待测试收尾，避免回调和返回时自动关闭连接
        await self._release.wait()

    async def wait_accepted(self, timeout: float = 5.0):
        await asyncio.wait_for(self._accepted_event.wait(), timeout)
        return self.accepted

    async def stop(self) -> None:
        if self._release is not None:
            self._release.set()
        if self._server is not None:
            self._server.close()
            await self._server.wait_closed()
            self._server = None


class TunnelManagerTest(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        self.manager = TunnelManager(pair_timeout_sec=5, idle_timeout_sec=5)
        self._sides = []
        self._writers = []

    async def asyncTearDown(self):
        await self.manager.drain()
        for writer in self._writers:
            writer.close()
        for side in self._sides:
            await side.stop()

    async def _pair(self, tunnel_id: str = "t-1", manager=None):
        """签发票据并把两侧都接上，返回 issued 与两侧 (reader, writer)。"""
        manager = manager or self.manager
        issued = await manager.issue(tunnel_id, ttl_sec=30)
        master = _SideServer(manager, tunnel_id, "master", issued["master"])
        agent = _SideServer(manager, tunnel_id, "agent", issued["agent"])
        await master.start()
        self._sides.append(master)
        await agent.start()
        self._sides.append(agent)

        master_reader, master_writer = await _connect(master.port)
        agent_reader, agent_writer = await _connect(agent.port)
        self._writers.extend([master_writer, agent_writer])

        self.assertTrue(await master.wait_accepted())
        self.assertTrue(await agent.wait_accepted())
        return issued, (master_reader, master_writer), (agent_reader, agent_writer)

    async def test_attach_and_bidirectional_splice(self):
        _, master_io, agent_io = await self._pair()
        master_reader, master_writer = master_io
        agent_reader, agent_writer = agent_io
        self.assertEqual(self.manager.count(), 1)

        # master → agent（~64KB，覆盖多次 read(65536)）
        payload = b"hello-from-master" * 4096
        master_writer.write(payload)
        await master_writer.drain()
        received = await asyncio.wait_for(agent_reader.readexactly(len(payload)), _TIMEOUT)
        self.assertEqual(received, payload)

        # agent → master
        reply = b"pong-from-agent" * 1024
        agent_writer.write(reply)
        await agent_writer.drain()
        received = await asyncio.wait_for(master_reader.readexactly(len(reply)), _TIMEOUT)
        self.assertEqual(received, reply)

        # 任一侧关闭 → 另一侧收到 EOF，隧道被清理
        master_writer.close()
        self.assertEqual(
            await asyncio.wait_for(agent_reader.read(1024), _TIMEOUT), b""
        )
        self.assertTrue(await _wait_until(lambda: self.manager.count() == 0))

    async def test_ticket_is_single_use(self):
        issued = await self.manager.issue("t-2", ttl_sec=30)
        master = await _SideServer(
            self.manager, "t-2", "master", issued["master"]
        ).start()
        self._sides.append(master)
        _, writer = await _connect(master.port)
        self._writers.append(writer)
        self.assertTrue(await master.wait_accepted())

        # 同一侧重复附着：角色已占用，拒绝并关闭新连接
        duplicate = await _SideServer(
            self.manager, "t-2", "master", issued["master"]
        ).start()
        self._sides.append(duplicate)
        dup_reader, dup_writer = await _connect(duplicate.port)
        self._writers.append(dup_writer)
        self.assertFalse(await duplicate.wait_accepted())
        self.assertEqual(await asyncio.wait_for(dup_reader.read(1024), 5), b"")

    async def test_invalid_ticket_and_unknown_tunnel_rejected(self):
        await self.manager.issue("t-3", ttl_sec=30)

        wrong = await _SideServer(
            self.manager, "t-3", "agent", "not-the-ticket"
        ).start()
        self._sides.append(wrong)
        wrong_reader, wrong_writer = await _connect(wrong.port)
        self._writers.append(wrong_writer)
        self.assertFalse(await wrong.wait_accepted())
        self.assertEqual(await asyncio.wait_for(wrong_reader.read(1024), 5), b"")

        ghost = await _SideServer(
            self.manager, "missing-tunnel", "agent", "whatever"
        ).start()
        self._sides.append(ghost)
        ghost_reader, ghost_writer = await _connect(ghost.port)
        self._writers.append(ghost_writer)
        self.assertFalse(await ghost.wait_accepted())
        self.assertEqual(await asyncio.wait_for(ghost_reader.read(1024), 5), b"")

        # 未到齐的 t-3 仍在等待，未被误关
        self.assertEqual(self.manager.count(), 1)

    async def test_pair_timeout_closes_pending_tunnel(self):
        manager = TunnelManager(pair_timeout_sec=0.2, idle_timeout_sec=5)
        issued = await manager.issue("t-4", ttl_sec=30)
        master = await _SideServer(manager, "t-4", "master", issued["master"]).start()
        self._sides.append(master)
        _, writer = await _connect(master.port)
        self._writers.append(writer)
        try:
            self.assertTrue(await master.wait_accepted())
            self.assertTrue(await _wait_until(lambda: manager.count() == 0))

            # 配对超时后再来的对端必须被拒绝
            agent = await _SideServer(manager, "t-4", "agent", issued["agent"]).start()
            self._sides.append(agent)
            agent_reader, agent_writer = await _connect(agent.port)
            self._writers.append(agent_writer)
            self.assertFalse(await agent.wait_accepted())
            self.assertEqual(
                await asyncio.wait_for(agent_reader.read(1024), 5), b""
            )
        finally:
            await manager.drain()

    async def test_idle_timeout_closes_splice(self):
        manager = TunnelManager(pair_timeout_sec=5, idle_timeout_sec=0.2)
        _, master_io, agent_io = await self._pair("t-5", manager=manager)
        master_reader, _ = master_io
        agent_reader, _ = agent_io
        try:
            self.assertEqual(await asyncio.wait_for(master_reader.read(1024), 5), b"")
            self.assertEqual(await asyncio.wait_for(agent_reader.read(1024), 5), b"")
            self.assertTrue(await _wait_until(lambda: manager.count() == 0))
        finally:
            await manager.drain()

    async def test_metrics_and_audit_are_called(self):
        metrics = _FakeMetrics()
        audit = _FakeAudit()
        manager = TunnelManager(
            pair_timeout_sec=5, idle_timeout_sec=5, metrics=metrics, audit=audit
        )
        try:
            await self._pair("t-6", manager=manager)
            names = metrics.names()
            self.assertIn("tunnel.issued", names)
            self.assertIn("tunnel.paired", names)
            self.assertIn("tunnel.active", names)
            kinds = audit.kinds()
            self.assertIn("tunnel.issue", kinds)
            self.assertIn("tunnel.opened", kinds)
        finally:
            await manager.drain()
        self.assertIn("tunnel.closed", audit.kinds())

    async def test_drain_closes_tunnels_and_rejects_new_issue(self):
        _, master_io, _agent_io = await self._pair("t-7")
        master_reader, _ = master_io
        await self.manager.drain()
        self.assertEqual(self.manager.count(), 0)
        self.assertEqual(await asyncio.wait_for(master_reader.read(1024), 5), b"")
        with self.assertRaises(RuntimeError):
            await self.manager.issue("t-8")


if __name__ == "__main__":
    unittest.main()
