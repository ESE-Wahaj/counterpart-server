-- An order has a number, a price and an end, so a buyer can follow it.
ALTER TABLE licence_orders DROP CONSTRAINT licence_orders_state_check;
ALTER TABLE licence_orders ADD CONSTRAINT licence_orders_state_check CHECK (state IN ('open','done','declined','cancelled','refunded'));
ALTER TABLE licence_orders ADD COLUMN number bigint GENERATED ALWAYS AS IDENTITY (START WITH 1001), ADD COLUMN price numeric(10,2), ADD COLUMN payment text, ADD COLUMN paid bigint;
-- What the payment company told us. Each message counts once, however often it is sent.
CREATE TABLE payments (id text PRIMARY KEY, at bigint NOT NULL DEFAULT now_ms(), kind text NOT NULL, payment text NOT NULL, order_id text, amount numeric(10,2) NOT NULL DEFAULT 0, currency text NOT NULL DEFAULT '', said text NOT NULL DEFAULT '');
CREATE INDEX payments_payment ON payments (payment);

-- How long an agent stays connected is chosen by the person who lets it in.
ALTER TABLE oauth_codes ADD COLUMN ends bigint;
ALTER TABLE tokens ADD COLUMN ends bigint;

-- What agents looked for and nobody has written down yet.
CREATE TABLE unanswered (id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, words text NOT NULL, question text NOT NULL, times integer NOT NULL DEFAULT 1, first bigint NOT NULL DEFAULT now_ms(), last bigint NOT NULL DEFAULT now_ms(), closed boolean NOT NULL DEFAULT false, UNIQUE (project_id, words));
-- Which notes agents really use.
ALTER TABLE notes ADD COLUMN reads integer NOT NULL DEFAULT 0, ADD COLUMN read_at bigint;

-- The files of every open pull request, so an agent hears about work that is only on GitHub.
ALTER TABLE pulls ADD COLUMN files text[] NOT NULL DEFAULT '{}';
