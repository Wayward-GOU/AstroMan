"""运维辅助（加入串 / 端口解析）测试。"""

import json
import os
import tempfile
import unittest

from relay import ops


def _write_config(directory: str, tunnel: str = "127.0.0.1:18444") -> str:
    """写一份最小可用配置（关闭 TLS，避免测试依赖证书文件）。"""
    payload = {
        "relayId": "relay-test",
        "listen": {
            "control": "127.0.0.1:18443",
            "tunnel": tunnel,
            "admin": "127.0.0.1:19443",
        },
        "tls": {"enabled": False},
        "adminToken": "t" * 32,
        "dataDir": os.path.join(directory, "data"),
    }
    path = os.path.join(directory, "relay.json")
    with open(path, "w", encoding="utf-8") as handle:
        json.dump(payload, handle)
    return path


class OpsPortTest(unittest.TestCase):
    def test_default_tunnel_port_reads_config(self):
        with tempfile.TemporaryDirectory() as temporary:
            config_path = _write_config(temporary)
            self.assertEqual(ops.default_tunnel_port(config_path), 18444)

    def test_default_tunnel_port_falls_back_when_config_missing(self):
        self.assertEqual(ops.default_tunnel_port("/nonexistent/relay.json"), 8443)

    def test_issue_join_uses_config_tunnel_port(self):
        with tempfile.TemporaryDirectory() as temporary:
            config_path = _write_config(temporary)
            ops.ensure_org_key(temporary)
            tickets = ops.issue_join(
                config_path,
                count=1,
                url="relay.test:18443",
            )
            self.assertEqual(len(tickets), 1)
            self.assertIn("tunnel=18444", tickets[0]["join"])
            self.assertIn("url=relay.test%3A18443", tickets[0]["join"])


if __name__ == "__main__":
    unittest.main()
