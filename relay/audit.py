"""审计日志：包装 ``Store.audit`` / ``Store.list_audit``，可选哈希链。

哈希链是否生效由 store 决定：若 ``store.audit`` 接受 ``prev_hash`` 与
``hash`` 两个关键字参数，则本模块逐条维护链；否则退化为普通审计写入，
不改变任何调用方代码。
"""

from __future__ import annotations

import hashlib
import inspect
import json
import logging
import threading
from typing import Any, List, Optional

_LOG = logging.getLogger(__name__)


class AuditLog:
    def __init__(self, store: Any) -> None:
        self._store = store
        self._lock = threading.Lock()
        self._prev_hash: Optional[str] = None
        self._chain = self._detect_chain_support()

    # ------------------------------------------------------------------ 内部

    def _detect_chain_support(self) -> bool:
        """探测 store.audit 是否支持哈希链参数。"""
        audit_fn = getattr(self._store, "audit", None)
        if not callable(audit_fn):
            return False
        try:
            params = inspect.signature(audit_fn).parameters
        except (TypeError, ValueError):
            return False
        if "prev_hash" in params and "hash" in params:
            return True
        return any(param.kind is inspect.Parameter.VAR_KEYWORD for param in params.values())

    @staticmethod
    def _dump(detail: Optional[dict]) -> str:
        """把 detail 规范化为稳定字符串，供哈希链计算使用。"""
        if detail is None:
            return ""
        try:
            return json.dumps(detail, ensure_ascii=False, sort_keys=True, default=str)
        except (TypeError, ValueError):
            return str(detail)

    @staticmethod
    def _hash(
        prev_hash: Optional[str],
        kind: str,
        org_id: Optional[str],
        device_id: Optional[str],
        job_id: Optional[str],
        detail_json: str,
    ) -> str:
        material = "\x1f".join(
            [
                prev_hash or "",
                kind or "",
                org_id or "",
                device_id or "",
                job_id or "",
                detail_json,
            ]
        )
        return hashlib.sha256(material.encode("utf-8")).hexdigest()

    # ------------------------------------------------------------------ 对外

    def write(
        self,
        kind: str,
        org_id: Optional[str] = None,
        device_id: Optional[str] = None,
        job_id: Optional[str] = None,
        detail: Optional[dict] = None,
    ) -> None:
        """写入一条审计。store 不可用或调用失败时只记录日志，不向上抛。"""
        audit_fn = getattr(self._store, "audit", None)
        if not callable(audit_fn):
            return
        detail_json = self._dump(detail)
        with self._lock:
            if self._chain:
                prev_hash = self._prev_hash
                record_hash = self._hash(
                    prev_hash, kind, org_id, device_id, job_id, detail_json
                )
                try:
                    audit_fn(
                        kind,
                        org_id=org_id,
                        device_id=device_id,
                        job_id=job_id,
                        detail=detail,
                        prev_hash=prev_hash,
                        hash=record_hash,
                    )
                    self._prev_hash = record_hash
                    return
                except TypeError:
                    # store 实际不支持链式参数：降级为普通审计
                    self._chain = False
                except Exception as exc:  # 审计失败不应影响主流程
                    _LOG.warning("审计写入失败(kind=%s): %s", kind, exc)
                    return
            try:
                audit_fn(
                    kind,
                    org_id=org_id,
                    device_id=device_id,
                    job_id=job_id,
                    detail=detail,
                )
            except TypeError:
                # 兼容只接受位置参数的实现
                try:
                    audit_fn(kind, org_id, device_id, job_id, detail)
                except Exception as exc:
                    _LOG.warning("审计写入失败(kind=%s): %s", kind, exc)
            except Exception as exc:
                _LOG.warning("审计写入失败(kind=%s): %s", kind, exc)

    def list(self, limit: int = 200) -> List[dict]:
        """读取最近审计记录；store 不支持时返回空列表。"""
        list_fn = getattr(self._store, "list_audit", None)
        if not callable(list_fn):
            return []
        try:
            rows = list_fn(limit)
        except TypeError:
            try:
                rows = list_fn()
            except Exception as exc:
                _LOG.warning("审计读取失败: %s", exc)
                return []
        except Exception as exc:
            _LOG.warning("审计读取失败: %s", exc)
            return []
        return list(rows or [])
