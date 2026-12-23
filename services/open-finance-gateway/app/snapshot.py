"""Monta o extrato de uma conexão ativa após a consulta obrigatória de contas."""

from collections.abc import Callable
from datetime import timedelta
from functools import partial

from .errors import PluggyError
from .normalize import (
    _is_card_account,
    normalize_account,
    normalize_bill,
    normalize_card,
    normalize_investment,
    normalize_loan,
    normalize_transaction,
)
from .pluggy import PluggyClient
from .store import utcnow


def _normalize_rows(rows: list, normalize: Callable[[dict], dict | None]) -> list[dict]:
    result = []
    for row in rows:
        if isinstance(row, dict):
            normalized = normalize(row)
            if normalized is not None:
                result.append(normalized)
    return result


def build_snapshot(
    pluggy: PluggyClient, connection: dict, raw_accounts: list, window_days: int
) -> dict:
    item_id = str(connection["provider_item_id"])
    permissions = set(connection.get("permissions") or [])
    warnings: list[str] = []

    def optional_rows(warning: str, fetch: Callable[[], list]) -> list:
        # Uma falha de produto não invalida os dados dos demais.
        try:
            return fetch() or []
        except PluggyError:
            if warning not in warnings:
                warnings.append(warning)
            return []

    accounts = [
        account for account in (raw_accounts or [])
        if isinstance(account, dict) and account.get("id") is not None
    ]
    # O desktop resolve accountExternalId também para transações e empréstimos.
    bank_accounts = []
    if permissions.intersection(("accounts", "transactions", "loans")):
        bank_accounts = [normalize_account(a) for a in accounts if not _is_card_account(a)]

    cards = []
    if "cards" in permissions:
        for card in accounts:
            if not _is_card_account(card):
                continue
            card_id = str(card["id"])
            bills = optional_rows(
                f"bills_unavailable:{card_id}", partial(pluggy.list_bills, card_id)
            )
            cards.append(normalize_card(card, bills, _normalize_rows(bills, normalize_bill)))

    transactions = []
    window_from = (utcnow().date() - timedelta(days=window_days)).isoformat()
    if "transactions" in permissions:
        for account in accounts:
            account_id = str(account["id"])
            is_card = _is_card_account(account)
            rows = optional_rows(
                f"transactions_unavailable:{account_id}",
                partial(pluggy.list_transactions, account_id, window_from),
            )
            normalize = partial(normalize_transaction, account_external_id=account_id, is_card=is_card)
            transactions.extend(_normalize_rows(rows, normalize))

    loans = []
    if "loans" in permissions:
        rows = optional_rows("loans_unavailable", partial(pluggy.list_loans, item_id))
        loans = _normalize_rows(rows, normalize_loan)

    investments = []
    if "investments" in permissions:
        rows = optional_rows("investments_unavailable", partial(pluggy.list_investments, item_id))
        investments = _normalize_rows(rows, normalize_investment)

    return {
        "institutionName": connection.get("institution_name") or "Instituição",
        "accounts": bank_accounts,
        "cards": cards,
        "loans": loans,
        "investments": investments,
        "transactions": transactions,
        "windowFrom": window_from,
        "complete": not warnings,
        "warnings": warnings,
    }
