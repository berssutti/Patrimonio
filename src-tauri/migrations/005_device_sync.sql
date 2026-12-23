BEGIN;
CREATE TABLE IF NOT EXISTS device_sync_settings(
  id INTEGER PRIMARY KEY CHECK(id=1),
  device_id TEXT NOT NULL,
  device_name TEXT NOT NULL,
  folder_path TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS device_sync_runs(
  id TEXT PRIMARY KEY,
  started_at TEXT NOT NULL,
  finished_at TEXT,
  status TEXT NOT NULL,
  direction TEXT NOT NULL,
  peers INTEGER NOT NULL DEFAULT 0,
  added INTEGER NOT NULL DEFAULT 0,
  updated INTEGER NOT NULL DEFAULT 0,
  deleted INTEGER NOT NULL DEFAULT 0,
  conflicts INTEGER NOT NULL DEFAULT 0,
  report TEXT NOT NULL,
  error_message TEXT
);
CREATE INDEX IF NOT EXISTS device_sync_runs_started ON device_sync_runs(started_at DESC);
ALTER TABLE ai_conversations ADD COLUMN user_id TEXT NOT NULL DEFAULT '';
CREATE INDEX IF NOT EXISTS ai_conversations_user ON ai_conversations(user_id, updated_at DESC);
PRAGMA user_version=5;
COMMIT;
