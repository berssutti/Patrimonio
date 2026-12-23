from app.errors import PluggyError
from fakes import make_item
from helpers import (
    ALL_PERMISSIONS,
    activate_connection,
    complete_session,
    create_connection,
    session_id_from_url,
)


def assert_error_envelope(response):
    payload = response.json()
    assert set(payload) == {"error"}
    assert set(payload["error"]) == {"code", "message", "kind"}
    return payload["error"]


def test_create_connection_and_hosted_page(make_client, gateway_headers):
    client, fake, store, _settings = make_client()
    fake.items["item-1"] = make_item("item-1", 601)

    created = create_connection(client, gateway_headers)
    assert created["status"] == "pending_authorization"
    assert created["authorizationUrl"].startswith(
        "http://127.0.0.1:8787/connect/"
    )
    session_id = session_id_from_url(created["authorizationUrl"])

    token_call = fake.connect_token_calls[-1]
    assert token_call["products"] == [
        "ACCOUNTS",
        "TRANSACTIONS",
        "CREDIT_CARDS",
        "LOANS",
        "INVESTMENTS",
    ]
    assert token_call["client_user_id"] == created["id"]
    assert token_call["item_id"] is None
    assert token_call["oauth_redirect_uri"] == created["authorizationUrl"]

    status = client.get(
        f"/v1/connections/{created['id']}", headers=gateway_headers
    )
    assert status.status_code == 200
    assert status.json() == {
        "id": created["id"],
        "status": "pending_authorization",
        "authorizationUrl": created["authorizationUrl"],
        "expiresAt": status.json()["expiresAt"],
        "reason": None,
    }

    page = client.get(f"/connect/{session_id}")  # sem Bearer: usa a sessão
    assert page.status_code == 200
    assert "https://cdn.pluggy.ai/pluggy-connect/v2.5.0/pluggy-connect.js" in page.text
    assert "PluggyConnect" in page.text
    assert "connect-token-1" in page.text
    assert "/v1/connect-sessions/" in page.text
    assert "/complete" in page.text
    assert session_id in page.text
    assert store.get_session(session_id)["connect_token"] == "connect-token-1"


def test_complete_activates_and_cannot_be_replayed(make_client, gateway_headers):
    client, fake, _store, _settings = make_client()
    fake.items["item-1"] = make_item("item-1", 601)
    fake.items["item-attacker"] = make_item("item-attacker", 601)

    created = create_connection(client, gateway_headers)
    session_id = session_id_from_url(created["authorizationUrl"])

    completed = complete_session(client, session_id, "item-1")  # sem Bearer
    assert completed.status_code == 200
    assert completed.json()["ok"] is True

    status = client.get(
        f"/v1/connections/{created['id']}", headers=gateway_headers
    )
    assert status.json()["status"] == "active"
    assert status.json()["authorizationUrl"] is None

    replay = complete_session(client, session_id, "item-attacker")
    assert replay.status_code == 409
    assert assert_error_envelope(replay)["code"] == "CONNECT_SESSION_ALREADY_COMPLETED"

    record = client.get(
        f"/v1/connections/{created['id']}", headers=gateway_headers
    )
    assert record.json()["status"] == "active"


def test_complete_rejects_item_from_another_connector(make_client, gateway_headers):
    client, fake, _store, _settings = make_client()
    fake.items["item-other"] = make_item("item-other", 200, "MeuPluggy")

    created = create_connection(client, gateway_headers)
    session_id = session_id_from_url(created["authorizationUrl"])

    response = complete_session(client, session_id, "item-other")
    assert response.status_code == 400
    assert assert_error_envelope(response)["code"] == "ITEM_CONNECTOR_MISMATCH"

    status = client.get(
        f"/v1/connections/{created['id']}", headers=gateway_headers
    )
    assert status.json()["status"] == "pending_authorization"


def test_complete_with_login_error_marks_reconnect_required(
    make_client, gateway_headers
):
    client, fake, _store, _settings = make_client()
    fake.items["item-1"] = make_item(
        "item-1", 601, status="LOGIN_ERROR", execution_status="INVALID_CREDENTIALS"
    )
    created = create_connection(client, gateway_headers)
    session_id = session_id_from_url(created["authorizationUrl"])

    response = complete_session(client, session_id, "item-1")
    assert response.status_code == 401
    assert assert_error_envelope(response)["kind"] == "auth"

    status = client.get(
        f"/v1/connections/{created['id']}", headers=gateway_headers
    )
    assert status.json()["status"] == "reconnect_required"
    assert status.json()["reason"] == "login_error"


def test_reconnect_flow_and_item_mismatch(make_client, gateway_headers):
    client, fake, store, _settings = make_client()
    connection_id = activate_connection(client, fake, gateway_headers)

    reconnected = client.post(
        f"/v1/connections/{connection_id}/reconnect", headers=gateway_headers
    )
    assert reconnected.status_code == 200
    assert reconnected.json()["status"] == "pending_authorization"
    assert fake.connect_token_calls[-1]["item_id"] == "item-1"
    session_id = session_id_from_url(reconnected.json()["authorizationUrl"])
    # Com item válido, mantém o update do item existente.
    session = store.get_session(session_id)
    assert session["mode"] == "reconnect"
    assert session["expected_item_id"] == "item-1"
    assert store.get_connection(connection_id)["provider_item_id"] == "item-1"

    fake.items["item-other"] = make_item("item-other", 601)
    mismatch = complete_session(client, session_id, "item-other")
    assert mismatch.status_code == 400
    assert assert_error_envelope(mismatch)["code"] == "ITEM_MISMATCH"

    ok = complete_session(client, session_id, "item-1")
    assert ok.status_code == 200
    status = client.get(f"/v1/connections/{connection_id}", headers=gateway_headers)
    assert status.json()["status"] == "active"


def test_new_reconnect_supersedes_previous_pending_session(
    make_client, gateway_headers
):
    client, fake, store, _settings = make_client()
    fake.items["item-1"] = make_item("item-1", 601)
    created = create_connection(client, gateway_headers)
    first_session = session_id_from_url(created["authorizationUrl"])

    reconnected = client.post(
        f"/v1/connections/{created['id']}/reconnect", headers=gateway_headers
    )
    assert reconnected.status_code == 200
    second_session = session_id_from_url(reconnected.json()["authorizationUrl"])
    assert second_session != first_session

    assert store.get_session(first_session)["connect_token"] is None
    page = client.get(f"/connect/{first_session}")
    assert "connect-token-1" not in page.text

    done = complete_session(client, second_session, "item-1")
    assert done.status_code == 200


def test_status_refresh_detects_expired_consent(make_client, gateway_headers):
    client, fake, _store, _settings = make_client()
    connection_id = activate_connection(client, fake, gateway_headers)

    fake.items["item-1"] = make_item(
        "item-1",
        601,
        status="LOGIN_ERROR",
        execution_status="USER_AUTHORIZATION_EXPIRED",
    )
    status = client.get(f"/v1/connections/{connection_id}", headers=gateway_headers)
    assert status.json()["status"] == "reconnect_required"
    assert status.json()["reason"] == "consent_expired"


def test_revoke_deletes_item_and_blocks_further_use(make_client, gateway_headers):
    client, fake, _store, _settings = make_client()
    connection_id = activate_connection(client, fake, gateway_headers)

    deleted = client.delete(
        f"/v1/connections/{connection_id}", headers=gateway_headers
    )
    assert deleted.status_code == 200
    assert deleted.json() == {"ok": True}
    assert fake.deleted_items == ["item-1"]

    status = client.get(f"/v1/connections/{connection_id}", headers=gateway_headers)
    assert status.json()["status"] == "revoked"

    sync = client.post(
        f"/v1/connections/{connection_id}/sync", headers=gateway_headers
    )
    assert sync.status_code == 403
    assert assert_error_envelope(sync)["kind"] == "consent_revoked"

    # Idempotente (enquanto revoked, o sync permanece bloqueado).
    again = client.delete(
        f"/v1/connections/{connection_id}", headers=gateway_headers
    )
    assert again.status_code == 200
    assert fake.deleted_items == ["item-1"]


def test_reconnect_after_revoke_creates_new_authorization_same_connection(
    make_client, gateway_headers
):
    client, fake, store, _settings = make_client()
    fake.items["item-1"] = make_item(
        "item-1", 601, consent_expires_at="2027-03-22T12:00:00.000Z"
    )
    connection_id = activate_connection(client, fake, gateway_headers)
    assert (
        store.get_connection(connection_id)["expires_at"]
        == "2027-03-22T12:00:00.000Z"
    )

    deleted = client.delete(
        f"/v1/connections/{connection_id}", headers=gateway_headers
    )
    assert deleted.status_code == 200
    assert fake.deleted_items == ["item-1"]
    status = client.get(f"/v1/connections/{connection_id}", headers=gateway_headers)
    assert status.json()["status"] == "revoked"

    # O desktop oferece Reconectar também para revoked: o gateway aceita,
    # criando uma nova autorização vinculada ao mesmo id local.
    reconnected = client.post(
        f"/v1/connections/{connection_id}/reconnect", headers=gateway_headers
    )
    assert reconnected.status_code == 200, reconnected.text
    payload = reconnected.json()
    assert payload["id"] == connection_id
    assert payload["status"] == "pending_authorization"
    assert payload["authorizationUrl"]

    # Sessão nova em mode=create: sem update do item antigo (já removido).
    token_call = fake.connect_token_calls[-1]
    assert token_call["item_id"] is None
    new_session_id = session_id_from_url(payload["authorizationUrl"])
    session = store.get_session(new_session_id)
    assert session["mode"] == "create"
    assert session["expected_item_id"] is None

    # Vínculo antigo limpo enquanto a nova autorização está pendente.
    stored = store.get_connection(connection_id)
    assert stored["status"] == "pending_authorization"
    assert stored["reason"] == "reconnect"
    assert stored["provider_item_id"] is None
    assert stored["expires_at"] is None

    status = client.get(f"/v1/connections/{connection_id}", headers=gateway_headers)
    assert status.json() == {
        "id": connection_id,
        "status": "pending_authorization",
        "authorizationUrl": payload["authorizationUrl"],
        "expiresAt": None,
        "reason": "reconnect",
    }

    # Complete com um item novo reativa a mesma conexão pelo novo item.
    fake.items["item-2"] = make_item("item-2", 601)
    done = complete_session(client, new_session_id, "item-2")
    assert done.status_code == 200, done.text

    status = client.get(f"/v1/connections/{connection_id}", headers=gateway_headers)
    assert status.json()["status"] == "active"
    assert store.get_connection(connection_id)["provider_item_id"] == "item-2"
    assert fake.deleted_items == ["item-1"]

    # A sessão concluída não aceita um segundo complete (item antigo/replay).
    replay = complete_session(client, new_session_id, "item-1")
    assert replay.status_code == 409

    sync = client.post(
        f"/v1/connections/{connection_id}/sync", headers=gateway_headers
    )
    assert sync.status_code == 200, sync.text


def test_revoke_transient_failure_keeps_connection(make_client, gateway_headers):
    client, fake, _store, _settings = make_client()
    connection_id = activate_connection(client, fake, gateway_headers)
    fake.errors["delete_item"] = PluggyError("transient", "PLUGGY_UNAVAILABLE", http_status=500)

    response = client.delete(
        f"/v1/connections/{connection_id}", headers=gateway_headers
    )
    assert response.status_code == 502
    assert assert_error_envelope(response)["kind"] == "transient"

    status = client.get(f"/v1/connections/{connection_id}", headers=gateway_headers)
    assert status.json()["status"] == "active"


def test_validation_and_not_found(make_client, gateway_headers):
    client, _fake, _store, _settings = make_client()

    empty = client.post(
        "/v1/connections",
        json={"institutionId": "601", "permissions": []},
        headers=gateway_headers,
    )
    assert empty.status_code == 400
    assert_error_envelope(empty)

    invalid = client.post(
        "/v1/connections",
        json={"institutionId": "601", "permissions": ["accounts", "everything"]},
        headers=gateway_headers,
    )
    assert invalid.status_code == 400

    unknown_connector = client.post(
        "/v1/connections",
        json={"institutionId": "424242", "permissions": ALL_PERMISSIONS},
        headers=gateway_headers,
    )
    assert unknown_connector.status_code == 404
    assert assert_error_envelope(unknown_connector)["kind"] == "not_found"

    unknown = client.get(
        "/v1/connections/does-not-exist", headers=gateway_headers
    )
    assert unknown.status_code == 404
    assert assert_error_envelope(unknown)["kind"] == "not_found"

    missing_body = client.post("/v1/connections", json={}, headers=gateway_headers)
    assert missing_body.status_code == 400
    assert_error_envelope(missing_body)
