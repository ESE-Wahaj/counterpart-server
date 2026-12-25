-- What people and their agents said while they worked, and what came out of it.
-- A chat belongs to its person. Others see it only after that person shares it.
CREATE TABLE chats (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, number integer NOT NULL, user_id text NOT NULL REFERENCES users ON DELETE CASCADE, agent text NOT NULL, source text NOT NULL, title text NOT NULL, shared boolean NOT NULL DEFAULT false, started bigint NOT NULL, updated bigint NOT NULL, lines integer NOT NULL DEFAULT 0, bytes bigint NOT NULL DEFAULT 0, PRIMARY KEY (project_id, number), UNIQUE (project_id, user_id, source));
CREATE INDEX chats_recent ON chats (project_id, updated DESC);
CREATE TABLE chat_lines (project_id text NOT NULL, chat integer NOT NULL, n integer NOT NULL, who text NOT NULL CHECK (who IN ('person','agent','step')), at bigint NOT NULL, text text NOT NULL, file text, words tsvector GENERATED ALWAYS AS (to_tsvector('simple', left(text, 200000))) STORED, PRIMARY KEY (project_id, chat, n), FOREIGN KEY (project_id, chat) REFERENCES chats ON DELETE CASCADE);
CREATE INDEX chat_lines_words ON chat_lines USING gin (words);
CREATE INDEX chat_lines_file ON chat_lines (project_id, file) WHERE file IS NOT NULL;
ALTER TABLE projects ADD COLUMN next_chat integer NOT NULL DEFAULT 1, ADD COLUMN chats boolean NOT NULL DEFAULT true, ADD COLUMN chat_days integer NOT NULL DEFAULT 365;
CREATE INDEX versions_author ON versions (project_id, author, at);
