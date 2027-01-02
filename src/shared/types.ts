/** Path → sha256 of the file's bytes. */
export type Manifest = Record<string, string>;

export interface ContractCase {
  name: string;
  method: string;
  path: string;
  headers?: Record<string, string>;
  body?: unknown;
  expect: { status: number; json?: unknown };
}

export type RequestState =
  | "pending" // waiting for a person to approve
  | "waiting" // part of a goal, and earlier parts are not finished
  | "approved" // waiting for the builder's computer to pick it up
  | "building"
  | "question" // the builder's AI needs an answer from the requester
  | "review" // built, but a person must read it before it runs
  | "delivered" // works for the builder; the requester's computer has not checked it yet
  | "proposed" // a pull request on GitHub waits to be merged
  | "accepted" // the requester's computer checked it, and everyone has it
  | "rejected" // the requester's computer could not make it work
  | "failed"
  | "declined"
  | "cancelled";

export interface BuildRequest {
  id: number; title: string; need: string; contract: ContractCase[];
  requester: string; assignee: string | null; state: RequestState; attempt?: string;
  /** A person does it, or did it, without a build. */
  byHand?: boolean;
  /** Earlier requests whose promises this one replaces. */
  replaces: number[];
  /** Built by the server agent, so no second computer checks it. */
  direct?: boolean; deliver?: "share" | "pull";
  /** Folders the rules allow for this request. Each list has to allow a file, or a person reads the change first. */
  limits?: string[][];
  snapshot: number | null; createdAt: number; updatedAt: number;
  goal?: any;
  draft?: { base: number; summary: string; learned?: Learned[]; changes?: Record<string, string | null>; risks?: string[]; reviewed?: boolean; files?: { path: string; before: string | null; after: string | null }[] } | null;
}

/** Something the next person or agent should know, saved as a note once the work is in the project. */
export interface Learned { title: string; body: string; files: string[] }

/** Calls that worked for the person who asked, and must keep working. The id is the request's. */
export interface Promised { id: number; title: string; contract: ContractCase[]; requester: string; assignee: string | null; version: number; releaseAsked: boolean; staging?: boolean; works?: boolean | null; checked?: number | null; detail?: string }

export interface RequestEvent { at: number; actor: string; kind: string; text: string }

export interface Snapshot { id: number; message: string; checks: "passed" | "none" }

export interface Device { id: string; name: string; publicKey: string }
export interface Member { id: string; name: string; area: string; role: string; online: boolean; status: string; editing: string[]; doing: string | null; agent: string; devices: Device[] }

/** Shared project commands, kept in counterpart.json and synced with the code. */
export interface ProjectConfig {
  setup?: string;
  checks?: string[];
  service?: { start: string; url: string; readyPath?: string };
}
