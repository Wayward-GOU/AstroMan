"""metrics 模块单测：计数器 / 瞬时值与 Prometheus 文本输出。"""

import unittest

from relay.metrics import Metrics


class MetricsPrometheusTest(unittest.TestCase):
    def test_counter_and_gauge_rendered(self):
        metrics = Metrics()
        metrics.inc("relay_invites_total", result="sent")
        metrics.inc("tunnel.bytes", 2048, direction="in")
        metrics.set("relay_agents_online", 3)
        metrics.set("relay_connections_active", 5)
        text = metrics.render_prometheus()
        self.assertIn("# TYPE relay_invites_total counter", text)
        self.assertIn('relay_invites_total{result="sent"} 1', text)
        # 内部用点号分层，导出时转下划线，否则 Prometheus 拒绝抓取
        self.assertIn('tunnel_bytes{direction="in"} 2048', text)
        self.assertIn("# TYPE relay_agents_online gauge", text)
        self.assertIn("relay_agents_online 3", text)
        self.assertIn("relay_uptime_seconds", text)
        self.assertTrue(text.endswith("\n"))

    def test_label_value_is_escaped(self):
        metrics = Metrics()
        metrics.inc("relay_events_total", note='a"b\\c')
        text = metrics.render_prometheus()
        self.assertIn('note="a\\"b\\\\c"', text)

    def test_non_numeric_value_is_skipped(self):
        metrics = Metrics()
        metrics.set("relay_text", "unknown")
        text = metrics.render_prometheus()
        self.assertNotIn("relay_text", text)
        self.assertIn("relay_uptime_seconds", text)

    def test_empty_metrics_still_reports_uptime(self):
        text = Metrics().render_prometheus()
        self.assertEqual(text.count("# TYPE"), 1)
        self.assertIn("relay_uptime_seconds", text)


if __name__ == "__main__":
    unittest.main()
