import type { ReactNode } from "react";
import { Ban, Check, Circle, CircleAlert, Clock3, Inbox, LoaderCircle, ShieldCheck } from "lucide-react";
import type { Phase, Review, Run, Task, Workspace } from "../ipc";

const runLabels: Record<Phase, string> = {
  queued: "已排队", executing: "执行中", verifying: "验证中", awaiting_review: "待审核",
  blocked: "缺少证据", failed: "执行失败", cancelled: "已取消", interrupted: "已中断",
};
const runIcons = {
  queued: Clock3, executing: LoaderCircle, verifying: LoaderCircle, awaiting_review: Inbox,
  blocked: CircleAlert, failed: CircleAlert, cancelled: Ban, interrupted: CircleAlert,
};
export const active = (run: Run) => ["queued", "executing", "verifying"].includes(run.phase);
export const reviewable = (run: Run) => ["awaiting_review", "failed", "blocked", "interrupted"].includes(run.phase);
export const short = (value: string) => value.length > 16 ? value.slice(0, 12) : value;
export const time = (value: string) => new Date(value).toLocaleString("zh-CN", { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });

export function Status({ run, review }: { run?: Run; review?: Review }) {
  if (review) {
    const approved = review.decision === "approved";
    const Icon = approved ? ShieldCheck : CircleAlert;
    return <span className={"status " + (approved ? "status-good" : "status-warn")}><Icon />{approved ? "已验收" : "已退回"}</span>;
  }
  const Icon = run ? runIcons[run.phase] : Circle;
  const style = !run ? "" : active(run) ? "status-active" : reviewable(run) ? "status-warn" : "";
  return <span className={"status " + style}><Icon />{run ? runLabels[run.phase] : "未开始"}</span>;
}

export function accepted(task: Task, workspace: Workspace) {
  return workspace.reviews.find((review) => review.decision === "approved" && review.task_revision === task.revision
    && workspace.runs.some((run) => run.id === review.run_id && run.task.id === task.id));
}

export function Empty({ icon, title, children }: { icon: ReactNode; title: string; children?: ReactNode }) {
  return <div className="empty"><div className="empty-icon">{icon}</div><h2>{title}</h2>{children}</div>;
}

export function Field({ label, children }: { label: string; children: ReactNode }) {
  return <label className="field"><span>{label}</span>{children}</label>;
}

export function PageHeading({ icon, title, children }: { icon: ReactNode; title: string; children?: ReactNode }) {
  return <header className="page-heading"><div className="page-title"><div className="page-icon">{icon}</div><h1>{title}</h1></div><div className="actions">{children}</div></header>;
}

export function ErrorState({ message }: { message: string }) {
  return <div className="error-state" role="alert"><CircleAlert size={17} /><span>{message}</span></div>;
}

export function CheckIcon({ passed }: { passed: boolean }) {
  return passed ? <Check className="check-good" size={16} /> : <CircleAlert className="check-bad" size={16} />;
}
