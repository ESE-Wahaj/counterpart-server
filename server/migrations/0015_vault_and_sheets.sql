-- A note keeps its place and its properties, so a vault that comes in goes out the same way.
-- folder: '' is the usual place for its kind, '.' the top of the vault. front: properties that mean something to the person, not to us, as they were written.
ALTER TABLE notes ADD COLUMN folder text NOT NULL DEFAULT '', ADD COLUMN front text NOT NULL DEFAULT '', ADD COLUMN tags text[] NOT NULL DEFAULT '{}', ADD COLUMN aliases text[] NOT NULL DEFAULT '{}';
-- Pictures and other files that notes show. The content is a blob like any other.
CREATE TABLE attachments (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, path text NOT NULL, hash bytea NOT NULL, size integer NOT NULL, author text NOT NULL REFERENCES users, at bigint NOT NULL DEFAULT now_ms(), PRIMARY KEY (project_id, path));
CREATE UNIQUE INDEX attachments_case ON attachments (project_id, lower(path));
-- The desktop app only: which project is kept as a folder on this computer, and for whom.
CREATE TABLE vault_folders (project_id text PRIMARY KEY REFERENCES projects ON DELETE CASCADE, user_id text NOT NULL REFERENCES users ON DELETE CASCADE, path text NOT NULL, at bigint, said text NOT NULL DEFAULT '');

-- Tables the whole team and its agents fill in. A project has one of kind 'cases': its test cases, which test runs answer.
ALTER TABLE projects ADD COLUMN next_sheet integer NOT NULL DEFAULT 1;
CREATE TABLE sheets (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, number integer NOT NULL, title text NOT NULL, about text NOT NULL DEFAULT '', kind text NOT NULL DEFAULT 'plain' CHECK (kind IN ('plain','cases')), columns jsonb NOT NULL, next_row integer NOT NULL DEFAULT 1, author text NOT NULL REFERENCES users, created bigint NOT NULL DEFAULT now_ms(), updated bigint NOT NULL DEFAULT now_ms(), PRIMARY KEY (project_id, number));
CREATE UNIQUE INDEX sheets_title ON sheets (project_id, lower(title));
CREATE UNIQUE INDEX sheets_cases ON sheets (project_id) WHERE kind = 'cases';
CREATE TABLE sheet_rows (project_id text NOT NULL, sheet integer NOT NULL, n integer NOT NULL, cells jsonb NOT NULL, edition integer NOT NULL DEFAULT 1, author text NOT NULL REFERENCES users, app text, created bigint NOT NULL DEFAULT now_ms(), updated bigint NOT NULL DEFAULT now_ms(), PRIMARY KEY (project_id, sheet, n), FOREIGN KEY (project_id, sheet) REFERENCES sheets ON DELETE CASCADE);
-- What a row was before each change, so nothing anyone wrote is lost.
CREATE TABLE sheet_changes (id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, project_id text NOT NULL, sheet integer NOT NULL, n integer NOT NULL, at bigint NOT NULL DEFAULT now_ms(), author text NOT NULL REFERENCES users, app text, was jsonb, FOREIGN KEY (project_id, sheet) REFERENCES sheets ON DELETE CASCADE);
CREATE INDEX sheet_changes_row ON sheet_changes (project_id, sheet, n, id DESC);
CREATE TABLE case_results (project_id text NOT NULL, n integer NOT NULL, run integer NOT NULL, result text NOT NULL CHECK (result IN ('passed','failed','blocked')), detail text NOT NULL DEFAULT '', PRIMARY KEY (project_id, n, run), FOREIGN KEY (project_id, run) REFERENCES test_runs ON DELETE CASCADE);
