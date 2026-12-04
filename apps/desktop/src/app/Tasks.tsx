import { useState } from "react";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import {
  ChevronDown, ChevronRight, Circle, Copy, FileText, FolderOpen, GitBranch, ListChecks,
  Pencil, Play, Plus, Search, SquareStack, X,
} from "lucide-react";
import { Button } from "../components/ui/button";
import { call, type List, type Run, type Skill, type Task, type Workspace } from "../ipc";
import { accepted, Empty, ErrorState, Field, PageHeading, short, Status, time } from "./shared";

const taskSections = ["目标", "范围", "验收说明"];

export function Tasks({ workspace, selected, onSelect, edit, add, addList, onRun, onNotice }: {
  workspace: Workspace; selected: string; onSelect: (id: string) => void; edit: (task: Task | List) => void;
  add: (list?: string, parent?: string) => void; addList: () => void; onRun: (run: string) => void; onNotice: (message: string) => void;
}) {
  const [filter, setFilter] = useState("all");
  const [query, setQuery] = useState("");
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  const [copying, setCopying] = useState(false);
  const lists = workspace.records.filter((item) => item.kind === "list").sort((a, b) => a.position - b.position);
  const tasks = workspace.records.filter((item) => item.kind === "task").sort((a, b) => a.position - b.position || a.title.localeCompare(b.title));
  const review = (task: Task) => accepted(task, workspace);
  const latest = (task: Task) => workspace.runs.find((run) => run.task.id === task.id && run.task.revision === task.revision);
  const matches = (task: Task) => (task.title + " " + task.id).toLocaleLowerCase().includes(query.toLocaleLowerCase())
    && (filter === "all" || (filter === "review" && latest(task)?.phase === "awaiting_review" && !review(task)) || (filter === "approved" && review(task)));
  const isFiltering = Boolean(query) || filter !== "all";
  const toggle = (id: string) => setCollapsed((previous) => {
    const next = new Set(previous);
    if (next.has(id)) next.delete(id); else next.add(id);
    return next;
  });
  const selectedTask = tasks.find((task) => task.id === selected);

  async function copyPrompt(task: Task, skill: string) {
    setCopying(true);
    try {
      const { project, records } = workspace;
      const checks = task.acceptance.map((item) => {
        if (item.method !== "automated") return { ...item, command: [] };
        if (item.command.length) return item;
        const feature = records.find((record) => record.id === item.feature_id);
        return { ...item, command: feature?.kind === "feature" ? feature.check : [] };
      });
      const managed = task.sources.some((source) => source.path.startsWith("task-flow:"))
        || checks.some((item) => item.command.some((arg) => arg.startsWith("task-flow:")));
      const files = managed ? await call<{ directory: string }>("project_files", { project_id: task.project_id }) : undefined;
      const context = [
        `项目：${project.title}`,
        `项目目录：${project.root}`,
        project.repo_path !== "." && `Git 仓库相对项目目录的路径：${project.repo_path}`,
        files && `托管资料目录：${files.directory}。以 task-flow: 开头的路径相对此目录解析。`,
        skill && `请使用 Skill：${skill}`,
      ].filter(Boolean).join("\n");
      const acceptance = checks.map((item) => [
        `- ${item.id}（${item.method === "automated" ? "自动" : "人工"}）${item.expected}`,
        item.command.length > 0 && `  检查命令参数：${JSON.stringify(item.command)}`,
        item.required_evidence.length > 0 && `  所需证据：${item.required_evidence.join("、")}`,
      ].filter(Boolean).join("\n")).join("\n");
      const sources = task.sources.map((source) => `- ${source.path}${source.heading ? `（章节：${source.heading}）` : ""}`).join("\n");
      await writeText([
        `请在以下项目中完成任务「${task.title}」（${task.id}，版本 ${task.revision}）。先阅读相关需求来源和仓库说明，再按任务范围实施并验证。`,
        context,
        ...taskSections.map((label, index) => task.sections[index]?.trim() && `## ${label}\n${task.sections[index]}`),
        acceptance && `## 验收标准\n${acceptance}`,
        sources && `## 需求来源（普通相对路径以项目目录为基准）\n${sources}`,
        "完成后说明改动、验证结果和仍需人工确认的事项。",
      ].filter(Boolean).join("\n\n"));
      onNotice("执行提示词已复制，可粘贴给 Agent。");
    } finally {
      setCopying(false);
    }
  }

  function renderNode(task: Task, depth: number): React.ReactNode {
    const children = tasks.filter((row) => row.parent_id === task.id);
    const rows = children.map((row) => renderNode(row, depth + 1)).filter(Boolean);
    if (!matches(task) && rows.length === 0) return null;
    const isClosed = collapsed.has(task.id);
    const run = latest(task);
    const decision = review(task) ?? workspace.reviews.find((review) => review.run_id === run?.id);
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
        <div className="task-run">{run ? <button className="text-button mono" onClick={() => onRun(run.id)} title={run.id}>{short(run.id)}</button> : <span className="muted">无</span>}</div>
      </div>
      {(!isClosed || isFiltering) && rows}
    </div>;
  }

  return <div className={"page " + (selectedTask ? "split-page" : "")}>
    <div className="page-main">
      <PageHeading title="任务" icon={<ListChecks />}>
        <Button onClick={addList}><FolderOpen />新建清单</Button><Button variant="primary" onClick={() => add()}><Plus />新建任务</Button>
      </PageHeading>
      <div className="task-tools">
        <div className="segmented" aria-label="任务状态筛选">
          {[["all", "全部任务"], ["review", "待审核"], ["approved", "已验收"]].map(([value, label]) =>
            <button key={value} aria-pressed={filter === value} onClick={() => setFilter(value)}>{label}</button>)}
        </div>
        <label className="search"><Search size={16} /><input aria-label="搜索任务" placeholder="搜索任务…" value={query} onChange={(event) => setQuery(event.target.value)} /></label>
      </div>
      {!tasks.length ? <Empty icon={<ListChecks />} title="清单中还没有任务"><p>新建任务并写下验收标准。</p><Button variant="primary" onClick={() => add()}><Plus />新建任务</Button></Empty> :
      !tasks.some(matches) ? <Empty icon={<Search />} title="没有匹配的任务"><Button onClick={() => { setFilter("all"); setQuery(""); }}>清除筛选</Button></Empty> :
      <section className="task-table" aria-label="任务树">
        <div className="table-header"><span>任务</span><span>状态</span><span>最近运行</span></div>
        {lists.map((list) => {
          const rows = tasks.filter((task) => task.list_id === list.id && !task.parent_id).map((task) => renderNode(task, 0)).filter(Boolean);
          if (isFiltering && !rows.length) return null;
          const isClosed = collapsed.has(list.id);
          return <div key={list.id}>
            <div className="list-row">
              <button className="list-button" onClick={() => toggle(list.id)} aria-expanded={!isClosed}>{isClosed ? <ChevronRight /> : <ChevronDown />}<FolderOpen />{list.title}</button>
              <div className="actions"><Button variant="ghost" className="icon-only" aria-label={"编辑清单 " + list.title} onClick={() => edit(list)}><Pencil /></Button>
                <Button variant="ghost" className="icon-only" aria-label={"向清单添加任务 " + list.title} onClick={() => add(list.id)}><Plus /></Button></div>
            </div>
            {(!isClosed || isFiltering) && (rows.length ? rows : <div className="list-empty">此清单没有任务</div>)}
          </div>;
        })}
      </section>}
    </div>
    {selectedTask && <TaskInspector key={selectedTask.id} task={selectedTask} workspace={workspace} close={() => onSelect("")}
      edit={() => edit(selectedTask)} add={() => add(selectedTask.list_id, selectedTask.id)} onRun={onRun}
      copying={copying} onCopy={(skill) => copyPrompt(selectedTask, skill)} />}
  </div>;
}

function TaskInspector({ task, workspace, close, edit, add, onRun, copying, onCopy }: {
  task: Task; workspace: Workspace; close: () => void; edit: () => void; add: () => void; onRun: (id: string) => void;
  copying: boolean; onCopy: (skill: string) => Promise<void>;
}) {
  const [skill, setSkill] = useState(workspace.project.preferred_skill || "");
  const [skills, setSkills] = useState<Skill[]>([]);
  const [loadingSkills, setLoadingSkills] = useState(false);
  const [sourceText, setSourceText] = useState("");
  const [error, setError] = useState("");
  const [pending, setPending] = useState(false);
  const children = workspace.records.filter((row) => row.kind === "task" && row.parent_id === task.id);
  const list = workspace.records.find((row) => row.kind === "list" && row.id === task.list_id);
  const runs = workspace.runs.filter((run) => run.task.id === task.id);
  const approved = accepted(task, workspace);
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
    } catch (reason) { setError(String(reason)); }
    finally { setPending(false); }
  }

  return <aside className="inspector" aria-label="任务详情">
    <header className="inspector-heading"><h2>任务详情</h2><Button variant="ghost" className="icon-only" aria-label="关闭任务详情" onClick={close}><X /></Button></header>
    <div className="inspector-body">
      {error && <ErrorState message={error} />}
      <div className="inspector-title"><div className="detail-kind"><ListChecks size={17} />{list?.title}</div><h2>{task.title}</h2>
        <div className="detail-meta"><code title={task.id}>{short(task.id)}</code><span>版本 {task.revision}</span><Status run={runs.find((run) => run.task.revision === task.revision)} review={approved} /></div></div>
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
      {!!runs.length && <section className="detail-section"><h3>运行历史</h3>{runs.map((run) => <button className="record-row" key={run.id} onClick={() => onRun(run.id)}><GitBranch size={16} /><code>{short(run.id)}</code><time>{time(run.created_at)}</time><Status run={run} review={workspace.reviews.find((review) => review.run_id === run.id)} /></button>)}</section>}
    </div>
  </aside>;
}
