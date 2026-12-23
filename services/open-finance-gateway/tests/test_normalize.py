from app.normalize import (
    account_kind,
    civil_date,
    normalize_card,
    normalize_investment,
    normalize_loan,
    normalize_transaction,
    supports_from_products,
    to_cents,
)


def test_to_cents_half_up_away_from_zero():
    assert to_cents("1.005") == 101
    assert to_cents("-1.005") == -101
    assert to_cents(2.675) == 268  # via str(), sem artefato binário do float
    assert to_cents("19.99") == 1999
    assert to_cents(0) == 0
    assert to_cents(None) is None
    assert to_cents("not-a-number") is None


def test_civil_date():
    assert civil_date("2026-12-20T00:00:00.000Z") == "2026-12-20"
    assert civil_date("2026-12-20") == "2026-12-20"
    assert civil_date("2026-13-01T00:00:00.000Z") is None
    assert civil_date(None) is None


def test_account_kind_mapping():
    base = {"type": "BANK", "currencyCode": "BRL"}
    assert account_kind({**base, "subtype": "CHECKING_ACCOUNT"}) == "checking"
    assert account_kind({**base, "subtype": "SAVINGS_ACCOUNT"}) == "savings"
    assert account_kind({**base, "subtype": "PAYMENT_ACCOUNT"}) == "payment"
    assert (
        account_kind(
            {**base, "subtype": "CHECKING_ACCOUNT", "currencyCode": "USD"}
        )
        == "international"
    )


def test_bank_transaction_uses_type_and_absolute_value():
    tx = normalize_transaction(
        {
            "id": "t1",
            "date": "2026-12-20T10:00:00.000Z",
            "amount": -45.70,
            "type": "DEBIT",
            "description": "Mercado",
        },
        "acc-1",
        is_card=False,
    )
    assert tx["amount"] == 4570
    assert tx["direction"] == "debit"


def test_card_transaction_uses_sign():
    purchase = normalize_transaction(
        {"id": "c1", "date": "2026-12-20", "amount": 120.50, "type": "CREDIT"},
        "card-1",
        is_card=True,
    )
    payment = normalize_transaction(
        {"id": "c2", "date": "2026-12-20", "amount": -250, "type": "DEBIT"},
        "card-1",
        is_card=True,
    )
    assert purchase["direction"] == "debit"
    assert payment["direction"] == "credit"
    assert payment["amount"] == 25000


def test_card_balance_preserves_sign():
    base = {
        "id": "card-1",
        "type": "CREDIT",
        "subtype": "CREDIT_CARD",
        "name": "Cartão",
        "number": "xxxx1234",
        "currencyCode": "BRL",
        "creditData": {"brand": "Visa", "creditLimit": 1000},
    }
    # Negativo = crédito/pagamento a maior (não vira dívida via abs).
    credit = normalize_card({**base, "balance": -12.34}, [], [])
    assert credit["balance"] == -1234
    # Positivo = dívida em aberto.
    debt = normalize_card({**base, "balance": 12.34}, [], [])
    assert debt["balance"] == 1234
    # Ausente = 0.
    missing = normalize_card(base, [], [])
    assert missing["balance"] == 0


def test_investment_never_invents_yield():
    investment = normalize_investment(
        {
            "id": "inv-1",
            "name": "CDB",
            "type": "FIXED_INCOME",
            "subtype": "CDB",
            "balance": 1000,
            "currencyCode": "BRL",
            "annualRate": 12.5,
            "rate": None,
            "fixedAnnualRate": None,
            "date": "2026-12-22T00:00:00.000Z",
        }
    )
    # annualRate (rentabilidade histórica) nunca vira rate/fixedAnnualRate.
    assert investment["rate"] is None
    assert investment["fixedAnnualRate"] is None
    assert investment["referenceDate"] == "2026-12-22"


def test_loan_normalization_top_level_and_credit_data():
    loan = normalize_loan(
        {
            "id": "loan-1",
            "name": "Financiamento Imobiliário",
            "accountId": "acc-check",
            "type": "FINANCING",
            "currencyCode": "BRL",
            "balance": -10500.50,
            "status": "ACTIVE",
            "creditData": {
                "principalAmount": 12000,
                "interestRate": 12.5,
                "totalInstallments": 12,
                "disbursementDate": "2026-01-10T00:00:00.000Z",
                "nextDueDate": "2027-01-15T00:00:00.000Z",
                "system": "SAC",
            },
        }
    )
    assert loan == {
        "externalId": "loan-1",
        "name": "Financiamento Imobiliário",
        "accountExternalId": "acc-check",
        "type": "FINANCING",
        "principal": 1200000,
        # Saldo devedor sai em centavos positivos (dívida), qualquer sinal.
        "outstandingBalance": 1050050,
        # 12,5% ao ano → 1250 bps.
        "annualRateBps": 1250,
        "termMonths": 12,
        "paidInstallments": None,
        "system": "sac",
        "currency": "BRL",
        "startDate": "2026-01-10",
        "dueDay": 15,
        "nextDueDate": "2027-01-15",
        "finalDueDate": None,
        "status": "ACTIVE",
    }


def test_loan_normalization_bps_direct_and_missing_fields():
    loan = normalize_loan(
        {
            "id": "loan-2",
            "balance": 500,
            "annualRateBps": 990,
            "installments": 36,
            "currencyCode": "USD",
        }
    )
    assert loan["annualRateBps"] == 990
    assert loan["termMonths"] == 36
    assert loan["principal"] is None
    assert loan["outstandingBalance"] == 50000
    assert loan["currency"] == "USD"
    assert loan["startDate"] is None
    assert loan["dueDay"] is None
    assert loan["name"] == "Operação de crédito"

    # Sem campo de taxa reconhecido: None, nunca zero presumido.
    sem_taxa = normalize_loan({"id": "loan-3", "balance": 10})
    assert sem_taxa["annualRateBps"] is None
    # Prazo fora da faixa do domínio é descartado, não truncado.
    prazo_ruim = normalize_loan({"id": "loan-4", "termMonths": 9999})
    assert prazo_ruim["termMonths"] is None
    # Sem id, a operação é descartada.
    assert normalize_loan({"name": "x"}) is None
    assert normalize_loan("não-dict") is None


def test_supports_includes_loans_only_when_product_declared():
    assert supports_from_products(["ACCOUNTS", "LOANS"]) == ["accounts", "loans"]
    assert supports_from_products(["ACCOUNTS"]) == ["accounts"]
