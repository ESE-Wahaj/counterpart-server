-- A buyer can ask for the money back within the first days. A person sends it back.
ALTER TABLE licence_orders ADD COLUMN refund_asked bigint, ADD COLUMN refund_why text NOT NULL DEFAULT '';
