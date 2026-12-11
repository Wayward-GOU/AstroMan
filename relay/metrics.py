"""进程内指标：线程安全的计数器与瞬时值。

只依赖标准库；所有写操作在同一把锁下完成，因此可以被事件循环线程、
管理面板线程同时调用。``snapshot()`` 返回可直接 JSON 序列化的字典。
"""

from __future__ import annotations

import threading
import time
from typing import Any, Dict


def _series_key(name: str, labels: Dict[str, Any]) -> str:
    """把指标名与标签拼成唯一键，例如 ``tunnel.closed{reason=idle}``。"""
    if not labels:
        return name
    parts = ",".join("%s=%s" % (key, labels[key]) for key in sorted(labels))
    return "%s{%s}" % (name, parts)


class Metrics:
    """计数器 + 瞬时值。

    - ``inc`` 用于只增不减的计数（隧道建立数、转发字节等）；
    - ``set`` 用于瞬时值（在线设备数、活跃隧道数等）。
    """

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._counters: Dict[str, Any] = {}
        self._gauges: Dict[str, Any] = {}
        self._started_at = int(time.time() * 1000)

    def inc(self, name: str, value: int = 1, **labels: Any) -> None:
        """计数器累加。"""
        if not name:
            return
        key = _series_key(name, labels)
        with self._lock:
            self._counters[key] = self._counters.get(key, 0) + value

    def set(self, name: str, value: Any, **labels: Any) -> None:
        """设置瞬时值。"""
        if not name:
            return
        key = _series_key(name, labels)
        with self._lock:
            self._gauges[key] = value

    def snapshot(self) -> dict:
        """返回 JSON 可序列化的快照。"""
        now = int(time.time() * 1000)
        with self._lock:
            counters = dict(self._counters)
            gauges = dict(self._gauges)
        return {
            "startedAt": self._started_at,
            "uptimeSec": max(0, (now - self._started_at) // 1000),
            "counters": counters,
            "gauges": gauges,
        }
