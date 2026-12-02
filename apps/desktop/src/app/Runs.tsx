import { useEffect, useState } from "react";
import { ArrowLeft, ArrowUpRight, CheckCheck, ChevronRight, FileCode2, FileText, GitBranch, Inbox, ListChecks, RotateCcw, X } from "lucide-react";
import { Button } from "../components/ui/button";
import { call, type Evidence, type Run, type RunDetail, type Workspace } from "../ipc";
import { active, CheckIcon, Empty, ErrorState, Field, PageHeading, reviewable, short, Status, time } from "./shared";

export function Runs({ workspace, inbox, selected, select, refresh }: {
  workspace: Workspace; inbox: boolean; selected: string; select: (id: string) => void; refresh: () => void;
}) {
  const [history, setHistory] = useState(false);
  const runs = workspace.runs.filter((run) => !inbox || (reviewable(run) && (history || !workspace.reviews.some((review) => review.run_id === run.id))));
  const title = inbox ? "审核收件箱" : "运行记录";
  if (selected) return <RunPage id={selected} workspace={workspace} key={selected} back={() => select("")} onRun={select} refresh={refresh} />;
  return <div className="page page-main">
    <PageHeading title={title} icon={inbox ? <Inbox /> : <GitBranch />}>
      {inbox && <label className="checkbox"><input type="checkbox" checked={history} onChange={(event) => setHistory(event.target.checked)} />包含已审核</label>}
    </PageHeading>
    {runs.length ? <div className="records">
      <div className="record-header"><span>任务 / Run</span><span>候选</span><span>状态</span><span>时间</span></div>
      {runs.map((run) => <button className="run-row" onClick={() => select(run.id)} key={run.id}>
        <span><strong>{run.task.title}</strong><code>{short(run.id)}</code></span><code>{run.candidate ? short(run.candidate) : "无"}</code>
        <Status run={run} review={workspace.reviews.find((review) => review.run_id === run.id)} /><time>{time(run.created_at)}</time><ChevronRight size={17} />
      </button>)}
    </div> : <Empty icon={inbox ? <Inbox /> : <GitBranch />} title={inbox ? "收件箱已清空" : "暂无运行记录"}>
      <p>{inbox ? "待审核或需要介入的运行会显示在这里。" : "从叶子任务发起一次运行。"}</p>
    </Empty>}
  </div>;
}

function RunPage({ id, workspace, back, onRun, refresh }: {
  id: string; workspace: Workspace; back: () => void; onRun: (id: string) => void; refresh: () => void;
}) {
  const [run, setRun] = useState<RunDetail>();
  const [tab, setTab] = useState("evidence");
  const [error, setError] = useState("");
  const [pending, setPending] = useState(false);
  const [reviewer, setReviewer] = useState(localStorage.getItem("task-flow-reviewer") ?? "");
  const [note, setNote] = useState("");
  const [manual, setManual] = useState<string[]>([]);
  const [file, setFile] = useState<{ name: string; url?: string; poster?: string; text?: string; mime: string }>();
  const knownVersion = workspace.runs.find((row) => row.id === id)?.revision;
  const knownReview = workspace.reviews.find((row) => row.run_id === id)?.id;
  useEffect(() => {
    let current = true;
    const fetch = () => call<RunDetail>("run_get", { run_id: id }).then((loaded) => { if (current) setRun(loaded); }).catch((reason) => { if (current) setError(String(reason)); });
    void fetch();
    const timer = setInterval(fetch, 2500);
    return () => { current = false; clearInterval(timer); };
  }, [id, knownVersion, knownReview]);
  useEffect(() => () => {
    if (file?.url) URL.revokeObjectURL(file.url);
    if (file?.poster) URL.revokeObjectURL(file.poster);
  }, [file]);

  if (!run) return <main className="page-main">
    <Button variant="ghost" onClick={back}><ArrowLeft />返回</Button>
    {error ? <ErrorState message={error} /> : <div className="loading-line" role="status">正在读取运行…</div>}
  </main>;
  const item = run;
  const current = workspace.records.find((record) => record.kind === "task" && record.id === item.task.id);
  const canReview = reviewable(item) && !item.review;
  const manualItems = item.task.acceptance.filter((value) => value.method === "manual");
  const canApprove = Boolean(reviewer.trim()) && item.phase === "awaiting_review" && item.evidence_errors.length === 0 && item.task.revision === current?.revision && manualItems.length === manual.length;

  async function action(operation: string, input: object) {
    setPending(true);
    setError("");
    try {
      const result = await call<Run>(operation, input);
      if (operation === "run_enqueue") { onRun(result.id); }
      else {
        if (operation === "run_review") localStorage.setItem("task-flow-reviewer", reviewer.trim());
        setRun(await call("run_get", { run_id: id }));
      }
      refresh();
    } catch (reason) { setError(String(reason)); }
    finally { setPending(false); }
  }

  async function openEvidence(evidence: Evidence, image?: Evidence) {
    setError("");
    try {
      const result = await call<{ kind: string; bytes: number[] }>("evidence", { run_id: id, evidence_id: evidence.id });
      const bytes = Uint8Array.from(result.bytes);
      if (result.kind === "test_report") setFile({ name: evidence.id, mime: "text/plain", text: new TextDecoder().decode(bytes) });
      else {
        const extension = evidence.path.split(".").pop();
        const mime = ({ png: "image/png", jpg: "image/jpeg", mp4: "video/mp4", webm: "video/webm" } as Record<string, string>)[extension || ""] || "application/octet-stream";
        let poster;
        if (image && result.kind === "video") {
          const thumbnail = await call<{ bytes: number[] }>("evidence", { run_id: id, evidence_id: image.id }).catch(() => null);
          if (thumbnail) poster = URL.createObjectURL(new Blob([Uint8Array.from(thumbnail.bytes)], { type: image.path.endsWith(".png") ? "image/png" : "image/jpeg" }));
        }
        setFile({ name: evidence.id, mime, poster, url: URL.createObjectURL(new Blob([bytes], { type: mime })) });
      }
    } catch (reason) { setError(String(reason)); }
  }

  function submitReview(decision: string) {
    void action("run_review", { run_id: item.id, run_revision: item.revision, candidate: item.candidate ?? null,
      reviewer: reviewer.trim(), decision, note: note.trim(), manual });
  }

  return <div className={"page " + (canReview || item.review ? "split-page" : "")}>
    <div className="page-main">
      <Button variant="ghost" className="back" onClick={back}><ArrowLeft />返回列表</Button>
      <PageHeading title={item.task.title} icon={<GitBranch />}>
        {active(item) ? <Button disabled={pending} onClick={() => action("run_cancel", { run_id: item.id })}>取消运行</Button> :
          <Button disabled={pending || !current} onClick={() => action("run_enqueue", { ...item.input, request_id: crypto.randomUUID() })}><RotateCcw />重新运行</Button>}
      </PageHeading>
      <div className="run-meta"><Status run={item} review={item.review ?? undefined} /><code title={item.id}>{short(item.id)}</code><span>任务版本 {item.task.revision}</span><time>{time(item.created_at)}</time></div>
      {error && <ErrorState message={error} />}
      <div className="run-tabs" aria-label="运行详情选项">
        {[["evidence", "验收证据"], ["diff", "代码差异"], ["timeline", "运行日志"]].map(([value, label]) =>
          <button key={value} type="button" aria-pressed={tab === value} onClick={() => setTab(value)}>{label}</button>)}
      </div>
      {tab === "evidence" && <div className="run-content">
        <div className="revision-strip"><div><span>Git 基线</span><code title={item.baseline}>{short(item.baseline)}</code></div>
          <div><span>候选版本</span><code title={item.candidate || ""}>{item.candidate ? short(item.candidate) : "待生成"}</code></div>
          {item.skill && <div><span>Skill</span><code title={item.skill.sha256}>{item.skill.name} {short(item.skill.sha256)}</code></div>}</div>
        {item.evidence_errors.length > 0 && <ErrorState message={item.evidence_errors.join("\n")} />}
        {item.task.acceptance.map((criterion) => {
          const check = item.checks.find((row) => row.acceptance_id === criterion.id);
          return <section className="evidence-row" key={criterion.id}>
            <div className="evidence-symbol">{check ? <CheckIcon passed={check.passed} /> : <ListChecks size={17} />}</div>
            <div className="evidence-main"><div className="evidence-label"><code>{criterion.id}</code><span>{criterion.method === "manual" ? "人工验收" : check ? check.passed ? "自动检查通过" : "自动检查未通过" : "待验证"}</span></div>
              <p>{criterion.expected}</p>
              {check && <>
                <div className="check-result"><code>{check.command.join(" ") || "无检查命令"}</code><span>退出码 {check.exit_code ?? "无"}</span></div>
                <div className="actions">{check.evidence.map((evidence) => <Button variant="outline" onClick={() => openEvidence(evidence, check.evidence.find((asset) => asset.kind === "screenshot"))} key={evidence.id}><FileText />{({ test_report: "查看检查输出", screenshot: "查看截图", video: "播放录像" } as Record<string, string>)[evidence.kind] || evidence.kind}<ArrowUpRight /></Button>)}</div>
              </>}
            </div>
          </section>;
        })}
        {item.verification && <section className="detail-section">
          <h3>独立验证</h3>
          <div className="detail-meta"><span>{item.verification.skill.name}</span>{item.verification.session && <code title={item.verification.session}>{short(item.verification.session)}</code>}
            {item.verification.candidate && <code title={item.verification.candidate}>{short(item.verification.candidate)}</code>}
            <span>{item.verification.passed == null ? "未验证" : item.verification.passed ? "已通过" : "未通过"}</span></div>
          <p className="pre-wrap">{item.verification.summary}</p>
        </section>}
        {item.summary && <section className="detail-section"><h3>运行摘要</h3><p className="pre-wrap">{item.summary}</p></section>}
      </div>}
      {tab === "diff" && <div className="run-content">{item.diff ? <pre className="code-block diff">{item.diff.split("\n").map((line, index) => <span className={line.startsWith("+") ? "diff-add" : line.startsWith("-") ? "diff-remove" : ""} key={index}>{line}{"\n"}</span>)}</pre> : <Empty icon={<FileCode2 />} title={item.candidate ? "候选无文件差异" : "候选尚未生成"} />}</div>}
      {tab === "timeline" && <div className="run-content timeline">
        {item.session && <div className="detail-meta"><span>Codex 会话</span><code>{item.session}</code></div>}
        {!item.events.length && <p className="muted">暂无运行日志。</p>}
        {item.events.map((event) => <div className="event" key={event.seq}><time>{time(event.at)}</time><div><strong>{event.kind}</strong><p className="pre-wrap">{event.message}</p></div></div>)}
      </div>}
    </div>
    {(canReview || item.review) && <aside className="inspector" aria-label="人工审核">
      <header className="inspector-heading"><h2><CheckCheck size={17} />人工审核</h2></header>
      <div className="inspector-body">
        {item.review ? <>
          <Status run={item} review={item.review} /><div className="detail-meta"><strong>{item.review.reviewer}</strong><time>{time(item.review.reviewed_at)}</time></div>
          {item.review.note && <p className="pre-wrap">{item.review.note}</p>}
          {item.review.manual.map((criterion) => <p key={criterion}><CheckIcon passed /> {criterion} 已确认</p>)}
        </> : <>
          <p className="muted">请核对当前候选的证据，再逐项确认人工验收标准。</p>
          {current?.revision !== item.task.revision && <ErrorState message="任务版本已变化。请重新运行后审核。" />}
          {manualItems.map((criterion) => <label className="manual-line checkbox" key={criterion.id}>
            <input type="checkbox" checked={manual.includes(criterion.id)} onChange={(event) => setManual(event.target.checked ? [...manual, criterion.id] : manual.filter((value) => value !== criterion.id))} />
            <span><code>{criterion.id}</code>{criterion.expected}</span>
          </label>)}
          <Field label="审核者"><input value={reviewer} onChange={(event) => setReviewer(event.target.value)} /></Field>
          <Field label="审核意见"><textarea rows={3} value={note} placeholder="退回时请写明原因" onChange={(event) => setNote(event.target.value)} /></Field>
          <div className="actions"><Button disabled={pending || !reviewer.trim() || !note.trim()} onClick={() => submitReview("changes_requested")}>退回</Button>
            <Button variant="primary" disabled={pending || !canApprove} onClick={() => submitReview("approved")}><CheckCheck />通过审核</Button></div>
        </>}
      </div>
    </aside>}
    {file && <div className="overlay" onMouseDown={(event) => { if (event.target === event.currentTarget) setFile(undefined); }}>
      <section className="media-dialog" role="dialog" aria-modal="true" aria-label="证据预览">
        <div className="inspector-heading"><h2>证据预览</h2><Button autoFocus className="icon-only" variant="ghost" aria-label="关闭预览" onClick={() => setFile(undefined)} onKeyDown={(event) => { if (event.key === "Escape") setFile(undefined); }}><X /></Button></div>
        {file.mime.startsWith("image/") ? <img src={file.url} alt={file.name} /> : file.mime.startsWith("video/") ? <video controls preload="metadata" poster={file.poster} src={file.url} /> : <pre className="code-block">{file.text ?? ""}</pre>}
      </section>
    </div>}
  </div>;
}
