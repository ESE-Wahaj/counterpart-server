-- What a call can answer: a sample for each status, written by hand, read from a file, or kept from a real answer.
ALTER TABLE calls ADD COLUMN examples jsonb NOT NULL DEFAULT '[]';
