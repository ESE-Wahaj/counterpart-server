-- Somebody signed in with their browser passes that on to the desktop app. The pass works once, for two minutes, and only in the app that asked.
CREATE TABLE app_passes (hash text PRIMARY KEY, challenge text NOT NULL, user_id text NOT NULL REFERENCES users ON DELETE CASCADE, expires bigint NOT NULL);
