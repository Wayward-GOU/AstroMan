"""server 模块集成测试：控制面全链路 + 隧道握手 + 配置校验。

TLS 关闭、全部监听在 127.0.0.1:0，隧道与面板使用测试替身。
"""

import asyncio
import hashlib
import json
import os
import shutil
import tempfile
import unittest

from relay import auth, protocol
from relay.config import Config, Limits, TlsConfig, parse_addr
from relay.registry import DeviceRegistry, InviteManager, JobManager
from relay.server import RelayServer
from relay.store import Store
from relay.tunnel import TunnelManager


class FakeTunnelManager:
    """隧道管理替身：只记录调用，不做真实拼接。"""

    def __init__(self):
        self.issued = []
        self.closed = []
        self.attached = []
        # 供 janitor 观测：当前活跃隧道与各自状态
        self.active = []
        self.states = {}

    async def issue(self, tunnel_id, ttl_sec=60):
        self.issued.append((tunnel_id, ttl_sec))
        return {
            "master": "master-ticket-" + tunnel_id,
            "agent": "agent-ticket-" + tunnel_id,
            "expiresAt": protocol.now_ms() + ttl_sec * 1000,
        }

    async def attach(self, tunnel_id, role, ticket, reader, writer):
        self.attached.append((tunnel_id, role, ticket))
        # 替身不做真实拼接，必须自己关掉交进来的流：
        # 否则测试结束时服务端 transport 仍是打开状态，触发 ResourceWarning
        writer.close()
        try:
            await writer.wait_closed()
        except Exception:
            pass
        return bool(tunnel_id and role and ticket)

    def close(self, tunnel_id):
        self.closed.append(tunnel_id)

    def count(self):
        return 0

    def active_ids(self):
        return list(self.active)

    def stats(self, tunnel_ids):
        return {item: self.states.get(item, {}) for item in tunnel_ids}

    async def drain(self):
        self.drained = True


class FakeAdminServer:
    """面板替身。"""

    def __init__(self):
        self.started = False
        self.stopped = False

    def start(self):
        self.started = True

    def stop(self):
        self.stopped = True


class Client:
    """NDJSON 测试客户端。"""

    def __init__(self, reader, writer):
        self.reader = reader
        self.writer = writer
        self.events = []

    async def send(self, message):
        await protocol.write_message(self.writer, message)

    async def recv(self, timeout=5.0):
        message = await asyncio.wait_for(protocol.read_message(self.reader), timeout)
        return message

    async def hello(self, role, token="", org_id=""):
        await self.send(
            {
                "type": "hello",
                "v": protocol.PROTOCOL_VERSION,
                "role": role,
                "token": token,
                "orgId": org_id,
                "ts": protocol.now_ms(),
            }
        )
        message = await self.recv()
        return message

    async def request(self, message):
        """发送请求并返回同 reqId 的响应；途中收到的事件缓存在 events。"""
        await self.send(message)
        for _ in range(20):
            response = await self.recv()
            if response is None:
                raise AssertionError("连接意外关闭")
            if response.get("type") == "error" and response.get("reqId") == message.get("reqId"):
                return response
            if response.get("reqId") == message.get("reqId"):
                return response
            self.events.append(response)
        raise AssertionError("未收到响应: %s" % message.get("type"))

    async def wait_event(self, event_name, timeout=5.0):
        """等待指定事件（先查缓存）。"""
        for index, event in enumerate(self.events):
            if event.get("event") == event_name:
                return self.events.pop(index)
        while True:
            message = await self.recv(timeout)
            if message is None:
                raise AssertionError("连接关闭，未收到事件 %s" % event_name)
            if message.get("event") == event_name:
                return message
            self.events.append(message)

    async def wait_message(self, message_type, timeout=5.0):
        """等待指定类型的推送消息。"""
        for index, event in enumerate(self.events):
            if event.get("type") == message_type:
                return self.events.pop(index)
        while True:
            message = await self.recv(timeout)
            if message is None:
                raise AssertionError("连接关闭，未收到消息 %s" % message_type)
            if message.get("type") == message_type:
                return message
            self.events.append(message)

    async def close(self):
        try:
            self.writer.close()
            await self.writer.wait_closed()
        except Exception:
            pass


class RelayServerTest(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        self.data_dir = tempfile.mkdtemp(prefix="relay-server-")
        self.config = Config(
            relay_id="relay-test",
            control_addr="127.0.0.1:0",
            tunnel_addr="127.0.0.1:0",
            admin_addr="127.0.0.1:0",
            admin_token="t" * 32,
            data_dir=self.data_dir,
            tls=TlsConfig(enabled=False),
            limits=Limits(),
        )
        self.store = Store(self.data_dir)
        self.registry = DeviceRegistry()
        self.jobs = JobManager(self.store, self.config.limits)
        self.invites = InviteManager(self.store, self.registry)
        self.tunnel = FakeTunnelManager()
        self.admin = FakeAdminServer()
        self.server = RelayServer(
            self.config,
            self.store,
            self.registry,
            self.invites,
            self.jobs,
            tunnel_manager=self.tunnel,
            admin_server=self.admin,
        )
        await self.server.start()
        self.ports = self.server.bound_ports()
        self.clients = []
        self.org_key = bytes(range(32))
        self.org_id, self.org_auth = auth.derive_org(self.org_key)

    async def asyncTearDown(self):
        for client in self.clients:
            await client.close()
        await self.server.stop()
        # 给控制连接清理任务留出收尾时间，避免在 store 关闭后写审计
        await asyncio.sleep(0.05)
        self.store.close()
        shutil.rmtree(self.data_dir, ignore_errors=True)

    # ---- 工具 ----

    async def connect(self, role):
        reader, writer = await asyncio.open_connection("127.0.0.1", self.ports["control"])
        client = Client(reader, writer)
        self.clients.append(client)
        welcome = await client.hello(role)
        self.assertEqual(welcome["type"], "welcome")
        self.assertEqual(welcome["v"], protocol.PROTOCOL_VERSION)
        self.assertEqual(welcome["relayId"], "relay-test")
        return client

    async def register_org(self, client):
        response = await client.request(
            {
                "type": "org.register",
                "reqId": "req-org-1",
                "orgId": self.org_id,
                "orgAuth": self.org_auth.hex(),
                "masterName": "master-1",
            }
        )
        self.assertEqual(response["type"], "org.registered", response)
        return response

    async def create_ticket(self, client, req_id="req-ticket-1"):
        response = await client.request(
            {"type": "org.ticket.create", "reqId": req_id, "count": 1, "ttlSec": 3600, "maxUses": 1}
        )
        self.assertEqual(response["type"], "org.ticket.created", response)
        return response["tickets"][0]

    async def enroll_device(self, client, ticket, device_id="dev-1"):
        response = await client.request(
            {
                "type": "agent.enroll",
                "reqId": "req-enroll-1",
                "orgId": self.org_id,
                "ticket": ticket["ticket"],
                "device": {
                    "deviceId": device_id,
                    "name": "压测机-1",
                    "labels": ["office"],
                    "os": "macos",
                    "arch": "arm64",
                    "cores": 8,
                    "memGb": 16,
                    "budget": 100,
                    "version": "1.1.9",
                    "caps": ["relay", "resume"],
                },
            }
        )
        self.assertEqual(response["type"], "agent.enrolled", response)
        return response

    # ---- 用例 ----

    async def test_agent_reconnect_with_device_token(self):
        """设备掉线后用 hello(token) 重新上线，无需再次消耗登记票据。"""
        master = await self.connect("master")
        await self.register_org(master)
        ticket = await self.create_ticket(master)
        agent = await self.connect("agent")
        enrolled = await self.enroll_device(agent, ticket)
        token = enrolled["deviceToken"]
        await agent.close()

        reconnected = await self.connect("agent")
        # 成功 hello 的 welcome 没有 reqId，直接读取
        await reconnected.send(
            {
                "type": "hello",
                "v": protocol.PROTOCOL_VERSION,
                "role": "agent",
                "token": token,
                "orgId": self.org_id,
                "deviceId": "dev-1",
                "ts": protocol.now_ms(),
            }
        )
        welcome = await reconnected.recv()
        self.assertEqual(welcome["type"], "welcome", welcome)

        ack = await reconnected.request(
            {
                "type": "agent.heartbeat",
                "reqId": "req-hb-2",
                "state": "idle",
                "allowInvite": True,
                "ts": protocol.now_ms(),
            }
        )
        self.assertEqual(ack["type"], "agent.heartbeat.ack", ack)

        listed = await master.request({"type": "agents.list", "reqId": "req-list-2"})
        devices = {item["deviceId"]: item for item in listed["devices"]}
        self.assertIn("dev-1", devices)
        self.assertTrue(devices["dev-1"]["online"])

    async def test_device_and_org_revoke_close_tunnels(self):
        """吊销设备或组织时，关联隧道必须立即关闭。"""
        master = await self.connect("master")
        await self.register_org(master)

        job_id = (
            await master.request({"type": "job.create", "reqId": "job-revoke-1", "summary": {}})
        )["jobId"]
        issued = await self.server._issue_tunnel(self.org_id, job_id, "dev-1")
        device_tunnel = issued["tunnelId"]
        self.assertEqual(self.server._tunnel_devices.get(device_tunnel), "dev-1")
        await master.request(
            {"type": "device.revoke", "reqId": "revoke-tunnel", "deviceId": "dev-1"}
        )
        self.assertIn(device_tunnel, self.tunnel.closed)
        self.assertNotIn(device_tunnel, self.server._tunnel_devices)

        job_id = (
            await master.request({"type": "job.create", "reqId": "job-revoke-2", "summary": {}})
        )["jobId"]
        issued = await self.server._issue_tunnel(self.org_id, job_id, "dev-2")
        org_tunnel = issued["tunnelId"]
        self.assertTrue(await self.server.revoke_org(self.org_id))
        self.assertIn(org_tunnel, self.tunnel.closed)
        self.assertNotIn(org_tunnel, self.server._tunnel_devices)

    async def test_tunnel_drop_auto_resumes_ticket_with_budget(self):
        """隧道接通后断开：relay 自动续签票据，每 (任务, 设备) 最多 3 次。"""
        master = await self.connect("master")
        await self.register_org(master)
        job_id = (
            await master.request({"type": "job.create", "reqId": "job-resume", "summary": {}})
        )["jobId"]
        ticket = await self.create_ticket(master)
        agent = await self.connect("agent")
        await self.enroll_device(agent, ticket, device_id="dev-resume")
        issued = await self.server._issue_tunnel(self.org_id, job_id, "dev-resume")
        tunnel_id = issued["tunnelId"]
        # 模拟设备正在执行该任务：真实链路里 invite.respond / 心跳会写入 currentJobId
        device_conn = self.registry.get(self.org_id, "dev-resume")
        device_conn.current_job_id = job_id
        device_conn.state = "running"

        # janitor 先看到隧道已接通（splicing），下一轮看到它消失才续传
        self.tunnel.active = [tunnel_id]
        self.tunnel.states = {tunnel_id: {"state": "splicing"}}
        await self.server._sweep_once()
        self.tunnel.active = []
        await self.server._sweep_once()
        for _ in range(40):
            if len(self.tunnel.issued) >= 2:
                break
            await asyncio.sleep(0.05)
        self.assertEqual(len(self.tunnel.issued), 2)
        self.assertEqual(self.server._resume_counts[(job_id, "dev-resume")], 1)

        # 预算用尽后不再续签，避免网络反复抖动时无限签发票据
        resumed = next(iter(self.server._job_tunnels[job_id] - {tunnel_id}))
        self.server._resume_counts[(job_id, "dev-resume")] = 3
        self.tunnel.active = [resumed]
        self.tunnel.states = {resumed: {"state": "splicing"}}
        await self.server._sweep_once()
        self.tunnel.active = []
        await self.server._sweep_once()
        await asyncio.sleep(1.0)
        self.assertEqual(len(self.tunnel.issued), 2)

    async def test_janitor_expires_stale_jobs(self):
        """主控崩溃遗留的 open 任务超过 TTL 后自动关闭，释放并发配额。"""
        master = await self.connect("master")
        await self.register_org(master)
        created = await master.request(
            {"type": "job.create", "reqId": "job-stale", "summary": {"name": "stale"}}
        )
        job_id = created["jobId"]
        self.jobs.job_ttl_ms = 1
        await asyncio.sleep(0.01)
        await self.server._sweep_once()
        self.assertEqual(self.store.get_job(job_id)["status"], "closed")

    async def test_admin_jobs_provider_lists_created_job(self):
        """面板 /api/jobs 走 provider.jobs()：任务管理器属性不能把它覆盖成空列表。"""
        master = await self.connect("master")
        await self.register_org(master)
        created = await master.request(
            {"type": "job.create", "reqId": "job-panel", "summary": {"name": "panel"}}
        )
        self.assertEqual(created["type"], "job.created", created)
        provider = getattr(self.server, "jobs")
        self.assertTrue(callable(provider), "RelayServer.jobs 被属性覆盖，面板任务页会永远为空")
        rows = provider()
        self.assertTrue(any(item["jobId"] == created["jobId"] for item in rows), rows)

    async def test_restart_closes_stale_open_jobs(self):
        """relay 重启后旧连接与隧道已丢失，遗留 open 任务应直接关闭。"""
        await self.server.stop()
        self.store.create_job("job-restart", self.org_id, auth.token_hash("restart"), {})
        await self.server.start()
        self.assertEqual(self.store.get_job("job-restart")["status"], "closed")

    async def test_admin_provider_exposes_running_loop(self):
        """面板线程依赖 provider.loop 调度异步动作，start 之后必须可用。"""
        loop = self.server.loop
        self.assertIsNotNone(loop)
        self.assertTrue(loop.is_running())

    def test_overview_reports_host_disk_and_alerts(self):
        """概览要带主机磁盘采样与告警字段，面板据此渲染首屏提示。"""
        overview = self.server.overview()
        self.assertIn("diskUsedPct", overview["host"])
        self.assertIsInstance(overview["alerts"], list)

    async def test_masters_reports_peer_and_since(self):
        """组织页要能看到主控连接来源 IP 与建立时间，用于排查异常登录。"""
        master = await self.connect("master")
        await self.register_org(master)
        masters = self.server.masters()
        self.assertEqual(len(masters), 1)
        item = masters[0]
        self.assertEqual(item["orgId"], self.org_id)
        self.assertEqual(item["masterName"], "master-1")
        self.assertTrue(item["remote"].startswith("127.0.0.1:"), item["remote"])
        self.assertTrue(item["connId"].startswith("c"))
        self.assertGreater(item["since"], 0)

    async def test_revoke_tickets_batch_reports_missing(self):
        """批量撤销要逐个跨组织定位：存在即吊销并写审计，不存在进 missing。"""
        master = await self.connect("master")
        await self.register_org(master)
        ticket = await self.create_ticket(master)
        ticket_id = ticket["ticketId"]

        result = await self.server.revoke_tickets([ticket_id, "tk-missing"])
        self.assertEqual(result["requested"], 2)
        self.assertEqual(result["revoked"], [ticket_id])
        self.assertEqual(result["missing"], ["tk-missing"])

        stored = self.store.list_tickets(self.org_id)
        self.assertTrue(stored[0]["revoked"])
        kinds = [row["kind"] for row in self.store.list_audit(50)]
        self.assertIn("ticket.revoked", kinds)

    async def test_master_offline_grace_closes_jobs(self):
        """主控全部离线超过宽限期后，任务自动关闭，避免占满并发配额。"""
        master = await self.connect("master")
        await self.register_org(master)
        created = await master.request(
            {"type": "job.create", "reqId": "job-grace", "summary": {"name": "grace"}}
        )
        job_id = created["jobId"]
        await master.close()
        for _ in range(25):
            if self.org_id in self.server._master_offline_at:
                break
            await asyncio.sleep(0.02)
        self.assertIn(self.org_id, self.server._master_offline_at)

        self.config.limits.master_job_grace_sec = 0
        await self.server._sweep_once()
        self.assertEqual(self.store.get_job(job_id)["status"], "closed")
        self.assertNotIn(self.org_id, self.server._master_offline_at)

    async def test_revoked_device_cannot_re_enroll_and_ticket_not_consumed(self):
        """吊销后的设备不能用新票据复活；失败登记不应消耗票据。"""
        master = await self.connect("master")
        await self.register_org(master)
        ticket = await self.create_ticket(master)
        agent = await self.connect("agent")
        await self.enroll_device(agent, ticket, device_id="dev-1")

        revoked = await master.request(
            {"type": "device.revoke", "reqId": "revoke-1", "deviceId": "dev-1"}
        )
        self.assertEqual(revoked["type"], "device.revoked", revoked)

        fresh = await self.create_ticket(master, req_id="req-ticket-2")
        again = await self.connect("agent")
        rejected = await again.request(
            {
                "type": "agent.enroll",
                "reqId": "enroll-revoked",
                "orgId": self.org_id,
                "ticket": fresh["ticket"],
                "device": {"deviceId": "dev-1", "name": "revoked"},
            }
        )
        self.assertEqual(rejected["type"], "error", rejected)
        self.assertEqual(rejected["code"], protocol.CODE_AUTH, rejected)

        # 同一张票据仍可给其他设备使用
        other = await self.connect("agent")
        enrolled = await other.request(
            {
                "type": "agent.enroll",
                "reqId": "enroll-other",
                "orgId": self.org_id,
                "ticket": fresh["ticket"],
                "device": {"deviceId": "dev-2", "name": "other"},
            }
        )
        self.assertEqual(enrolled["type"], "agent.enrolled", enrolled)

    async def test_disabled_org_rejects_token_reconnect(self):
        """组织被停用后，master/agent 都不能用旧令牌重新上线。"""
        master = await self.connect("master")
        registered = await self.register_org(master)
        ticket = await self.create_ticket(master)
        agent = await self.connect("agent")
        enrolled = await self.enroll_device(agent, ticket)

        self.assertTrue(await self.server.revoke_org(self.org_id))

        reader, writer = await asyncio.open_connection("127.0.0.1", self.ports["control"])
        master2 = Client(reader, writer)
        self.clients.append(master2)
        reply = await master2.hello("master", token=registered["masterToken"], org_id=self.org_id)
        self.assertEqual(reply["type"], "error", reply)
        self.assertEqual(reply["code"], protocol.CODE_ORG_DISABLED, reply)

        reader, writer = await asyncio.open_connection("127.0.0.1", self.ports["control"])
        agent2 = Client(reader, writer)
        self.clients.append(agent2)
        reply = await agent2.hello("agent", token=enrolled["deviceToken"], org_id=self.org_id)
        self.assertEqual(reply["type"], "error", reply)
        self.assertEqual(reply["code"], protocol.CODE_ORG_DISABLED, reply)

    async def test_agent_reconnect_with_invalid_token_rejected(self):
        """无效设备令牌不能通过 agent.heartbeat 鉴权。"""
        master = await self.connect("master")
        await self.register_org(master)
        ticket = await self.create_ticket(master)
        agent = await self.connect("agent")
        await self.enroll_device(agent, ticket)
        await agent.close()

        reconnected = await self.connect("agent")
        await reconnected.send(
            {
                "type": "hello",
                "v": protocol.PROTOCOL_VERSION,
                "role": "agent",
                "token": "invalid-token",
                "orgId": self.org_id,
                "deviceId": "dev-1",
                "ts": protocol.now_ms(),
            }
        )
        # hello 本身无 reqId 响应，直接验证需要 agent 身份的命令被拒绝
        response = await reconnected.request(
            {
                "type": "agent.heartbeat",
                "reqId": "req-hb-invalid",
                "state": "idle",
                "allowInvite": True,
                "ts": protocol.now_ms(),
            }
        )
        self.assertEqual(response["type"], "error", response)
        self.assertEqual(response["code"], protocol.CODE_AUTH, response)

    async def test_full_enroll_flow(self):
        master = await self.connect("master")
        registered = await self.register_org(master)
        self.assertTrue(registered["masterToken"])
        self.assertEqual(registered["role"], "owner")
        self.assertTrue(registered["created"])
        self.assertEqual(self.ports["control"] > 0, True)

        ticket = await self.create_ticket(master)
        self.assertIn(".", ticket["ticket"])
        listed = await master.request(
            {"type": "org.ticket.list", "reqId": "req-ticket-list"}
        )
        self.assertEqual(listed["type"], "org.ticket.list.result", listed)
        self.assertEqual(listed["tickets"][0]["ticketId"], ticket["ticketId"])
        # 列表只返回元信息，不返回明文票据
        self.assertNotIn("ticket", listed["tickets"][0])

        agent = await self.connect("agent")
        enrolled = await self.enroll_device(agent, ticket)
        self.assertTrue(enrolled["deviceToken"])

        ack = await agent.request(
            {
                "type": "agent.heartbeat",
                "reqId": "req-hb-1",
                "state": "idle",
                "allowInvite": True,
                "host": {"cpuPct": 12.5, "memUsedMb": 1024},
                "ts": protocol.now_ms(),
            }
        )
        self.assertEqual(ack["type"], "agent.heartbeat.ack")

        listed = await master.request({"type": "agents.list", "reqId": "req-list-1"})
        self.assertEqual(listed["type"], "agents.list.result")
        devices = {item["deviceId"]: item for item in listed["devices"]}
        self.assertIn("dev-1", devices)
        device = devices["dev-1"]
        self.assertTrue(device["online"])
        self.assertEqual(device["name"], "压测机-1")
        self.assertEqual(device["labels"], ["office"])
        self.assertEqual(device["state"], "idle")
        self.assertEqual(device["host"], {"cpuPct": 12.5, "memUsedMb": 1024})

        # 票据已用尽，重复登记应失败
        agent2 = await self.connect("agent")
        again = await agent2.request(
            {
                "type": "agent.enroll",
                "reqId": "req-enroll-2",
                "orgId": self.org_id,
                "ticket": ticket["ticket"],
                "device": {"deviceId": "dev-2"},
            }
        )
        self.assertEqual(again["type"], "error")
        self.assertEqual(again["code"], protocol.CODE_AUTH)

    async def test_rotate_requires_reregister(self):
        master = await self.connect("master")
        await self.register_org(master)
        new_auth = bytes(range(64, 96))
        rotated = await master.request(
            {"type": "org.rotate", "reqId": "req-rotate", "orgAuth": new_auth.hex()}
        )
        self.assertEqual(rotated["type"], "org.rotated", rotated)
        # 当前连接不再保留 master 权限
        blocked = await master.request({"type": "agents.list", "reqId": "req-after-rotate"})
        self.assertEqual(blocked["type"], "error", blocked)
        self.assertEqual(blocked["code"], protocol.CODE_AUTH)
        # 用新 orgAuth 重新注册后恢复
        registered = await master.request(
            {
                "type": "org.register",
                "reqId": "req-re-register",
                "orgId": self.org_id,
                "orgAuth": new_auth.hex(),
                "masterName": "master-2",
            }
        )
        self.assertEqual(registered["type"], "org.registered", registered)
        listed = await master.request({"type": "agents.list", "reqId": "req-after-reregister"})
        self.assertEqual(listed["type"], "agents.list.result", listed)

    async def test_auth_failure_rate_limit(self):
        master = await self.connect("master")
        await self.register_org(master)
        self.config.limits.max_auth_failures_per_minute = 1
        wrong = "00" * 32
        first = await master.request(
            {
                "type": "org.register",
                "reqId": "req-wrong-1",
                "orgId": self.org_id,
                "orgAuth": wrong,
                "masterName": "bad",
            }
        )
        self.assertEqual(first["type"], "error", first)
        self.assertEqual(first["code"], protocol.CODE_AUTH)
        second = await master.request(
            {
                "type": "org.register",
                "reqId": "req-wrong-2",
                "orgId": self.org_id,
                "orgAuth": wrong,
                "masterName": "bad",
            }
        )
        self.assertEqual(second["type"], "error", second)
        self.assertEqual(second["code"], protocol.CODE_LIMIT)

    async def test_org_register_wrong_auth(self):
        master = await self.connect("master")
        await self.register_org(master)

        other = await self.connect("master")
        response = await other.request(
            {
                "type": "org.register",
                "reqId": "req-bad-1",
                "orgId": self.org_id,
                "orgAuth": (b"\x00" * 32).hex(),
                "masterName": "evil",
            }
        )
        self.assertEqual(response["type"], "error")
        self.assertEqual(response["code"], protocol.CODE_AUTH)

    async def test_unknown_message_returns_error_and_keeps_connection(self):
        master = await self.connect("master")
        await self.register_org(master)
        response = await master.request({"type": "no.such.command", "reqId": "req-x"})
        self.assertEqual(response["type"], "error")
        self.assertEqual(response["code"], protocol.CODE_NOT_FOUND)
        pong = await master.request({"type": "ping", "reqId": "req-ping", "ts": 42})
        self.assertEqual(pong["type"], "pong")
        self.assertEqual(pong["ts"], 42)

    async def test_master_commands_require_auth(self):
        agent = await self.connect("agent")
        response = await agent.request({"type": "agents.list", "reqId": "req-1"})
        self.assertEqual(response["type"], "error")
        self.assertEqual(response["code"], protocol.CODE_AUTH)

    async def test_request_is_idempotent_by_req_id(self):
        master = await self.connect("master")
        registered = await self.register_org(master)
        repeated = await master.request(
            {
                "type": "org.register",
                "reqId": "req-org-1",
                "orgId": self.org_id,
                "orgAuth": self.org_auth.hex(),
                "masterName": "master-1",
            }
        )
        # 相同 reqId 直接回放首次响应
        self.assertEqual(repeated["masterToken"], registered["masterToken"])

    async def test_request_cache_is_isolated_per_connection(self):
        master = await self.connect("master")
        await self.register_org(master)
        other = await self.connect("master")
        # 另一个连接复用相同 reqId，不应拿到别人缓存的 org.registered
        response = await other.request({"type": "ping", "reqId": "req-org-1", "ts": 7})
        self.assertEqual(response["type"], "pong")
        self.assertNotIn("masterToken", response)

    async def test_invite_accept_issues_tunnel(self):
        master = await self.connect("master")
        await self.register_org(master)
        ticket = await self.create_ticket(master)

        agent = await self.connect("agent")
        await self.enroll_device(agent, ticket)
        await agent.request({"type": "agent.heartbeat", "reqId": "hb-1", "state": "idle", "allowInvite": True})

        created = await master.request(
            {"type": "job.create", "reqId": "req-job-1", "summary": {"name": "公网压测", "target": "https://example.com"}}
        )
        self.assertEqual(created["type"], "job.created")
        job_id = created["jobId"]
        self.assertEqual(created["limits"]["maxNodesPerJob"], self.config.limits.max_nodes_per_job)

        invited = await master.request(
            {"type": "job.invite", "reqId": "req-inv-1", "jobId": job_id, "deviceIds": ["dev-1"]}
        )
        self.assertEqual(invited["type"], "invite.result")
        self.assertEqual(invited["results"][0]["status"], "pending")

        event = await agent.wait_event("invite")
        self.assertEqual(event["type"], "agent.events")
        invite_id = event["inviteId"]
        self.assertEqual(event["job"]["target"], "https://example.com")

        responded = await agent.request(
            {"type": "invite.respond", "reqId": "req-respond-1", "inviteId": invite_id, "accept": True}
        )
        self.assertEqual(responded["type"], "invite.responded")
        self.assertTrue(responded["accepted"])
        self.assertIn("tunnelId", responded)

        accepted = await master.wait_event("inviteAccepted")
        self.assertEqual(accepted["deviceId"], "dev-1")
        issued = await master.wait_event("tunnelIssued")
        master_ticket = await master.wait_message("job.tunnel.ticket")
        self.assertEqual(master_ticket["role"], "master")
        self.assertEqual(master_ticket["tunnelId"], issued["tunnelId"])
        agent_ticket = await agent.wait_message("job.tunnel.ticket")
        self.assertEqual(agent_ticket["role"], "agent")
        self.assertEqual(agent_ticket["tunnelId"], responded["tunnelId"])
        device_conn = self.registry.get(self.org_id, "dev-1")
        self.assertIsNotNone(device_conn)
        self.assertEqual(device_conn.state, "invited")

        closed = await master.request({"type": "job.close", "reqId": "req-close-1", "jobId": job_id})
        self.assertEqual(closed["type"], "job.closed")
        self.assertIn(issued["tunnelId"], self.tunnel.closed)
        self.assertEqual(self.jobs.get(job_id)["status"], "closed")

    async def test_org_kill_closes_open_jobs(self):
        """熔断组织时关闭 open 任务，恢复后不继续占用并发配额。"""
        master = await self.connect("master")
        await self.register_org(master)
        created = await master.request(
            {"type": "job.create", "reqId": "job-kill", "summary": {}}
        )
        job_id = created["jobId"]
        response = await master.request({"type": "org.kill", "reqId": "kill-org"})
        self.assertEqual(response["type"], "org.killed", response)
        self.assertEqual(self.store.get_job(job_id)["status"], "closed")
        self.assertEqual(self.store.get_org(self.org_id)["status"], "disabled")

    async def test_invite_closed_job_rejected(self):
        """已关闭任务不能再邀请设备。"""
        master = await self.connect("master")
        await self.register_org(master)
        created = await master.request(
            {"type": "job.create", "reqId": "job-closed", "summary": {}}
        )
        job_id = created["jobId"]
        await master.request({"type": "job.close", "reqId": "close-job", "jobId": job_id})
        response = await master.request(
            {"type": "job.invite", "reqId": "invite-closed", "jobId": job_id, "deviceIds": ["dev-1"]}
        )
        self.assertEqual(response["type"], "error", response)
        self.assertEqual(response["code"], protocol.CODE_NOT_FOUND, response)

    async def test_cancel_invites_and_reject(self):
        master = await self.connect("master")
        await self.register_org(master)
        ticket = await self.create_ticket(master)
        agent = await self.connect("agent")
        await self.enroll_device(agent, ticket)
        await agent.request({"type": "agent.heartbeat", "reqId": "hb-1", "state": "idle", "allowInvite": True})

        job_id = (await master.request({"type": "job.create", "reqId": "j-1", "summary": {}}))["jobId"]
        await master.request(
            {"type": "job.invite", "reqId": "i-1", "jobId": job_id, "deviceIds": ["dev-1"]}
        )
        event = await agent.wait_event("invite")
        invite_id = event["inviteId"]

        cancelled = await master.request(
            {"type": "job.cancel_invites", "reqId": "c-1", "jobId": job_id}
        )
        self.assertEqual(cancelled["cancelled"], 1)
        cancel_event = await agent.wait_event("inviteCancelled")
        self.assertEqual(cancel_event["inviteId"], invite_id)

        late = await agent.request(
            {"type": "invite.respond", "reqId": "r-1", "inviteId": invite_id, "accept": True}
        )
        self.assertEqual(late["type"], "error")
        self.assertEqual(late["code"], protocol.CODE_BUSY)

    async def test_job_invite_limits_nodes(self):
        self.config.limits.max_nodes_per_job = 1
        master = await self.connect("master")
        await self.register_org(master)
        ticket = await self.create_ticket(master)
        agent_a = await self.connect("agent")
        await self.enroll_device(agent_a, ticket, device_id="dev-a")
        agent_b = await self.connect("agent")
        ticket_b = await self.create_ticket(master, req_id="req-ticket-2")
        await self.enroll_device(agent_b, ticket_b, device_id="dev-b")

        job_id = (await master.request({"type": "job.create", "reqId": "j-1", "summary": {}}))["jobId"]
        await master.request(
            {"type": "job.invite", "reqId": "i-1", "jobId": job_id, "deviceIds": ["dev-a"]}
        )
        response = await master.request(
            {"type": "job.invite", "reqId": "i-2", "jobId": job_id, "deviceIds": ["dev-b"]}
        )
        self.assertEqual(response["type"], "error")
        self.assertEqual(response["code"], protocol.CODE_LIMIT)

    async def test_job_invite_repeat_device_not_counted_twice(self):
        """失败重邀同一台设备不应占用多个节点名额。"""
        self.config.limits.max_nodes_per_job = 2
        master = await self.connect("master")
        await self.register_org(master)
        ticket = await self.create_ticket(master)
        agent = await self.connect("agent")
        await self.enroll_device(agent, ticket)

        job_id = (await master.request({"type": "job.create", "reqId": "j-1", "summary": {}}))["jobId"]
        for index in range(3):
            invited = await master.request(
                {"type": "job.invite", "reqId": "i-%d" % index, "jobId": job_id, "deviceIds": ["dev-1"]}
            )
            self.assertEqual(invited["type"], "invite.result", invited)
            self.assertEqual(invited["results"][0]["status"], "pending", invited)
            event = await agent.wait_event("invite")
            responded = await agent.request(
                {
                    "type": "invite.respond",
                    "reqId": "r-%d" % index,
                    "inviteId": event["inviteId"],
                    "accept": True,
                }
            )
            self.assertEqual(responded["type"], "invite.responded", responded)
            # 模拟加入失败后设备回到空闲：历史 accepted 邀请仍留在库里
            await agent.request(
                {
                    "type": "agent.heartbeat",
                    "reqId": "hb-%d" % index,
                    "state": "idle",
                    "currentJobId": None,
                }
            )

    async def test_invite_accept_rolls_back_when_tunnel_quota_exhausted(self):
        """票据发放失败时邀请要退回待响应，不能留下「已接受但没有隧道」的节点。"""
        master = await self.connect("master")
        await self.register_org(master)
        ticket = await self.create_ticket(master)
        agent = await self.connect("agent")
        await self.enroll_device(agent, ticket)
        job_id = (
            await master.request({"type": "job.create", "reqId": "j-1", "summary": {}})
        )["jobId"]
        invited = await master.request(
            {"type": "job.invite", "reqId": "i-1", "jobId": job_id, "deviceIds": ["dev-1"]}
        )
        invite_id = invited["results"][0]["inviteId"]
        event = await agent.wait_event("invite")
        self.assertEqual(event["inviteId"], invite_id)
        # 模拟隧道配额打满：签发必然失败
        self.config.limits.max_tunnels = 0
        failed = await agent.request(
            {"type": "invite.respond", "reqId": "r-1", "inviteId": invite_id, "accept": True}
        )
        self.assertEqual(failed["type"], "error", failed)
        self.assertEqual(failed["code"], protocol.CODE_LIMIT, failed)
        self.assertEqual(self.store.get_invite(invite_id)["status"], "pending")
        live = self.registry.get(self.org_id, "dev-1")
        self.assertEqual(live.state, "idle")
        self.assertIsNone(live.current_job_id)

    async def test_tunnel_handshake_is_passed_to_manager(self):
        reader, writer = await asyncio.open_connection("127.0.0.1", self.ports["tunnel"])
        # 4 行 CRLF，无空行；空行会被拼进隧道载荷
        writer.write(
            b"ASTROMAN-RELAY/1\r\nrole: agent\r\ntunnel: tn-1\r\nticket: ticket-1\r\n"
        )
        await writer.drain()
        for _ in range(50):
            if self.tunnel.attached:
                break
            await asyncio.sleep(0.02)
        self.assertEqual(self.tunnel.attached, [("tn-1", "agent", "ticket-1")])
        writer.close()
        await writer.wait_closed()

    async def test_tunnel_four_line_header_does_not_leak_bytes(self):
        """4 行握手头（CRLF，无空行）不应把任何字节拼进隧道载荷。"""
        manager = TunnelManager(pair_timeout_sec=5, idle_timeout_sec=5)
        self.server.tunnel_manager = manager
        tickets = await manager.issue("tn-raw", ttl_sec=30)

        master_reader, master_writer = await asyncio.open_connection(
            "127.0.0.1", self.ports["tunnel"]
        )
        agent_reader, agent_writer = await asyncio.open_connection(
            "127.0.0.1", self.ports["tunnel"]
        )
        try:
            master_writer.write(
                (
                    "ASTROMAN-RELAY/1\r\n"
                    "role: master\r\n"
                    "tunnel: tn-raw\r\n"
                    "ticket: %s\r\n" % tickets["master"]
                ).encode("utf-8")
            )
            await master_writer.drain()
            agent_writer.write(
                (
                    "ASTROMAN-RELAY/1\r\n"
                    "role: agent\r\n"
                    "tunnel: tn-raw\r\n"
                    "ticket: %s\r\n" % tickets["agent"]
                ).encode("utf-8")
            )
            await agent_writer.drain()
            await asyncio.sleep(0.1)

            master_writer.write(b"from-master")
            await master_writer.drain()
            got = await asyncio.wait_for(agent_reader.readexactly(11), timeout=2)
            self.assertEqual(got, b"from-master")

            agent_writer.write(b"from-agent")
            await agent_writer.drain()
            got = await asyncio.wait_for(master_reader.readexactly(10), timeout=2)
            self.assertEqual(got, b"from-agent")
        finally:
            master_writer.close()
            agent_writer.close()
            await manager.drain()
            # 等传输真正关闭，避免测试进程退出时留下未关闭的 socket / transport
            for writer in (master_writer, agent_writer):
                try:
                    await writer.wait_closed()
                except Exception:
                    pass

    async def test_server_stop_broadcasts_draining(self):
        master = await self.connect("master")
        await self.register_org(master)
        await self.server.stop()
        message = await master.recv()
        self.assertEqual(message["type"], "relay.draining")
        # 再次 stop 不应抛错
        await self.server.stop()

    async def test_bound_ports_and_provider_api(self):
        master = await self.connect("master")
        await self.register_org(master)
        self.assertGreater(self.ports["control"], 0)
        self.assertGreater(self.ports["tunnel"], 0)
        overview = self.server.overview()
        self.assertEqual(overview["relayId"], "relay-test")
        self.assertEqual(overview["orgs"], 1)
        self.assertEqual(len(self.server.orgs()), 1)
        self.assertGreaterEqual(len(self.server.audit(10)), 1)


    async def test_task_code_claim_rejects_owned_device_and_rolls_back(self):
        """任务码不能覆盖已有设备；隧道失败必须回滚任务码与临时设备。"""
        master = await self.connect("master")
        await self.register_org(master)
        ticket = await self.create_ticket(master)
        agent = await self.connect("agent")
        await self.enroll_device(agent, ticket, "dev-owned")
        job_id = (
            await master.request({"type": "job.create", "reqId": "job-code-1", "summary": {}})
        )["jobId"]
        created = await master.request(
            {"type": "job.code.create", "reqId": "code-1", "jobId": job_id, "maxUses": 1}
        )
        code = created["code"]
        code_hash = hashlib.sha256(code.encode("utf-8")).digest()

        claimant = await self.connect("agent")
        rejected = await claimant.request(
            {
                "type": "agent.claimJob",
                "reqId": "claim-owned",
                "code": code,
                "device": {"deviceId": "dev-owned", "name": "hijack"},
            }
        )
        self.assertEqual(rejected["type"], "error", rejected)
        self.assertIn("设备号已被占用", rejected.get("message", ""))
        self.assertEqual(self.store.find_job_code(code_hash)["usedCount"], 0)

        # 模拟隧道配额打满：认领失败后任务码与临时设备都要回滚
        self.config.limits.max_tunnels = 0
        failed = await claimant.request(
            {
                "type": "agent.claimJob",
                "reqId": "claim-fail",
                "code": code,
                "device": {"deviceId": "dev-temp", "name": "temp"},
            }
        )
        self.assertEqual(failed["type"], "error", failed)
        self.assertIsNone(self.store.get_device(self.org_id, "dev-temp"))
        self.assertEqual(self.store.find_job_code(code_hash)["usedCount"], 0)


class ConfigTest(unittest.TestCase):
    def _base(self, **kwargs):
        params = dict(
            relay_id="relay-test",
            control_addr="127.0.0.1:8443",
            tunnel_addr="127.0.0.1:9443",
            admin_addr="127.0.0.1:10443",
            admin_token="x" * 32,
            data_dir=tempfile.mkdtemp(prefix="relay-config-"),
            tls=TlsConfig(enabled=False),
            limits=Limits(),
        )
        params.update(kwargs)
        return Config(**params)

    def test_parse_addr(self):
        self.assertEqual(parse_addr("127.0.0.1:0"), ("127.0.0.1", 0))
        self.assertEqual(parse_addr("[::1]:443"), ("::1", 443))
        with self.assertRaises(ValueError):
            parse_addr("127.0.0.1")
        with self.assertRaises(ValueError):
            parse_addr("127.0.0.1:abc")

    def test_tls_disabled_requires_loopback(self):
        config = self._base(control_addr="0.0.0.0:443")
        with self.assertRaises(ValueError) as ctx:
            config.validate()
        self.assertIn("回环", str(ctx.exception))
        shutil.rmtree(config.data_dir, ignore_errors=True)

    def test_admin_token_length(self):
        config = self._base(admin_token="short")
        with self.assertRaises(ValueError):
            config.validate()
        shutil.rmtree(config.data_dir, ignore_errors=True)

    def test_admin_2fa_and_session_config(self):
        directory = tempfile.mkdtemp(prefix="relay-cfg-")
        config = Config.from_dict(
            {
                "relayId": "r-2fa",
                "listen": {
                    "control": "127.0.0.1:1443",
                    "tunnel": "127.0.0.1:8444",
                    "admin": "127.0.0.1:9443",
                },
                "adminToken": "x" * 32,
                "adminTokenExpiresAt": 1900000000000,
                "adminTotpSecret": "GEZD GNBV GY3T QOJQ GEZD GNBV GY3T QOJQ",
                "adminSessionTtlHours": 6,
                "adminSessionIdleMinutes": 15,
                "dataDir": directory,
                "tls": {"enabled": False},
            }
        )
        config.validate()
        self.assertEqual(config.admin_token_expires_at, 1900000000000)
        self.assertEqual(config.admin_session_ttl_sec, 6 * 3600)
        self.assertEqual(config.admin_session_idle_sec, 15 * 60)
        self.assertTrue(config.admin_totp_secret)
        shutil.rmtree(directory, ignore_errors=True)

    def test_admin_session_idle_minutes_bounds(self):
        """空闲超时可关闭（0），但超出 1 天必须拒绝，避免误配成永久在线。"""
        base = {
            "relayId": "r-idle",
            "listen": {
                "control": "127.0.0.1:1443",
                "tunnel": "127.0.0.1:8444",
                "admin": "127.0.0.1:9443",
            },
            "adminToken": "x" * 32,
            "tls": {"enabled": False},
        }
        directory = tempfile.mkdtemp(prefix="relay-cfg-")
        try:
            config = Config.from_dict(
                dict(base, dataDir=directory, adminSessionIdleMinutes=0)
            )
            self.assertEqual(config.admin_session_idle_sec, 0)
            with self.assertRaises(ValueError):
                Config.from_dict(dict(base, dataDir=directory, adminSessionIdleMinutes=1441))
            with self.assertRaises(ValueError):
                Config.from_dict(dict(base, dataDir=directory, adminSessionIdleMinutes=-1))
        finally:
            shutil.rmtree(directory, ignore_errors=True)

    def test_invalid_admin_2fa_secret_rejected(self):
        config = self._base(admin_totp_secret="abc")
        with self.assertRaises(ValueError) as ctx:
            config.validate()
        self.assertIn("adminTotpSecret", str(ctx.exception))
        shutil.rmtree(config.data_dir, ignore_errors=True)

    def test_invalid_admin_session_ttl_rejected(self):
        config = self._base(admin_session_ttl_sec=60)
        with self.assertRaises(ValueError):
            config.validate()
        shutil.rmtree(config.data_dir, ignore_errors=True)

    def test_listen_address_conflict_rejected(self):
        config = self._base(tunnel_addr="127.0.0.1:8443")
        with self.assertRaises(ValueError) as ctx:
            config.validate()
        self.assertIn("冲突", str(ctx.exception))
        shutil.rmtree(config.data_dir, ignore_errors=True)

    def test_loopback_config_is_valid(self):
        config = self._base()
        config.validate()
        self.assertIsNone(config.ssl_context())
        shutil.rmtree(config.data_dir, ignore_errors=True)

    def test_missing_tls_files(self):
        config = self._base(
            tls=TlsConfig(enabled=True, cert="/nonexistent/relay.crt", key="/nonexistent/relay.key")
        )
        with self.assertRaises(FileNotFoundError):
            config.validate()
        shutil.rmtree(config.data_dir, ignore_errors=True)

    def test_load_missing_file(self):
        missing = os.path.join(tempfile.mkdtemp(prefix="relay-cfg-"), "relay.json")
        with self.assertRaises(FileNotFoundError) as ctx:
            Config.load(missing)
        self.assertIn("找不到配置文件", str(ctx.exception))

    def test_load_from_json(self):
        directory = tempfile.mkdtemp(prefix="relay-cfg-")
        path = os.path.join(directory, "relay.json")
        # 用 json.dump 生成配置文件：Windows 路径里的反斜杠必须由序列化器转义，
        # 手工拼字符串会在 C:\... 上写出非法 JSON（这正是本用例要覆盖的场景）
        payload = {
            "relayId": "r-9",
            "listen": {"control": "127.0.0.1:1443"},
            "tls": {"enabled": False},
            "adminToken": "0123456789abcdef",
            "dataDir": directory,
            "limits": {"maxNodesPerJob": 8},
        }
        with open(path, "w", encoding="utf-8") as handle:
            json.dump(payload, handle, ensure_ascii=False)
        config = Config.load(path)
        self.assertEqual(config.relay_id, "r-9")
        self.assertEqual(config.control_addr, "127.0.0.1:1443")
        self.assertFalse(config.tls.enabled)
        self.assertEqual(config.limits.max_nodes_per_job, 8)
        self.assertEqual(config.limits.max_line_bytes, 1048576)
        shutil.rmtree(directory, ignore_errors=True)


if __name__ == "__main__":
    unittest.main()
