-- Esquema 8 (Fase 8A do plano de lacunas): auditoria detalhada e histórico.
-- Estende a tabela `audit` (criada na 001) sem remover nada dos registros
-- antigos: `user_id` (autor; '' = legado/sem perfil), `entity_id`
-- (identificador da entidade afetada; registros antigos recebem o valor de
-- `record`), `before_json`/`after_json` (estado redigido antes/depois,
-- limitados pela aplicação) e `created_at` (preenchido a partir de `time`
-- nos registros antigos). O livro-razão persistido usa as tabelas
-- `journal_entries`/`postings` da migração 006 (não editada): esta migração
-- só evolui a auditoria e não altera o documento da família.
BEGIN;
ALTER TABLE audit ADD COLUMN user_id TEXT NOT NULL DEFAULT '';
ALTER TABLE audit ADD COLUMN entity_id TEXT;
ALTER TABLE audit ADD COLUMN before_json TEXT;
ALTER TABLE audit ADD COLUMN after_json TEXT;
ALTER TABLE audit ADD COLUMN created_at TEXT;
UPDATE audit SET created_at = time, entity_id = record;
CREATE INDEX IF NOT EXISTS audit_created ON audit(created_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS audit_user_created ON audit(user_id, created_at DESC);
CREATE INDEX IF NOT EXISTS audit_entity ON audit(collection, entity_id, created_at DESC);
CREATE INDEX IF NOT EXISTS audit_operation_created ON audit(operation, created_at DESC);
PRAGMA user_version=8;
COMMIT;
