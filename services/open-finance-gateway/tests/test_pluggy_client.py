import base64
import json
from datetime import datetime, timezone

import httpx
from fastapi.testclient import TestClient

from app.main import create_app
from app.pluggy import PluggyClient, _classify_kind
from app.settings import Settings
from conftest import GATEWAY_TOKEN, PLUGGY_SECRET
from helpers import session_id_from_url


def make_jwt(expires_in_seconds: int, marker: str) -> str:
    def encode(payload: dict) -> str:
        raw = json.dumps(payload).encode()
        return base64.urlsafe_b64encode(raw).decode().rstrip("=")

    exp = int(datetime.now(timezone.utc).timestamp()) + expires_in_seconds
    return f"{encode({'alg': 'none'})}.{encode({'exp': exp, 'jti': marker})}.sig"


def json_response(payload, status=200):
    return httpx.Response(status, json=payload)


class MockPluggyServer:
    """Transporte httpx falso: exercita o PluggyClient real, sem rede."""

    def __init__(self, *, accounts_always_401=False, accounts_401_once=False):
        self.auth_calls = 0
        self.accounts_api_keys: list[str] = []
        self.transaction_params: list[dict] = []
        self.connect_token_bodies: list[dict] = []
        self.accounts_always_401 = accounts_always_401
        self.accounts_401_once = accounts_401_once
        self._accounts_seen = 0
        self.connector = {
            "id": 601,
            "name": "Banco Exemplo",
            "isOpenFinance": True,
            "isSandbox": False,
            "products": ["ACCOUNTS", "TRANSACTIONS", "CREDIT_CARDS", "INVESTMENTS"],
        }
        self.item = {
            "id": "item-1",
            "status": "UPDATED",
            "executionStatus": "SUCCESS",
            "consentExpiresAt": None,
            "connector": {"id": 601, "name": "Banco Exemplo"},
        }

    def handler(self, request: httpx.Request) -> httpx.Response:
        path = request.url.path
        params = dict(request.url.params)

        if path == "/auth":
            self.auth_calls += 1
            body = json.loads(request.content.decode())
            assert body["clientId"] == "test-client-id"
            assert body["clientSecret"] == PLUGGY_SECRET  # enviado só ao servidor falso
            return json_response({"apiKey": make_jwt(7200, f"key-{self.auth_calls}")})

        if path == "/connectors/601":
            return json_response(self.connector)

        if path == "/connect_token":
            self.connect_token_bodies.append(json.loads(request.content.decode()))
            return json_response({"accessToken": "connect-token-from-mock"})

        if path == "/items/item-1":
            return json_response(self.item)

        if path == "/accounts":
            self._accounts_seen += 1
            self.accounts_api_keys.append(request.headers.get("x-api-key", ""))
            if self.accounts_always_401 or (
                self.accounts_401_once and self._accounts_seen == 1
            ):
                return json_response(
                    {"code": 401, "codeDescription": "UNAUTHORIZED", "message": "no"},
                    status=401,
                )
            return json_response(
                {
                    "page": 1,
                    "totalPages": 1,
                    "total": 2,
                    "results": [
                        {
                            "id": "acc-1",
                            "type": "BANK",
                            "subtype": "CHECKING_ACCOUNT",
                            "number": "0001/1-0",
                            "name": "Conta",
                            "balance": 100,
                            "currencyCode": "BRL",
                            "owner": "Titular",
                        },
                        {
                            "id": "card-1",
                            "type": "CREDIT",
                            "subtype": "CREDIT_CARD",
                            "number": "xxxx9999",
                            "name": "Cartão",
                            "balance": 10,
                            "currencyCode": "BRL",
                            "creditData": {"brand": "Elo", "creditLimit": 1000},
                        },
                    ],
                }
            )

        if path == "/bills":
            page = int(params.get("page", "1"))
            if page == 1:
                return json_response(
                    {
                        "page": 1,
                        "totalPages": 2,
                        "total": 2,
                        "results": [
                            {
                                "id": "bill-p1",
                                "dueDate": "2026-12-10T00:00:00.000Z",
                                "totalAmount": 10,
                                "totalAmountCurrencyCode": "BRL",
                                "payments": [],
                            }
                        ],
                    }
                )
            return json_response(
                {
                    "page": 2,
                    "totalPages": 2,
                    "total": 2,
                    "results": [
                        {
                            "id": "bill-p2",
                            "dueDate": "2027-01-10T00:00:00.000Z",
                            "totalAmount": 20,
                            "totalAmountCurrencyCode": "BRL",
                            "payments": [],
                        }
                    ],
                }
            )

        if path == "/v2/transactions":
            self.transaction_params.append(params)
            assert params.get("dateFrom")
            if not params.get("after"):
                return json_response(
                    {
                        "results": [
                            {
                                "id": "tx-1",
                                "date": "2026-12-20T00:00:00.000Z",
                                "amount": -10,
                                "type": "DEBIT",
                                "status": "POSTED",
                                "description": "Um",
                            }
                        ],
                        "next": "?after=cursor-tx-1",
                    }
                )
            assert params["after"] == "cursor-tx-1"
            return json_response(
                {
                    "results": [
                        {
                            "id": "tx-2",
                            "date": "2026-12-21T00:00:00.000Z",
                            "amount": 5,
                            "type": "CREDIT",
                            "status": "POSTED",
                            "description": "Dois",
                        }
                    ],
                    "next": None,
                }
            )

        if path == "/v2/investments":
            if not params.get("after"):
                return json_response(
                    {
                        "results": [
                            {
                                "id": "inv-1",
                                "name": "CDB",
                                "type": "FIXED_INCOME",
                                "subtype": "CDB",
                                "balance": 10,
                                "currencyCode": "BRL",
                                "date": "2026-12-22T00:00:00.000Z",
                            }
                        ],
                        "next": "?after=cursor-inv-1",
                    }
                )
            return json_response(
                {
                    "results": [
                        {
                            "id": "inv-2",
                            "name": "Tesouro",
                            "type": "FIXED_INCOME",
                            "subtype": "TREASURY",
                            "balance": 20,
                            "currencyCode": "BRL",
                            "date": "2026-12-22T00:00:00.000Z",
                        }
                    ],
                    "next": None,
                }
            )

        return json_response({"code": 404, "codeDescription": "NOT_FOUND"}, status=404)


def test_classify_kind_mapping():
    assert _classify_kind(302, "") == "invalid_response"
    assert _classify_kind(429, "") == "rate_limit"
    assert _classify_kind(401, "UNAUTHORIZED") == "auth"
    assert _classify_kind(400, "USER_AUTHORIZATION_EXPIRED") == "consent_expired"
    assert _classify_kind(400, "USER_AUTHORIZATION_REVOKED") == "consent_revoked"
    assert _classify_kind(404, "ITEM_NOT_FOUND") == "not_found"
    assert _classify_kind(503, "INTERNAL_SERVER_ERROR") == "transient"
    # Segredo expirado é falha de configuração/autenticação do gateway, não
    # consentimento do usuário.
    assert _classify_kind(401, "CLIENT_SECRET_EXPIRED") == "auth"


def make_mock_client(tmp_path, server: MockPluggyServer):
    settings = Settings(
        pluggy_client_id="test-client-id",
        pluggy_client_secret=PLUGGY_SECRET,
        pluggy_base_url="https://api.pluggy.ai",
        gateway_token=GATEWAY_TOKEN,
        public_base_url="http://127.0.0.1:8787",
        database_path=tmp_path / "gateway.db",
    )
    pluggy = PluggyClient(
        settings, transport=httpx.MockTransport(server.handler)
    )
    app = create_app(settings=settings, pluggy_client=pluggy)
    headers = {"Authorization": f"Bearer {GATEWAY_TOKEN}"}
    return TestClient(app), headers


def activate_via_api(client, headers):
    created = client.post(
        "/v1/connections",
        json={
            "institutionId": "601",
            "permissions": ["accounts", "transactions", "cards", "investments"],
        },
        headers=headers,
    )
    assert created.status_code == 200, created.text
    session_id = session_id_from_url(created.json()["authorizationUrl"])
    done = client.post(
        f"/v1/connect-sessions/{session_id}/complete", json={"itemId": "item-1"}
    )
    assert done.status_code == 200, done.text
    return created.json()["id"]


def test_cursor_and_page_pagination_and_api_key_cache(tmp_path):
    server = MockPluggyServer()
    client, headers = make_mock_client(tmp_path, server)
    connection_id = activate_via_api(client, headers)

    response = client.post(
        f"/v1/connections/{connection_id}/sync", headers=headers
    )
    assert response.status_code == 200, response.text
    snapshot = response.json()

    assert [tx["externalId"] for tx in snapshot["transactions"]][:2] == ["tx-1", "tx-2"]
    # Transações do cartão produzem páginas vazias/iguais no mock; o foco é o cursor.
    assert {inv["externalId"] for inv in snapshot["investments"]} == {"inv-1", "inv-2"}
    assert [b["id"] for b in snapshot["cards"][0]["bills"]] == ["bill-p1", "bill-p2"]
    assert server.connect_token_bodies[0]["options"]["products"] == [
        "ACCOUNTS",
        "TRANSACTIONS",
        "CREDIT_CARDS",
        "INVESTMENTS",
    ]
    # API key JWT válida por 2h: um único /auth para todo o fluxo.
    assert server.auth_calls == 1


def test_api_key_renewed_once_on_401(tmp_path):
    server = MockPluggyServer(accounts_401_once=True)
    client, headers = make_mock_client(tmp_path, server)
    connection_id = activate_via_api(client, headers)
    assert server.auth_calls == 1

    response = client.post(
        f"/v1/connections/{connection_id}/sync", headers=headers
    )
    assert response.status_code == 200, response.text
    assert server.auth_calls == 2
    assert server.accounts_api_keys[0] != server.accounts_api_keys[1]


class ConnectorsMockServer:
    """Servidor falso de /connectors: captura os parâmetros da requisição."""

    def __init__(self):
        self.captured_params: list[httpx.QueryParams] = []
        self.captured_api_keys: list[str] = []
        self.pages = {
            1: [
                {
                    "id": 601,
                    "name": "Banco Exemplo",
                    "isOpenFinance": True,
                    "isSandbox": False,
                    "products": [
                        "ACCOUNTS",
                        "TRANSACTIONS",
                        "CREDIT_CARDS",
                        "INVESTMENTS",
                    ],
                }
            ],
            2: [
                {
                    "id": 200,
                    "name": "MeuPluggy",
                    "isOpenFinance": False,
                    "isSandbox": False,
                    "products": ["ACCOUNTS", "TRANSACTIONS"],
                },
                {
                    "id": 9001,
                    "name": "Pluggy Bank",
                    "isOpenFinance": False,
                    "isSandbox": True,
                    "products": ["ACCOUNTS", "TRANSACTIONS", "CREDIT_CARDS"],
                },
            ],
        }

    def handler(self, request: httpx.Request) -> httpx.Response:
        if request.url.path == "/auth":
            return json_response({"apiKey": make_jwt(7200, "connectors-key")})
        if request.url.path == "/connectors":
            self.captured_params.append(request.url.params)
            self.captured_api_keys.append(request.headers.get("x-api-key", ""))
            page = int(request.url.params.get("page", "1"))
            return json_response(
                {
                    "page": page,
                    "totalPages": 2,
                    "total": 3,
                    "results": self.pages.get(page, []),
                }
            )
        return json_response(
            {"code": 404, "codeDescription": "NOT_FOUND"}, status=404
        )


def _pluggy_settings(tmp_path, **overrides):
    return Settings(
        pluggy_client_id="test-client-id",
        pluggy_client_secret=PLUGGY_SECRET,
        pluggy_base_url="https://api.pluggy.ai",
        gateway_token=GATEWAY_TOKEN,
        public_base_url="http://127.0.0.1:8787",
        database_path=tmp_path / "gateway.db",
        **overrides,
    )


def test_list_connectors_uses_brazil_without_sandbox_filter(tmp_path):
    server = ConnectorsMockServer()
    pluggy = PluggyClient(
        _pluggy_settings(tmp_path),
        transport=httpx.MockTransport(server.handler),
    )

    connectors = pluggy.list_connectors()

    # Paginação completa (2 páginas) com todos os tipos de conector.
    assert [c["id"] for c in connectors] == [601, 200, 9001]
    assert len(server.captured_params) == 2
    for params in server.captured_params:
        # País Brasil, formato aceito pela Pluggy (explode=false, valor único).
        assert params.get_list("countries") == ["BR"]
        # Regression: sandbox=true restringiria o catálogo a sandbox.
        assert "sandbox" not in params
        assert params.get("pageSize") == "500"
    assert [p.get("page") for p in server.captured_params] == ["1", "2"]
    assert all(server.captured_api_keys)


def test_institutions_catalog_includes_open_finance_direct_and_sandbox(tmp_path):
    server = ConnectorsMockServer()
    settings = _pluggy_settings(tmp_path)
    pluggy = PluggyClient(settings, transport=httpx.MockTransport(server.handler))
    app = create_app(settings=settings, pluggy_client=pluggy)
    client = TestClient(app)

    response = client.get(
        "/v1/institutions",
        headers={"Authorization": f"Bearer {GATEWAY_TOKEN}"},
    )
    assert response.status_code == 200, response.text
    by_id = {item["id"]: item for item in response.json()["institutions"]}

    assert set(by_id) == {"601", "200", "9001"}
    assert by_id["601"]["isSandbox"] is False
    assert "Open Finance" in by_id["601"]["note"]
    # O conector falso deste servidor não declara LOANS: `supports` segue
    # apenas os produtos declarados.
    assert by_id["601"]["supports"] == [
        "accounts",
        "transactions",
        "cards",
        "investments",
    ]
    assert by_id["9001"]["isSandbox"] is True
    assert "sandbox" in by_id["9001"]["note"].lower()
    assert server.captured_params
    assert all("sandbox" not in p for p in server.captured_params)


def test_api_key_renewal_is_bounded(tmp_path):
    server = MockPluggyServer(accounts_always_401=True)
    client, headers = make_mock_client(tmp_path, server)
    connection_id = activate_via_api(client, headers)

    response = client.post(
        f"/v1/connections/{connection_id}/sync", headers=headers
    )
    assert response.status_code == 401
    assert response.json()["error"]["kind"] == "auth"
    # Auth inicial + uma renovação; sem loop.
    assert server.auth_calls == 2
