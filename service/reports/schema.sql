-- What people have written, and which files belong to it. The files themselves are in the key-value store.
CREATE TABLE IF NOT EXISTS reports (
  id TEXT PRIMARY KEY,
  at INTEGER NOT NULL,
  name TEXT NOT NULL,
  text TEXT NOT NULL,
  about TEXT NOT NULL,
  -- [{ "name": "...", "size": 1 }]
  files TEXT NOT NULL,
  -- One bit for each file that has arrived.
  arrived INTEGER NOT NULL DEFAULT 0,
  -- SHA-256 of what whoever wrote it needs to send the files.
  upload TEXT NOT NULL,
  seen INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS reports_at ON reports (at);
-- How many came from where within the hour. The place is a hash that changes every day, and is forgotten after one.
CREATE TABLE IF NOT EXISTS visits (place TEXT PRIMARY KEY, at INTEGER NOT NULL, count INTEGER NOT NULL);
