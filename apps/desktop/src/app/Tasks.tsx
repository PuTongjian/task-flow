import { useState, type FormEvent } from "react";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import {
  BookOpenCheck, ChevronDown, ChevronRight, Circle, Copy, FileText, FolderOpen,
  ListChecks, Pencil, Play, Plus, Search, Settings2, SquareStack, WandSparkles, X,
} from "lucide-react";
import { Button } from "../components/ui/button";
import { call, type DraftPreview, type Rule, type Run, type Skill, type Task, type Workspace } from "../ipc";
import { RunReview } from "./RunReview";
import { accepted, Empty, ErrorState, Field, PageHeading, short, Status } from "./shared";

const taskSections = ["目标", "范围", "验收说明"];

export function Tasks({ workspace, selected, onSelect, edit, add, editRule, openRepository, refresh, onNotice }: {
  workspace: Workspace; selected: string; onSelect: (id: string) => void; edit: (task: Task) => void;
  add: (parent?: string) => void; editRule: (rule?: Rule) => void; openRepository: () => void;
  refresh: () => void; onNotice: (message: string) => void;
}) {
  const [filter, setFilter] = useState("all");
  const [query, setQuery] = useState("");
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  const [copying, setCopying] = useState(false);
  const [splitting, setSplitting] = useState(false);
  const [sourcePath, setSourcePath] = useState("");
  const [heading, setHeading] = useState("");
  const [splitError, setSplitError] = useState("");
  const [pending, setPending] = useState(false);
  const [selectedRun, setSelectedRun] = useState("");
  const rules = workspace.records.filter((item): item is Rule => item.kind === "rule");
  const rule = rules.find((item) => item.id === workspace.project.default_rule_id) ?? rules[0];
  const list = workspace.records.find((item) => item.kind === "list");
  const tasks = workspace.records.filter((item): item is Task => item.kind === "task")
    .sort((a, b) => a.position - b.position || a.title.localeCompare(b.title));
  const review = (task: Task) => accepted(task, workspace);
  const latest = (task: Task) => workspace.runs.find((run) => run.task.id === task.id && run.task.revision === task.revision);
  const matches = (task: Task) => (task.title + " " + task.id).toLocaleLowerCase().includes(query.toLocaleLowerCase())
    && (filter === "all" || (filter === "review" && latest(task)?.phase === "awaiting_review" && !review(task)) || (filter === "approved" && review(task)));
  const isFiltering = Boolean(query) || filter !== "all";
  const selectedTask = tasks.find((task) => task.id === selected);

  const toggle = (id: string) => setCollapsed((previous) => {
    const next = new Set(previous);
    if (next.has(id)) next.delete(id); else next.add(id);
    return next;
  });

  async function copyPrompt(task: Task, skill: string) {
    setCopying(true);
    try {
      const command = (...args: string[]) => JSON.stringify(["task-flow", "--data-dir", workspace.data_dir, ...args]);
      const parent = tasks.some((item) => item.parent_id === task.id);
      const target = parent ? "<叶子任务 ID>" : task.id;
      await writeText([
        `请通过 Task Flow CLI 执行任务「${task.title}」（${task.id}）。以下命令以参数数组表示，请用本机终端或进程工具执行，并替换尖括号占位符。`,
        `1. 读取当前任务，确认返回的 id 和 revision，并以返回的目标、范围、验收项和需求来源为准。\n${command("task", "get", "--project", task.project_id, task.id)}`,
        ...(parent ? [`这是父任务。先列出项目任务，沿 parent_id 找到该任务下的叶子任务。每次处理一个叶子任务，先用 task get 读取它，并为每个叶子任务使用独立的请求 ID。\n${command("task", "list", "--project", task.project_id)}`] : []),
        `2. 用读取到的 revision 开始运行。重试同一次开始操作时沿用同一个请求 ID。\n${command("run", "start", "--project", task.project_id, target, "--revision", "<任务 revision>", "--request-id", parent ? "<本叶子任务请求 ID>" : crypto.randomUUID(), ...(skill ? ["--skill", skill] : []))}`,
        `3. 记下返回的 run.id。run.phase 为 executing 时，在返回的 working_directory 中阅读仓库说明，直接在当前分支实施 run.task 快照，保留已有改动。若返回 skill_file，先读取该 Skill。对每份需求来源，用下面的命令读取。来源指定章节时附上 --heading 和章节名，并确认 source.sha256 与快照一致。其他阶段直接跳到第 5 步。\n${command("project", "document-read", task.project_id, "<来源 path>")}`,
        `4. 将本任务改动保留在当前分支的工作区。不要切换分支、创建 worktree、暂存、提交或推送。完成后运行 run submit 记录交付快照，桌面应用或托盘需保持运行以领取验收检查。若实施无法完成，用 run fail 记录原因。\n${command("run", "submit", "<Run ID>", "--summary", "<交付摘要>")}\n${command("run", "fail", "<Run ID>", "--summary", "<失败原因>")}`,
        `5. 用 CLI 查询同一个 Run，查看 phase、candidate、checks 和 evidence_errors。已提交的候选在 queued 或 verifying 时继续查询，直到有验证结果，或确认桌面 Worker 未运行。向用户报告 Run ID、实际结果和仍需确认的事项。awaiting_review 表示等待人工验收。\n${command("run", "get", "<Run ID>")}`,
      ].join("\n\n"));
      onNotice("执行提示词已复制，可粘贴给 Agent。");
    } finally {
      setCopying(false);
    }
  }

  async function generateTasks(event: FormEvent) {
    event.preventDefault();
    if (!rule || !list || pending) return;
    setPending(true);
    setSplitError("");
    let draftId = "";
    try {
      const preview = await call<DraftPreview>("plan_generate", {
        project_id: workspace.project.id,
        rule_id: rule.id,
        list_id: list.id,
        source: { path: sourcePath.trim(), heading: heading.trim() || null },
      });
      draftId = preview.draft.id;
      const created = await call<Task[]>("plan_apply", { draft_id: draftId });
      setSplitting(false);
      setSourcePath("");
      setHeading("");
      setFilter("all");
      setQuery("");
      setCollapsed(new Set());
      onNotice(`已生成 ${created.length} 条任务。`);
      refresh();
    } catch (reason) {
      if (draftId) await call("plan_delete", { draft_id: draftId }).catch(() => undefined);
      setSplitError(String(reason));
    } finally {
      setPending(false);
    }
  }

  function renderNode(task: Task, depth: number): React.ReactNode {
    const children = tasks.filter((row) => row.parent_id === task.id);
    const rows = children.map((row) => renderNode(row, depth + 1)).filter(Boolean);
    if (!matches(task) && rows.length === 0) return null;
    const isClosed = collapsed.has(task.id);
    const run = latest(task);
    const decision = review(task) ?? workspace.reviews.find((item) => item.run_id === run?.id);
    const leaves = (nodes: Task[]): Task[] => nodes.flatMap((node) => {
      const descendants = tasks.filter((row) => row.parent_id === node.id);
      return descendants.length ? leaves(descendants) : [node];
    });
    const descendants = children.length ? leaves(children) : [];
    return <div key={task.id}>
      <div className={"task-line " + (selected === task.id ? "line-selected" : "")} style={{ "--indent": depth } as React.CSSProperties}>
        {children.length > 0 && <Button variant="ghost" className="icon-only tree-toggle" onClick={() => toggle(task.id)} aria-label={isClosed ? "展开子任务" : "折叠子任务"} aria-expanded={!isClosed}>
          {isClosed ? <ChevronRight /> : <ChevronDown />}
        </Button>}
        <button className={"task-select " + (children.length ? "has-toggle" : "")} onClick={() => onSelect(task.id)} aria-pressed={selected === task.id}>
          {children.length ? <SquareStack /> : <Circle />}<span>{task.title}</span>
        </button>
        <div className="task-state">{children.length ? <span className="subprogress">{descendants.filter((child) => review(child)).length} / {descendants.length} 已验收</span> : <Status run={run} review={decision} />}</div>
      </div>
      {(!isClosed || isFiltering) && rows}
    </div>;
  }

  return <div className={"page " + (selectedTask ? "split-page" : "")}>
    <div className="page-main">
      <PageHeading title="任务" icon={<ListChecks />}>
        <Button variant="ghost" disabled={pending} title={workspace.project.root} onClick={openRepository}><FolderOpen />打开仓库</Button>
        <Button disabled={pending} onClick={() => editRule(rule)}>{rule ? <><Settings2 />拆分规则</> : <><BookOpenCheck />设置拆分规则</>}</Button>
        <Button disabled={pending || !rule || !list} aria-expanded={splitting} onClick={() => { setSplitError(""); setSplitting((value) => !value); }}><WandSparkles />按规则拆分</Button>
        <Button variant="primary" onClick={() => add()} disabled={pending || !list}><Plus />新增任务</Button>
      </PageHeading>
      {splitting && <section className="split-form-panel">
        <div className="section-heading"><h2><WandSparkles />按规则生成任务</h2><Button variant="ghost" className="icon-only" aria-label="关闭" disabled={pending} onClick={() => setSplitting(false)}><X /></Button></div>
        {splitError && <ErrorState message={splitError} />}
        <form className="split-form" onSubmit={(event) => void generateTasks(event)}>
          <Field label="需求文档"><input required list="planning-documents" disabled={pending} placeholder="docs/requirements.md" value={sourcePath} onChange={(event) => setSourcePath(event.target.value)} /></Field>
          <datalist id="planning-documents">{Array.from(new Set(workspace.project.documents.map((document) => document.path))).map((path) => <option key={path} value={path} />)}</datalist>
          <Field label="章节（可选）"><input disabled={pending} value={heading} onChange={(event) => setHeading(event.target.value)} /></Field>
          <Button type="submit" variant="primary" disabled={pending || !rule || !list || !sourcePath.trim()}><WandSparkles />{pending ? "正在生成任务…" : "生成任务"}</Button>
        </form>
      </section>}
      <div className="task-tools">
        <div className="segmented" aria-label="任务状态筛选">
          {[["all", "全部任务"], ["review", "待审核"], ["approved", "已验收"]].map(([value, label]) =>
            <button key={value} aria-pressed={filter === value} onClick={() => setFilter(value)}>{label}</button>)}
        </div>
        <label className="search"><Search size={16} /><input aria-label="搜索任务" placeholder="搜索任务…" value={query} onChange={(event) => setQuery(event.target.value)} /></label>
      </div>
      {!tasks.length ? <Empty icon={<ListChecks />} title="还没有任务" /> :
        !tasks.some(matches) ? <Empty icon={<Search />} title="没有匹配的任务"><Button onClick={() => { setFilter("all"); setQuery(""); }}>清除筛选</Button></Empty> :
          <section className="task-table" aria-label="任务树">
            <div className="table-header"><span>任务</span><span>状态</span></div>
            {tasks.filter((task) => !task.parent_id).map((task) => renderNode(task, 0))}
          </section>}
    </div>
    {selectedTask && <TaskInspector key={selectedTask.id} task={selectedTask} workspace={workspace} close={() => onSelect("")}
      edit={() => edit(selectedTask)} add={() => add(selectedTask.id)} onRun={setSelectedRun} refresh={refresh}
      copying={copying} onCopy={(skill) => copyPrompt(selectedTask, skill)} />}
    {selectedRun && <RunReview key={selectedRun} id={selectedRun} workspace={workspace} back={() => setSelectedRun("")}
      onRun={setSelectedRun} refresh={refresh} />}
  </div>;
}

function TaskInspector({ task, workspace, close, edit, add, onRun, refresh, copying, onCopy }: {
  task: Task; workspace: Workspace; close: () => void; edit: () => void; add: () => void;
  onRun: (id: string) => void; refresh: () => void;
  copying: boolean; onCopy: (skill: string) => Promise<void>;
}) {
  const [skill, setSkill] = useState(workspace.project.preferred_skill || "");
  const [skills, setSkills] = useState<Skill[]>([]);
  const [loadingSkills, setLoadingSkills] = useState(false);
  const [sourceText, setSourceText] = useState("");
  const [error, setError] = useState("");
  const [pending, setPending] = useState(false);
  const children = workspace.records.filter((row) => row.kind === "task" && row.parent_id === task.id);
  const approved = accepted(task, workspace);
  const currentRun = workspace.runs.find((run) => run.task.id === task.id && run.task.revision === task.revision);
  const canDemo = workspace.project.root.endsWith("/demo-repository");

  async function loadSkills() {
    setLoadingSkills(true);
    setError("");
    try { setSkills(await call("skills_list", { project_id: task.project_id })); }
    catch (reason) { setError(String(reason)); }
    finally { setLoadingSkills(false); }
  }

  async function execute(fixture: boolean) {
    setPending(true);
    setError("");
    try {
      const run = await call<Run>("run_enqueue", { project_id: task.project_id, task_id: task.id, fixture, skill_path: fixture ? null : skill || null, request_id: crypto.randomUUID() });
      onRun(run.id);
      refresh();
    } catch (reason) { setError(String(reason)); }
    finally { setPending(false); }
  }

  return <aside className="inspector" aria-label="任务详情">
    <header className="inspector-heading"><h2>任务详情</h2><Button variant="ghost" className="icon-only" aria-label="关闭任务详情" onClick={close}><X /></Button></header>
    <div className="inspector-body">
      {error && <ErrorState message={error} />}
      <div className="inspector-title"><div className="detail-kind"><ListChecks size={17} />{task.parent_id ? "子任务" : "任务"}</div><h2>{task.title}</h2>
        <div className="detail-meta"><code title={task.id}>{short(task.id)}</code><span>版本 {task.revision}</span><Status run={currentRun} review={approved} />
          {currentRun && <button className="text-button" onClick={() => onRun(currentRun.id)}>查看验收</button>}</div></div>
      <div className="actions"><Button onClick={edit}><Pencil />编辑任务</Button><Button variant="ghost" onClick={add}><Plus />添加子任务</Button>
        <Button disabled={copying} onClick={async () => {
          setError("");
          try { await onCopy(children.length ? "" : skill.trim()); }
          catch (reason) { setError(`无法复制执行提示词：${String(reason)}`); }
        }}><Copy />复制执行提示词</Button></div>
      {task.sections.map((body, i) => body && <section className="detail-section" key={i}><h3>{taskSections[i]}</h3><p className="pre-wrap">{body}</p></section>)}
      <section className="detail-section"><h3>验收标准 <span className="count">{task.acceptance.length}</span></h3>
        {task.acceptance.map((item) => <div className="criterion" key={item.id}><div><span>{item.id}</span><span>{item.method === "automated" ? "自动" : "人工"}</span></div><p>{item.expected}</p></div>)}
        {!task.acceptance.length && <p className="muted">尚未填写</p>}
      </section>
      <section className="detail-section"><h3>需求来源</h3>
        {task.sources.map((source) => <button className="doc-link" key={source.path + source.heading} onClick={async () => {
          try {
            const result = await call<{ text: string; source: typeof source }>("project_document_read", { project_id: task.project_id, ...source });
            setSourceText(result.text);
          } catch (reason) { setError(String(reason)); }
        }}><FileText />{source.path}{source.heading && <span>{source.heading}</span>}</button>)}
        {!task.sources.length && <p className="muted">手动建立</p>}
        {sourceText && <details open><summary>需求内容</summary><pre className="source-text">{sourceText}</pre></details>}
      </section>
      {!children.length && <section className="detail-section"><h3>执行</h3>
        <Field label="选用 Skill"><input list="available-skills" placeholder="选择或输入 SKILL.md 路径" value={skill} onFocus={() => { if (!skills.length && !loadingSkills) void loadSkills(); }} onChange={(event) => setSkill(event.target.value)} /></Field>
        <datalist id="available-skills">{skills.map((item) => <option key={item.path} value={item.path}>{item.name}</option>)}</datalist>
        <div className="actions"><Button variant="primary" disabled={pending || !task.acceptance.length} onClick={() => execute(false)}><Play />执行任务</Button>
          {canDemo && <Button disabled={pending} onClick={() => execute(true)}>演示运行</Button>}</div>
      </section>}
    </div>
  </aside>;
}
