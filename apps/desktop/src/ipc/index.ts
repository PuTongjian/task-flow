import { invoke, isTauri } from "@tauri-apps/api/core";

export const desktop = isTauri();

export function call<T>(op: string, args?: object): Promise<T> {
  return invoke<T>("dispatch", { operation: { op, args } });
}

export type Source = { path: string; heading?: string | null; sha256?: string | null };
export type RuleVersion = { id: string; version: number };
export type Acceptance = {
  id: string; method: "manual" | "automated"; expected: string;
  command: string[]; required_evidence: string[]; feature_id?: string | null;
};
type Base = { id: string; project_id: string; revision: number; title: string; sections: string[] };
export type Project = Base & {
  kind: "project"; root: string; repo_path: string; documents: Source[];
  default_rule_id?: string | null; preferred_skill?: string | null; verification_skill?: string | null;
};
export type List = Base & { kind: "list"; position: number };
export type Rule = Base & {
  kind: "rule"; granularity: string; require_source: boolean; require_verification: boolean;
  planning_skill?: string | null;
};
export type Feature = Base & { kind: "feature"; entrance: string; check: string[] };
export type Task = Base & {
  kind: "task"; list_id: string; parent_id?: string | null; position: number;
  sources: Source[]; rule?: RuleVersion | null; acceptance: Acceptance[];
};
export type FlowRecord = Project | List | Rule | Feature | Task;
export type Phase = "queued" | "executing" | "verifying" | "awaiting_review" | "blocked" | "failed" | "cancelled" | "interrupted";
export type Skill = { name: string; path: string; sha256: string; plugin?: string | null; plugin_version?: string | null };
export type RunInput = { project_id: string; task_id: string; request_id?: string; fixture?: boolean; skill_path?: string | null };
export type Evidence = { id: string; kind: string; path: string; sha256: string };
export type Check = { acceptance_id: string; candidate: string; passed: boolean; command: string[]; exit_code: number | null; summary: string; evidence: Evidence[] };
export type Run = {
  id: string; project_id: string; revision: number; task: Task; baseline: string; candidate?: string | null;
  skill?: Skill | null; session?: string | null; phase: Phase; created_at: string;
  summary: string; checks: Check[]; verification?: { skill: Skill; candidate?: string | null; session?: string | null; passed?: boolean | null; summary: string } | null; input: RunInput;
};
export type Review = {
  id: string; run_id: string; task_revision: number; run_revision: number; reviewer: string;
  reviewed_at: string; decision: "approved" | "changes_requested"; note: string; manual: string[];
};
export type RunDetail = Run & {
  review?: Review | null; diff: string; evidence_errors: string[];
  events: { seq: number; at: string; kind: string; message: string }[];
};
export type Workspace = { data_dir: string; project: Project; records: FlowRecord[]; drafts?: DraftSummary[]; runs: Run[]; reviews: Review[]; export_errors: { path: string; error: string }[]; repository_head?: string | null };
export type DraftSummary = { id: string; source: Source; rule: RuleVersion; list_id: string };
export type DraftPreview = {
  draft: DraftSummary & { tasks: Task[] };
  overlaps: { proposed_id: string; existing_id: string; title: string }[];
  updates: { before: Task; after: Task }[];
};
export type Diagnostic = { rule_id: string; path: string; line: number; column: number; message: string; fix: string };
