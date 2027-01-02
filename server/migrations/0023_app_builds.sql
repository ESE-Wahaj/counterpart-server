-- A run can test a finished app, such as an APK, instead of code. { url, name, sha256 }
ALTER TABLE test_runs ADD COLUMN build jsonb;
