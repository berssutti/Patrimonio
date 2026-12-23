"""Cliente Pluggy falso para testes: nenhuma chamada de rede real."""

from __future__ import annotations

import copy

from app.errors import PluggyError


def make_connector(
    connector_id: int,
    name: str,
    *,
    is_open_finance: bool = False,
    is_sandbox: bool = False,
    products: list[str] | None = None,
) -> dict:
    return {
        "id": connector_id,
        "name": name,
        "isOpenFinance": is_open_finance,
        "isSandbox": is_sandbox,
        "products": products
        or ["ACCOUNTS", "TRANSACTIONS", "CREDIT_CARDS", "INVESTMENTS"],
    }


def make_item(
    item_id: str,
    connector_id: int = 601,
    connector_name: str = "Banco Exemplo",
    *,
    status: str = "UPDATED",
    execution_status: str = "SUCCESS",
    consent_expires_at: str | None = None,
) -> dict:
    return {
        "id": item_id,
        "status": status,
        "executionStatus": execution_status,
        "consentExpiresAt": consent_expires_at,
        "connector": {"id": connector_id, "name": connector_name},
    }


class FakePluggy:
    def __init__(self) -> None:
        self.connectors = [
            make_connector(
                601,
                "Banco Exemplo",
                is_open_finance=True,
                products=[
                    "ACCOUNTS",
                    "TRANSACTIONS",
                    "CREDIT_CARDS",
                    "LOANS",
                    "INVESTMENTS",
                    "IDENTITY",
                ],
            ),
            make_connector(
                200,
                "MeuPluggy",
                products=["ACCOUNTS", "TRANSACTIONS", "CREDIT_CARDS", "INVESTMENTS"],
            ),
            make_connector(
                9001,
                "Pluggy Bank",
                is_sandbox=True,
                products=["ACCOUNTS", "TRANSACTIONS", "CREDIT_CARDS"],
            ),
        ]
        self.items: dict[str, dict] = {}
        self.accounts: dict[str, list] = {}
        self.bills: dict[str, list] = {}
        self.transactions: dict[str, list] = {}
        self.investments: list = []
        self.loans: list = []
        self.errors: dict[str, PluggyError] = {}
        self.calls: list[tuple[str, tuple]] = []
        self.connect_token_calls: list[dict] = []
        self.deleted_items: list[str] = []
        self._token_counter = 0

    def _record(self, method: str, args: tuple) -> None:
        self.calls.append((method, args))

    def _maybe_raise(self, key: str) -> None:
        error = self.errors.get(key)
        if error is not None:
            raise error

    def methods_called(self) -> list[str]:
        return [method for method, _args in self.calls]

    # -- interface usada pelo gateway --------------------------------------

    def list_connectors(self) -> list:
        self._record("list_connectors", ())
        self._maybe_raise("connectors")
        return copy.deepcopy(self.connectors)

    def get_connector(self, connector_id: object) -> dict:
        self._record("get_connector", (connector_id,))
        self._maybe_raise("get_connector")
        for connector in self.connectors:
            if str(connector["id"]) == str(connector_id):
                return copy.deepcopy(connector)
        raise PluggyError("not_found", "CONNECTOR_NOT_FOUND", http_status=404)

    def create_connect_token(
        self,
        item_id: str | None = None,
        products: list[str] | None = None,
        client_user_id: str | None = None,
        oauth_redirect_uri: str | None = None,
    ) -> str:
        self._record("create_connect_token", (item_id,))
        self.connect_token_calls.append(
            {
                "item_id": item_id,
                "products": list(products or []),
                "client_user_id": client_user_id,
                "oauth_redirect_uri": oauth_redirect_uri,
            }
        )
        self._maybe_raise("connect_token")
        self._token_counter += 1
        return f"connect-token-{self._token_counter}"

    def get_item(self, item_id: str) -> dict:
        self._record("get_item", (item_id,))
        self._maybe_raise("get_item")
        item = self.items.get(item_id)
        if item is None:
            raise PluggyError("not_found", "ITEM_NOT_FOUND", http_status=404)
        return copy.deepcopy(item)

    def delete_item(self, item_id: str) -> None:
        self._record("delete_item", (item_id,))
        self._maybe_raise("delete_item")
        if item_id not in self.items:
            raise PluggyError("not_found", "ITEM_NOT_FOUND", http_status=404)
        self.deleted_items.append(item_id)
        del self.items[item_id]

    def list_accounts(self, item_id: str) -> list:
        self._record("list_accounts", (item_id,))
        self._maybe_raise("accounts")
        return copy.deepcopy(self.accounts.get(item_id, []))

    def list_bills(self, account_id: str) -> list:
        self._record("list_bills", (account_id,))
        self._maybe_raise(f"bills:{account_id}")
        self._maybe_raise("bills")
        return copy.deepcopy(self.bills.get(account_id, []))

    def list_transactions(self, account_id: str, date_from: str) -> list:
        self._record("list_transactions", (account_id, date_from))
        self._maybe_raise(f"transactions:{account_id}")
        self._maybe_raise("transactions")
        return copy.deepcopy(self.transactions.get(account_id, []))

    def list_investments(self, item_id: str) -> list:
        self._record("list_investments", (item_id,))
        self._maybe_raise("investments")
        return copy.deepcopy(self.investments)

    def list_loans(self, item_id: str) -> list:
        self._record("list_loans", (item_id,))
        self._maybe_raise("loans")
        return copy.deepcopy(self.loans)
