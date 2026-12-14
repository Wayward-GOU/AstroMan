"""AdminServer 测试：本机回环起管理面板，验证鉴权、路由与降级行为。"""

from __future__ import annotations

import asyncio
import json
import threading
import time
import unittest
from urllib.error import HTTPError
from urllib.request import Request, urlopen

from relay import totp
from relay.admin import AdminServer

TOKEN = "test-token-0123456789abcdef"
WRONG_TOKEN = "wrong-token-0123456789"


class _FakeProvider:
    """记录调用参数的假 provider。"""

    def __init__(self):
        self.calls = []

    def overview(self):
        self.calls.append(("overview",))
        return {"relayId": "relay-test", "tunnels": 2, "devices": 3}

    def orgs(self):
        self.calls.append(("orgs",))
        return [{"orgId": "org-1", "devices": 2}]

    def devices(self):
        self.calls.append(("devices",))
        return [{"deviceId": "dev-1", "state": "idle"}]

    def jobs(self):
        self.calls.append(("jobs",))
        return []

    def audit(self, limit=200):
        self.calls.append(("audit", limit))
        return [{"kind": "org.register", "at": 1}]

    def audit_search(self, **filters):
        self.calls.append(("audit_search", filters))
        return {
            "items": [{"kind": "org.register", "at": 1, "id": 3}],
            "nextBefore": 3 if filters.get("limit") == 1 else None,
            "limit": filters.get("limit"),
        }

    def metrics_prometheus(self):
        self.calls.append(("metrics_prometheus",))
        return "relay_uptime_seconds 12\n"

    def kill_job(self, job_id):
        self.calls.append(("kill_job", job_id))
        return {"jobId": job_id, "killed": True}

    def revoke_org(self, org_id):
        self.calls.append(("revoke_org", org_id))
        return {"orgId": org_id, "revoked": True}

    def offline_device(self, device_id):
        self.calls.append(("offline_device", device_id))
        return {"deviceId": device_id, "offline": True}

    def tickets(self):
        self.calls.append(("tickets",))
        return [{"ticketId": "tk-1", "status": "active"}]

    def revoke_ticket(self, ticket_id):
        self.calls.append(("revoke_ticket", ticket_id))
        return True

    def revoke_tickets(self, ticket_ids):
        self.calls.append(("revoke_tickets", list(ticket_ids)))
        return {"requested": len(ticket_ids), "revoked": list(ticket_ids), "missing": []}

    def masters(self):
        self.calls.append(("masters",))
        return [
            {
                "orgId": "org-1",
                "masterName": "master-1",
                "connId": "c-1",
                "remote": "203.0.113.9:51234",
                "since": 1700000000000,
            }
        ]


class _AsyncProvider:
    """模拟 RelayServer：破坏性动作是 async def，需要调度回事件循环执行。"""

    def __init__(self):
        self.calls = []
        self.loop = None

    def overview(self):
        return {"relayId": "relay-async"}

    async def kill_job(self, job_id):
        await asyncio.sleep(0)
        self.calls.append(("kill_job", job_id))
        return {"jobId": job_id, "killed": True}

    async def offline_device(self, device_id):
        self.calls.append(("offline_device", device_id))
        return False


class _BrokenProvider:
    """provider 抛异常时面板要返回 500，而不是把线程打挂。"""

    def jobs(self):
        raise RuntimeError("boom")


class _BareProvider:
    """缺少大部分能力的 provider，用于验证不崩溃。"""


class _AdminServerMixin:
    """启动面板与 HTTP 请求工具，供具体用例复用。"""

    provider_factory = _FakeProvider
    # 传给 AdminServer 的额外参数（令牌过期、TOTP 密钥、会话 TTL）
    server_kwargs = {}

    def setUp(self):
        self.provider = self.provider_factory()
        self.server = AdminServer(
            "127.0.0.1:0", TOKEN, self.provider, **self.server_kwargs
        )
        self.server.start()
        self.addCleanup(self.server.stop)
        self.base = "http://127.0.0.1:%d" % self.server.bound_port

    def request(self, path, method="GET", token=None, body=None):
        request = Request(self.base + path, method=method)
        if token is not None:
            request.add_header("Authorization", "Bearer " + token)
        if body is not None:
            request.data = body
            request.add_header("Content-Type", "application/json")
        try:
            with urlopen(request, timeout=5) as response:
                return response.status, response.read(), response.headers
        except HTTPError as exc:
            return exc.code, exc.read(), exc.headers

    def get_json(self, path, token=TOKEN, method="GET", body=None):
        status, raw, _headers = self.request(path, method=method, token=token, body=body)
        return status, json.loads(raw.decode("utf-8"))


class AdminServerTest(_AdminServerMixin, unittest.TestCase):
    def test_healthz_without_token(self):
        status, payload = self.get_json("/healthz", token=None)
        self.assertEqual(status, 200)
        self.assertTrue(payload.get("ok"))

    def test_index_serves_embedded_html(self):
        status, raw, headers = self.request("/", token=None)
        self.assertEqual(status, 200)
        self.assertIn("text/html", headers.get("Content-Type", ""))
        self.assertIn(b"AstroMan Relay", raw)

    def test_api_requires_token(self):
        for path in (
            "/api/overview",
            "/api/orgs",
            "/api/devices",
            "/api/jobs",
            "/api/audit",
        ):
            status, payload = self.get_json(path, token=None)
            self.assertEqual(status, 401, path)
            self.assertEqual(payload.get("error"), "unauthorized", path)

    def test_wrong_token_rejected(self):
        status, payload = self.get_json("/api/overview", token=WRONG_TOKEN)
        self.assertEqual(status, 401)
        self.assertEqual(payload.get("error"), "unauthorized")

    def test_api_with_token_returns_data(self):
        status, payload = self.get_json("/api/overview")
        self.assertEqual(status, 200)
        self.assertEqual(payload.get("relayId"), "relay-test")

        status, payload = self.get_json("/api/orgs")
        self.assertEqual(status, 200)
        self.assertEqual(payload[0]["orgId"], "org-1")

        status, payload = self.get_json("/api/devices")
        self.assertEqual(status, 200)
        self.assertEqual(payload[0]["deviceId"], "dev-1")

        status, payload = self.get_json("/api/jobs")
        self.assertEqual(status, 200)
        self.assertEqual(payload, [])

    def test_audit_limit_is_forwarded(self):
        status, payload = self.get_json("/api/audit")
        self.assertEqual(status, 200)
        self.assertEqual(payload["items"][0]["kind"], "org.register")
        filters = [call[1] for call in self.provider.calls if call[0] == "audit_search"][-1]
        self.assertEqual(filters["limit"], 200)
        self.assertIsNone(filters["before"])

    def test_audit_filters_and_cursor_are_forwarded(self):
        status, payload = self.get_json(
            "/api/audit?limit=1&before=42&kind=job.closed&org=org-1&q=abc&since=1000"
        )
        self.assertEqual(status, 200)
        self.assertEqual(payload["nextBefore"], 3)
        filters = [call[1] for call in self.provider.calls if call[0] == "audit_search"][-1]
        self.assertEqual(filters["limit"], 1)
        self.assertEqual(filters["before"], 42)
        self.assertEqual(filters["kind"], "job.closed")
        self.assertEqual(filters["org"], "org-1")
        self.assertEqual(filters["q"], "abc")
        self.assertEqual(filters["since"], 1000)
        self.assertIsNone(filters["until"])

    def test_metrics_requires_token(self):
        status, _raw, _headers = self.request("/metrics", token=None)
        self.assertEqual(status, 401)

    def test_metrics_returns_prometheus_text(self):
        status, raw, headers = self.request("/metrics", token=TOKEN)
        self.assertEqual(status, 200)
        self.assertIn("text/plain", headers.get("Content-Type", ""))
        self.assertIn(b"relay_uptime_seconds 12", raw)

    def test_post_actions_require_token(self):
        status, _payload = self.get_json(
            "/api/jobs/job-1/kill", token=None, method="POST", body=b"{}"
        )
        self.assertEqual(status, 401)
        self.assertNotIn(("kill_job", "job-1"), self.provider.calls)

    def test_post_actions_are_dispatched(self):
        status, payload = self.get_json(
            "/api/jobs/job-1/kill", method="POST", body=b"{}"
        )
        self.assertEqual(status, 200)
        self.assertTrue(payload.get("ok"))
        self.assertIn(("kill_job", "job-1"), self.provider.calls)

        status, _payload = self.get_json(
            "/api/orgs/org-1/revoke", method="POST", body=b"{}"
        )
        self.assertEqual(status, 200)
        self.assertIn(("revoke_org", "org-1"), self.provider.calls)

        status, _payload = self.get_json(
            "/api/devices/dev-1/offline", method="POST", body=b"{}"
        )
        self.assertEqual(status, 200)
        self.assertIn(("offline_device", "dev-1"), self.provider.calls)

    def test_unknown_path_returns_404(self):
        status, payload = self.get_json("/api/unknown")
        self.assertEqual(status, 404)
        self.assertEqual(payload.get("error"), "not_found")

    def test_tickets_can_be_listed_and_revoked(self):
        status, payload = self.get_json("/api/tickets")
        self.assertEqual(status, 200)
        self.assertEqual(payload[0]["ticketId"], "tk-1")

        status, payload = self.get_json(
            "/api/tickets/tk-1/revoke", method="POST", body=b"{}"
        )
        self.assertEqual(status, 200)
        self.assertTrue(payload.get("ok"))
        self.assertIn(("revoke_ticket", "tk-1"), self.provider.calls)

    def test_batch_ticket_revoke_is_forwarded(self):
        body = json.dumps({"ids": ["tk-1", "tk-2", "tk-1"]}).encode("utf-8")
        status, payload = self.get_json("/api/tickets/revoke", method="POST", body=body)
        self.assertEqual(status, 200)
        self.assertTrue(payload.get("ok"))
        self.assertEqual(payload["action"], "revoke_tickets")
        # 重复 ID 去重后再交给 provider，且保持顺序
        self.assertIn(("revoke_tickets", ["tk-1", "tk-2"]), self.provider.calls)
        self.assertEqual(payload["result"]["requested"], 2)

    def test_batch_ticket_revoke_rejects_bad_payload(self):
        for body in (b"{}", b'{"ids": []}', b'{"ids": [""]}', b'{"ids": "tk-1"}', b"not-json"):
            status, payload = self.get_json("/api/tickets/revoke", method="POST", body=body)
            self.assertEqual(status, 400, body)
            self.assertEqual(payload.get("error"), "bad_request", body)
        too_many = json.dumps({"ids": ["tk-%d" % i for i in range(101)]}).encode("utf-8")
        status, payload = self.get_json("/api/tickets/revoke", method="POST", body=too_many)
        self.assertEqual(status, 400)
        self.assertEqual(payload.get("error"), "bad_request")

    def test_masters_are_listed(self):
        status, payload = self.get_json("/api/masters")
        self.assertEqual(status, 200)
        self.assertEqual(payload[0]["remote"], "203.0.113.9:51234")
        self.assertIn(("masters",), self.provider.calls)

    def test_head_has_no_body(self):
        status, raw, _headers = self.request("/healthz", method="HEAD")
        self.assertEqual(status, 200)
        self.assertEqual(raw, b"")


class AdminAsyncProviderTest(_AdminServerMixin, unittest.TestCase):
    """provider 的 async def 动作必须真正执行，而不是返回未 await 的协程。"""

    provider_factory = _AsyncProvider

    def setUp(self):
        super().setUp()
        loop = asyncio.new_event_loop()
        self.provider.loop = loop
        self._loop_thread = threading.Thread(target=loop.run_forever, daemon=True)
        self._loop_thread.start()
        self.addCleanup(self._stop_loop)

    def _stop_loop(self):
        loop = self.provider.loop
        loop.call_soon_threadsafe(loop.stop)
        self._loop_thread.join(timeout=5)
        loop.close()

    def test_async_action_is_executed(self):
        status, payload = self.get_json(
            "/api/jobs/job-9/kill", method="POST", body=b"{}"
        )
        self.assertEqual(status, 200)
        self.assertTrue(payload.get("ok"))
        self.assertEqual(payload.get("result"), {"jobId": "job-9", "killed": True})
        self.assertIn(("kill_job", "job-9"), self.provider.calls)

    def test_false_result_maps_to_404(self):
        status, payload = self.get_json(
            "/api/devices/dev-9/offline", method="POST", body=b"{}"
        )
        self.assertEqual(status, 404)
        self.assertEqual(payload.get("error"), "not_found")
        self.assertIn(("offline_device", "dev-9"), self.provider.calls)


class AdminAsyncWithoutLoopTest(_AdminServerMixin, unittest.TestCase):
    """异步 provider 但没有事件循环时返回 500，且不留下未 await 的协程。"""

    provider_factory = _AsyncProvider

    def test_async_action_without_loop_returns_500(self):
        status, payload = self.get_json(
            "/api/jobs/job-1/kill", method="POST", body=b"{}"
        )
        self.assertEqual(status, 500)
        self.assertEqual(payload.get("error"), "provider_error")


class AdminBrokenProviderTest(_AdminServerMixin, unittest.TestCase):
    provider_factory = _BrokenProvider

    def test_provider_exception_returns_500(self):
        status, payload = self.get_json("/api/jobs")
        self.assertEqual(status, 500)
        self.assertEqual(payload.get("error"), "provider_error")


class AdminServerBareProviderTest(_AdminServerMixin, unittest.TestCase):
    """provider 缺少方法时：列表返回空数据、破坏性操作返回 501。"""

    provider_factory = _BareProvider

    def test_healthz_without_token(self):
        status, payload = self.get_json("/healthz", token=None)
        self.assertEqual(status, 200)
        self.assertTrue(payload.get("ok"))

    def test_empty_data_when_provider_lacks_methods(self):
        for path in ("/api/orgs", "/api/devices", "/api/jobs", "/api/audit", "/api/masters"):
            status, payload = self.get_json(path)
            self.assertEqual(status, 200, path)
            self.assertEqual(payload, [], path)

        status, payload = self.get_json("/api/overview")
        self.assertEqual(status, 200)
        self.assertEqual(payload, {})

    def test_post_without_provider_method_returns_501(self):
        status, payload = self.get_json(
            "/api/jobs/job-1/kill", method="POST", body=b"{}"
        )
        self.assertEqual(status, 501)
        self.assertEqual(payload.get("error"), "unsupported")

    def test_batch_revoke_without_provider_method_returns_501(self):
        body = json.dumps({"ids": ["tk-1"]}).encode("utf-8")
        status, payload = self.get_json("/api/tickets/revoke", method="POST", body=body)
        self.assertEqual(status, 501)
        self.assertEqual(payload.get("error"), "unsupported")


class AdminSessionTest(_AdminServerMixin, unittest.TestCase):
    """登录换取短期会话：过期、注销与旧令牌兼容。"""

    def login(self, token=TOKEN, code=""):
        body = json.dumps({"token": token, "code": code}).encode("utf-8")
        return self.get_json("/api/session", method="POST", body=body)

    def test_login_issues_session_and_logout_revokes(self):
        status, payload = self.login()
        self.assertEqual(status, 200, payload)
        self.assertTrue(payload["ok"])
        self.assertNotEqual(payload["token"], TOKEN)
        self.assertFalse(payload["totp"])
        self.assertGreater(payload["expiresAt"], int(time.time() * 1000))
        session_token = payload["token"]
        expires_at = payload["expiresAt"]

        status, payload = self.get_json("/api/session", token=session_token)
        self.assertEqual(status, 200)
        self.assertEqual(payload["kind"], "session")
        self.assertEqual(payload["expiresAt"], expires_at)

        status, payload = self.get_json("/api/overview", token=session_token)
        self.assertEqual(status, 200)
        self.assertEqual(payload["relayId"], "relay-test")

        status, payload = self.get_json("/api/logout", token=session_token, method="POST", body=b"{}")
        self.assertEqual(status, 200)
        self.assertTrue(payload["revoked"])

        status, payload = self.get_json("/api/overview", token=session_token)
        self.assertEqual(status, 401)
        self.assertEqual(payload["error"], "unauthorized")

    def test_login_rejects_bad_payload_and_wrong_token(self):
        for body in (b"", b"not-json", b"[]"):
            status, payload = self.get_json("/api/session", method="POST", body=body)
            self.assertEqual(status, 400, body)
            self.assertEqual(payload["error"], "bad_request")

        status, payload = self.login(token="wrong-token-0123456789")
        self.assertEqual(status, 401)
        self.assertEqual(payload["error"], "unauthorized")

    def test_long_token_still_works_without_2fa(self):
        """未启用二次因子时保留旧脚本用法：长期令牌可直接访问 API。"""
        status, _payload = self.get_json("/api/overview")
        self.assertEqual(status, 200)
        status, payload = self.get_json("/api/session")
        self.assertEqual(status, 200)
        self.assertEqual(payload["kind"], "static")


class AdminExpiredTokenTest(_AdminServerMixin, unittest.TestCase):
    server_kwargs = {"token_expires_at": int(time.time() * 1000) - 1000}

    def test_expired_long_token_is_rejected(self):
        status, payload = self.get_json("/api/overview")
        self.assertEqual(status, 401)
        self.assertEqual(payload["error"], "token_expired")

        status, payload = self.get_json(
            "/api/session", method="POST", body=json.dumps({"token": TOKEN}).encode("utf-8")
        )
        self.assertEqual(status, 401)
        self.assertEqual(payload["error"], "token_expired")


class AdminExpiredSessionTest(_AdminServerMixin, unittest.TestCase):
    server_kwargs = {"session_ttl_sec": 1}

    def test_expired_session_returns_session_expired(self):
        body = json.dumps({"token": TOKEN}).encode("utf-8")
        status, payload = self.get_json("/api/session", method="POST", body=body)
        self.assertEqual(status, 200)
        session_token = payload["token"]
        time.sleep(1.2)
        status, payload = self.get_json("/api/overview", token=session_token)
        self.assertEqual(status, 401)
        self.assertEqual(payload["error"], "session_expired")

    def test_expired_session_does_not_trip_rate_limit(self):
        """面板自动刷新会并发打多个 401，会话过期不能把用户锁成 429。"""
        body = json.dumps({"token": TOKEN}).encode("utf-8")
        status, payload = self.get_json("/api/session", method="POST", body=body)
        self.assertEqual(status, 200)
        session_token = payload["token"]
        time.sleep(1.2)
        for _ in range(12):
            status, payload = self.get_json("/api/overview", token=session_token)
            self.assertEqual(status, 401, payload)
            self.assertEqual(payload["error"], "session_expired")


class AdminTwoFactorTest(_AdminServerMixin, unittest.TestCase):
    """启用 TOTP 后：长期令牌只留给 /metrics，面板 API 必须用会话令牌。"""

    secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"
    server_kwargs = {"totp_secret": secret}

    def login(self, code=""):
        body = json.dumps({"token": TOKEN, "code": code}).encode("utf-8")
        return self.get_json("/api/session", method="POST", body=body)

    def test_static_token_cannot_access_api_but_can_scrape_metrics(self):
        status, payload = self.get_json("/api/overview")
        self.assertEqual(status, 401)
        self.assertEqual(payload["error"], "session_required")

        status, raw, _headers = self.request("/metrics", token=TOKEN)
        self.assertEqual(status, 200)
        self.assertIn(b"relay_uptime_seconds", raw)

    def test_code_is_required_and_replay_is_rejected(self):
        status, payload = self.login()
        self.assertEqual(status, 401)
        self.assertEqual(payload["error"], "code_required")

        status, payload = self.login(code="000000")
        self.assertEqual(status, 401)
        self.assertEqual(payload["error"], "code_invalid")

        # 取稍早的时间步，避免恰好跨 30 秒边界导致重放判断抖动
        code = totp.code_now(self.secret, at=time.time() - 15)
        status, payload = self.login(code=code)
        self.assertEqual(status, 200, payload)
        self.assertTrue(payload["totp"])
        session_token = payload["token"]

        status, _payload = self.get_json("/api/overview", token=session_token)
        self.assertEqual(status, 200)

        # 同一动态码第二次使用必须失败（防重放）
        status, payload = self.login(code=code)
        self.assertEqual(status, 401)
        self.assertEqual(payload["error"], "code_invalid")


class AdminSessionHardeningTest(unittest.TestCase):
    """会话来源绑定与失败限速表的容量控制（直接测模块级函数）。"""

    def setUp(self):
        from relay import admin

        self.admin = admin
        admin._SESSIONS.clear()
        admin._AUTH_FAILURES.clear()

    def tearDown(self):
        self.admin._SESSIONS.clear()
        self.admin._AUTH_FAILURES.clear()

    def test_session_token_is_bound_to_issuing_address(self):
        session = self.admin._session_create(3600, "192.0.2.10")
        now = int(time.time() * 1000)
        record = self.admin._session_lookup(session["token"], now, "192.0.2.10")
        self.assertIsInstance(record, dict)
        self.assertEqual(record["remote"], "192.0.2.10")
        self.assertEqual(
            self.admin._session_lookup(session["token"], now, "198.51.100.7"),
            "remote_changed",
            "会话令牌被复制到其他来源时必须要求重新登录",
        )
        # 不传来源（内部调用）时只校验过期，不做绑定
        self.assertIsInstance(self.admin._session_lookup(session["token"], now), dict)

    def test_idle_session_expires_and_activity_refreshes_it(self):
        session = self.admin._session_create(3600, "192.0.2.10", idle_sec=60)
        key = self.admin._token_digest(session["token"])
        now = int(time.time() * 1000)
        self.assertIsInstance(
            self.admin._session_lookup(session["token"], now, "192.0.2.10"), dict
        )
        # 61 秒无请求：空闲超时生效
        with self.admin._SESSION_LOCK:
            self.admin._SESSIONS[key]["lastSeenAt"] = now - 61_000
        self.assertEqual(
            self.admin._session_lookup(session["token"], now, "192.0.2.10"), "idle"
        )
        # 正常访问会刷新活跃时间，不会误杀正在使用的会话
        with self.admin._SESSION_LOCK:
            self.admin._SESSIONS[key]["lastSeenAt"] = now - 1_000
        self.assertIsInstance(
            self.admin._session_lookup(session["token"], now, "192.0.2.10"), dict
        )
        with self.admin._SESSION_LOCK:
            self.assertEqual(self.admin._SESSIONS[key]["lastSeenAt"], now)

    def test_failure_table_evicts_oldest_without_clearing_active_limits(self):
        window = self.admin._AUTH_MAX_FAILURES
        for _ in range(window):
            self.admin._auth_record_failure("203.0.113.50")
        self.assertTrue(self.admin._auth_blocked("203.0.113.50"))

        # 大量随机来源刷失败表：不能整表清空，最新来源必须仍在表内
        total = self.admin._AUTH_MAX_IPS + 50
        for index in range(total):
            self.admin._auth_record_failure("198.51.%d.%d" % (index // 200, index % 200))
        self.assertLessEqual(len(self.admin._AUTH_FAILURES), self.admin._AUTH_MAX_IPS)
        newest = "198.51.%d.%d" % ((total - 1) // 200, (total - 1) % 200)
        self.assertIn(newest, self.admin._AUTH_FAILURES, "最新来源必须仍在表内")


if __name__ == "__main__":
    unittest.main()
