import os
import tempfile
import unittest

from relay.hoststats import HostStats

STAT_1 = "cpu  100 0 100 800 0 0 0 0 0 0\ncpu0 50 0 50 400 0 0 0 0 0 0\n"
STAT_2 = "cpu  200 0 200 1600 0 0 0 0 0 0\ncpu0 100 0 100 800 0 0 0 0 0 0\n"
MEMINFO = "MemTotal:        2048000 kB\nMemFree:          512000 kB\nMemAvailable:    1024000 kB\n"
NET_1 = (
    "Inter-|   Receive                                                |  Transmit\n"
    " face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed\n"
    "    lo:   99999       0    0    0    0     0          0         0    99999       0    0    0    0     0       0          0\n"
    "  eth0:    1000      10    0    0    0     0          0         0      500      5    0    0    0     0       0          0\n"
)
NET_2 = NET_1.replace("eth0:    1000", "eth0:    3000").replace(" 500      5", " 1500      5")


class HostStatsTest(unittest.TestCase):
    def setUp(self):
        self.root = tempfile.mkdtemp(prefix="relay-hoststats-")
        os.makedirs(os.path.join(self.root, "net"))
        self.write(STAT_1, MEMINFO, NET_1)

    def write(self, stat, meminfo, net):
        with open(os.path.join(self.root, "stat"), "w", encoding="utf-8") as handle:
            handle.write(stat)
        with open(os.path.join(self.root, "meminfo"), "w", encoding="utf-8") as handle:
            handle.write(meminfo)
        with open(os.path.join(self.root, "net", "dev"), "w", encoding="utf-8") as handle:
            handle.write(net)

    def test_first_snapshot_only_reports_memory(self):
        stats = HostStats(self.root, clock=lambda: 0.0)
        snap = stats.snapshot()
        self.assertIsNone(snap["cpuPct"], "第一次采样没有基线，不能编造 CPU")
        self.assertIsNone(snap["netRxKbps"])
        # 2GB 总量 - 1GB 可用 = 1GB 已用
        self.assertEqual(snap["memUsedMb"], 1000.0)
        self.assertEqual(snap["memTotalMb"], 2000.0)

    def test_second_snapshot_computes_delta(self):
        ticks = iter([0.0, 1.0])
        stats = HostStats(self.root, clock=lambda: next(ticks))
        stats.snapshot()
        self.write(STAT_2, MEMINFO, NET_2)
        snap = stats.snapshot()
        # 总时间片增量 1000，其中空闲增量 800 → 20%
        self.assertAlmostEqual(snap["cpuPct"], 20.0, places=1)
        # 2000 字节 / 1 秒 / 1024 ≈ 1.95 KB/s；lo 不计入
        self.assertAlmostEqual(snap["netRxKbps"], 2.0, places=1)
        self.assertAlmostEqual(snap["netTxKbps"], 1.0, places=1)

    def test_missing_proc_returns_empty_values(self):
        stats = HostStats(os.path.join(self.root, "missing"))
        snap = stats.snapshot()
        self.assertIsNone(snap["cpuPct"])
        self.assertIsNone(snap["memUsedMb"])
        self.assertIsNone(snap["netRxKbps"])

    def test_disk_usage_from_data_dir(self):
        stats = HostStats(self.root, clock=lambda: 0.0, disk_path=self.root)
        snap = stats.snapshot()
        self.assertGreater(snap["diskTotalMb"], 0)
        self.assertGreaterEqual(snap["diskUsedPct"], 0)
        self.assertLessEqual(snap["diskUsedPct"], 100)

    def test_disk_usage_missing_path(self):
        stats = HostStats(self.root, clock=lambda: 0.0, disk_path=os.path.join(self.root, "nope"))
        snap = stats.snapshot()
        self.assertIsNone(snap["diskUsedPct"])


if __name__ == "__main__":
    unittest.main()
