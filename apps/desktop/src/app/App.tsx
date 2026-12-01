import { useCallback, useEffect, useState, type FormEvent } from "react";
import { ArrowRight, ChevronDown, FolderGit2, GitBranch, GitPullRequest, Inbox, ListChecks, PanelLeft, Plus, Puzzle, Workflow, X } from "lucide-react";
import { Button } from "../components/ui/button";
import { call, desktop, type FlowRecord, type Project, type Workspace } from "../ipc";
import { EditRecord, newRecord } from "./EditRecord";
import { Extensions, Planning } from "./Management";
import { Overview } from "./Overview";
import { Runs } from "./Runs";
import { Empty, ErrorState, Field, reviewable } from "./shared";
import { Tasks } from "./Tasks";

const nav = [
  { id: "overview", label: "项目概览", icon: FolderGit2 },
  { id: "tasks", label: "任务", icon: ListChecks },
  { id: "planning", label: "拆分规则", icon: GitPullRequest },
  { id: "runs", label: "运行记录", icon: GitBranch },
  { id: "inbox", label: "审核收件箱", icon: Inbox },
  { id: "extensions", label: "Skills 与 Plugins", icon: Puzzle },
] as const;
type Page = (typeof nav)[number]["id"];
type Editable = Exclude<FlowRecord, Project>;

function readPage(): Page {
  const section = location.hash.slice(1);
  return nav.find((entry) => entry.id === section)?.id ?? "tasks";
}

export function App() {
  const [page, setPage] = useState(readPage);
  const [projects, setProjects] = useState<Project[]>([]);
  const [projectId, setProjectId] = useState(localStorage.getItem("task-flow-project") ?? "");
  const [workspace, setWorkspace] = useState<Workspace>();
  const [registerMode, setRegisterMode] = useState<"project" | "demo">();
  const [initializing, setInitializing] = useState(desktop);
  const [selectedTask, setSelectedTask] = useState("");
  const [selectedRun, setSelectedRun] = useState("");
  const [selectedReview, setSelectedReview] = useState("");
  const [editor, setEditor] = useState<Editable>();
  const [mobileNav, setMobileNav] = useState(false);
  const [error, setError] = useState("");
  const [toast, setToast] = useState("");

  const getProjects = useCallback(async () => {
    const result = await call<Project[]>("project_list");
    setProjects(result);
    setProjectId((id) => result.some((project) => project.id === id) ? id : result[0]?.id ?? "");
  }, []);

  const getWorkspace = useCallback(async () => {
    if (!projectId) return;
    const result = await call<Workspace>("workspace", { project_id: projectId });
    setWorkspace((current) => localStorage.getItem("task-flow-project") === projectId ? result : current);
    setProjects((current) => current.map((project) => project.id === result.project.id && project.revision !== result.project.revision ? result.project : project));
  }, [projectId]);

  const refresh = useCallback(() => {
    void getWorkspace().then(() => setError("")).catch((reason) => setError(String(reason)));
  }, [getWorkspace]);

  useEffect(() => {
    if (!desktop) return;
    void getProjects().catch((reason) => setError(String(reason))).finally(() => setInitializing(false));
  }, [getProjects]);

  useEffect(() => {
    if (!desktop || !projectId) return;
    localStorage.setItem("task-flow-project", projectId);
    refresh();
    const timer = setInterval(refresh, 1400);
    return () => clearInterval(timer);
  }, [projectId, refresh]);

  useEffect(() => {
    const update = () => setPage(readPage());
    addEventListener("hashchange", update);
    return () => removeEventListener("hashchange", update);
  }, []);

  useEffect(() => {
    if (!toast) return;
    const timer = setTimeout(() => setToast(""), 3200);
    return () => clearTimeout(timer);
  }, [toast]);

  function navigate(next: Page) {
    setPage(next);
    setMobileNav(false);
    if (location.hash !== "#" + next) location.hash = next;
  }

  function changeProject(id: string) {
    localStorage.setItem("task-flow-project", id);
    setProjectId(id);
    setSelectedTask("");
    setSelectedRun("");
    setSelectedReview("");
    setEditor(undefined);
    setError("");
  }

  const current = workspace?.project.id === projectId ? workspace : undefined;
  const pendingReviews = current?.runs.filter((run) => reviewable(run) && !current.reviews.some((review) => review.run_id === run.id)).length ?? 0;
  const currentProject = projects.find((project) => project.id === projectId);

  function openRun(id: string) { setSelectedRun(id); navigate("runs"); refresh(); }

  return <div className="shell">
    <header className="topbar">
      <Button variant="ghost" className="icon-only mobile-nav-toggle" aria-label="切换导航" aria-expanded={mobileNav} onClick={() => setMobileNav(!mobileNav)}><PanelLeft /></Button>
      <div className="brand"><div className="brand-mark"><Workflow size={20} strokeWidth={2.15} /></div><strong>Task Flow</strong></div>
      <div className="topbar-path">{currentProject && <><span className="topbar-divider" /><FolderGit2 size={15} /><span>{currentProject.title}</span></>}</div>
      <div className="topbar-actions"><Button onClick={() => setRegisterMode("project")} disabled={!desktop}><Plus />登记项目</Button></div>
    </header>
    <div className="shell-body">
      <aside className={"sidebar " + (mobileNav ? "sidebar-open" : "")}>
        <div className="project-switch">
          <label htmlFor="project-selector">项目</label>
          <div><FolderGit2 size={17} /><select id="project-selector" value={projectId} onChange={(event) => changeProject(event.target.value)} disabled={!projects.length}>
            {!projects.length && <option value="">选择项目</option>}
            {projects.map((project) => <option key={project.id} value={project.id}>{project.title}</option>)}
          </select><ChevronDown size={14} /></div>
        </div>
        <nav className="nav" aria-label="工作区">
          {nav.map(({ id, label, icon: Icon }) => <a key={id} href={"#" + id}
            onClick={(event) => { event.preventDefault(); navigate(id); }}
            aria-current={page === id ? "page" : undefined}><Icon size={18} /><span>{label}</span>{id === "inbox" && pendingReviews > 0 && <span className="nav-count">{pendingReviews}</span>}</a>)}
        </nav>
        {currentProject && <div className="sidebar-footer" title={currentProject.root}><FolderGit2 size={15} /><span>{currentProject.root.split(/[\\/]/).at(-1)}</span></div>}
      </aside>
      <main className="stage" id="workspace">
        {error && <div className="stage-error"><ErrorState message={error} /></div>}
        {!desktop ? <div className="welcome"><Empty icon={<Workflow />} title="在桌面端打开 Task Flow"><p>从仓库根目录运行 <code>pnpm dev</code>，访问本地项目和运行记录。</p></Empty></div> :
          initializing ? <div className="loading-line" role="status">正在打开工作区…</div> :
          page === "extensions" ? <Extensions projectId={projectId || undefined} /> :
          !projectId ? <div className="welcome"><div className="welcome-content">
            <div className="welcome-art" aria-hidden="true"><Workflow size={41} strokeWidth={1.7} /></div>
            <h1>打开你的第一个项目</h1>
            <p>登记一个本地 Git 仓库，管理任务、运行记录和验收证据。</p>
            <div className="actions"><Button variant="primary" onClick={() => setRegisterMode("project")}><Plus />登记项目</Button>
              <Button onClick={() => setRegisterMode("demo")}>试用演示项目<ArrowRight /></Button></div>
          </div></div> :
          !current ? <div className="loading-line" role="status">正在读取项目…</div> :
          page === "overview" ? <Overview key={current.project.id} workspace={current} refresh={refresh}
            feature={(feature) => setEditor(feature || newRecord(current, "feature"))} /> :
          page === "tasks" ? <Tasks key={current.project.id} workspace={current} selected={selectedTask} onSelect={setSelectedTask} edit={setEditor}
            add={(list, parent) => { const task = newRecord(current, "task"); setEditor({ ...task, list_id: list || task.list_id, parent_id: parent || null }); }}
            addList={() => setEditor(newRecord(current, "list"))} onRun={openRun} /> :
          page === "planning" ? <Planning key={current.project.id} workspace={current} refresh={refresh}
            edit={(rule) => setEditor(rule || newRecord(current, "rule"))} /> :
          <Runs key={page + current.project.id} workspace={current} inbox={page === "inbox"} selected={page === "inbox" ? selectedReview : selectedRun}
            select={page === "inbox" ? setSelectedReview : setSelectedRun} refresh={refresh} />}
      </main>
    </div>
    {toast && <div className="toast" role="status">{toast}</div>}
    {registerMode && <Register demo={registerMode === "demo"} close={() => setRegisterMode(undefined)} done={async (project) => {
      await getProjects();
      changeProject(project.id);
      navigate("tasks");
      setRegisterMode(undefined);
      setToast("项目已打开。");
    }} />}
    {editor && current && <div className="overlay" onMouseDown={(event) => { if (event.target === event.currentTarget) setEditor(undefined); }}>
      <section className="editor-dialog" role="dialog" aria-modal="true" aria-label="编辑记录">
        <EditRecord initial={editor} workspace={current} onClose={() => setEditor(undefined)} onSaved={(record) => {
          setEditor(undefined);
          if (record.kind === "task") setSelectedTask(record.id);
          refresh();
          setToast("记录已保存。");
        }} />
      </section>
    </div>}
  </div>;
}

function Register({ close, done, demo }: { close: () => void; done: (project: Project) => Promise<void>; demo: boolean }) {
  const [path, setPath] = useState("");
  const [title, setTitle] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  async function register(demo: boolean) {
    setBusy(true);
    setError("");
    try {
      const project = demo ? await call<Project>("demo_project") : await call<Project>("project_register", { path: path.trim(), title: title.trim() || null });
      await done(project);
    } catch (reason) { setError(String(reason)); }
    finally { setBusy(false); }
  }

  return <div className="overlay" onMouseDown={(event) => { if (event.target === event.currentTarget && !busy) close(); }}>
    <section className="register-dialog" role="dialog" aria-modal="true" aria-label="登记项目" onKeyDown={(event) => { if (event.key === "Escape" && !busy) close(); }}>
      <header className="inspector-heading"><h2><FolderGit2 size={18} />登记项目</h2><Button variant="ghost" className="icon-only" aria-label="关闭登记" onClick={close} disabled={busy}><X /></Button></header>
      <form onSubmit={(event: FormEvent) => { event.preventDefault(); void register(demo); }}>
        <div className="editor-body">
          {error && <ErrorState message={error} />}
          {demo ? <p>在本机应用数据目录中创建独立的演示仓库。</p> : <><Field label="本地 Git 仓库路径"><input required autoFocus placeholder="/Users/…/project" value={path} onChange={(event) => setPath(event.target.value)} /></Field>
          <Field label="项目名称（可选）"><input value={title} onChange={(event) => setTitle(event.target.value)} /></Field></>}
        </div>
        <footer className="editor-footer"><Button disabled={busy} onClick={close}>取消</Button><Button variant="primary" type="submit" disabled={busy || (!demo && !path.trim())}>{busy ? "正在处理…" : demo ? "创建演示项目" : "登记项目"}</Button></footer>
      </form>
    </section>
  </div>;
}
