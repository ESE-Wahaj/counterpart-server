-- Webhooks: another program hears what happens in a project. `sealed` holds the address and the key for signatures.
CREATE TABLE hooks (id text PRIMARY KEY, project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, name text NOT NULL, sealed bytea NOT NULL, host text NOT NULL, events text[] NOT NULL, active boolean NOT NULL DEFAULT true, fails integer NOT NULL DEFAULT 0, problem text, by_whom text NOT NULL, created bigint NOT NULL DEFAULT now_ms());
CREATE INDEX hooks_project ON hooks (project_id);
-- What has to be sent is written down together with what happened, so nothing is lost when the other side or this server is down. `next` is empty when there is nothing left to do.
CREATE TABLE hook_posts (id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, hook text NOT NULL REFERENCES hooks ON DELETE CASCADE, event text NOT NULL, data jsonb NOT NULL, at bigint NOT NULL DEFAULT now_ms(), tries integer NOT NULL DEFAULT 0, next bigint DEFAULT now_ms(), status integer, problem text, sent bigint);
CREATE INDEX hook_posts_due ON hook_posts (next) WHERE next IS NOT NULL;
CREATE INDEX hook_posts_hook ON hook_posts (hook, id DESC);

CREATE FUNCTION hook_out(p text, what text, d jsonb) RETURNS void LANGUAGE sql AS $$
  INSERT INTO hook_posts (hook, event, data) SELECT id, what, d FROM hooks WHERE project_id = p AND active AND what = ANY(events);
$$;
CREATE FUNCTION name_of(who text) RETURNS text LANGUAGE sql STABLE AS $$ SELECT name FROM users WHERE id = who $$;

CREATE FUNCTION request_hook() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE d jsonb;
BEGIN
  IF NEW.imported OR (TG_OP = 'UPDATE' AND NEW.state = OLD.state AND NEW.assignee IS NOT DISTINCT FROM OLD.assignee) OR NOT EXISTS (SELECT 1 FROM hooks WHERE project_id = NEW.project_id AND active) THEN RETURN NULL; END IF;
  d := jsonb_build_object('number', NEW.number, 'title', NEW.title, 'state', NEW.state, 'from', name_of(NEW.requester), 'to', name_of(NEW.assignee), 'pull_url', NEW.pull_url, 'page', 'requests/' || NEW.number);
  IF TG_OP = 'INSERT' THEN PERFORM hook_out(NEW.project_id, 'request.created', d); ELSE PERFORM hook_out(NEW.project_id, 'request.changed', d || jsonb_build_object('before', OLD.state)); END IF;
  RETURN NULL;
END $$;
CREATE TRIGGER request_hook AFTER INSERT OR UPDATE OF state, assignee ON requests FOR EACH ROW EXECUTE FUNCTION request_hook();

CREATE FUNCTION goal_hook() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'UPDATE' AND NEW.state = OLD.state THEN RETURN NULL; END IF;
  PERFORM hook_out(NEW.project_id, 'goal.changed', jsonb_build_object('number', NEW.number, 'title', NEW.title, 'state', NEW.state, 'from', name_of(NEW.creator), 'page', 'goals/' || NEW.number));
  RETURN NULL;
END $$;
CREATE TRIGGER goal_hook AFTER INSERT OR UPDATE OF state ON goals FOR EACH ROW EXECUTE FUNCTION goal_hook();

CREATE FUNCTION note_hook() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.kind <> 'decision' OR (TG_OP = 'UPDATE' AND NEW.state = OLD.state AND NEW.kind = OLD.kind AND NEW.edition = OLD.edition) THEN RETURN NULL; END IF;
  PERFORM hook_out(NEW.project_id, 'decision.changed', jsonb_build_object('number', NEW.number, 'title', NEW.title, 'state', NEW.state, 'edition', NEW.edition, 'from', name_of(NEW.author), 'page', 'notes/' || NEW.number));
  RETURN NULL;
END $$;
CREATE TRIGGER note_hook AFTER INSERT OR UPDATE OF state, kind, edition ON notes FOR EACH ROW EXECUTE FUNCTION note_hook();

CREATE FUNCTION version_hook() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  PERFORM hook_out(NEW.project_id, 'version.shared', jsonb_build_object('number', NEW.number, 'message', left(NEW.message, 500), 'request', NEW.request, 'from', name_of(NEW.author), 'page', 'history/' || NEW.number));
  RETURN NULL;
END $$;
CREATE TRIGGER version_hook AFTER INSERT ON versions FOR EACH ROW EXECUTE FUNCTION version_hook();

CREATE FUNCTION test_hook() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.state NOT IN ('done', 'lost') OR (TG_OP = 'UPDATE' AND NEW.state = OLD.state) THEN RETURN NULL; END IF;
  PERFORM hook_out(NEW.project_id, 'test.finished', jsonb_build_object('number', NEW.number, 'state', NEW.state, 'passed', NEW.passed, 'failed', NEW.failed, 'blocked', NEW.blocked, 'place', NEW.place, 'branch', NEW.branch, 'pull', NEW.pull, 'from', name_of(NEW.computer), 'page', 'tests/' || NEW.number));
  RETURN NULL;
END $$;
CREATE TRIGGER test_hook AFTER INSERT OR UPDATE OF state ON test_runs FOR EACH ROW EXECUTE FUNCTION test_hook();

CREATE FUNCTION deploy_hook() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'UPDATE' AND NEW.state = OLD.state THEN RETURN NULL; END IF;
  PERFORM hook_out(NEW.project_id, 'release.changed', jsonb_build_object('place', NEW.place, 'state', NEW.state, 'version', NEW.version, 'commit', NEW.sha, 'page', 'production'));
  RETURN NULL;
END $$;
CREATE TRIGGER deploy_hook AFTER INSERT OR UPDATE OF state ON deploys FOR EACH ROW EXECUTE FUNCTION deploy_hook();
