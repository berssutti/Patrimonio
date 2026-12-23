"""Normalização Pluggy -> contrato do MVP05.

Valores monetários saem em centavos inteiros calculados com ``Decimal``
(arredondamento meio-para-fora), nunca a partir de aritmética de ``float``.
Datas são civis ``YYYY-MM-DD``. Campos ausentes viram ``None`` quando o
contrato admite ausência; nada é inventado (em especial rentabilidade).
"""

from __future__ import annotations

import re
from datetime import date, datetime
from decimal import ROUND_HALF_UP, Decimal, InvalidOperation


def to_cents(value: object) -> int | None:
    """Converte um valor monetário Pluggy em centavos inteiros."""
    if value is None or isinstance(value, bool):
        return None
    try:
        cents = (Decimal(str(value)) * 100).quantize(
            Decimal("1"), rounding=ROUND_HALF_UP
        )
    except (InvalidOperation, ValueError, OverflowError, ArithmeticError):
        return None
    return int(cents)


def cents_or_zero(value: object) -> int:
    result = to_cents(value)
    return result if result is not None else 0


def civil_date(value: object) -> str | None:
    """Extrai a data civil ``YYYY-MM-DD`` de um valor Pluggy."""
    if isinstance(value, datetime):
        return value.date().isoformat()
    if isinstance(value, date):
        return value.isoformat()
    if not isinstance(value, str):
        return None
    text = value.strip()
    if len(text) < 10:
        return None
    candidate = text[:10]
    try:
        parsed = date.fromisoformat(candidate)
    except ValueError:
        return None
    return parsed.isoformat()


def _day_of_month(value: object) -> int | None:
    civil = civil_date(value)
    if civil is None:
        return None
    return int(civil[8:10])


def _decimal_str(value: object) -> str | None:
    if value is None or isinstance(value, bool):
        return None
    try:
        number = Decimal(str(value))
    except (InvalidOperation, ValueError, OverflowError):
        return None
    if not number.is_finite():
        return None
    if number == 0:
        return "0"
    return format(number.normalize(), "f")


def _int_or_none(value: object) -> int | None:
    if value is None or isinstance(value, bool):
        return None
    try:
        number = Decimal(str(value))
    except (InvalidOperation, ValueError, OverflowError):
        return None
    if not number.is_finite():
        return None
    return int(number)


def _str_or_none(value: object) -> str | None:
    if value is None:
        return None
    text = str(value).strip()
    return text if text else None


def _currency(raw: dict) -> str:
    code = (
        raw.get("currencyCode")
        or raw.get("currency")
        or raw.get("totalAmountCurrencyCode")
        or "BRL"
    )
    return str(code).strip().upper() or "BRL"


def _is_card_account(raw: dict) -> bool:
    account_type = str(raw.get("type") or "").strip().upper()
    subtype = str(raw.get("subtype") or "").strip().upper()
    return account_type == "CREDIT" or subtype == "CREDIT_CARD"


def account_kind(raw: dict) -> str:
    currency = _currency(raw)
    subtype = str(raw.get("subtype") or "").strip().upper()
    account_type = str(raw.get("type") or "").strip().upper()
    if (
        currency != "BRL"
        or "INTERNATIONAL" in subtype
        or "INTERNATIONAL" in account_type
    ):
        return "international"
    if "SAVINGS" in subtype:
        return "savings"
    if "PAYMENT" in subtype or account_type == "PAYMENT_ACCOUNT":
        return "payment"
    if "CHECKING" in subtype:
        return "checking"
    if account_type == "BANK":
        return "checking"
    return "other"


def normalize_account(raw: dict) -> dict:
    return {
        "externalId": str(raw.get("id")),
        "name": _str_or_none(raw.get("name"))
        or _str_or_none(raw.get("marketingName"))
        or "Conta",
        "kind": account_kind(raw),
        "currency": _currency(raw),
        "balance": cents_or_zero(raw.get("balance")),
        "owner": _str_or_none(raw.get("owner")),
        "number": _str_or_none(raw.get("number")),
    }


def normalize_bill(raw: dict) -> dict | None:
    if raw.get("id") is None:
        return None
    payments: list[dict] = []
    for payment in raw.get("payments") or []:
        if not isinstance(payment, dict) or payment.get("id") is None:
            continue
        amount = to_cents(payment.get("amount"))
        pay_date = civil_date(payment.get("paymentDate") or payment.get("date"))
        if amount is None or pay_date is None:
            continue
        payments.append(
            {
                "id": str(payment.get("id")),
                "date": pay_date,
                "amount": abs(amount),
            }
        )
    return {
        "id": str(raw.get("id")),
        "dueDate": civil_date(raw.get("dueDate")),
        "total": cents_or_zero(raw.get("totalAmount")),
        "currency": _currency(raw),
        "payments": payments,
    }


def normalize_card(raw: dict, bills_raw: list, bills: list) -> dict:
    credit = raw.get("creditData") if isinstance(raw.get("creditData"), dict) else {}

    brand = _str_or_none(credit.get("brand"))
    if brand is not None:
        brand = brand.upper()
        if brand == "OTHER":
            extra = _str_or_none(credit.get("brandAdditionalInfo"))
            brand = extra.upper() if extra else None

    digits = re.sub(r"\D", "", str(raw.get("number") or ""))
    if len(digits) >= 4:
        last4: str | None = digits[-4:]
    elif digits:
        last4 = digits
    else:
        last4 = None

    closing_day = _day_of_month(credit.get("balanceCloseDate"))
    if closing_day is None:
        for bill in bills_raw:
            if isinstance(bill, dict):
                closing_day = _day_of_month(bill.get("billClosingDate"))
                if closing_day is not None:
                    break

    due_day = _day_of_month(credit.get("balanceDueDate"))
    if due_day is None and bills:
        due_dates = [
            bill["dueDate"] for bill in bills if isinstance(bill, dict) and bill.get("dueDate")
        ]
        if due_dates:
            due_day = _day_of_month(max(due_dates))

    # Pluggy/cartão: positivo = dívida em aberto, negativo = crédito
    # (pagamento a maior). O sinal é preservado; o desktop usa -balance.
    balance = to_cents(raw.get("balance"))
    return {
        "externalId": str(raw.get("id")),
        "name": _str_or_none(raw.get("name"))
        or _str_or_none(raw.get("marketingName"))
        or "Cartão",
        "currency": _currency(raw),
        "limit": to_cents(credit.get("creditLimit")),
        "balance": balance if balance is not None else 0,
        "brand": brand,
        "last4": last4,
        "closingDay": closing_day,
        "dueDay": due_day,
        "bills": bills,
    }


def normalize_investment(raw: dict) -> dict | None:
    if raw.get("id") is None:
        return None
    return {
        "externalId": str(raw.get("id")),
        "name": _str_or_none(raw.get("name")) or "Investimento",
        "type": _str_or_none(raw.get("type")),
        "subtype": _str_or_none(raw.get("subtype")),
        "code": _str_or_none(raw.get("code")),
        "isin": _str_or_none(raw.get("isin")),
        "currency": _currency(raw),
        "balance": cents_or_zero(raw.get("balance")),
        "quantity": _decimal_str(raw.get("quantity")),
        "unitPrice": _decimal_str(raw.get("value")),
        "amountOriginal": to_cents(raw.get("amountOriginal")),
        "amountWithdrawal": to_cents(raw.get("amountWithdrawal")),
        "dueDate": civil_date(raw.get("dueDate")),
        "rateType": _str_or_none(raw.get("rateType")),
        "rate": _decimal_str(raw.get("rate")),
        "fixedAnnualRate": _decimal_str(raw.get("fixedAnnualRate")),
        "issuer": _str_or_none(raw.get("issuer")),
        "owner": _str_or_none(raw.get("owner")),
        "referenceDate": civil_date(raw.get("date")),
    }


def _first_present(raw: dict, *keys: str) -> object:
    for key in keys:
        if raw.get(key) is not None:
            return raw.get(key)
    return None


def _rate_bps_from_percent(value: object) -> int | None:
    """Taxa anual em % (ex.: ``12.5``) → pontos-base inteiros (``1250``)."""
    if value is None or isinstance(value, bool):
        return None
    try:
        bps = (Decimal(str(value)) * 100).quantize(
            Decimal("1"), rounding=ROUND_HALF_UP
        )
    except (InvalidOperation, ValueError, OverflowError, ArithmeticError):
        return None
    result = int(bps)
    return result if 0 <= result <= 100_000 else None


def _loan_annual_rate_bps(merged: dict) -> int | None:
    # Formas aceitas, em ordem: bps explícito, percentual anual explícito e
    # `interestRate`/`annualRate` tratados como percentual anual (a forma
    # documentada dos produtos de crédito). Nada é inventado: sem nenhum
    # campo de taxa reconhecido, o resultado é `None` e o desktop usa o
    # passivo manual em vez de um cronograma com taxa zero presumida.
    direct = _int_or_none(
        _first_present(
            merged,
            "annualRateBps",
            "annualInterestRateBps",
            "interestRateBps",
        )
    )
    if direct is not None and 0 <= direct <= 100_000:
        return direct
    percent = _first_present(
        merged,
        "annualRatePercent",
        "annualInterestRatePercent",
        "fixedAnnualRate",
        "annualRate",
        "interestRate",
    )
    return _rate_bps_from_percent(percent)


def normalize_loan(raw: dict) -> dict | None:
    """Normaliza uma operação de crédito da Pluggy (``GET /loans``).

    A Pluggy aninha parte dos campos em ``creditData``; a normalização lê
    os dois níveis (topo tem precedência). Valores monetários saem em
    centavos inteiros, a taxa anual em pontos-base e as datas civis.
    ``outstandingBalance`` é o saldo devedor em aberto (``abs`` do campo
    de saldo quando ele vem com sinal de dívida). Sem ``id`` a operação é
    descartada; campos ausentes viram ``None`` (nunca presumidos).
    """
    if not isinstance(raw, dict) or raw.get("id") is None:
        return None
    credit = raw.get("creditData") if isinstance(raw.get("creditData"), dict) else {}
    merged: dict = {**credit, **raw}

    principal = to_cents(
        _first_present(
            merged,
            "principal",
            "principalAmount",
            "disbursedAmount",
            "amount",
            "totalAmount",
        )
    )
    outstanding_raw = _first_present(
        merged,
        "outstandingBalance",
        "outstanding",
        "debtBalance",
        "balance",
    )
    outstanding = to_cents(outstanding_raw)
    if outstanding is not None:
        outstanding = abs(outstanding)

    term = _int_or_none(
        _first_present(
            merged,
            "termMonths",
            "loanTermMonths",
            "totalInstallments",
            "installments",
            "numberOfInstallments",
            "installmentCount",
        )
    )
    if term is not None and not (0 < term <= 600):
        term = None

    paid = _int_or_none(
        _first_present(merged, "paidInstallments", "installmentsPaid", "currentInstallment")
    )

    start = civil_date(
        _first_present(
            merged,
            "startDate",
            "disbursementDate",
            "disbursedDate",
            "contractDate",
            "date",
        )
    )
    next_due = civil_date(
        _first_present(merged, "nextDueDate", "nextPaymentDate", "firstDueDate")
    )
    final_due = civil_date(
        _first_present(merged, "finalDueDate", "maturityDate", "dueDate")
    )

    due_day = _int_or_none(_first_present(merged, "dueDay", "paymentDay"))
    if due_day is None or not (1 <= due_day <= 31):
        due_day = _day_of_month(next_due) or _day_of_month(start)

    system_raw = _str_or_none(
        _first_present(merged, "system", "amortizationSystem")
    )
    system = None
    if system_raw is not None:
        lowered = system_raw.strip().lower()
        if lowered in ("price", "sac"):
            system = lowered

    return {
        "externalId": str(raw.get("id")),
        "name": _str_or_none(merged.get("name"))
        or _str_or_none(merged.get("marketingName"))
        or "Operação de crédito",
        "accountExternalId": _str_or_none(
            _first_present(merged, "accountId", "account_id")
        ),
        "type": _str_or_none(
            _first_present(merged, "type", "subtype", "loanType", "creditType")
        ),
        "principal": principal,
        "outstandingBalance": outstanding,
        "annualRateBps": _loan_annual_rate_bps(merged),
        "termMonths": term,
        "paidInstallments": paid,
        "system": system,
        "currency": _currency(merged),
        "startDate": start,
        "dueDay": due_day,
        "nextDueDate": next_due,
        "finalDueDate": final_due,
        "status": _str_or_none(merged.get("status")),
    }


def normalize_transaction(raw: dict, account_external_id: str, is_card: bool) -> dict | None:
    if raw.get("id") is None:
        return None
    tx_status = str(raw.get("status") or "").strip().upper()
    if tx_status and tx_status != "POSTED":
        return None
    tx_date = civil_date(raw.get("date"))
    cents = to_cents(raw.get("amount"))
    if tx_date is None or cents is None or cents == 0:
        return None

    if is_card:
        # Cartões: positivo aumenta a dívida (compra/débito); negativo
        # reduz (pagamento/estorno/crédito).
        direction = "debit" if cents > 0 else "credit"
    else:
        raw_type = str(raw.get("type") or "").strip().upper()
        if raw_type == "DEBIT":
            direction = "debit"
        elif raw_type == "CREDIT":
            direction = "credit"
        else:
            direction = "debit" if cents < 0 else "credit"

    metadata = raw.get("creditCardMetadata")
    if not isinstance(metadata, dict):
        metadata = {}

    return {
        "externalId": str(raw.get("id")),
        "accountExternalId": str(account_external_id),
        "date": tx_date,
        "description": _str_or_none(raw.get("description"))
        or _str_or_none(raw.get("descriptionRaw"))
        or "Sem descrição",
        "amount": abs(cents),
        "direction": direction,
        "operationType": _str_or_none(raw.get("operationType")),
        "installmentNumber": _int_or_none(metadata.get("installmentNumber")),
        "totalInstallments": _int_or_none(metadata.get("totalInstallments")),
        "billId": _str_or_none(metadata.get("billId")),
    }


_PRODUCT_BY_PERMISSION = (
    ("accounts", "ACCOUNTS"),
    ("transactions", "TRANSACTIONS"),
    ("cards", "CREDIT_CARDS"),
    ("loans", "LOANS"),
    ("investments", "INVESTMENTS"),
)


def supports_from_products(products: object) -> list[str]:
    available = set()
    if isinstance(products, (list, tuple, set)):
        available = {str(item).strip().upper() for item in products}
    return [
        permission
        for permission, product in _PRODUCT_BY_PERMISSION
        if product in available
    ]


def normalize_connector(raw: dict) -> dict:
    is_sandbox = bool(raw.get("isSandbox"))
    is_open_finance = bool(raw.get("isOpenFinance"))
    if is_sandbox:
        note = "Conector sandbox da Pluggy, para testes com dados sintéticos."
    elif is_open_finance:
        note = "Open Finance Brasil via Pluggy."
    else:
        note = "Conector direto da Pluggy (não é Open Finance regulado)."
    return {
        "id": str(raw.get("id")),
        "name": _str_or_none(raw.get("name")) or "Instituição",
        "provider": "gateway",
        "isSandbox": is_sandbox,
        "supports": supports_from_products(raw.get("products")),
        "note": note,
    }
