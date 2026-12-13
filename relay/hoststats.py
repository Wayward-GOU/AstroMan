"""relay 主机自身资源采样（仅标准库）。

面板概览要回答「这台中转机自己吃不吃紧」，这里只读 Linux /proc；
其他平台返回 None，面板显示 —。CPU 与网速需要两次采样做差，
第一次调用只建立基线，返回 None。磁盘占用按数据目录所在分区统计，
因为审计库与 WAL 是 relay 唯一持续增长的文件。
"""

import shutil
import time
from typing import Callable, Dict, Optional


class HostStats:
    """按需采样主机 CPU / 内存 / 网卡速率 / 磁盘占用，结果带缓存基线。"""

    def __init__(
        self,
        proc_root: str = "/proc",
        clock: Callable[[], float] = time.monotonic,
        disk_path: str = "/",
    ) -> None:
        self.proc_root = proc_root.rstrip("/")
        self.disk_path = disk_path or "/"
        self._clock = clock
        # (ts, cpu_total, cpu_idle, rx_bytes, tx_bytes)
        self._last = None  # type: Optional[tuple]

    def snapshot(self) -> Dict[str, Optional[float]]:
        cpu_total, cpu_idle = self._read_cpu()
        rx, tx = self._read_net()
        mem = self._read_mem()
        disk = self._read_disk()
        now = self._clock()
        cpu_pct = None
        rx_kbps = None
        tx_kbps = None
        if cpu_total is not None and self._last is not None:
            last_ts, last_total, last_idle, last_rx, last_tx = self._last
            total_delta = cpu_total - last_total
            idle_delta = cpu_idle - last_idle
            if total_delta > 0:
                cpu_pct = max(0.0, min(100.0, 100.0 * (total_delta - idle_delta) / total_delta))
            elapsed = max(1e-6, now - last_ts)
            if rx is not None and last_rx is not None and rx >= last_rx:
                rx_kbps = (rx - last_rx) / elapsed / 1024.0
            if tx is not None and last_tx is not None and tx >= last_tx:
                tx_kbps = (tx - last_tx) / elapsed / 1024.0
        if cpu_total is not None:
            self._last = (now, cpu_total, cpu_idle, rx, tx)
        return {
            "cpuPct": _round(cpu_pct, 1),
            "memUsedMb": None if mem is None else _round(mem[0], 0),
            "memTotalMb": None if mem is None else _round(mem[1], 0),
            "netRxKbps": _round(rx_kbps, 1),
            "netTxKbps": _round(tx_kbps, 1),
            "diskUsedMb": None if disk is None else _round(disk[0], 0),
            "diskTotalMb": None if disk is None else _round(disk[1], 0),
            "diskUsedPct": None if disk is None else _round(disk[2], 1),
            "sampledAt": int(time.time() * 1000),
        }

    # ------------------------------------------------------------------

    def _path(self, name: str) -> str:
        return "%s/%s" % (self.proc_root, name)

    def _read_cpu(self):
        try:
            with open(self._path("stat"), "r", encoding="utf-8") as handle:
                line = handle.readline()
        except OSError:
            return None, None
        if not line.startswith("cpu "):
            return None, None
        fields = [int(value) for value in line.split()[1:] if value.isdigit()]
        if len(fields) < 4:
            return None, None
        idle = fields[3] + (fields[4] if len(fields) > 4 else 0)
        total = sum(fields)
        return total, idle

    def _read_mem(self):
        try:
            with open(self._path("meminfo"), "r", encoding="utf-8") as handle:
                values = {}
                for line in handle:
                    key, _, rest = line.partition(":")
                    if key in ("MemTotal", "MemAvailable", "MemFree"):
                        values[key] = int(rest.split()[0]) if rest.split() else 0
        except (OSError, ValueError):
            return None
        total = values.get("MemTotal")
        if not total:
            return None
        available = values.get("MemAvailable", values.get("MemFree", 0))
        used = max(0, total - available)
        return used / 1024.0, total / 1024.0

    def _read_net(self):
        try:
            with open(self._path("net/dev"), "r", encoding="utf-8") as handle:
                lines = handle.readlines()[2:]
        except OSError:
            return None, None
        rx_total = 0
        tx_total = 0
        for line in lines:
            name, _, rest = line.partition(":")
            if name.strip() == "lo":
                continue
            fields = rest.split()
            if len(fields) < 9:
                continue
            rx_total += int(fields[0])
            tx_total += int(fields[8])
        return rx_total, tx_total


    def _read_disk(self):
        """返回 (已用 MB, 总量 MB, 已用百分比)；路径不可用时返回 None。"""
        try:
            usage = shutil.disk_usage(self.disk_path)
        except (OSError, ValueError):
            return None
        total_mb = usage.total / (1024.0 * 1024.0)
        used_mb = usage.used / (1024.0 * 1024.0)
        pct = (100.0 * usage.used / usage.total) if usage.total else 0.0
        return used_mb, total_mb, pct


def _round(value, digits):
    if value is None:
        return None
    return round(float(value), digits)
