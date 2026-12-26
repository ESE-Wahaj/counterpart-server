import cases from "../../shared/keys.json" with { type: "json" };

const PRIVATE_PART = /^(\.git|git~.*|\.hg|\.svn|\.counterpart|\.claude|\.codex|\.gemini|\.grok|\.kimi|\.kimi-code|\.devin|node_modules|\.ds_store|thumbs\.db|(con|prn|aux|nul|com\d|lpt\d)(\..*)?)$/;
const PRIVATE_FILE = /^(\.env(\..+)?|\.envrc|\.mcp\.json|mcp(_config)?\.json|opencode\.jsonc?|\.npmrc|\.netrc|\.pypirc|id_(rsa|dsa|ecdsa|ed25519)(\..*)?|.*\.(pem|key|p12|pfx|jks|keystore))$/;

/**
 * Whether a path may travel between computers. The same rule runs here and on the server (shared/paths.json
 * keeps them equal), so neither a careless client nor a hostile server can move keys or write tool settings.
 */
export function isShareable(path: string): boolean {
  if (!path || path.length > 400 || /[\\:*?"<>|\0-\x1f]/.test(path)) return false;
  const parts = path.toLowerCase().split("/");
  // Windows drops trailing dots and spaces, so ".git." would otherwise become ".git".
  if (!parts.every((p) => p && !/[. ]$/.test(p) && !PRIVATE_PART.test(p))) return false;
  const name = parts.at(-1)!;
  return name === ".env.example" || name === ".env.sample" || !PRIVATE_FILE.test(name);
}

/** Files that change how tools behave. An AI build must never touch them for a teammate. */
export function isBuildProtected(path: string): boolean {
  const p = path.toLowerCase();
  return p === "counterpart.json" || p === ".gitmodules" || p === ".gitattributes" || /^(\.github|\.husky|\.vscode|\.cursor|\.idea|\.devcontainer|\.agents|\.windsurf)\//.test(p) || /(^|\/)(claude|agents|gemini)\.md$/.test(p);
}

/** Files that decide which packages are installed. When they change, setup has to run again. */
export const isDependencyFile = (path: string) => /(^|\/)(package\.json|package-lock\.json|npm-shrinkwrap\.json|yarn\.lock|pnpm-lock\.yaml|bun\.lockb?|requirements[^/]*\.txt|pyproject\.toml|poetry\.lock|uv\.lock|pipfile(\.lock)?|go\.(mod|sum)|cargo\.(toml|lock)|gemfile(\.lock)?|composer\.(json|lock)|pubspec\.(yaml|lock)|pom\.xml|build\.gradle(\.kts)?|[^/]*\.csproj)$/i.test(path);
export const isTest = (path: string) => /(^|\/)(tests?|__tests__|spec|e2e)\/|\.(test|spec)\.|(^|\/)(test_[^/]*|[^/]*_test)\.\w+$|(^|\/)(test|conftest)\.\w+$/i.test(path);

/** What a person should read before an AI's work runs on their computer. */
export function risksOf(changes: { path: string; before: string | null; after: string | null }[]): string[] {
  const out: string[] = [];
  const json = (s: string | null) => { try { return JSON.parse(s ?? "{}"); } catch { return {}; } };
  for (const { path, before, after } of changes) {
    if (/(^|\/)package\.json$/i.test(path)) {
      const a = json(before), b = json(after);
      if (JSON.stringify(a.scripts ?? {}) !== JSON.stringify(b.scripts ?? {})) out.push(`${path}: changes the commands that run`);
      const had = { ...a.dependencies, ...a.devDependencies, ...a.optionalDependencies }, has = { ...b.dependencies, ...b.devDependencies, ...b.optionalDependencies };
      const added = Object.keys(has).filter((k) => has[k] !== had[k]);
      if (added.length) out.push(`${path}: installs ${added.map((k) => `${k} ${has[k]}`).join(", ")}`);
    } else if (isDependencyFile(path)) out.push(`${path}: changes installed packages`);
    else if (isTest(path) && before !== null) out.push(after === null ? `${path}: deletes a test` : `${path}: changes an existing test`);
    else if (/(^|\/)(makefile|dockerfile[^/]*|docker-compose[^/]*|compose\.ya?ml|justfile|procfile|tox\.ini|setup\.(py|cfg)|build\.rs|[^/]*\.config\.[cm]?[jt]s|[^/]*\.(sh|ps1|bat|cmd))$/i.test(path)) out.push(`${path}: can run commands`);
  }
  return out;
}

const KEYS = (cases as [string, string][]).map(([name, source]) => [name, new RegExp(source)] as const);
export const findKey = (text: string): string | null => KEYS.find(([, re]) => re.test(text))?.[0] ?? null;
