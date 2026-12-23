BEGIN;
CREATE TABLE IF NOT EXISTS open_finance_settings(
  id INTEGER PRIMARY KEY CHECK(id=1),
  gateway_url TEXT NOT NULL DEFAULT ''
);
CREATE TABLE IF NOT EXISTS open_finance_connections(
  id TEXT PRIMARY KEY,
  provider TEXT NOT NULL,
  provider_connection_id TEXT,
  institution_id TEXT NOT NULL,
  institution_name TEXT NOT NULL,
  status TEXT NOT NULL,
  status_reason TEXT,
  authorization_url TEXT,
  last_synced_at TEXT,
  next_retry_at TEXT,
  retry_count INTEGER NOT NULL DEFAULT 0,
  last_error_code TEXT,
  last_error_message TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS open_finance_connections_status ON open_finance_connections(status, updated_at);
CREATE INDEX IF NOT EXISTS open_finance_connections_provider ON open_finance_connections(provider, institution_id);
CREATE TABLE IF NOT EXISTS open_finance_consents(
  id TEXT PRIMARY KEY,
  connection_id TEXT NOT NULL UNIQUE REFERENCES open_finance_connections(id),
  status TEXT NOT NULL,
  permissions TEXT NOT NULL,
  granted_at TEXT,
  expires_at TEXT,
  revoked_at TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS open_finance_consents_status ON open_finance_consents(status, expires_at);
CREATE TABLE IF NOT EXISTS open_finance_links(
  id TEXT PRIMARY KEY,
  connection_id TEXT NOT NULL REFERENCES open_finance_connections(id),
  kind TEXT NOT NULL,
  external_id TEXT NOT NULL,
  local_id TEXT NOT NULL,
  metadata TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  UNIQUE(connection_id, kind, external_id)
);
CREATE INDEX IF NOT EXISTS open_finance_links_local ON open_finance_links(local_id, kind);
CREATE INDEX IF NOT EXISTS open_finance_links_connection ON open_finance_links(connection_id, kind);
CREATE TABLE IF NOT EXISTS open_finance_external_transactions(
  id TEXT PRIMARY KEY,
  connection_id TEXT NOT NULL REFERENCES open_finance_connections(id),
  external_id TEXT NOT NULL,
  account_external_id TEXT NOT NULL,
  local_account_id TEXT,
  local_transaction_id TEXT,
  fingerprint TEXT NOT NULL,
  snapshot TEXT NOT NULL,
  status TEXT NOT NULL,
  last_seen_run_id TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  UNIQUE(connection_id, external_id)
);
CREATE INDEX IF NOT EXISTS open_finance_external_tx_account ON open_finance_external_transactions(connection_id, account_external_id, local_transaction_id);
CREATE INDEX IF NOT EXISTS open_finance_external_tx_local ON open_finance_external_transactions(local_transaction_id);
CREATE TABLE IF NOT EXISTS open_finance_external_bills(
  id TEXT PRIMARY KEY,
  connection_id TEXT NOT NULL REFERENCES open_finance_connections(id),
  card_external_id TEXT NOT NULL,
  bill_external_id TEXT NOT NULL,
  amount INTEGER,
  closing_date TEXT,
  due_date TEXT,
  snapshot TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  UNIQUE(connection_id, card_external_id, bill_external_id)
);
CREATE INDEX IF NOT EXISTS open_finance_external_bills_card ON open_finance_external_bills(connection_id, card_external_id, amount);
CREATE TABLE IF NOT EXISTS open_finance_sync_policies(
  connection_id TEXT PRIMARY KEY REFERENCES open_finance_connections(id),
  auto_sync_enabled INTEGER NOT NULL DEFAULT 1,
  sync_interval_hours INTEGER NOT NULL DEFAULT 24 CHECK(sync_interval_hours IN (6, 12, 24)),
  updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS open_finance_sync_runs(
  id TEXT PRIMARY KEY,
  connection_id TEXT NOT NULL REFERENCES open_finance_connections(id),
  trigger TEXT NOT NULL,
  status TEXT NOT NULL,
  started_at TEXT NOT NULL,
  finished_at TEXT,
  duration_ms INTEGER,
  counts TEXT NOT NULL,
  error_code TEXT,
  error_message TEXT
);
CREATE INDEX IF NOT EXISTS open_finance_runs_connection ON open_finance_sync_runs(connection_id, started_at DESC);
CREATE TABLE IF NOT EXISTS open_finance_reviews(
  id TEXT PRIMARY KEY,
  connection_id TEXT NOT NULL REFERENCES open_finance_connections(id),
  kind TEXT NOT NULL,
  external_id TEXT NOT NULL,
  local_id TEXT,
  title TEXT NOT NULL,
  summary TEXT NOT NULL,
  before_json TEXT NOT NULL,
  after_json TEXT,
  after_snapshot TEXT,
  fingerprint_after TEXT,
  status TEXT NOT NULL,
  created_at TEXT NOT NULL,
  resolved_at TEXT
);
CREATE INDEX IF NOT EXISTS open_finance_reviews_status ON open_finance_reviews(status, created_at DESC);
CREATE INDEX IF NOT EXISTS open_finance_reviews_connection ON open_finance_reviews(connection_id, status, created_at DESC);
CREATE UNIQUE INDEX IF NOT EXISTS open_finance_reviews_pending_unique
  ON open_finance_reviews(connection_id, kind, external_id) WHERE status='pending';
PRAGMA user_version=4;
COMMIT;
