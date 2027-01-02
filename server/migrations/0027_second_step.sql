-- Two-step sign-in: a code from the person's phone after their password, or after Google or GitHub.
-- `since` is empty until the first code proved that the phone has the key. `last` is the newest code that was used, so none works twice.
CREATE TABLE second_steps (user_id text PRIMARY KEY REFERENCES users ON DELETE CASCADE, sealed bytea NOT NULL, since bigint, last bigint NOT NULL DEFAULT 0, spare text[] NOT NULL DEFAULT '{}');
-- Somebody who passed the first step and not the second one yet. It opens nothing.
CREATE TABLE half_ins (hash text PRIMARY KEY, user_id text NOT NULL REFERENCES users ON DELETE CASCADE, tries integer NOT NULL DEFAULT 0, expires bigint NOT NULL);
