"""registry 模块单测：在线注册表、心跳 TTL、邀请状态机、任务配额。"""

import shutil
import tempfile
import threading
import unittest

from relay import auth, protocol
from relay.config import Limits
from relay.registry import DeviceConn, DeviceRegistry, InviteManager, JobManager
from relay.store import Store, now_ms


class FakeWriter:
    """StreamWriter 替身，记录写入内容。"""

    def __init__(self):
        self.chunks = []
        self.closed = False

    def write(self, data):
        self.chunks.append(data)

    async def drain(self):
        return None

    def close(self):
        self.closed = True

    async def wait_closed(self):
        return None

    def get_extra_info(self, name, default=None):
        return ("127.0.0.1", 40000)

    @property
    def data(self):
        return b"".join(self.chunks)


def make_conn(conn_id, org_id="org-1", device_id="dev-1", **kwargs):
    return DeviceConn(conn_id=conn_id, org_id=org_id, device_id=device_id, writer=FakeWriter(), **kwargs)


class DeviceRegistryTest(unittest.IsolatedAsyncioTestCase):
    def setUp(self):
        self.registry = DeviceRegistry()

    def test_register_get_unregister(self):
        conn = make_conn("c-1", last_seen=now_ms())
        self.registry.register(conn)
        self.assertIs(self.registry.get("org-1", "dev-1"), conn)
        self.assertEqual(self.registry.count(), 1)
        self.registry.unregister("c-1")
        self.assertIsNone(self.registry.get("org-1", "dev-1"))
        self.assertEqual(self.registry.count(), 0)

    def test_same_device_replaces_old_connection(self):
        first = make_conn("c-1", last_seen=now_ms())
        second = make_conn("c-2", last_seen=now_ms())
        self.registry.register(first)
        self.registry.register(second)
        self.assertIs(self.registry.get("org-1", "dev-1"), second)
        self.assertEqual(self.registry.count(), 1)

    def test_snapshot_is_per_org(self):
        self.registry.register(make_conn("c-1", org_id="org-1", device_id="dev-1", last_seen=now_ms()))
        self.registry.register(make_conn("c-2", org_id="org-2", device_id="dev-2", last_seen=now_ms()))
        snapshot = self.registry.snapshot("org-1")
        self.assertEqual(len(snapshot), 1)
        self.assertEqual(snapshot[0]["deviceId"], "dev-1")
        self.assertEqual(snapshot[0]["state"], "idle")
        self.assertEqual(self.registry.count_org("org-2"), 1)

    def test_heartbeat_updates_fields(self):
        conn = make_conn("c-1", last_seen=0)
        self.registry.register(conn)
        before = now_ms()
        self.registry.heartbeat(
            "org-1",
            "dev-1",
            {
                "state": "idle",
                "allowInvite": False,
                "currentJobId": "job-9",
                "host": {"cpuPct": 12.5},
                "rttMs": 20,
                "version": "1.1.9",
                "caps": ["relay", "resume"],
                "ts": 123456,
            },
        )
        self.assertEqual(conn.state, "idle")
        self.assertFalse(conn.allow_invite)
        self.assertEqual(conn.current_job_id, "job-9")
        self.assertEqual(conn.host, {"cpuPct": 12.5})
        self.assertEqual(conn.rtt_ms, 20)
        self.assertEqual(conn.version, "1.1.9")
        self.assertEqual(conn.caps, ["relay", "resume"])
        self.assertGreaterEqual(conn.last_seen, before)

    def test_heartbeat_unknown_device_is_noop(self):
        self.registry.heartbeat("org-1", "nope", {"state": "idle"})

    def test_heartbeat_is_scoped_by_org(self):
        """同名设备分属不同组织时，心跳只能更新本组织那条连接。"""
        first = make_conn("c-1", org_id="org-1", device_id="dev-1", last_seen=0)
        second = make_conn("c-2", org_id="org-2", device_id="dev-1", last_seen=0)
        self.registry.register(first)
        self.registry.register(second)
        self.registry.heartbeat("org-1", "dev-1", {"state": "running", "currentJobId": "job-1"})
        self.assertEqual(first.state, "running")
        self.assertEqual(first.current_job_id, "job-1")
        self.assertEqual(second.state, "idle")
        self.assertIsNone(second.current_job_id)

    def test_mark_offline(self):
        old = make_conn("c-1", device_id="dev-old", last_seen=now_ms() - 60_000)
        fresh = make_conn("c-2", device_id="dev-fresh", last_seen=now_ms())
        self.registry.register(old)
        self.registry.register(fresh)
        removed = self.registry.mark_offline(ttl_ms=10_000)
        self.assertEqual(removed, ["c-1"])
        self.assertIsNone(self.registry.get("org-1", "dev-old"))
        self.assertIsNotNone(self.registry.get("org-1", "dev-fresh"))

    async def test_send_event(self):
        conn = make_conn("c-1", last_seen=now_ms())
        self.registry.register(conn)
        sent = await self.registry.send_event("org-1", "dev-1", {"type": "agent.events", "event": "invite"})
        self.assertTrue(sent)
        self.assertIn(b"agent.events", conn.writer.data)
        self.assertFalse(await self.registry.send_event("org-1", "dev-x", {"type": "x"}))

    async def test_send_event_swallows_write_errors(self):
        class BrokenWriter(FakeWriter):
            def write(self, data):
                raise OSError("broken")

        conn = DeviceConn(conn_id="c-1", org_id="org-1", device_id="dev-1", writer=BrokenWriter())
        self.registry.register(conn)
        self.assertFalse(await self.registry.send_event("org-1", "dev-1", {"type": "x"}))


class DeviceRegistryThreadSafetyTest(unittest.TestCase):
    """面板线程读取快照时事件循环线程仍在注册/注销，不允许抛 RuntimeError。"""

    def test_snapshot_during_churn(self):
        registry = DeviceRegistry()
        stop = threading.Event()
        errors = []

        def churn():
            index = 0
            try:
                while not stop.is_set():
                    conn = make_conn(
                        "c-%d" % index, device_id="dev-%d" % index, last_seen=now_ms()
                    )
                    registry.register(conn)
                    registry.heartbeat(conn.org_id, conn.device_id, {"state": "idle"})
                    registry.mark_offline(ttl_ms=10_000)
                    registry.unregister(conn.conn_id)
                    index += 1
            except Exception as exc:  # noqa: BLE001 - 把线程里的异常带回主线程断言
                errors.append(exc)

        thread = threading.Thread(target=churn)
        thread.start()
        try:
            for _ in range(1000):
                registry.snapshot("org-1")
                registry.all()
                registry.count()
        finally:
            stop.set()
            thread.join(timeout=5)
        self.assertEqual(errors, [])


class ManagersTestCase(unittest.IsolatedAsyncioTestCase):
    """邀请与任务管理器的公共夹具。"""

    async def asyncSetUp(self):
        self.data_dir = tempfile.mkdtemp(prefix="relay-registry-")
        self.store = Store(self.data_dir)
        self.registry = DeviceRegistry()
        self.invites = InviteManager(self.store, self.registry)
        self.jobs = JobManager(self.store, Limits())
        self.org_id = "org-1"

    async def asyncTearDown(self):
        self.store.close()
        shutil.rmtree(self.data_dir, ignore_errors=True)

    def _register_device(self, device_id, allow_invite=True):
        conn = make_conn("c-" + device_id, org_id=self.org_id, device_id=device_id, last_seen=now_ms())
        conn.allow_invite = allow_invite
        self.registry.register(conn)
        self.store.upsert_device(
            self.org_id, device_id, auth.token_hash("token-" + device_id), device_id, [],
            "linux", "x86_64", 4, 8.0, 50,
        )
        return conn


class InviteManagerTest(ManagersTestCase):
    async def test_create_sends_invite(self):
        conn = self._register_device("dev-1")
        results = await self.invites.create("job-1", self.org_id, ["dev-1"], {"name": "压测"})
        self.assertEqual(results[0]["status"], "pending")
        self.assertIn("inviteId", results[0])
        self.assertEqual(conn.state, "consent_pending")
        self.assertEqual(conn.current_job_id, "job-1")
        self.assertIn(b"agent.events", conn.writer.data)
        self.assertIn(b"invite", conn.writer.data)

    async def test_create_offline_and_busy(self):
        results = await self.invites.create("job-1", self.org_id, ["ghost"], {})
        self.assertEqual(results[0]["status"], "offline")

        self._register_device("dev-1")
        await self.invites.create("job-1", self.org_id, ["dev-1"], {})
        again = await self.invites.create("job-2", self.org_id, ["dev-1"], {})
        self.assertEqual(again[0]["status"], "busy")

    async def test_create_rejects_device_without_allow_invite(self):
        self._register_device("dev-1", allow_invite=False)
        results = await self.invites.create("job-1", self.org_id, ["dev-1"], {})
        self.assertEqual(results[0]["status"], "rejected")

    async def test_respond_accept_then_reject_flow(self):
        conn = self._register_device("dev-1")
        results = await self.invites.create("job-1", self.org_id, ["dev-1"], {})
        invite_id = results[0]["inviteId"]

        accepted = await self.invites.respond(invite_id, self.org_id, "dev-1", True)
        self.assertEqual(accepted["status"], "accepted")
        self.assertTrue(accepted["accepted"])
        self.assertEqual(conn.state, "invited")

        with self.assertRaises(ValueError) as ctx:
            await self.invites.respond(invite_id, self.org_id, "dev-1", True)
        self.assertEqual(str(ctx.exception), "invite_not_pending")

    async def test_respond_reject_releases_device(self):
        conn = self._register_device("dev-1")
        results = await self.invites.create("job-1", self.org_id, ["dev-1"], {})
        rejected = await self.invites.respond(results[0]["inviteId"], self.org_id, "dev-1", False)
        self.assertEqual(rejected["status"], "rejected")
        self.assertEqual(conn.state, "idle")
        self.assertIsNone(conn.current_job_id)

    async def test_respond_errors(self):
        with self.assertRaises(ValueError) as ctx:
            await self.invites.respond("iv-missing", self.org_id, "dev-1", True)
        self.assertEqual(str(ctx.exception), "invite_not_found")

        self._register_device("dev-1")
        invite_id = (await self.invites.create("job-1", self.org_id, ["dev-1"], {}))[0]["inviteId"]
        with self.assertRaises(ValueError) as ctx:
            await self.invites.respond(invite_id, "org-2", "dev-1", True)
        self.assertEqual(str(ctx.exception), "invite_forbidden")

    async def test_respond_expired(self):
        conn = self._register_device("dev-1")
        self.store.create_invite("iv-old", "job-1", self.org_id, "dev-1", 1)
        conn.state = "consent_pending"
        with self.assertRaises(ValueError) as ctx:
            await self.invites.respond("iv-old", self.org_id, "dev-1", True)
        self.assertEqual(str(ctx.exception), "invite_expired")
        self.assertEqual(self.store.get_invite("iv-old")["status"], "timeout")
        self.assertEqual(conn.state, "idle")

    async def test_cancel_job_notifies_agent(self):
        conn = self._register_device("dev-1")
        await self.invites.create("job-1", self.org_id, ["dev-1"], {})
        conn.writer.chunks.clear()
        await self.invites.cancel_job("job-1")
        self.assertEqual(conn.state, "idle")
        self.assertIn(b"inviteCancelled", conn.writer.data)
        pending = [i for i in self.store.list_invites("job-1") if i["status"] == "pending"]
        self.assertEqual(pending, [])

    async def test_expire(self):
        conn = self._register_device("dev-1")
        self.store.create_invite("iv-old", "job-1", self.org_id, "dev-1", 1)
        conn.state = "consent_pending"
        expired_ids = self.invites.expire()
        self.assertEqual(expired_ids, ["iv-old"])
        self.assertEqual(conn.state, "idle")
        self.assertEqual(self.invites.expire(), [])


class JobManagerTest(ManagersTestCase):
    async def test_create_and_close(self):
        job_id, token = self.jobs.create(self.org_id, {"name": "压测"})
        self.assertTrue(token)
        job = self.jobs.get(job_id)
        self.assertEqual(job["status"], "open")
        self.jobs.close(job_id)
        self.assertEqual(self.jobs.get(job_id)["status"], "closed")

    async def test_concurrent_limit(self):
        limits = Limits(max_concurrent_jobs_per_org=1)
        jobs = JobManager(self.store, limits)
        jobs.create(self.org_id, {})
        with self.assertRaises(ValueError):
            jobs.create(self.org_id, {})

    async def test_daily_limit(self):
        limits = Limits(jobs_per_day_per_org=1)
        jobs = JobManager(self.store, limits)
        job_id, _ = jobs.create(self.org_id, {})
        jobs.close(job_id)
        with self.assertRaises(ValueError):
            jobs.create(self.org_id, {})

    async def test_get_missing(self):
        self.assertIsNone(self.jobs.get("nope"))

    def test_job_token_not_stored_in_plaintext(self):
        job_id, token = self.jobs.create(self.org_id, {})
        row = self.store._conn.execute(
            "SELECT job_token_hash FROM jobs WHERE job_id = ?", (job_id,)
        ).fetchone()
        self.assertEqual(bytes(row["job_token_hash"]), auth.token_hash(token))


if __name__ == "__main__":
    unittest.main()
