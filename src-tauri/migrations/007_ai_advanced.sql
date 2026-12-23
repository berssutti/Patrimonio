-- Esquema 7 (Fase 6A do plano de lacunas): registro de uso/custo da IA e
-- fundação dos relatórios proativos da Fase 6B.
--
-- Convenções:
-- - ai_usage: uma linha por chamada ao provedor concluída (resposta válida).
--   month é 'YYYY-MM' (UTC, derivado de created_at na gravação) para o
--   consumo/limite mensal ser uma consulta indexada; a virada de mês zera o
--   total exibido porque as linhas antigas ficam em outro mês.
--   input_tokens/output_tokens são inteiros >= 0 (0 quando o provedor não
--   devolveu o uso e a estimativa por caracteres também não foi possível);
--   cost_usd_micros é o custo estimado em milionésimos de dólar (inteiro,
--   nunca ponto flutuante no banco). estimated=1 quando tokens ou preço
--   foram estimados/desconhecidos (ver ai::usage); price_known=0 quando
--   não há preço padrão nem configurado para provedor/modelo (custo 0).
--   conversation_id/user_id são o escopo da chamada (user_id '' = legado
--   sem perfil); nenhuma chave de API é gravada aqui.
-- - ai_reports: relatórios proativos da 6B (tipo, período, conteúdo e
--   evidências). A unicidade (user_id, type, period) deduplica a geração
--   do mesmo relatório no período; read_at NULL = não lido. Nenhuma
--   geração automática é criada nesta fase — só a tabela e os helpers.
BEGIN;
CREATE TABLE IF NOT EXISTS ai_usage(
  id TEXT PRIMARY KEY,
  created_at TEXT NOT NULL,
  month TEXT NOT NULL CHECK(length(month) = 7),
  provider TEXT NOT NULL,
  protocol TEXT NOT NULL DEFAULT '',
  model TEXT NOT NULL,
  activity TEXT NOT NULL,
  input_tokens INTEGER NOT NULL DEFAULT 0 CHECK(input_tokens >= 0),
  output_tokens INTEGER NOT NULL DEFAULT 0 CHECK(output_tokens >= 0),
  cost_usd_micros INTEGER NOT NULL DEFAULT 0 CHECK(cost_usd_micros >= 0),
  estimated INTEGER NOT NULL DEFAULT 0 CHECK(estimated IN (0, 1)),
  price_known INTEGER NOT NULL DEFAULT 1 CHECK(price_known IN (0, 1)),
  conversation_id TEXT,
  user_id TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS ai_usage_month ON ai_usage(month, created_at);
CREATE INDEX IF NOT EXISTS ai_usage_conversation ON ai_usage(conversation_id, created_at);
CREATE INDEX IF NOT EXISTS ai_usage_provider_model ON ai_usage(provider, model, created_at);
CREATE TABLE IF NOT EXISTS ai_reports(
  id TEXT PRIMARY KEY,
  type TEXT NOT NULL,
  period TEXT NOT NULL,
  content TEXT NOT NULL,
  evidence_json TEXT NOT NULL DEFAULT '[]',
  created_at TEXT NOT NULL,
  read_at TEXT,
  user_id TEXT NOT NULL DEFAULT '',
  UNIQUE(user_id, type, period)
);
CREATE INDEX IF NOT EXISTS ai_reports_user_created ON ai_reports(user_id, created_at DESC);
CREATE INDEX IF NOT EXISTS ai_reports_unread ON ai_reports(user_id, type, period) WHERE read_at IS NULL;
PRAGMA user_version=7;
COMMIT;
