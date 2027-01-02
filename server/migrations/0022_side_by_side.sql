-- One sign-in is often held by several windows of the same app. When one of them renews, the others keep working.
CREATE TABLE token_twins (hash text PRIMARY KEY, token text NOT NULL REFERENCES tokens ON DELETE CASCADE, expires bigint NOT NULL, refresh text UNIQUE, refresh_until bigint);
CREATE INDEX token_twins_token ON token_twins (token);
