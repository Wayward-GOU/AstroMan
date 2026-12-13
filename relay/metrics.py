"""进程内指标：线程安全的计数器与瞬时值。

只依赖标准库；所有写操作在同一把锁下完成，因此可以被事件循环线程、
管理面板线程同时调用。``snapshot()`` 返回可直接 JSON 序列化的字典，
``render_prometheus()`` 输出 Prometheus 文本格式（version=0.0.4）。
"""

from __future__ import annotations

import math
import re
import threading
import time
from typing import Any, Dict, Iterable, List, Set, Tuple

# Prometheus 指标名只允许 [a-zA-Z0-9_:]；relay 内部用点号分层（tunnel.closed），这里转下划线
_PROM_NAME_RE = re.compile(r"[^a-zA-Z0-9_:]")


def _series_key(name: str, labels: Dict[str, Any]) -> str:
    """把指标名与标签拼成唯一键，例如 ``tunnel.closed{reason=idle}``。"""
    if not labels:
        return name
    parts = ",".join("%s=%s" % (key, labels[key]) for key in sorted(labels))
    return "%s{%s}" % (name, parts)


def _prom_name(name: str) -> str:
    """把内部指标名转成合法的 Prometheus 指标名。"""
    cleaned = _PROM_NAME_RE.sub("_", name or "")
    cleaned = cleaned.lstrip("_")
    if not cleaned:
        return "relay_unknown"
    if cleaned[0].isdigit():
        return "relay_" + cleaned
    return cleaned


def _prom_value(value: Any) -> str:
    """把指标值转成 Prometheus 接受的数字；非数字返回空串（调用方跳过）。"""
    if isinstance(value, bool):
        return "1" if value else "0"
    if isinstance(value, int):
        return str(value)
    if isinstance(value, float):
        if math.isnan(value) or math.isinf(value):
            return ""
        return repr(value)
    try:
        number = float(value)
    except (TypeError, ValueError):
        return ""
    if math.isnan(number) or math.isinf(number):
        return ""
    return repr(number)


def _split_series(key: str) -> Tuple[str, List[Tuple[str, str]]]:
    """把 ``name{a=1,b=2}`` 拆成 (name, [(label, value), ...])。"""
    name, _, rest = key.partition("{")
    labels = []  # type: List[Tuple[str, str]]
    if rest:
        body = rest[:-1] if rest.endswith("}") else rest
        for part in body.split(","):
            label, sep, value = part.partition("=")
            if sep and label.strip():
                labels.append((label.strip(), value.strip()))
    return name, labels


def _prom_labels(labels: Iterable[Tuple[str, str]]) -> str:
    if not labels:
        return ""
    parts = []
    for label, value in labels:
        escaped = value.replace("\\", "\\\\").replace("\n", "\\n").replace('"', '\\"')
        parts.append('%s="%s"' % (_PROM_NAME_RE.sub("_", label), escaped))
    return "{%s}" % ",".join(parts)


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

    def render_prometheus(self) -> str:
        """按 Prometheus 文本格式（version=0.0.4）输出全部指标。

        计数器与瞬时值分开声明 TYPE；同名指标只声明一次。标签值做转义，
        非数字值跳过，避免一次坏数据让整个抓取失败。
        """
        snapshot = self.snapshot()
        lines = []  # type: List[str]
        declared = set()  # type: Set[str]

        def emit(series: Dict[str, Any], kind: str) -> None:
            for key in sorted(series):
                raw_name, labels = _split_series(key)
                name = _prom_name(raw_name)
                value = _prom_value(series[key])
                if value == "":
                    continue
                if name not in declared:
                    # 同名指标可能同时被当计数器与瞬时值写过，只按先出现的类型声明一次
                    lines.append("# TYPE %s %s" % (name, kind))
                    declared.add(name)
                lines.append("%s%s %s" % (name, _prom_labels(labels), value))

        emit(snapshot["counters"], "counter")
        emit(snapshot["gauges"], "gauge")
        # 运行时长是抓取时最能判断「是否刚重启」的指标，单独补一条
        lines.append("# TYPE relay_uptime_seconds gauge")
        lines.append("relay_uptime_seconds %d" % int(snapshot["uptimeSec"]))
        return "\n".join(lines) + "\n"
