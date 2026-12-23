BEGIN;
CREATE TABLE IF NOT EXISTS ai_settings(
  id INTEGER PRIMARY KEY CHECK(id=1),
  settings TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS ai_conversations(
  id TEXT PRIMARY KEY,
  title TEXT NOT NULL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS ai_messages(
  id TEXT PRIMARY KEY,
  conversation_id TEXT NOT NULL,
  role TEXT NOT NULL CHECK(role IN ('user','assistant')),
  content TEXT NOT NULL,
  meta TEXT,
  created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS ai_messages_conversation ON ai_messages(conversation_id, created_at);
CREATE TABLE IF NOT EXISTS ai_tool_runs(
  id TEXT PRIMARY KEY,
  conversation_id TEXT NOT NULL,
  message_id TEXT,
  tool TEXT NOT NULL,
  args TEXT NOT NULL,
  result TEXT NOT NULL,
  created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS ai_tool_runs_conversation ON ai_tool_runs(conversation_id, created_at);
PRAGMA user_version=3;
COMMIT;
