"""AdminServer 测试：本机回环起管理面板，验证鉴权、路由与降级行为。"""

from __future__ import annotations

import json
import unittest
from urllib.error import HTTPError
from urllib.request import Request, urlopen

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

    def kill_job(self, job_id):
        self.calls.append(("kill_job", job_id))
        return {"jobId": job_id, "killed": True}

    def revoke_org(self, org_id):
        self.calls.append(("revoke_org", org_id))
        return {"orgId": org_id, "revoked": True}

    def offline_device(self, device_id):
        self.calls.append(("offline_device", device_id))
        return {"deviceId": device_id, "offline": True}


class _BareProvider:
    """缺少大部分能力的 provider，用于验证不崩溃。"""


class _AdminServerMixin:
    """启动面板与 HTTP 请求工具，供具体用例复用。"""

    provider_factory = _FakeProvider

    def setUp(self):
        self.provider = self.provider_factory()
        self.server = AdminServer("127.0.0.1:0", TOKEN, self.provider)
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
        status, _payload = self.get_json("/api/audit")
        self.assertEqual(status, 200)
        self.assertIn(("audit", 200), self.provider.calls)

        status, payload = self.get_json("/api/audit?limit=5")
        self.assertEqual(status, 200)
        self.assertIn(("audit", 5), self.provider.calls)
        self.assertEqual(payload[0]["kind"], "org.register")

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


class AdminServerBareProviderTest(_AdminServerMixin, unittest.TestCase):
    """provider 缺少方法时：列表返回空数据、破坏性操作返回 501。"""

    provider_factory = _BareProvider

    def test_healthz_without_token(self):
        status, payload = self.get_json("/healthz", token=None)
        self.assertEqual(status, 200)
        self.assertTrue(payload.get("ok"))

    def test_empty_data_when_provider_lacks_methods(self):
        for path in ("/api/orgs", "/api/devices", "/api/jobs", "/api/audit"):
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


if __name__ == "__main__":
    unittest.main()
