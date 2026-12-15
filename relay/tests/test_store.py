"""store 模块单测：组织、票据、设备、任务、邀请与审计。"""

import hashlib
import shutil
import tempfile
import unittest

from relay import auth
from relay.store import Store, now_ms


class StoreTestCase(unittest.TestCase):
    def setUp(self):
        self.data_dir = tempfile.mkdtemp(prefix="relay-store-")
        self.store = Store(self.data_dir)
        self.org_id = "org-" + "a" * 24

    def tearDown(self):
        self.store.close()
        shutil.rmtree(self.data_dir, ignore_errors=True)

    def _seed_org(self, master_name="master-1"):
        auth_hash, salt = auth.hash_secret(b"org-auth-bytes")
        self.store.upsert_org(self.org_id, auth_hash, salt, master_name)
        return self.store.get_org(self.org_id)

    # ---- 组织 ----

    def test_org_create_and_read(self):
        org = self._seed_org()
        self.assertEqual(org["orgId"], self.org_id)
        self.assertEqual(org["status"], "active")
        self.assertTrue(auth.verify_secret(b"org-auth-bytes", org["authHash"], org["salt"]))
        self.assertFalse(auth.verify_secret(b"wrong", org["authHash"], org["salt"]))

    def test_org_missing_returns_none(self):
        self.assertIsNone(self.store.get_org("nope"))

    def test_org_status_and_auth_update(self):
        self._seed_org()
        self.store.set_org_status(self.org_id, "revoked")
        self.assertEqual(self.store.get_org(self.org_id)["status"], "revoked")

        new_hash, new_salt = auth.hash_secret(b"rotated")
        self.store.update_org_auth(self.org_id, new_hash, new_salt)
        org = self.store.get_org(self.org_id)
        self.assertTrue(auth.verify_secret(b"rotated", org["authHash"], org["salt"]))

    # ---- 登记票据 ----

    def test_create_and_list_tickets(self):
        self._seed_org()
        tickets = self.store.create_tickets(self.org_id, 3, ttl_sec=3600, max_uses=1)
        self.assertEqual(len(tickets), 3)
        listed = self.store.list_tickets(self.org_id)
        self.assertEqual(len(listed), 3)
        for item in listed:
            self.assertNotIn("ticket", item)
            self.assertFalse(item["revoked"])

    def test_ticket_plaintext_is_not_stored(self):
        self._seed_org()
        ticket = self.store.create_tickets(self.org_id, 1, ttl_sec=3600, max_uses=1)[0]
        row = self.store._conn.execute(
            "SELECT ticket_hash FROM enroll_tickets WHERE ticket_id = ?", (ticket["ticketId"],)
        ).fetchone()
        self.assertEqual(bytes(row["ticket_hash"]), auth.token_hash(ticket["ticket"]))
        self.assertNotEqual(bytes(row["ticket_hash"]), ticket["ticket"].encode("utf-8"))

    def test_consume_ticket_token_once(self):
        self._seed_org()
        ticket = self.store.create_tickets(self.org_id, 1, ttl_sec=3600, max_uses=1)[0]
        record = self.store.consume_ticket_token(self.org_id, ticket["ticket"])
        self.assertEqual(record["ticketId"], ticket["ticketId"])
        with self.assertRaises(ValueError) as ctx:
            self.store.consume_ticket_token(self.org_id, ticket["ticket"])
        self.assertEqual(str(ctx.exception), "ticket_exhausted")

    def test_consume_ticket_wrong_secret(self):
        self._seed_org()
        ticket = self.store.create_tickets(self.org_id, 1, ttl_sec=3600, max_uses=5)[0]
        with self.assertRaises(ValueError) as ctx:
            self.store.consume_ticket_token(self.org_id, ticket["ticketId"] + ".bad-secret")
        self.assertEqual(str(ctx.exception), "ticket_invalid")

    def test_consume_ticket_other_org(self):
        self._seed_org()
        ticket = self.store.create_tickets(self.org_id, 1, ttl_sec=3600, max_uses=1)[0]
        with self.assertRaises(ValueError):
            self.store.consume_ticket_token("other-org", ticket["ticket"])

    def test_ticket_expired_and_revoked(self):
        self._seed_org()
        expired = self.store.create_tickets(self.org_id, 1, ttl_sec=-1000, max_uses=1)[0]
        with self.assertRaises(ValueError) as ctx:
            self.store.consume_ticket_token(self.org_id, expired["ticket"])
        self.assertEqual(str(ctx.exception), "ticket_expired")

        ticket = self.store.create_tickets(self.org_id, 1, ttl_sec=3600, max_uses=1)[0]
        self.store.revoke_ticket(ticket["ticketId"], self.org_id)
        with self.assertRaises(ValueError) as ctx:
            self.store.consume_ticket_token(self.org_id, ticket["ticket"])
        self.assertEqual(str(ctx.exception), "ticket_revoked")

    def test_revoke_unknown_ticket(self):
        self._seed_org()
        with self.assertRaises(ValueError):
            self.store.revoke_ticket("tk-nope", self.org_id)

    def test_revoke_ticket_any_resolves_org(self):
        """面板只有 ticketId：跨组织吊销要能定位所属组织并立即失效。"""
        self._seed_org()
        ticket = self.store.create_tickets(self.org_id, 1, ttl_sec=3600, max_uses=1)[0]
        self.assertEqual(self.store.revoke_ticket_any(ticket["ticketId"]), self.org_id)
        with self.assertRaises(ValueError) as ctx:
            self.store.consume_ticket_token(self.org_id, ticket["ticket"])
        self.assertEqual(str(ctx.exception), "ticket_revoked")

    def test_revoke_ticket_any_unknown(self):
        with self.assertRaises(ValueError):
            self.store.revoke_ticket_any("tk-nope")

    # ---- 设备 ----

    def test_device_upsert_and_list(self):
        self._seed_org()
        self.store.upsert_device(
            self.org_id, "dev-1", auth.token_hash("token-1"), "机器一", ["office"], "macos",
            "arm64", 8, 16.0, 100,
        )
        device = self.store.get_device(self.org_id, "dev-1")
        self.assertEqual(device["name"], "机器一")
        self.assertEqual(device["labels"], ["office"])
        self.assertEqual(device["cores"], 8)
        self.assertEqual(device["memGb"], 16.0)

        # 重复登记应覆盖并换 token
        self.store.upsert_device(
            self.org_id, "dev-1", auth.token_hash("token-2"), "机器一改", [], "macos",
            "arm64", 10, 32.0, 200,
        )
        device = self.store.get_device(self.org_id, "dev-1")
        self.assertEqual(device["name"], "机器一改")
        self.assertEqual(len(self.store.list_devices(self.org_id)), 1)
        self.assertIsNotNone(self.store.find_device_by_token(auth.token_hash("token-2")))
        self.assertIsNone(self.store.find_device_by_token(auth.token_hash("token-1")))

    def test_device_status_and_touch(self):
        self._seed_org()
        self.store.upsert_device(
            self.org_id, "dev-1", auth.token_hash("t"), "n", [], "linux", "x86_64", 4, 8.0, 50
        )
        self.store.set_device_status(self.org_id, "dev-1", "revoked")
        self.assertEqual(self.store.get_device(self.org_id, "dev-1")["status"], "revoked")
        self.store.touch_device(self.org_id, "dev-1", 1234)
        self.assertEqual(self.store.get_device(self.org_id, "dev-1")["lastSeen"], 1234)

    # ---- 任务 ----

    def test_job_lifecycle(self):
        self._seed_org()
        self.store.create_job("job-1", self.org_id, auth.token_hash("jt"), {"name": "压测"})
        job = self.store.get_job("job-1")
        self.assertEqual(job["status"], "open")
        self.assertEqual(job["summary"]["name"], "压测")
        self.assertEqual(self.store.count_open_jobs(self.org_id), 1)
        self.assertEqual(self.store.count_jobs_since(self.org_id, 0), 1)
        self.store.close_job("job-1")
        self.assertEqual(self.store.get_job("job-1")["status"], "closed")
        self.assertEqual(self.store.count_open_jobs(self.org_id), 0)
        self.assertEqual(len(self.store.list_jobs(self.org_id)), 1)

    def test_expire_open_jobs(self):
        self._seed_org()
        self.store.create_job("job-old", self.org_id, auth.token_hash("jt1"), {})
        expired = self.store.expire_open_jobs(now_ms() + 1000)
        self.assertEqual([item["jobId"] for item in expired], ["job-old"])
        self.assertEqual(self.store.get_job("job-old")["status"], "closed")

        self.store.create_job("job-new", self.org_id, auth.token_hash("jt2"), {})
        # 阈值早于创建时间时不应误关
        self.assertEqual(self.store.expire_open_jobs(now_ms() - 1000), [])
        self.assertEqual(self.store.get_job("job-new")["status"], "open")

    def test_job_missing(self):
        self.assertIsNone(self.store.get_job("nope"))

    # ---- 邀请 ----

    def test_invite_lifecycle(self):
        self._seed_org()
        self.store.create_invite("iv-1", "job-1", self.org_id, "dev-1", 9_999_999_999_999)
        invite = self.store.get_invite("iv-1")
        self.assertEqual(invite["status"], "pending")
        self.assertIsNotNone(self.store.pending_invite_for_device(self.org_id, "dev-1"))
        self.store.update_invite("iv-1", "accepted")
        invite = self.store.get_invite("iv-1")
        self.assertEqual(invite["status"], "accepted")
        self.assertIsNotNone(invite["respondedAt"])
        self.assertIsNone(self.store.pending_invite_for_device(self.org_id, "dev-1"))
        self.assertEqual(len(self.store.list_invites("job-1")), 1)

    def test_cancel_pending_invites(self):
        self._seed_org()
        self.store.create_invite("iv-pending", "job-1", self.org_id, "dev-1", 9_999_999_999_999)
        self.store.create_invite("iv-accepted", "job-1", self.org_id, "dev-2", 9_999_999_999_999)
        self.store.update_invite("iv-accepted", "accepted")
        cancelled = self.store.cancel_pending_invites()
        self.assertEqual([item["inviteId"] for item in cancelled], ["iv-pending"])
        self.assertEqual(self.store.get_invite("iv-pending")["status"], "cancelled")
        self.assertEqual(self.store.get_invite("iv-accepted")["status"], "accepted")

    def test_expire_invites(self):
        self._seed_org()
        self.store.create_invite("iv-old", "job-1", self.org_id, "dev-1", 1)
        self.store.create_invite("iv-new", "job-1", self.org_id, "dev-2", 9_999_999_999_999)
        expired = self.store.expire_invites()
        self.assertEqual([item["inviteId"] for item in expired], ["iv-old"])
        self.assertEqual(self.store.get_invite("iv-old")["status"], "timeout")
        self.assertEqual(self.store.get_invite("iv-new")["status"], "pending")

    # ---- 审计 ----

    def test_audit_appends_with_hash_chain(self):
        self.store.audit("org.registered", org_id=self.org_id, detail={"k": "v"})
        self.store.audit("ticket.created", org_id=self.org_id)
        records = self.store.list_audit(10)
        self.assertEqual(len(records), 2)
        newest, oldest = records[0], records[1]
        self.assertEqual(newest["kind"], "ticket.created")
        self.assertEqual(oldest["detail"], {"k": "v"})
        self.assertEqual(newest["prevHash"], oldest["hash"])
        self.assertEqual(len(newest["hash"]), 64)

    def test_list_audit_limit(self):
        for index in range(5):
            self.store.audit("test", detail={"i": index})
        self.assertEqual(len(self.store.list_audit(2)), 2)

    def test_query_audit_cursor_pagination(self):
        for index in range(5):
            self.store.audit("test", detail={"i": index})
        first, cursor = self.store.query_audit(limit=2)
        self.assertEqual([row["detail"]["i"] for row in first], [4, 3])
        self.assertIsNotNone(cursor)
        second, cursor2 = self.store.query_audit(limit=2, before_id=cursor)
        self.assertEqual([row["detail"]["i"] for row in second], [2, 1])
        third, cursor3 = self.store.query_audit(limit=2, before_id=cursor2)
        self.assertEqual([row["detail"]["i"] for row in third], [0])
        self.assertIsNone(cursor3, "没有更早记录时游标必须为空")

    def test_query_audit_filters(self):
        self.store.audit("job.closed", org_id="org-a", job_id="job-1", detail={"reason": "done"})
        self.store.audit("device.offline", org_id="org-b", device_id="dev-1")
        self.store.audit("job.closed", org_id="org-a", job_id="job-2", detail={"reason": "killed"})

        items, _cursor = self.store.query_audit(kind="job.closed")
        self.assertEqual(len(items), 2)
        items, _cursor = self.store.query_audit(org_id="org-b")
        self.assertEqual(len(items), 1)
        self.assertEqual(items[0]["kind"], "device.offline")
        items, _cursor = self.store.query_audit(keyword="killed")
        self.assertEqual(len(items), 1)
        self.assertEqual(items[0]["jobId"], "job-2")
        items, _cursor = self.store.query_audit(keyword="100%_done")
        self.assertEqual(items, [], "关键字里的 % 与 _ 必须按字面匹配")

    # ---- 保留策略 ----

    def test_purge_expired_only_removes_old_terminal_rows(self):
        """保留清理只删过期终态行：open 任务与 pending 邀请必须保留。"""
        self._seed_org()
        self.store.create_job("job-old", self.org_id, b"h" * 32, {})
        self.store.create_job("job-open", self.org_id, b"h" * 32, {})
        self.store.close_job("job-old")
        self.store.create_invite("iv-old", "job-old", self.org_id, "dev-1", 1)
        self.store.create_invite("iv-pending", "job-open", self.org_id, "dev-2", 9_999_999_999_999)
        self.store.expire_invites()
        self.store.audit("keep", org_id=self.org_id)

        # 阈值取未来时刻：所有历史行都算过期，用来验证筛选条件本身
        future = now_ms() + 86_400_000
        removed = self.store.purge_expired(
            jobs_before_ms=future, invites_before_ms=future, audit_before_ms=future
        )
        self.assertEqual(removed["jobs"], 1)
        self.assertEqual(removed["invites"], 1)
        self.assertEqual(removed["audit"], 1)
        self.assertIsNone(self.store.get_job("job-old"))
        self.assertIsNotNone(self.store.get_job("job-open"))
        self.assertIsNotNone(self.store.get_invite("iv-pending"))
        self.assertEqual(self.store.list_audit(10), [])

    def test_purge_expired_respects_batch_limit(self):
        """单次清理按批上限返回，剩余行下一轮继续，避免长事务卡住写入。"""
        for index in range(5):
            self.store.audit("bulk", detail={"i": index})
        removed = self.store.purge_expired(audit_before_ms=now_ms() + 86_400_000, limit=2)
        self.assertEqual(removed["audit"], 2)
        self.assertEqual(len(self.store.list_audit(10)), 3)
        removed = self.store.purge_expired(audit_before_ms=now_ms() + 86_400_000, limit=10)
        self.assertEqual(removed["audit"], 3)
        self.assertEqual(self.store.list_audit(10), [])


class StoreSchemaTest(unittest.TestCase):
    def test_required_tables_exist(self):
        data_dir = tempfile.mkdtemp(prefix="relay-schema-")
        store = Store(data_dir)
        try:
            rows = store._conn.execute(
                "SELECT name FROM sqlite_master WHERE type='table'"
            ).fetchall()
            names = {row["name"] for row in rows}
        finally:
            store.close()
            shutil.rmtree(data_dir, ignore_errors=True)
        for table in ("orgs", "devices", "enroll_tickets", "jobs", "invites", "audit"):
            self.assertIn(table, names)


class JobCodeStoreTest(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix="relay-jobcode-")
        self.store = Store(self.dir)

    def tearDown(self):
        self.store.close()
        shutil.rmtree(self.dir, ignore_errors=True)

    def test_job_code_single_use_and_expiry(self):
        code_hash = hashlib.sha256(b"ABCD2345").digest()
        self.store.create_job_code("job-1", "org-1", code_hash, now_ms() + 60_000, 1)
        first = self.store.consume_job_code(code_hash)
        self.assertIsNotNone(first)
        self.assertEqual(first["jobId"], "job-1")
        self.assertIsNone(self.store.consume_job_code(code_hash), "任务码只能使用一次")
        expired_hash = hashlib.sha256(b"EXPIRED1").digest()
        self.store.create_job_code("job-1", "org-1", expired_hash, now_ms() - 1000, 1)
        self.assertIsNone(self.store.consume_job_code(expired_hash))

    def test_revoke_and_cleanup_ephemeral_devices(self):
        code_hash = hashlib.sha256(b"REVOKE12").digest()
        self.store.create_job_code("job-2", "org-1", code_hash, now_ms() + 60_000, 1)
        self.assertEqual(self.store.revoke_job_codes("job-2"), 1)
        self.assertIsNone(self.store.consume_job_code(code_hash))
        self.store.upsert_device(
            "org-1", "dev-temp", b"t" * 32, "temp", [], "linux", "x86_64", 4, 8.0, 100,
            runtime="headless", trust_level="borrowed", hardware_id="hw-1",
            node_no="AST-000001", ephemeral=1, ephemeral_job="job-2",
        )
        self.store.upsert_device(
            "org-1", "dev-keep", b"t" * 32, "keep", [], "linux", "x86_64", 4, 8.0, 100,
        )
        cleaned = self.store.cleanup_ephemeral_devices("job-2")
        self.assertEqual(cleaned, ["dev-temp"])
        self.assertIsNone(self.store.get_device("org-1", "dev-temp"))
        self.assertIsNotNone(self.store.get_device("org-1", "dev-keep"))


if __name__ == "__main__":
    unittest.main()
