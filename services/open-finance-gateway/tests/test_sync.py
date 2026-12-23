import re
from datetime import datetime, timedelta, timezone

from app.errors import PluggyError
from fakes import make_item
from helpers import activate_connection


def seed_full_snapshot(fake):
    fake.items["item-1"] = make_item("item-1", 601)
    fake.accounts["item-1"] = [
        {
            "id": "acc-check",
            "type": "BANK",
            "subtype": "CHECKING_ACCOUNT",
            "number": "0001/12345-0",
            "name": "Conta Corrente",
            "balance": 1500.50,
            "currencyCode": "BRL",
            "owner": "Titular",
        },
        {
            "id": "acc-save",
            "type": "BANK",
            "subtype": "SAVINGS_ACCOUNT",
            "number": "0002/67890-1",
            "name": "Poupança",
            "balance": 200.25,
            "currencyCode": "BRL",
            "owner": "Titular",
        },
        {
            "id": "acc-pay",
            "type": "BANK",
            "subtype": "PAYMENT_ACCOUNT",
            "number": "0003/11111-2",
            "name": "Conta de pagamento",
            "balance": 10,
            "currencyCode": "BRL",
            "owner": None,
        },
        {
            "id": "acc-usd",
            "type": "BANK",
            "subtype": "CHECKING_ACCOUNT",
            "number": "0004/22222-3",
            "name": "Conta USD",
            "balance": 50,
            "currencyCode": "USD",
            "owner": "Titular",
        },
        {
            "id": "card-1",
            "type": "CREDIT",
            "subtype": "CREDIT_CARD",
            "number": "xxxx1234",
            "name": "Cartão Exemplo",
            "balance": -250.00,
            "currencyCode": "BRL",
            "owner": "Titular",
            "creditData": {
                "brand": "Visa",
                "creditLimit": 5000,
                "balanceCloseDate": "2026-12-03T00:00:00.000Z",
                "balanceDueDate": "2026-12-10T00:00:00.000Z",
            },
        },
    ]
    fake.bills["card-1"] = [
        {
            "id": "bill-1",
            "dueDate": "2026-12-10T00:00:00.000Z",
            "billClosingDate": "2026-12-03T00:00:00.000Z",
            "totalAmount": 250.00,
            "totalAmountCurrencyCode": "BRL",
            "payments": [
                {
                    "id": "pay-1",
                    "paymentDate": "2026-11-10T00:00:00.000Z",
                    "amount": 100.005,
                    "currencyCode": "BRL",
                }
            ],
        },
        {
            "id": "bill-2",
            "dueDate": "2027-01-10T00:00:00.000Z",
            "billClosingDate": "2027-01-03T00:00:00.000Z",
            "totalAmount": 0,
            "totalAmountCurrencyCode": "BRL",
            "payments": [],
        },
    ]
    fake.transactions["acc-check"] = [
        {
            "id": "tx-1",
            "date": "2026-12-20T00:00:00.000Z",
            "amount": -45.70,
            "type": "DEBIT",
            "status": "POSTED",
            "description": "Mercado",
            "operationType": "PIX",
        },
        {
            "id": "tx-2",
            "date": "2026-12-19T00:00:00.000Z",
            "amount": 19.99,
            "type": "CREDIT",
            "status": "POSTED",
            "description": "Estorno",
            "operationType": None,
        },
        {
            "id": "tx-pending",
            "date": "2026-12-21T00:00:00.000Z",
            "amount": -1,
            "type": "DEBIT",
            "status": "PENDING",
            "description": "Pendente",
        },
        {
            "id": "tx-zero",
            "date": "2026-12-21T00:00:00.000Z",
            "amount": 0,
            "type": "DEBIT",
            "status": "POSTED",
            "description": "Zero",
        },
    ]
    fake.transactions["acc-save"] = []
    fake.transactions["acc-pay"] = []
    fake.transactions["acc-usd"] = []
    fake.transactions["card-1"] = [
        {
            "id": "ctx-1",
            "date": "2026-12-01T00:00:00.000Z",
            "amount": 120.50,
            "type": "DEBIT",
            "status": "POSTED",
            "description": "Compra parcelada",
            "operationType": "OUTROS",
            "creditCardMetadata": {
                "installmentNumber": 2,
                "totalInstallments": 3,
                "billId": "bill-1",
            },
        },
        {
            "id": "ctx-2",
            "date": "2026-11-10T00:00:00.000Z",
            "amount": -250,
            "type": "CREDIT",
            "status": "POSTED",
            "description": "Pagamento de fatura",
            "operationType": "PAGAMENTO_FATURA",
            "creditCardMetadata": {"billId": "bill-1"},
        },
    ]
    fake.loans = [
        {
            "id": "loan-1",
            "name": "Financiamento Exemplo",
            "accountId": "acc-check",
            "type": "FINANCING",
            "currencyCode": "BRL",
            "balance": 10500.50,
            "status": "ACTIVE",
            "creditData": {
                "principalAmount": 12000,
                "interestRate": 12.5,
                "totalInstallments": 12,
                "disbursementDate": "2026-01-10T00:00:00.000Z",
                "nextDueDate": "2027-01-15T00:00:00.000Z",
                "system": "price",
            },
        },
        {
            "id": "loan-sem-taxa",
            "currencyCode": "BRL",
            "balance": 700,
        },
        {"name": "sem id deve ser descartada"},
    ]
    fake.investments = [
        {
            "id": "inv-1",
            "name": "CDB Exemplo",
            "type": "FIXED_INCOME",
            "subtype": "CDB",
            "code": None,
            "isin": None,
            "currencyCode": "BRL",
            "balance": 1000,
            "quantity": None,
            "value": None,
            "amountOriginal": 950,
            "amountWithdrawal": 1000,
            "dueDate": "2028-01-01T00:00:00.000Z",
            "rateType": "CDI",
            "rate": 100,
            "fixedAnnualRate": None,
            "annualRate": 5.5,
            "issuer": "Banco Exemplo",
            "owner": "Titular",
            "date": "2026-12-22T00:00:00.000Z",
        },
        {
            "id": "inv-2",
            "name": "Ação Exemplo",
            "type": "EQUITY",
            "subtype": "STOCK",
            "code": "PETR4",
            "isin": "BRPETRACNOR9",
            "currencyCode": "BRL",
            "balance": 500.25,
            "quantity": 10,
            "value": 50.025,
            "amountOriginal": 400.005,
            "dueDate": None,
            "rateType": None,
            "rate": None,
            "fixedAnnualRate": None,
            "issuer": None,
            "owner": "Titular",
            "date": "2026-12-22T00:00:00.000Z",
        },
    ]


def sync(client, headers, connection_id):
    return client.post(
        f"/v1/connections/{connection_id}/sync", headers=headers
    )


def test_sync_full_snapshot(make_client, gateway_headers):
    client, fake, _store, _settings = make_client()
    seed_full_snapshot(fake)
    connection_id = activate_connection(client, fake, gateway_headers)

    response = sync(client, gateway_headers, connection_id)
    assert response.status_code == 200, response.text
    snapshot = response.json()

    assert snapshot["institutionName"] == "Banco Exemplo"
    assert snapshot["complete"] is True
    assert snapshot["warnings"] == []

    today = datetime.now(timezone.utc).date()
    expected_window = (today - timedelta(days=365)).isoformat()
    window = datetime.fromisoformat(snapshot["windowFrom"]).date()
    assert abs((window - datetime.fromisoformat(expected_window).date()).days) <= 1

    kinds = {a["externalId"]: a["kind"] for a in snapshot["accounts"]}
    assert kinds == {
        "acc-check": "checking",
        "acc-save": "savings",
        "acc-pay": "payment",
        "acc-usd": "international",
    }
    checking = next(a for a in snapshot["accounts"] if a["externalId"] == "acc-check")
    assert checking == {
        "externalId": "acc-check",
        "name": "Conta Corrente",
        "kind": "checking",
        "currency": "BRL",
        "balance": 150050,
        "owner": "Titular",
        "number": "0001/12345-0",
    }

    assert len(snapshot["cards"]) == 1
    card = snapshot["cards"][0]
    assert card["externalId"] == "card-1"
    assert card["limit"] == 500000
    # Pluggy: balance de cartão negativo (-250.00) = crédito/pagamento a
    # maior; o sinal é preservado (o desktop usa -balance como dívida).
    assert card["balance"] == -25000
    assert card["brand"] == "VISA"
    assert card["last4"] == "1234"
    assert card["closingDay"] == 3
    assert card["dueDay"] == 10
    assert card["bills"][0] == {
        "id": "bill-1",
        "dueDate": "2026-12-10",
        "total": 25000,
        "currency": "BRL",
        "payments": [{"id": "pay-1", "date": "2026-11-10", "amount": 10001}],
    }

    txs = {tx["externalId"]: tx for tx in snapshot["transactions"]}
    assert "tx-pending" not in txs
    assert "tx-zero" not in txs
    assert txs["tx-1"]["amount"] == 4570
    assert txs["tx-1"]["direction"] == "debit"
    assert txs["tx-1"]["operationType"] == "PIX"
    assert txs["tx-2"]["amount"] == 1999
    assert txs["tx-2"]["direction"] == "credit"
    assert txs["ctx-1"]["direction"] == "debit"
    assert txs["ctx-1"]["amount"] == 12050
    assert txs["ctx-1"]["installmentNumber"] == 2
    assert txs["ctx-1"]["totalInstallments"] == 3
    assert txs["ctx-1"]["billId"] == "bill-1"
    assert txs["ctx-2"]["direction"] == "credit"
    assert txs["ctx-2"]["amount"] == 25000

    loans = {loan["externalId"]: loan for loan in snapshot["loans"]}
    assert set(loans) == {"loan-1", "loan-sem-taxa"}
    assert loans["loan-1"] == {
        "externalId": "loan-1",
        "name": "Financiamento Exemplo",
        "accountExternalId": "acc-check",
        "type": "FINANCING",
        "principal": 1200000,
        "outstandingBalance": 1050050,
        "annualRateBps": 1250,
        "termMonths": 12,
        "paidInstallments": None,
        "system": "price",
        "currency": "BRL",
        "startDate": "2026-01-10",
        "dueDay": 15,
        "nextDueDate": "2027-01-15",
        "finalDueDate": None,
        "status": "ACTIVE",
    }
    # Sem taxa/prazo/início: campos ficam None (o desktop usa passivo manual).
    assert loans["loan-sem-taxa"]["annualRateBps"] is None
    assert loans["loan-sem-taxa"]["termMonths"] is None
    assert loans["loan-sem-taxa"]["startDate"] is None
    assert loans["loan-sem-taxa"]["outstandingBalance"] == 70000
    assert "list_loans" in fake.methods_called()

    investments = {inv["externalId"]: inv for inv in snapshot["investments"]}
    assert investments["inv-1"] == {
        "externalId": "inv-1",
        "name": "CDB Exemplo",
        "type": "FIXED_INCOME",
        "subtype": "CDB",
        "code": None,
        "isin": None,
        "currency": "BRL",
        "balance": 100000,
        "quantity": None,
        "unitPrice": None,
        "amountOriginal": 95000,
        "amountWithdrawal": 100000,
        "dueDate": "2028-01-01",
        "rateType": "CDI",
        "rate": "100",
        "fixedAnnualRate": None,
        "issuer": "Banco Exemplo",
        "owner": "Titular",
        "referenceDate": "2026-12-22",
    }
    assert investments["inv-2"]["quantity"] == "10"
    assert investments["inv-2"]["unitPrice"] == "50.025"
    assert investments["inv-2"]["amountOriginal"] == 40001
    assert investments["inv-2"]["amountWithdrawal"] is None


def test_sync_partial_warnings_keep_other_products(make_client, gateway_headers):
    client, fake, _store, _settings = make_client()
    seed_full_snapshot(fake)
    connection_id = activate_connection(client, fake, gateway_headers)

    fake.errors["investments"] = PluggyError("transient", "PLUGGY_UNAVAILABLE", http_status=500)
    fake.errors["bills:card-1"] = PluggyError("rate_limit", "RATE_LIMIT", http_status=429)
    fake.errors["transactions:acc-check"] = PluggyError("transient", "PLUGGY_UNAVAILABLE", http_status=500)
    fake.errors["loans"] = PluggyError("transient", "PLUGGY_UNAVAILABLE", http_status=500)

    response = sync(client, gateway_headers, connection_id)
    assert response.status_code == 200, response.text
    snapshot = response.json()
    assert snapshot["complete"] is False
    assert "loans_unavailable" in snapshot["warnings"]
    assert snapshot["loans"] == []
    assert "investments_unavailable" in snapshot["warnings"]
    assert "bills_unavailable:card-1" in snapshot["warnings"]
    assert "transactions_unavailable:acc-check" in snapshot["warnings"]
    assert snapshot["cards"][0]["bills"] == []
    assert snapshot["investments"] == []
    tx_ids = {tx["externalId"] for tx in snapshot["transactions"]}
    assert "ctx-1" in tx_ids
    assert "tx-1" not in tx_ids
    assert len(snapshot["accounts"]) == 4


def test_sync_ignores_invalid_rows_and_reports_each_warning_once(make_client, gateway_headers):
    client, fake, _store, _settings = make_client()
    seed_full_snapshot(fake)
    connection_id = activate_connection(client, fake, gateway_headers)
    fake.accounts["item-1"].extend([None, {}, {"id": "acc-check", "type": "BANK"}])
    fake.investments.extend([None, {}])
    fake.loans.extend([None, {}])
    fake.errors["transactions:acc-check"] = PluggyError("transient", "PLUGGY_UNAVAILABLE")

    response = sync(client, gateway_headers, connection_id)
    assert response.status_code == 200
    snapshot = response.json()
    assert snapshot["warnings"] == ["transactions_unavailable:acc-check"]
    assert snapshot["complete"] is False
    assert any(tx["externalId"] == "ctx-1" for tx in snapshot["transactions"])
    assert snapshot["investments"] and snapshot["loans"]


def test_sync_consent_expired_is_classified_error(make_client, gateway_headers):
    client, fake, _store, _settings = make_client()
    connection_id = activate_connection(client, fake, gateway_headers)
    fake.items["item-1"] = make_item(
        "item-1",
        601,
        status="LOGIN_ERROR",
        execution_status="USER_AUTHORIZATION_EXPIRED",
    )

    response = sync(client, gateway_headers, connection_id)
    assert response.status_code == 403
    error = response.json()["error"]
    assert error["kind"] == "consent_expired"
    assert "accounts" not in response.json()

    # A nova tentativa já começa com a conexão marcada para reconexão.
    retry = sync(client, gateway_headers, connection_id)
    assert retry.status_code == response.status_code
    assert retry.json()["error"] == error

    status = client.get(f"/v1/connections/{connection_id}", headers=gateway_headers)
    assert status.json()["status"] == "reconnect_required"
    assert status.json()["reason"] == "consent_expired"


def test_sync_rate_limit_on_foundational_accounts(make_client, gateway_headers):
    client, fake, _store, _settings = make_client()
    connection_id = activate_connection(client, fake, gateway_headers)
    fake.errors["accounts"] = PluggyError("rate_limit", "RATE_LIMIT", http_status=429)

    response = sync(client, gateway_headers, connection_id)
    assert response.status_code == 429
    assert response.json()["error"]["kind"] == "rate_limit"

    status = client.get(f"/v1/connections/{connection_id}", headers=gateway_headers)
    assert status.json()["status"] == "active"


def test_sync_respects_permissions(make_client, gateway_headers):
    client, fake, _store, _settings = make_client()
    seed_full_snapshot(fake)
    connection_id = activate_connection(
        client, fake, gateway_headers, permissions=["accounts"]
    )

    response = sync(client, gateway_headers, connection_id)
    assert response.status_code == 200, response.text
    snapshot = response.json()
    assert len(snapshot["accounts"]) == 4
    assert snapshot["cards"] == []
    assert snapshot["loans"] == []
    assert snapshot["investments"] == []
    assert snapshot["transactions"] == []
    called = fake.methods_called()
    assert "list_transactions" not in called
    assert "list_loans" not in called
    assert "list_investments" not in called
    assert "list_bills" not in called


def test_sync_transactions_without_accounts_permission_returns_accounts(
    make_client, gateway_headers
):
    client, fake, _store, _settings = make_client()
    seed_full_snapshot(fake)
    connection_id = activate_connection(
        client, fake, gateway_headers, permissions=["transactions"]
    )

    # O produto ACCOUNTS é pedido à Pluggy para resolver as transações.
    assert fake.connect_token_calls[-1]["products"] == [
        "ACCOUNTS",
        "TRANSACTIONS",
    ]

    response = sync(client, gateway_headers, connection_id)
    assert response.status_code == 200, response.text
    snapshot = response.json()

    # Sem permissão accounts, as contas bancárias vêm mesmo assim para o
    # desktop resolver accountExternalId das transações.
    assert {a["externalId"] for a in snapshot["accounts"]} == {
        "acc-check",
        "acc-save",
        "acc-pay",
        "acc-usd",
    }
    tx_ids = {tx["externalId"] for tx in snapshot["transactions"]}
    assert "tx-1" in tx_ids
    assert "tx-2" in tx_ids
    account_ids = {a["externalId"] for a in snapshot["accounts"]}
    assert all(
        tx["accountExternalId"] in account_ids
        for tx in snapshot["transactions"]
        if tx["accountExternalId"].startswith("acc-")
    )
    # Sem permissão cards/investments, esses produtos não são devolvidos.
    assert snapshot["cards"] == []
    assert snapshot["investments"] == []
    assert "list_bills" not in fake.methods_called()
    assert "list_investments" not in fake.methods_called()


def test_sync_pending_connection_is_rejected(make_client, gateway_headers):
    client, fake, _store, _settings = make_client()
    fake.items["item-1"] = make_item("item-1", 601)
    from helpers import create_connection

    created = create_connection(client, gateway_headers)
    response = sync(client, gateway_headers, created["id"])
    assert response.status_code == 409
    assert response.json()["error"]["code"] == "CONNECTION_NOT_ACTIVE"


def test_sync_loans_without_accounts_permission_returns_accounts(
    make_client, gateway_headers
):
    client, fake, _store, _settings = make_client()
    seed_full_snapshot(fake)
    connection_id = activate_connection(
        client, fake, gateway_headers, permissions=["loans"]
    )

    # O produto ACCOUNTS é pedido à Pluggy para resolver accountExternalId.
    assert fake.connect_token_calls[-1]["products"] == ["ACCOUNTS", "LOANS"]

    response = sync(client, gateway_headers, connection_id)
    assert response.status_code == 200, response.text
    snapshot = response.json()

    assert {loan["externalId"] for loan in snapshot["loans"]} == {
        "loan-1",
        "loan-sem-taxa",
    }
    # Contas bancárias vêm junto para resolver a conta da operação.
    assert {a["externalId"] for a in snapshot["accounts"]} == {
        "acc-check",
        "acc-save",
        "acc-pay",
        "acc-usd",
    }
    assert snapshot["cards"] == []
    assert snapshot["investments"] == []
    assert snapshot["transactions"] == []
    assert "list_transactions" not in fake.methods_called()
    assert "list_investments" not in fake.methods_called()
    assert "list_bills" not in fake.methods_called()


def test_sync_window_from_format(make_client, gateway_headers):
    client, fake, _store, _settings = make_client()
    connection_id = activate_connection(client, fake, gateway_headers)
    response = sync(client, gateway_headers, connection_id)
    assert re.fullmatch(r"\d{4}-\d{2}-\d{2}", response.json()["windowFrom"])
