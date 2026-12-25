import type { BuildRequest, Member, ProjectConfig, Promised } from "../shared/types.ts";
import type { Api } from "./api.ts";
import { runChecks, type Job } from "./verify.ts";
import type { CheckOutcome } from "./workspace.ts";

/** The gate everything passes before it is shared: the project's checks, this request's calls, and every promise. */
export async function checkBeforeSharing(root: string, api: Api, config: ProjectConfig, opts: { request?: BuildRequest; signal?: AbortSignal } = {}): Promise<CheckOutcome> {
  const { promises, members } = await api.get<{ promises: Promised[]; members: Member[] }>("brief");
  const keep = promises.filter((p) => !opts.request?.replaces.includes(p.id));
  const jobs: Job[] = keep.map((p) => ({ cases: p.contract, promise: { id: p.id, title: p.title, to: members.find((m) => m.id === p.requester)?.name ?? "A teammate" } }));
  if (opts.request?.contract.length) jobs.unshift({ cases: opts.request.contract });
  const result = await runChecks(root, config, jobs, opts);
  if (!result.ok && !opts.signal?.aborted) await api.post("catches", { kind: result.broke ? "promise" : "check", detail: result.detail }).catch(() => {});
  return { ...result, promises: keep.map((p) => p.id) };
}
