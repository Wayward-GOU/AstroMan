"""SQLite 存储层：orgs / devices / enroll_tickets / jobs / invites / audit。

DDL 对齐企业方案附录 D；所有 token 只存 SHA-256；审计可选哈希链。
"""

import json
import os
import sqlite3
import threading
import time
from typing import Any, Dict, List, Optional, Tuple

from . import auth

SCHEMA = """
CREATE TABLE IF NOT EXISTS orgs (
  org_id TEXT PRIMARY KEY,
  auth_hash BLOB NOT NULL,
  salt BLOB NOT NULL,
  master_name TEXT,
  status TEXT NOT NULL DEFAULT 'active',
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS devices (
  org_id TEXT NOT NULL,
  device_id TEXT NOT NULL,
  token_hash BLOB NOT NULL,
  name TEXT, labels TEXT,
  os TEXT, arch TEXT,
  cores INTEGER, mem_gb REAL, budget INTEGER,
  status TEXT NOT NULL DEFAULT 'active',
  created_at INTEGER NOT NULL,
  last_seen INTEGER,
  PRIMARY KEY (org_id, device_id)
);

CREATE TABLE IF NOT EXISTS enroll_tickets (
  ticket_id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL,
  ticket_hash BLOB NOT NULL,
  max_uses INTEGER NOT NULL DEFAULT 1,
  used INTEGER NOT NULL DEFAULT 0,
  expires_at INTEGER NOT NULL,
  revoked INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS jobs (
  job_id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL,
  job_token_hash BLOB NOT NULL,
  summary_json TEXT,
  status TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  closed_at INTEGER
);

CREATE TABLE IF NOT EXISTS invites (
  invite_id TEXT PRIMARY KEY,
  job_id TEXT NOT NULL,
  org_id TEXT NOT NULL,
  device_id TEXT NOT NULL,
  status TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL,
  responded_at INTEGER
);

CREATE TABLE IF NOT EXISTS audit (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  at INTEGER NOT NULL,
  org_id TEXT,
  device_id TEXT,
  job_id TEXT,
  kind TEXT NOT NULL,
  detail_json TEXT,
  prev_hash TEXT,
  hash TEXT
);

CREATE INDEX IF NOT EXISTS idx_devices_org ON devices(org_id);
CREATE INDEX IF NOT EXISTS idx_enroll_tickets_org ON enroll_tickets(org_id);
CREATE INDEX IF NOT EXISTS idx_jobs_org ON jobs(org_id);
CREATE INDEX IF NOT EXISTS idx_invites_job ON invites(job_id);
CREATE INDEX IF NOT EXISTS idx_invites_device ON invites(org_id, device_id);
CREATE INDEX IF NOT EXISTS idx_audit_at ON audit(at);

CREATE TABLE IF NOT EXISTS job_codes (
  code_hash BLOB PRIMARY KEY,
  job_id TEXT NOT NULL,
  org_id TEXT NOT NULL,
  max_uses INTEGER NOT NULL DEFAULT 1,
  used_count INTEGER NOT NULL DEFAULT 0,
  expires_at INTEGER NOT NULL,
  revoked INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_job_codes_job ON job_codes(job_id);
CREATE INDEX IF NOT EXISTS idx_job_codes_org ON job_codes(org_id);
"""


def now_ms() -> int:
    """毫秒时间戳。"""
    return int(time.time() * 1000)


def _text_or(value: Any, default: str) -> str:
    text = str(value).strip() if value is not None else ""
    return text or default


# 历史数据保留窗口（天）：relay 定时分批清理，避免 jobs / invites / audit 无限增长
JOB_RETENTION_DAYS = 30
INVITE_RETENTION_DAYS = 7
AUDIT_RETENTION_DAYS = 90


class Store:
    """relay 的唯一持久化入口；内部用 RLock 保护 sqlite3 连接。"""

    def __init__(self, data_dir: str):
        if not data_dir:
            raise ValueError("data_dir 不能为空")
        self.data_dir = data_dir
        os.makedirs(data_dir, exist_ok=True)
        self._lock = threading.RLock()
        db_path = os.path.join(data_dir, "relay.db")
        self._conn = sqlite3.connect(db_path, check_same_thread=False)
        self._conn.row_factory = sqlite3.Row
        self._conn.execute("PRAGMA journal_mode=WAL")
        self._conn.execute("PRAGMA synchronous=NORMAL")
        # 写事务遇到 WAL 检查点或面板读连接时等待而不是立刻抛 database is locked
        self._conn.execute("PRAGMA busy_timeout=5000")
        self._conn.executescript(SCHEMA)
        self._migrate()
        self._conn.commit()
        # 面板审计检索用独立只读连接：LIKE 全表扫描绝不能持有写锁，
        # 否则事件循环上的心跳 / 审计写入会被长时间阻塞（WAL 下读写互不阻塞）
        self._read_lock = threading.RLock()
        self._read_conn = sqlite3.connect(db_path, check_same_thread=False)
        self._read_conn.row_factory = sqlite3.Row
        self._read_conn.execute("PRAGMA busy_timeout=5000")

    def _migrate(self) -> None:
        """幂等补列：旧库升级后补齐设备运行形态与临时设备字段。"""
        columns = {
            row[1] for row in self._conn.execute("PRAGMA table_info(devices)").fetchall()
        }
        additions = [
            ("runtime", "TEXT DEFAULT 'desktop'"),
            ("trust_level", "TEXT DEFAULT 'owned'"),
            ("hardware_id", "TEXT"),
            ("node_no", "TEXT"),
            ("ephemeral", "INTEGER DEFAULT 0"),
            ("ephemeral_job", "TEXT"),
        ]
        for name, ddl in additions:
            if name not in columns:
                self._conn.execute("ALTER TABLE devices ADD COLUMN %s %s" % (name, ddl))

    def close(self) -> None:
        """关闭连接。"""
        with self._lock:
            try:
                self._conn.close()
            except sqlite3.ProgrammingError:
                pass
        with self._read_lock:
            try:
                self._read_conn.close()
            except sqlite3.ProgrammingError:
                pass

    # ---- 内部行转换 ----

    @staticmethod
    def _org_row(row: sqlite3.Row) -> dict:
        return {
            "orgId": row["org_id"],
            "authHash": row["auth_hash"],
            "salt": row["salt"],
            "masterName": row["master_name"],
            "status": row["status"],
            "createdAt": row["created_at"],
            "updatedAt": row["updated_at"],
        }

    @staticmethod
    def _ticket_row(row: sqlite3.Row) -> dict:
        return {
            "ticketId": row["ticket_id"],
            "orgId": row["org_id"],
            "maxUses": row["max_uses"],
            "used": row["used"],
            "expiresAt": row["expires_at"],
            "revoked": bool(row["revoked"]),
            "createdAt": row["created_at"],
        }

    @staticmethod
    def _device_row(row: sqlite3.Row) -> dict:
        try:
            labels = json.loads(row["labels"]) if row["labels"] else []
        except ValueError:
            labels = []
        return {
            "orgId": row["org_id"],
            "deviceId": row["device_id"],
            "name": row["name"],
            "labels": labels if isinstance(labels, list) else [],
            "os": row["os"],
            "arch": row["arch"],
            "cores": row["cores"],
            "memGb": row["mem_gb"],
            "budget": row["budget"],
            "status": row["status"],
            "ephemeral": bool(row["ephemeral"]),
            "ephemeralJob": row["ephemeral_job"],
            "createdAt": row["created_at"],
            "lastSeen": row["last_seen"],
        }

    @staticmethod
    def _job_row(row: sqlite3.Row) -> dict:
        try:
            summary = json.loads(row["summary_json"]) if row["summary_json"] else {}
        except ValueError:
            summary = {}
        return {
            "jobId": row["job_id"],
            "orgId": row["org_id"],
            "summary": summary if isinstance(summary, dict) else {},
            "status": row["status"],
            "createdAt": row["created_at"],
            "closedAt": row["closed_at"],
        }

    @staticmethod
    def _invite_row(row: sqlite3.Row) -> dict:
        return {
            "inviteId": row["invite_id"],
            "jobId": row["job_id"],
            "orgId": row["org_id"],
            "deviceId": row["device_id"],
            "status": row["status"],
            "createdAt": row["created_at"],
            "expiresAt": row["expires_at"],
            "respondedAt": row["responded_at"],
        }

    @staticmethod
    def _audit_row(row: sqlite3.Row) -> dict:
        try:
            detail = json.loads(row["detail_json"]) if row["detail_json"] else None
        except ValueError:
            detail = None
        return {
            "id": row["id"],
            "at": row["at"],
            "orgId": row["org_id"],
            "deviceId": row["device_id"],
            "jobId": row["job_id"],
            "kind": row["kind"],
            "detail": detail,
            "prevHash": row["prev_hash"],
            "hash": row["hash"],
        }

    # ---- 组织 ----

    def upsert_org(self, org_id: str, auth_hash: bytes, salt: bytes, master_name: str) -> None:
        """创建或覆盖组织记录（用于首次注册）。"""
        at = now_ms()
        with self._lock:
            self._conn.execute(
                "INSERT INTO orgs (org_id, auth_hash, salt, master_name, status, created_at, updated_at)"
                " VALUES (?, ?, ?, ?, 'active', ?, ?)"
                " ON CONFLICT(org_id) DO UPDATE SET auth_hash=excluded.auth_hash, salt=excluded.salt,"
                " master_name=excluded.master_name, updated_at=excluded.updated_at",
                (org_id, bytes(auth_hash), bytes(salt), master_name, at, at),
            )
            self._conn.commit()

    def get_org(self, org_id: str) -> Optional[dict]:
        with self._lock:
            row = self._conn.execute("SELECT * FROM orgs WHERE org_id = ?", (org_id,)).fetchone()
        return self._org_row(row) if row else None

    def set_org_status(self, org_id: str, status: str) -> None:
        with self._lock:
            self._conn.execute(
                "UPDATE orgs SET status = ?, updated_at = ? WHERE org_id = ?", (status, now_ms(), org_id)
            )
            self._conn.commit()

    def update_org_auth(self, org_id: str, auth_hash: bytes, salt: bytes) -> None:
        with self._lock:
            self._conn.execute(
                "UPDATE orgs SET auth_hash = ?, salt = ?, updated_at = ? WHERE org_id = ?",
                (bytes(auth_hash), bytes(salt), now_ms(), org_id),
            )
            self._conn.commit()

    def list_orgs(self) -> List[dict]:
        with self._lock:
            rows = self._conn.execute("SELECT * FROM orgs ORDER BY created_at DESC").fetchall()
        return [self._org_row(row) for row in rows]

    # ---- 登记票据 ----

    def create_tickets(self, org_id: str, count: int, ttl_sec: int, max_uses: int) -> List[dict]:
        """批量生成登记票据；返回含明文 ticket 的列表（明文只出现这一次）。"""
        if count < 1:
            raise ValueError("count 必须 >= 1")
        at = now_ms()
        expires_at = at + int(ttl_sec) * 1000
        tickets = []  # type: List[dict]
        with self._lock:
            for _ in range(int(count)):
                ticket_id = "tk-%s" % auth.new_token(8).replace("-", "").replace("_", "")[:16]
                secret = auth.new_token(32)
                token = "%s.%s" % (ticket_id, secret)
                self._conn.execute(
                    "INSERT INTO enroll_tickets"
                    " (ticket_id, org_id, ticket_hash, max_uses, used, expires_at, revoked, created_at)"
                    " VALUES (?, ?, ?, ?, 0, ?, 0, ?)",
                    (ticket_id, org_id, auth.token_hash(token), max(1, int(max_uses)), expires_at, at),
                )
                tickets.append(
                    {
                        "ticketId": ticket_id,
                        "orgId": org_id,
                        "ticket": token,
                        "expiresAt": expires_at,
                        "maxUses": max(1, int(max_uses)),
                        "used": 0,
                        "createdAt": at,
                    }
                )
            self._conn.commit()
        return tickets

    def list_tickets(self, org_id: str) -> List[dict]:
        with self._lock:
            rows = self._conn.execute(
                "SELECT * FROM enroll_tickets WHERE org_id = ? ORDER BY created_at DESC", (org_id,)
            ).fetchall()
        return [self._ticket_row(row) for row in rows]

    def consume_ticket(self, ticket_id: str, org_id: str) -> dict:
        """按 ticketId 占用一次额度（不校验明文）；非法时抛 ValueError。"""
        with self._lock:
            row = self._conn.execute(
                "SELECT * FROM enroll_tickets WHERE ticket_id = ? AND org_id = ?", (ticket_id, org_id)
            ).fetchone()
            if row is None:
                raise ValueError("ticket_not_found")
            self._consume_locked(row)
            self._conn.execute(
                "UPDATE enroll_tickets SET used = used + 1 WHERE ticket_id = ?", (ticket_id,)
            )
            self._conn.commit()
            record = self._ticket_row(row)
        record["used"] = record["used"] + 1
        return record

    def consume_ticket_token(self, org_id: str, token: str) -> dict:
        """按明文票据（"ticketId.secret"）占用一次额度并校验哈希。"""
        text = str(token or "").strip()
        ticket_id, _, secret = text.partition(".")
        if not ticket_id or not secret:
            raise ValueError("ticket_invalid")
        with self._lock:
            row = self._conn.execute(
                "SELECT * FROM enroll_tickets WHERE ticket_id = ? AND org_id = ?", (ticket_id, org_id)
            ).fetchone()
            if row is None:
                raise ValueError("ticket_invalid")
            if not auth.constant_time_eq(bytes(row["ticket_hash"]), auth.token_hash(text)):
                raise ValueError("ticket_invalid")
            self._consume_locked(row)
            self._conn.execute(
                "UPDATE enroll_tickets SET used = used + 1 WHERE ticket_id = ?", (ticket_id,)
            )
            self._conn.commit()
            record = self._ticket_row(row)
        record["used"] = record["used"] + 1
        return record

    @staticmethod
    def _consume_locked(row: sqlite3.Row) -> None:
        """在校验锁内检查票据状态（调用方需持有 self._lock）。"""
        if row["revoked"]:
            raise ValueError("ticket_revoked")
        if row["expires_at"] <= now_ms():
            raise ValueError("ticket_expired")
        if row["used"] >= row["max_uses"]:
            raise ValueError("ticket_exhausted")

    def revoke_ticket(self, ticket_id: str, org_id: str) -> None:
        with self._lock:
            cursor = self._conn.execute(
                "UPDATE enroll_tickets SET revoked = 1 WHERE ticket_id = ? AND org_id = ?",
                (ticket_id, org_id),
            )
            self._conn.commit()
            if cursor.rowcount == 0:
                raise ValueError("ticket_not_found")

    def revoke_ticket_any(self, ticket_id: str) -> str:
        """按 ticketId 吊销票据（跨组织查找），返回所属 orgId。

        面板只有 ticketId 没有组织上下文，这里一次查询即可定位；不存在抛 ValueError。
        """
        with self._lock:
            row = self._conn.execute(
                "SELECT org_id FROM enroll_tickets WHERE ticket_id = ?", (ticket_id,)
            ).fetchone()
            if row is None:
                raise ValueError("ticket_not_found")
            self._conn.execute(
                "UPDATE enroll_tickets SET revoked = 1 WHERE ticket_id = ?", (ticket_id,)
            )
            self._conn.commit()
            return str(row["org_id"])

    # ---- 设备 ----

    def upsert_device(
        self,
        org_id: str,
        device_id: str,
        token_hash: bytes,
        name: str,
        labels: List[str],
        os_name: str,
        arch: str,
        cores: int,
        mem_gb: float,
        budget: int,
        runtime: str = "desktop",
        trust_level: str = "owned",
        hardware_id: str = "",
        node_no: str = "",
        ephemeral: int = 0,
        ephemeral_job: str = "",
    ) -> None:
        at = now_ms()
        labels_json = json.dumps(list(labels or []), ensure_ascii=False)
        with self._lock:
            self._conn.execute(
                "INSERT INTO devices"
                " (org_id, device_id, token_hash, name, labels, os, arch, cores, mem_gb, budget,"
                "  status, created_at, last_seen, runtime, trust_level, hardware_id, node_no,"
                "  ephemeral, ephemeral_job)"
                " VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'active', ?, ?, ?, ?, ?, ?, ?, ?)"
                " ON CONFLICT(org_id, device_id) DO UPDATE SET"
                "  token_hash=excluded.token_hash, name=excluded.name, labels=excluded.labels,"
                "  os=excluded.os, arch=excluded.arch, cores=excluded.cores, mem_gb=excluded.mem_gb,"
                "  budget=excluded.budget, status='active', last_seen=excluded.last_seen,"
                "  runtime=excluded.runtime, trust_level=excluded.trust_level,"
                "  hardware_id=excluded.hardware_id, node_no=excluded.node_no,"
                "  ephemeral=excluded.ephemeral, ephemeral_job=excluded.ephemeral_job",
                (
                    org_id,
                    device_id,
                    bytes(token_hash),
                    name,
                    labels_json,
                    os_name,
                    arch,
                    int(cores or 0),
                    float(mem_gb or 0.0),
                    int(budget or 0),
                    at,
                    at,
                    _text_or(runtime, "desktop"),
                    _text_or(trust_level, "owned"),
                    _text_or(hardware_id, ""),
                    _text_or(node_no, ""),
                    int(ephemeral or 0),
                    _text_or(ephemeral_job, ""),
                ),
            )
            self._conn.commit()

    # ---- 一次性任务码 / 临时设备 ----

    def create_job_code(
        self,
        job_id: str,
        org_id: str,
        code_hash: bytes,
        expires_at: int,
        max_uses: int = 1,
    ) -> None:
        with self._lock:
            self._conn.execute(
                "INSERT INTO job_codes"
                " (code_hash, job_id, org_id, max_uses, used_count, expires_at, revoked, created_at)"
                " VALUES (?, ?, ?, ?, 0, ?, 0, ?)",
                (bytes(code_hash), job_id, org_id, int(max_uses), int(expires_at), now_ms()),
            )
            self._conn.commit()

    def find_job_code(self, code_hash: bytes) -> Optional[dict]:
        with self._lock:
            row = self._conn.execute(
                "SELECT * FROM job_codes WHERE code_hash = ?", (bytes(code_hash),)
            ).fetchone()
        if row is None:
            return None
        return {
            "jobId": row["job_id"],
            "orgId": row["org_id"],
            "maxUses": row["max_uses"],
            "usedCount": row["used_count"],
            "expiresAt": row["expires_at"],
            "revoked": bool(row["revoked"]),
            "createdAt": row["created_at"],
        }

    def consume_job_code(self, code_hash: bytes, now: Optional[int] = None) -> Optional[dict]:
        """原子消耗一次任务码；已撤销 / 过期 / 用尽返回 None。"""
        at = int(now if now is not None else now_ms())
        with self._lock:
            cursor = self._conn.execute(
                "UPDATE job_codes SET used_count = used_count + 1"
                " WHERE code_hash = ? AND revoked = 0 AND expires_at > ? AND used_count < max_uses",
                (bytes(code_hash), at),
            )
            if cursor.rowcount <= 0:
                self._conn.rollback()
                return None
            row = self._conn.execute(
                "SELECT * FROM job_codes WHERE code_hash = ?", (bytes(code_hash),)
            ).fetchone()
            self._conn.commit()
        if row is None:
            return None
        return {
            "jobId": row["job_id"],
            "orgId": row["org_id"],
            "maxUses": row["max_uses"],
            "usedCount": row["used_count"],
            "expiresAt": row["expires_at"],
            "revoked": bool(row["revoked"]),
        }

    def revoke_job_codes(self, job_id: str, code_hash: Optional[bytes] = None) -> int:
        with self._lock:
            if code_hash is None:
                cursor = self._conn.execute(
                    "UPDATE job_codes SET revoked = 1 WHERE job_id = ? AND revoked = 0",
                    (job_id,),
                )
            else:
                cursor = self._conn.execute(
                    "UPDATE job_codes SET revoked = 1 WHERE job_id = ? AND code_hash = ? AND revoked = 0",
                    (job_id, bytes(code_hash)),
                )
            self._conn.commit()
            return int(cursor.rowcount or 0)

    def cleanup_ephemeral_devices(self, job_id: str) -> List[str]:
        """任务结束时清理该任务签发的临时设备，返回被清理的设备号。"""
        with self._lock:
            rows = self._conn.execute(
                "SELECT device_id FROM devices WHERE ephemeral = 1 AND ephemeral_job = ?",
                (job_id,),
            ).fetchall()
            device_ids = [row["device_id"] for row in rows]
            self._conn.execute(
                "DELETE FROM devices WHERE ephemeral = 1 AND ephemeral_job = ?", (job_id,)
            )
            self._conn.execute("DELETE FROM job_codes WHERE job_id = ?", (job_id,))
            self._conn.commit()
        return device_ids

    def delete_ephemeral_device(self, org_id: str, device_id: str, job_id: str) -> None:
        """回滚任务码认领时创建的临时设备（只删本任务签发的临时设备）。"""
        with self._lock:
            self._conn.execute(
                "DELETE FROM devices WHERE org_id = ? AND device_id = ?"
                " AND ephemeral = 1 AND ephemeral_job = ?",
                (org_id, device_id, job_id),
            )
            self._conn.commit()

    def restore_job_code(self, code_hash: bytes) -> None:
        """隧道签发失败时回滚一次任务码消耗，避免用户被迫重新生成任务码。"""
        with self._lock:
            self._conn.execute(
                "UPDATE job_codes SET used_count = CASE"
                " WHEN used_count > 0 THEN used_count - 1 ELSE 0 END"
                " WHERE code_hash = ?",
                (bytes(code_hash),),
            )
            self._conn.commit()

    def get_device(self, org_id: str, device_id: str) -> Optional[dict]:
        with self._lock:
            row = self._conn.execute(
                "SELECT * FROM devices WHERE org_id = ? AND device_id = ?", (org_id, device_id)
            ).fetchone()
        return self._device_row(row) if row else None

    def find_device_by_token(self, token_hash: bytes) -> Optional[dict]:
        """按设备 token 的 SHA-256 查设备（跨组织唯一由 token 随机性保证）。"""
        with self._lock:
            row = self._conn.execute(
                "SELECT * FROM devices WHERE token_hash = ?", (bytes(token_hash),)
            ).fetchone()
        return self._device_row(row) if row else None

    def set_device_status(self, org_id: str, device_id: str, status: str) -> None:
        with self._lock:
            self._conn.execute(
                "UPDATE devices SET status = ? WHERE org_id = ? AND device_id = ?",
                (status, org_id, device_id),
            )
            self._conn.commit()

    def touch_device(self, org_id: str, device_id: str, ts: Optional[int] = None) -> None:
        """刷新设备最近心跳时间（心跳限频落库时使用）。"""
        with self._lock:
            self._conn.execute(
                "UPDATE devices SET last_seen = ? WHERE org_id = ? AND device_id = ?",
                (int(ts if ts is not None else now_ms()), org_id, device_id),
            )
            self._conn.commit()

    def list_devices(self, org_id: str) -> List[dict]:
        with self._lock:
            rows = self._conn.execute(
                "SELECT * FROM devices WHERE org_id = ? ORDER BY COALESCE(last_seen, 0) DESC", (org_id,)
            ).fetchall()
        return [self._device_row(row) for row in rows]

    # ---- 任务 ----

    def create_job(self, job_id: str, org_id: str, token_hash: bytes, summary: dict) -> None:
        with self._lock:
            self._conn.execute(
                "INSERT INTO jobs (job_id, org_id, job_token_hash, summary_json, status, created_at)"
                " VALUES (?, ?, ?, ?, 'open', ?)",
                (
                    job_id,
                    org_id,
                    bytes(token_hash),
                    json.dumps(summary or {}, ensure_ascii=False),
                    now_ms(),
                ),
            )
            self._conn.commit()

    def get_job(self, job_id: str) -> Optional[dict]:
        with self._lock:
            row = self._conn.execute("SELECT * FROM jobs WHERE job_id = ?", (job_id,)).fetchone()
        return self._job_row(row) if row else None

    def close_job(self, job_id: str) -> None:
        with self._lock:
            self._conn.execute(
                "UPDATE jobs SET status = 'closed', closed_at = ? WHERE job_id = ? AND status != 'closed'",
                (now_ms(), job_id),
            )
            self._conn.commit()

    def count_open_jobs(self, org_id: str) -> int:
        with self._lock:
            row = self._conn.execute(
                "SELECT COUNT(1) AS n FROM jobs WHERE org_id = ? AND status = 'open'", (org_id,)
            ).fetchone()
        return int(row["n"]) if row else 0

    def expire_open_jobs(self, before_ms: int, limit: int = 200) -> List[dict]:
        """把创建时间早于阈值的 open 任务置为 closed，返回被关闭的任务。"""
        with self._lock:
            rows = self._conn.execute(
                "SELECT job_id, org_id FROM jobs"
                " WHERE status = 'open' AND created_at < ?"
                " ORDER BY created_at LIMIT ?",
                (int(before_ms), int(limit)),
            ).fetchall()
            if not rows:
                return []
            ids = [row["job_id"] for row in rows]
            placeholders = ",".join("?" for _ in ids)
            self._conn.execute(
                "UPDATE jobs SET status = 'closed', closed_at = ?"
                " WHERE status = 'open' AND job_id IN (%s)" % placeholders,
                [now_ms()] + ids,
            )
            self._conn.commit()
        return [{"jobId": row["job_id"], "orgId": row["org_id"]} for row in rows]

    def close_org_open_jobs(self, org_id: str) -> List[dict]:
        """关闭某组织全部 open 任务（主控长时间离线时回收配额）。"""
        with self._lock:
            rows = self._conn.execute(
                "SELECT job_id FROM jobs WHERE org_id = ? AND status = 'open'", (org_id,)
            ).fetchall()
            if not rows:
                return []
            ids = [row["job_id"] for row in rows]
            placeholders = ",".join("?" for _ in ids)
            self._conn.execute(
                "UPDATE jobs SET status = 'closed', closed_at = ?"
                " WHERE status = 'open' AND job_id IN (%s)" % placeholders,
                [now_ms()] + ids,
            )
            self._conn.commit()
        return [{"jobId": job_id, "orgId": org_id} for job_id in ids]

    def count_jobs_since(self, org_id: str, since_ms: int) -> int:
        with self._lock:
            row = self._conn.execute(
                "SELECT COUNT(1) AS n FROM jobs WHERE org_id = ? AND created_at >= ?", (org_id, int(since_ms))
            ).fetchone()
        return int(row["n"]) if row else 0

    def list_jobs(self, org_id: Optional[str] = None, limit: int = 200) -> List[dict]:
        with self._lock:
            if org_id:
                rows = self._conn.execute(
                    "SELECT * FROM jobs WHERE org_id = ? ORDER BY created_at DESC LIMIT ?",
                    (org_id, int(limit)),
                ).fetchall()
            else:
                rows = self._conn.execute(
                    "SELECT * FROM jobs ORDER BY created_at DESC LIMIT ?", (int(limit),)
                ).fetchall()
        return [self._job_row(row) for row in rows]

    # ---- 邀请 ----

    def create_invite(
        self, invite_id: str, job_id: str, org_id: str, device_id: str, expires_at: int
    ) -> None:
        with self._lock:
            self._conn.execute(
                "INSERT INTO invites (invite_id, job_id, org_id, device_id, status, created_at, expires_at)"
                " VALUES (?, ?, ?, ?, 'pending', ?, ?)",
                (invite_id, job_id, org_id, device_id, now_ms(), int(expires_at)),
            )
            self._conn.commit()

    def get_invite(self, invite_id: str) -> Optional[dict]:
        with self._lock:
            row = self._conn.execute("SELECT * FROM invites WHERE invite_id = ?", (invite_id,)).fetchone()
        return self._invite_row(row) if row else None

    def update_invite(self, invite_id: str, status: str) -> None:
        with self._lock:
            self._conn.execute(
                "UPDATE invites SET status = ?, responded_at = ? WHERE invite_id = ?",
                (status, now_ms(), invite_id),
            )
            self._conn.commit()

    def list_invites(self, job_id: str) -> List[dict]:
        with self._lock:
            rows = self._conn.execute(
                "SELECT * FROM invites WHERE job_id = ? ORDER BY created_at ASC", (job_id,)
            ).fetchall()
        return [self._invite_row(row) for row in rows]

    def invite_counts(self) -> List[dict]:
        """按任务聚合邀请状态计数，供面板任务页展示。"""
        with self._lock:
            rows = self._conn.execute(
                "SELECT job_id, status, COUNT(1) AS total FROM invites GROUP BY job_id, status"
            ).fetchall()
        grouped = {}  # type: Dict[str, dict]
        for row in rows:
            job_id = row["job_id"]
            item = grouped.setdefault(
                job_id,
                {"jobId": job_id, "pending": 0, "accepted": 0, "rejected": 0,
                 "cancelled": 0, "timeout": 0, "total": 0},
            )
            count = int(row["total"])
            status = str(row["status"])
            if status in item:
                item[status] = count
            item["total"] += count
        return list(grouped.values())

    def pending_invite_for_device(self, org_id: str, device_id: str) -> Optional[dict]:
        with self._lock:
            row = self._conn.execute(
                "SELECT * FROM invites WHERE org_id = ? AND device_id = ? AND status = 'pending'"
                " ORDER BY created_at DESC LIMIT 1",
                (org_id, device_id),
            ).fetchone()
        return self._invite_row(row) if row else None

    def count_invites_since(self, org_id: str, since_ms: int) -> int:
        """统计组织在指定时间之后创建的邀请数（含已结束），用于频率限制。"""
        with self._lock:
            row = self._conn.execute(
                "SELECT COUNT(*) AS total FROM invites WHERE org_id = ? AND created_at >= ?",
                (org_id, int(since_ms)),
            ).fetchone()
        return int(row["total"]) if row else 0

    def count_device_invites_since(self, org_id: str, device_id: str, since_ms: int) -> int:
        """统计单台设备在指定时间之后收到的邀请数，用于设备级冷却。"""
        with self._lock:
            row = self._conn.execute(
                "SELECT COUNT(*) AS total FROM invites"
                " WHERE org_id = ? AND device_id = ? AND created_at >= ?",
                (org_id, device_id, int(since_ms)),
            ).fetchone()
        return int(row["total"]) if row else 0

    def cancel_pending_invites(self) -> List[dict]:
        """取消全部 pending 邀请（relay 重启后旧邀请已无意义）。"""
        with self._lock:
            rows = self._conn.execute(
                "SELECT invite_id, org_id, device_id, job_id FROM invites WHERE status = 'pending'"
            ).fetchall()
            if not rows:
                return []
            self._conn.execute(
                "UPDATE invites SET status = 'cancelled', responded_at = ? WHERE status = 'pending'",
                (now_ms(),),
            )
            self._conn.commit()
        return [
            {
                "inviteId": row["invite_id"],
                "orgId": row["org_id"],
                "deviceId": row["device_id"],
                "jobId": row["job_id"],
            }
            for row in rows
        ]

    def expire_invites(self, at_ms: Optional[int] = None) -> List[dict]:
        """把所有超过 expires_at 的 pending 邀请置为 timeout，返回原记录。"""
        at = int(at_ms if at_ms is not None else now_ms())
        expired = []  # type: List[dict]
        with self._lock:
            rows = self._conn.execute(
                "SELECT * FROM invites WHERE status = 'pending' AND expires_at <= ?", (at,)
            ).fetchall()
            for row in rows:
                self._conn.execute(
                    "UPDATE invites SET status = 'timeout', responded_at = ? WHERE invite_id = ?",
                    (at, row["invite_id"]),
                )
                record = self._invite_row(row)
                record["status"] = "timeout"
                record["respondedAt"] = at
                expired.append(record)
            self._conn.commit()
        return expired

    # ---- 审计 ----

    def audit(
        self,
        kind: str,
        org_id: Optional[str] = None,
        device_id: Optional[str] = None,
        job_id: Optional[str] = None,
        detail: Optional[dict] = None,
    ) -> None:
        """只追加审计；带简单哈希链（prev_hash + 内容 的 SHA-256）。"""
        with self._lock:
            at = now_ms()
            row = self._conn.execute("SELECT hash FROM audit ORDER BY id DESC LIMIT 1").fetchone()
            prev_hash = (row["hash"] if row and row["hash"] else "")
            detail_json = json.dumps(detail, ensure_ascii=False, sort_keys=True) if detail else None
            body = json.dumps(
                {
                    "at": at,
                    "kind": kind,
                    "orgId": org_id,
                    "deviceId": device_id,
                    "jobId": job_id,
                    "detail": detail,
                },
                ensure_ascii=False,
                sort_keys=True,
                separators=(",", ":"),
            )
            digest = auth.sha256_hex((prev_hash + body).encode("utf-8"))
            self._conn.execute(
                "INSERT INTO audit (at, org_id, device_id, job_id, kind, detail_json, prev_hash, hash)"
                " VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
                (at, org_id, device_id, job_id, kind, detail_json, prev_hash, digest),
            )
            self._conn.commit()

    def list_audit(self, limit: int = 200) -> List[dict]:
        with self._lock:
            rows = self._conn.execute(
                "SELECT * FROM audit ORDER BY id DESC LIMIT ?", (int(limit),)
            ).fetchall()
        return [self._audit_row(row) for row in rows]

    def query_audit(
        self,
        limit: int = 200,
        before_id: Optional[int] = None,
        kind: Optional[str] = None,
        org_id: Optional[str] = None,
        device_id: Optional[str] = None,
        job_id: Optional[str] = None,
        since_ms: Optional[int] = None,
        until_ms: Optional[int] = None,
        keyword: Optional[str] = None,
    ) -> Tuple[List[dict], Optional[int]]:
        """游标分页检索审计，返回 (最新在前的一页, 下一页游标)。

        分页用 ``id < before_id`` 而不是 OFFSET：审计只追加，游标翻页不会因为
        新事件写入而重复或漏行。多取一条用来判断是否还有更早的记录。
        """
        limit = max(1, min(1000, int(limit)))
        clauses = []  # type: List[str]
        args = []  # type: List[Any]
        if before_id is not None:
            clauses.append("id < ?")
            args.append(int(before_id))
        if kind:
            clauses.append("kind = ?")
            args.append(kind)
        if org_id:
            clauses.append("org_id = ?")
            args.append(org_id)
        if device_id:
            clauses.append("device_id = ?")
            args.append(device_id)
        if job_id:
            clauses.append("job_id = ?")
            args.append(job_id)
        if since_ms is not None:
            clauses.append("at >= ?")
            args.append(int(since_ms))
        if until_ms is not None:
            clauses.append("at <= ?")
            args.append(int(until_ms))
        if keyword:
            escaped = (
                keyword.replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_")
            )
            like = "%" + escaped + "%"
            clauses.append(
                "(kind LIKE ? ESCAPE '\\' OR org_id LIKE ? ESCAPE '\\'"
                " OR device_id LIKE ? ESCAPE '\\' OR job_id LIKE ? ESCAPE '\\'"
                " OR detail_json LIKE ? ESCAPE '\\')"
            )
            args.extend([like] * 5)
        where = (" WHERE " + " AND ".join(clauses)) if clauses else ""
        # 用只读连接：关键字 LIKE 会扫全表，不能占住写路径的 RLock
        with self._read_lock:
            rows = self._read_conn.execute(
                "SELECT * FROM audit%s ORDER BY id DESC LIMIT ?" % where,
                tuple(args) + (limit + 1,),
            ).fetchall()
        items = [self._audit_row(row) for row in rows[:limit]]
        next_before = items[-1]["id"] if len(rows) > limit and items else None
        return items, next_before

    def purge_expired(
        self,
        jobs_before_ms: Optional[int] = None,
        invites_before_ms: Optional[int] = None,
        audit_before_ms: Optional[int] = None,
        limit: int = 500,
    ) -> Dict[str, int]:
        """分批清理过期历史行，返回本次删除数量。

        - jobs：只删已 closed 且创建时间早于阈值的任务（open 任务交给 TTL 流程）；
        - invites：只删已结束（非 pending）且创建时间早于阈值的邀请；
        - audit：删 at 早于阈值的审计。哈希链只保证保留窗口内连续，
          窗口前最早一条的 prev_hash 指向已删除行，校验应从当前最早一条起算。

        每类单次最多删 ``limit`` 行，避免长事务把事件循环上的写入卡住。
        """
        removed = {"jobs": 0, "invites": 0, "audit": 0}  # type: Dict[str, int]
        limit = max(1, int(limit))
        with self._lock:
            if jobs_before_ms is not None:
                cursor = self._conn.execute(
                    "DELETE FROM jobs WHERE job_id IN ("
                    " SELECT job_id FROM jobs WHERE status = 'closed' AND created_at < ?"
                    " ORDER BY created_at LIMIT ?)",
                    (int(jobs_before_ms), limit),
                )
                removed["jobs"] = max(0, cursor.rowcount)
            if invites_before_ms is not None:
                cursor = self._conn.execute(
                    "DELETE FROM invites WHERE invite_id IN ("
                    " SELECT invite_id FROM invites"
                    " WHERE status != 'pending' AND created_at < ?"
                    " ORDER BY created_at LIMIT ?)",
                    (int(invites_before_ms), limit),
                )
                removed["invites"] = max(0, cursor.rowcount)
            if audit_before_ms is not None:
                cursor = self._conn.execute(
                    "DELETE FROM audit WHERE id IN ("
                    " SELECT id FROM audit WHERE at < ? ORDER BY id LIMIT ?)",
                    (int(audit_before_ms), limit),
                )
                removed["audit"] = max(0, cursor.rowcount)
            if any(removed.values()):
                self._conn.commit()
        return removed
