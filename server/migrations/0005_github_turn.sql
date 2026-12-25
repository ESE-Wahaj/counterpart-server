-- Until when somebody is syncing this project with GitHub. Two at once could mistake work that is on its way for deleted files.
ALTER TABLE github ADD COLUMN busy bigint NOT NULL DEFAULT 0;
