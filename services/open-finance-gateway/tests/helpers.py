"""Helpers de fluxo compartilhados pelos testes (sem rede)."""

from __future__ import annotations

ALL_PERMISSIONS = ["accounts", "transactions", "cards", "loans", "investments"]


def session_id_from_url(url: str) -> str:
    return url.rsplit("/connect/", 1)[-1]


def create_connection(
    client,
    headers: dict,
    *,
    institution_id: str = "601",
    permissions: list[str] | None = None,
) -> dict:
    response = client.post(
        "/v1/connections",
        json={
            "institutionId": institution_id,
            "permissions": permissions or ALL_PERMISSIONS,
        },
        headers=headers,
    )
    assert response.status_code == 200, response.text
    return response.json()


def complete_session(client, session_id: str, item_id: str):
    return client.post(
        f"/v1/connect-sessions/{session_id}/complete",
        json={"itemId": item_id},
    )


def activate_connection(
    client,
    fake,
    headers: dict,
    *,
    item_id: str = "item-1",
    connector_id: int = 601,
    permissions: list[str] | None = None,
) -> str:
    if item_id not in fake.items:
        from fakes import make_item

        fake.items[item_id] = make_item(item_id, connector_id)
    created = create_connection(
        client,
        headers,
        institution_id=str(connector_id),
        permissions=permissions,
    )
    response = complete_session(
        client, session_id_from_url(created["authorizationUrl"]), item_id
    )
    assert response.status_code == 200, response.text
    return created["id"]
