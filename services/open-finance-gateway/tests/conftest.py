import sys
from pathlib import Path

import pytest
from fastapi.testclient import TestClient

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))

from app.main import create_app  # noqa: E402
from app.settings import Settings  # noqa: E402
from fakes import FakePluggy  # noqa: E402

GATEWAY_TOKEN = "gateway-token-for-tests"
PLUGGY_SECRET = "pluggy-secret-must-never-leak"


@pytest.fixture()
def gateway_headers() -> dict:
    return {"Authorization": f"Bearer {GATEWAY_TOKEN}"}


@pytest.fixture()
def make_client(tmp_path):
    def _make(fake: FakePluggy | None = None, token: str = GATEWAY_TOKEN, **overrides):
        fake = fake or FakePluggy()
        settings = Settings(
            pluggy_client_id="test-client-id",
            pluggy_client_secret=PLUGGY_SECRET,
            pluggy_base_url="https://api.pluggy.ai",
            gateway_token=token,
            public_base_url="http://127.0.0.1:8787",
            database_path=tmp_path / "gateway.db",
            **overrides,
        )
        app = create_app(settings=settings, pluggy_client=fake)
        client = TestClient(app)
        return client, fake, app.state.store, settings

    return _make
