-- Esquema 6 (Fase 0 do plano de lacunas): fundação do livro-razão persistido.
-- Apenas cria as tabelas-base vazias; o documento JSON da família continua
-- sendo a fonte de verdade nesta fase. A gravação transacional das partidas,
-- o backfill a partir do documento e a verificação de saldos são da Fase 8
-- (ver docs/PLANO-LACUNAS.md, item 8.1, e docs/CHECKLIST-COLECAO.md).
--
-- Convenções:
-- - journal_entries: um lançamento contábil (diário) por evento de origem.
--   O vínculo com a origem é (origin_collection, origin_id), ex.:
--   ('transactions', <id da transação>). reversal_of_id aponta para o
--   lançamento original quando este lançamento estorna aquele.
-- - postings: partidas dobradas do lançamento. amount_cents é assinado, em
--   centavos inteiros: positivo = débito na conta, negativo = crédito.
--   A soma das partidas de um lançamento deve ser zero; o SQLite não tem
--   CHECK sobre agregados e as partidas são inseridas uma a uma, portanto
--   essa invariante é verificada pela aplicação (Fase 8), não por trigger.
-- - account_id é uma chave de conta contábil em texto livre: pode ser o id
--   de uma conta do documento, o id de um investimento (contrapartida de
--   aporte/resgate) ou um balde sistêmico ('income', 'expense'), espelhando
--   as contrapartidas que o snapshot atual já gera em `postings`.
-- - currency: código ISO 4217 de três letras em maiúsculas. Valores
--   monetários são sempre centavos inteiros, nunca ponto flutuante.
BEGIN;
CREATE TABLE IF NOT EXISTS journal_entries(
  id TEXT PRIMARY KEY,
  entry_date TEXT NOT NULL,
  description TEXT NOT NULL DEFAULT '',
  currency TEXT NOT NULL CHECK(length(currency) = 3 AND currency = upper(currency)),
  origin_collection TEXT NOT NULL,
  origin_id TEXT NOT NULL,
  reversal_of_id TEXT REFERENCES journal_entries(id),
  created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE INDEX IF NOT EXISTS journal_entries_date ON journal_entries(entry_date, id);
CREATE INDEX IF NOT EXISTS journal_entries_origin ON journal_entries(origin_collection, origin_id);
CREATE INDEX IF NOT EXISTS journal_entries_currency_date ON journal_entries(currency, entry_date);
CREATE TABLE IF NOT EXISTS postings(
  id TEXT PRIMARY KEY,
  journal_entry_id TEXT NOT NULL REFERENCES journal_entries(id),
  account_id TEXT NOT NULL,
  counterpart_account_id TEXT,
  amount_cents INTEGER NOT NULL CHECK(amount_cents <> 0),
  currency TEXT NOT NULL CHECK(length(currency) = 3 AND currency = upper(currency)),
  created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE INDEX IF NOT EXISTS postings_entry ON postings(journal_entry_id, id);
CREATE INDEX IF NOT EXISTS postings_account ON postings(account_id, currency, created_at);
CREATE INDEX IF NOT EXISTS postings_counterpart ON postings(counterpart_account_id);
PRAGMA user_version=6;
COMMIT;
