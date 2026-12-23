import logging

from conftest import GATEWAY_TOKEN, PLUGGY_SECRET
from fakes import make_item
from helpers import activate_connection, complete_session, create_connection, session_id_from_url


def test_secret_never_leaks_in_responses_logs_or_store(
    make_client, gateway_headers, caplog
):
    client, fake, store, settings = make_client()
    connection_id = activate_connection(client, fake, gateway_headers)

    with caplog.at_level(logging.DEBUG):
        response = client.get("/v1/institutions", headers=gateway_headers)
        sync = client.post(
            f"/v1/connections/{connection_id}/sync", headers=gateway_headers
        )
        missing = client.get("/v1/connections/nope", headers=gateway_headers)

    for payload in (response, sync, missing):
        assert PLUGGY_SECRET not in payload.text
        assert GATEWAY_TOKEN not in payload.text
    assert PLUGGY_SECRET not in caplog.text
    assert GATEWAY_TOKEN not in caplog.text

    db_bytes = settings.database_path.read_bytes()
    assert PLUGGY_SECRET.encode() not in db_bytes
    assert GATEWAY_TOKEN.encode() not in db_bytes


def test_connect_page_escapes_institution_name(make_client, gateway_headers):
    client, fake, _store, _settings = make_client()
    fake.connectors[0] = {
        **fake.connectors[0],
        "name": "Banco <script>alert(1)</script>",
    }
    created = create_connection(client, gateway_headers)
    session_id = session_id_from_url(created["authorizationUrl"])

    page = client.get(f"/connect/{session_id}")
    assert page.status_code == 200
    assert "<script>alert(1)</script>" not in page.text
    assert "&lt;script&gt;" in page.text


def test_unknown_connect_session_page(make_client):
    client, _fake, _store, _settings = make_client()
    page = client.get("/connect/00000000-0000-0000-0000-000000000000")
    assert page.status_code == 404


def test_expired_session_page_and_complete(make_client, gateway_headers):
    client, fake, store, _settings = make_client()
    fake.items["item-1"] = make_item("item-1", 601)
    created = create_connection(client, gateway_headers)
    session_id = session_id_from_url(created["authorizationUrl"])

    store.update_session(
        session_id, expires_at="2020-01-01T00:00:00.000Z"
    )

    page = client.get(f"/connect/{session_id}")
    assert page.status_code == 200
    assert "expirada" in page.text.lower()
    assert "connect-token-1" not in page.text

    response = complete_session(client, session_id, "item-1")
    assert response.status_code == 403
    assert response.json()["error"]["kind"] == "consent_expired"


def test_connect_token_cleared_after_completion(make_client, gateway_headers):
    client, fake, store, _settings = make_client()
    fake.items["item-1"] = make_item("item-1", 601)
    created = create_connection(client, gateway_headers)
    session_id = session_id_from_url(created["authorizationUrl"])

    done = complete_session(client, session_id, "item-1")
    assert done.status_code == 200
    assert store.get_session(session_id)["connect_token"] is None

    page = client.get(f"/connect/{session_id}")
    assert "connect-token-1" not in page.text
    assert "já concluída" in page.text


def test_oversized_payload_is_rejected_before_routing(make_client, gateway_headers):
    client, _fake, _store, _settings = make_client()
    big = {"institutionId": "x" * (70 * 1024), "permissions": ["accounts"]}
    response = client.post("/v1/connections", json=big, headers=gateway_headers)
    assert response.status_code == 413
    assert response.json()["error"]["code"] == "PAYLOAD_TOO_LARGE"


def test_security_headers_and_csp(make_client, gateway_headers):
    client, _fake, _store, _settings = make_client()
    response = client.get("/v1/institutions", headers=gateway_headers)
    assert response.headers["x-frame-options"] == "DENY"
    assert "frame-ancestors 'none'" in response.headers["content-security-policy"]
    created = create_connection(client, gateway_headers)
    session_id = session_id_from_url(created["authorizationUrl"])
    page = client.get(f"/connect/{session_id}")
    assert page.headers["x-frame-options"] == "DENY"
    assert "cdn.pluggy.ai" in page.headers["content-security-policy"]


def test_provider_response_over_limit_is_rejected():
    import httpx
    import pytest

    from app.errors import PluggyError
    from app.pluggy import PluggyClient
    from app.settings import Settings

    settings = Settings(
        pluggy_client_id="id",
        pluggy_client_secret="secret",
        max_response_bytes=1024,
    )

    def handler(request):
        if request.url.path == "/auth":
            return httpx.Response(200, json={"apiKey": "key"})
        return httpx.Response(200, content=b"x" * 5000)

    transport = httpx.MockTransport(handler)
    pluggy = PluggyClient(settings, transport=transport)
    with pytest.raises(PluggyError) as excinfo:
        pluggy.list_connectors()
    assert excinfo.value.code == "PROVIDER_RESPONSE_TOO_LARGE"


def test_configuration_missing_pluggy_credentials(make_client, gateway_headers):
    client, _fake, _store, _settings = make_client()
    # Troca o fake por um cliente real sem credenciais usando outro app.
    from app.main import create_app
    from app.settings import Settings
    from fastapi.testclient import TestClient as _TC

    settings = Settings(
        pluggy_client_id="",
        pluggy_client_secret="",
        gateway_token=GATEWAY_TOKEN,
        public_base_url="http://127.0.0.1:8787",
        database_path=_settings.database_path.with_name("other.db"),
    )
    real_client = _TC(create_app(settings=settings))
    response = real_client.get("/v1/institutions", headers=gateway_headers)
    assert response.status_code == 500
    assert response.json()["error"]["kind"] == "configuration"
    assert PLUGGY_SECRET not in response.text
