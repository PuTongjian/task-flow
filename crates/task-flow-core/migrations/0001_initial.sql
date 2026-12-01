CREATE TABLE records (
  kind TEXT NOT NULL,
  id TEXT NOT NULL,
  project_id TEXT NOT NULL,
  revision INTEGER NOT NULL,
  data TEXT NOT NULL,
  PRIMARY KEY (kind, id, revision)
);
CREATE INDEX records_project ON records(project_id, kind, id, revision DESC);

CREATE TABLE projects (
  id TEXT PRIMARY KEY,
  root TEXT NOT NULL UNIQUE
);

CREATE TABLE runs (
  id TEXT PRIMARY KEY,
  project_id TEXT NOT NULL REFERENCES projects(id),
  repo TEXT NOT NULL,
  task_id TEXT NOT NULL,
  request_id TEXT,
  phase TEXT NOT NULL,
  created_at TEXT NOT NULL,
  data TEXT NOT NULL,
  UNIQUE(project_id, request_id)
);
CREATE UNIQUE INDEX one_active_run_per_repo ON runs(repo) WHERE phase IN ('executing', 'verifying');
CREATE INDEX runs_queue ON runs(phase, created_at, id);

CREATE TABLE reviews (
  run_id TEXT PRIMARY KEY REFERENCES runs(id),
  data TEXT NOT NULL
);

CREATE TABLE run_events (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  run_id TEXT NOT NULL REFERENCES runs(id),
  at TEXT NOT NULL,
  kind TEXT NOT NULL,
  message TEXT NOT NULL
);
CREATE INDEX events_run ON run_events(run_id, seq);

CREATE TABLE drafts (
  id TEXT PRIMARY KEY,
  project_id TEXT NOT NULL REFERENCES projects(id),
  applied INTEGER NOT NULL DEFAULT 0,
  data TEXT NOT NULL
);

CREATE TABLE exports (
  project_id TEXT NOT NULL REFERENCES projects(id),
  path TEXT NOT NULL,
  content TEXT NOT NULL,
  last_hash TEXT,
  error TEXT,
  pending INTEGER NOT NULL DEFAULT 1,
  PRIMARY KEY (project_id, path)
);
