from conftest import GATEWAY_TOKEN


def test_health_is_public(make_client):
    client, _fake, _store, _settings = make_client()
    response = client.get("/health")
    assert response.status_code == 200
    assert response.json() == {"ok": True}


def test_bearer_required_when_token_configured(make_client, gateway_headers):
    client, _fake, _store, _settings = make_client()

    missing = client.get("/v1/institutions")
    assert missing.status_code == 401
    error = missing.json()["error"]
    assert error["kind"] == "auth"
    assert set(error) == {"code", "message", "kind"}

    wrong = client.get(
        "/v1/institutions", headers={"Authorization": "Bearer wrong-token"}
    )
    assert wrong.status_code == 401
    assert wrong.json()["error"]["kind"] == "auth"

    ok = client.get("/v1/institutions", headers=gateway_headers)
    assert ok.status_code == 200


def test_no_bearer_needed_when_token_unset(make_client):
    client, _fake, _store, _settings = make_client(token="")
    response = client.get("/v1/institutions")
    assert response.status_code == 200


def test_catalog_normalization(make_client, gateway_headers):
    client, _fake, _store, _settings = make_client()
    response = client.get("/v1/institutions", headers=gateway_headers)
    assert response.status_code == 200
    institutions = response.json()["institutions"]
    by_id = {item["id"]: item for item in institutions}

    assert by_id["601"] == {
        "id": "601",
        "name": "Banco Exemplo",
        "provider": "gateway",
        "isSandbox": False,
        "supports": ["accounts", "transactions", "cards", "loans", "investments"],
        "note": "Open Finance Brasil via Pluggy.",
    }
    sandbox = by_id["9001"]
    assert sandbox["isSandbox"] is True
    assert sandbox["supports"] == ["accounts", "transactions", "cards"]
    assert "sandbox" in sandbox["note"].lower()

    meu_pluggy = by_id["200"]
    assert meu_pluggy["isSandbox"] is False
    assert "Open Finance" in meu_pluggy["note"]


def test_gateway_token_itself_is_not_accepted_as_pluggy_secret(make_client, gateway_headers):
    client, _fake, _store, _settings = make_client()
    response = client.get("/v1/institutions", headers=gateway_headers)
    assert GATEWAY_TOKEN not in response.text
