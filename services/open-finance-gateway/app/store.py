"""Persistência local do gateway em SQLite (somente biblioteca padrão).

Persiste conexões e sessões de autorização. Nunca persiste credenciais
bancárias, o segredo da Pluggy nem a API key da Pluggy. O connect token é
mantido apenas enquanto a sessão está pendente e é apagado ao concluir,
expirar, falhar ou revogar.
"""

from __future__ import annotations

import json
import sqlite3
import threading
from datetime import datetime, timezone
from pathlib import Path


def utcnow() -> datetime:
    return datetime.now(timezone.utc)


def iso_z(moment: datetime) -> str:
    return moment.astimezone(timezone.utc).isoformat().replace("+00:00", "Z")


def now_iso() -> str:
    return iso_z(utcnow())


def parse_iso(value: object) -> datetime | None:
    if not isinstance(value, str) or not value.strip():
        return None
    text = value.strip()
    if text.endswith("Z"):
        text = text[:-1] + "+00:00"
    try:
        parsed = datetime.fromisoformat(text)
    except ValueError:
        return None
    if parsed.tzinfo is None:
        parsed = parsed.replace(tzinfo=timezone.utc)
    return parsed.astimezone(timezone.utc)


_CONNECTION_COLUMNS = (
    "id",
    "institution_id",
    "institution_name",
    "institution_is_sandbox",
    "provider_item_id",
    "status",
    "permissions",
    "reason",
    "expires_at",
    "created_at",
    "updated_at",
)

_SESSION_COLUMNS = (
    "id",
    "connection_id",
    "mode",
    "connector_id",
    "expected_item_id",
    "connect_token",
    "status",
    "created_at",
    "expires_at",
    "completed_at",
    "completed_item_id",
    "updated_at",
)


class Store:
    def __init__(self, database_path: str | Path) -> None:
        self._path = str(database_path)
        if self._path != ":memory:":
            Path(self._path).parent.mkdir(parents=True, exist_ok=True)
        self._lock = threading.RLock()
        self._conn = sqlite3.connect(self._path, check_same_thread=False)
        self._conn.row_factory = sqlite3.Row
        with self._lock:
            if self._path != ":memory:":
                self._conn.execute("PRAGMA journal_mode=WAL")
            self._conn.executescript(
                """
                CREATE TABLE IF NOT EXISTS connections (
                    id TEXT PRIMARY KEY,
                    institution_id TEXT NOT NULL,
                    institution_name TEXT,
                    institution_is_sandbox INTEGER NOT NULL DEFAULT 0,
                    provider_item_id TEXT,
                    status TEXT NOT NULL,
                    permissions TEXT NOT NULL DEFAULT '[]',
                    reason TEXT,
                    expires_at TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS connect_sessions (
                    id TEXT PRIMARY KEY,
                    connection_id TEXT NOT NULL REFERENCES connections(id),
                    mode TEXT NOT NULL,
                    connector_id TEXT NOT NULL,
                    expected_item_id TEXT,
                    connect_token TEXT,
                    status TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    expires_at TEXT,
                    completed_at TEXT,
                    completed_item_id TEXT,
                    updated_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_sessions_connection
                    ON connect_sessions(connection_id, created_at);
                """
            )
            self._conn.commit()

    def close(self) -> None:
        with self._lock:
            self._conn.close()

    # -- conexões ---------------------------------------------------------

    def create_connection(self, record: dict) -> dict:
        row = {column: record.get(column) for column in _CONNECTION_COLUMNS}
        row["institution_is_sandbox"] = (
            1 if row.get("institution_is_sandbox") else 0
        )
        row["permissions"] = json.dumps(record.get("permissions") or [])
        now = now_iso()
        if not row.get("created_at"):
            row["created_at"] = now
        if not row.get("updated_at"):
            row["updated_at"] = now
        placeholders = ", ".join("?" for _ in _CONNECTION_COLUMNS)
        columns = ", ".join(_CONNECTION_COLUMNS)
        with self._lock:
            self._conn.execute(
                f"INSERT INTO connections ({columns}) VALUES ({placeholders})",
                [row[column] for column in _CONNECTION_COLUMNS],
            )
            self._conn.commit()
        return self.get_connection(row["id"])  # type: ignore[return-value]

    def get_connection(self, connection_id: str) -> dict | None:
        with self._lock:
            cursor = self._conn.execute(
                "SELECT * FROM connections WHERE id = ?", (connection_id,)
            )
            row = cursor.fetchone()
        if row is None:
            return None
        data = dict(row)
        try:
            data["permissions"] = json.loads(data.get("permissions") or "[]")
        except (TypeError, ValueError):
            data["permissions"] = []
        data["institution_is_sandbox"] = bool(
            data.get("institution_is_sandbox")
        )
        return data

    def update_connection(self, connection_id: str, **fields: object) -> dict | None:
        allowed = set(_CONNECTION_COLUMNS) - {"id", "created_at"}
        updates = {k: v for k, v in fields.items() if k in allowed}
        if "permissions" in updates:
            updates["permissions"] = json.dumps(updates["permissions"] or [])
        if "institution_is_sandbox" in updates:
            updates["institution_is_sandbox"] = (
                1 if updates["institution_is_sandbox"] else 0
            )
        updates["updated_at"] = now_iso()
        assignments = ", ".join(f"{column} = ?" for column in updates)
        with self._lock:
            self._conn.execute(
                f"UPDATE connections SET {assignments} WHERE id = ?",
                [*updates.values(), connection_id],
            )
            self._conn.commit()
        return self.get_connection(connection_id)

    # -- sessões de conexão ----------------------------------------------

    def create_session(self, record: dict) -> dict:
        row = {column: record.get(column) for column in _SESSION_COLUMNS}
        now = now_iso()
        if not row.get("created_at"):
            row["created_at"] = now
        if not row.get("updated_at"):
            row["updated_at"] = now
        placeholders = ", ".join("?" for _ in _SESSION_COLUMNS)
        columns = ", ".join(_SESSION_COLUMNS)
        with self._lock:
            self._conn.execute(
                f"INSERT INTO connect_sessions ({columns}) VALUES ({placeholders})",
                [row[column] for column in _SESSION_COLUMNS],
            )
            self._conn.commit()
        return self.get_session(row["id"])  # type: ignore[return-value]

    def get_session(self, session_id: str) -> dict | None:
        with self._lock:
            cursor = self._conn.execute(
                "SELECT * FROM connect_sessions WHERE id = ?", (session_id,)
            )
            row = cursor.fetchone()
        return dict(row) if row is not None else None

    def update_session(self, session_id: str, **fields: object) -> dict | None:
        allowed = set(_SESSION_COLUMNS) - {"id", "created_at"}
        updates = {k: v for k, v in fields.items() if k in allowed}
        updates["updated_at"] = now_iso()
        assignments = ", ".join(f"{column} = ?" for column in updates)
        with self._lock:
            self._conn.execute(
                f"UPDATE connect_sessions SET {assignments} WHERE id = ?",
                [*updates.values(), session_id],
            )
            self._conn.commit()
        return self.get_session(session_id)

    def latest_pending_session(self, connection_id: str) -> dict | None:
        with self._lock:
            cursor = self._conn.execute(
                """
                SELECT * FROM connect_sessions
                WHERE connection_id = ? AND status = 'pending'
                ORDER BY created_at DESC, rowid DESC
                LIMIT 1
                """,
                (connection_id,),
            )
            row = cursor.fetchone()
        return dict(row) if row is not None else None

    def cancel_pending_sessions(self, connection_id: str) -> None:
        with self._lock:
            self._conn.execute(
                """
                UPDATE connect_sessions
                SET status = 'cancelled', connect_token = NULL, updated_at = ?
                WHERE connection_id = ? AND status = 'pending'
                """,
                (now_iso(), connection_id),
            )
            self._conn.commit()
