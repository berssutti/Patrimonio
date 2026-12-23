"""Configuração do gateway a partir de variáveis de ambiente.

Segredos (``PLUGGY_CLIENT_SECRET`` e o token do gateway) vivem apenas no
ambiente do servidor. Nada aqui é persistido nem devolvido em respostas.
"""

from __future__ import annotations

import os
from dataclasses import dataclass
from pathlib import Path

_SERVICE_DIR = Path(__file__).resolve().parent.parent
DEFAULT_DATABASE_PATH = _SERVICE_DIR / "data" / "gateway.db"
DEFAULT_PLUGGY_BASE_URL = "https://api.pluggy.ai"
DEFAULT_PUBLIC_BASE_URL = "http://127.0.0.1:8787"


def _env_str(env: dict, names: tuple[str, ...], default: str) -> str:
    for name in names:
        value = env.get(name)
        if value is not None and str(value).strip() != "":
            return str(value).strip()
    return default


def _env_int(env: dict, name: str, default: int) -> int:
    raw = env.get(name)
    if raw is None or str(raw).strip() == "":
        return default
    try:
        return int(str(raw).strip())
    except ValueError:
        return default


def _env_float(env: dict, name: str, default: float) -> float:
    raw = env.get(name)
    if raw is None or str(raw).strip() == "":
        return default
    try:
        return float(str(raw).strip())
    except ValueError:
        return default


@dataclass(frozen=True)
class Settings:
    pluggy_client_id: str = ""
    pluggy_client_secret: str = ""
    pluggy_base_url: str = DEFAULT_PLUGGY_BASE_URL
    gateway_token: str = ""
    public_base_url: str = DEFAULT_PUBLIC_BASE_URL
    database_path: Path = DEFAULT_DATABASE_PATH
    http_timeout_seconds: float = 20.0
    # Fase 8B (8.4): teto da resposta lida do provedor (bytes).
    max_response_bytes: int = 8 * 1024 * 1024
    max_pages: int = 100
    connect_session_ttl_minutes: int = 30
    sync_window_days: int = 365

    def __post_init__(self) -> None:
        object.__setattr__(
            self, "pluggy_base_url", (self.pluggy_base_url or "").rstrip("/")
        )
        object.__setattr__(
            self, "public_base_url", (self.public_base_url or "").rstrip("/")
        )
        object.__setattr__(self, "database_path", Path(self.database_path))

    @property
    def pluggy_configured(self) -> bool:
        return bool(self.pluggy_client_id and self.pluggy_client_secret)

    @classmethod
    def from_env(cls, env: dict | None = None) -> "Settings":
        source = os.environ if env is None else env
        db_raw = _env_str(
            source,
            ("GATEWAY_DB_PATH", "OPEN_FINANCE_GATEWAY_DB", "DATABASE_PATH"),
            "",
        )
        return cls(
            pluggy_client_id=_env_str(source, ("PLUGGY_CLIENT_ID",), ""),
            pluggy_client_secret=_env_str(
                source, ("PLUGGY_CLIENT_SECRET",), ""
            ),
            pluggy_base_url=_env_str(
                source, ("PLUGGY_BASE_URL",), DEFAULT_PLUGGY_BASE_URL
            ),
            gateway_token=_env_str(
                source, ("PATRIMONIO_GATEWAY_TOKEN",), ""
            ),
            public_base_url=_env_str(
                source, ("PUBLIC_BASE_URL",), DEFAULT_PUBLIC_BASE_URL
            ),
            database_path=Path(db_raw) if db_raw else DEFAULT_DATABASE_PATH,
            http_timeout_seconds=_env_float(
                source, "HTTP_TIMEOUT_SECONDS", 20.0
            ),
            max_response_bytes=max(
                1024,
                _env_int(source, "MAX_RESPONSE_BYTES", 8 * 1024 * 1024),
            ),
            max_pages=max(1, _env_int(source, "MAX_PAGES", 100)),
            connect_session_ttl_minutes=max(
                1,
                _env_int(source, "CONNECT_SESSION_TTL_MINUTES", 30),
            ),
            sync_window_days=max(
                1, _env_int(source, "SYNC_WINDOW_DAYS", 365)
            ),
        )
