import { useCallback, useEffect, useState, type FormEvent } from "react";
import { ArrowRight, FolderGit2, FolderOpen, Plus, Workflow, X } from "lucide-react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { Button } from "../components/ui/button";
import { call, desktop, type FlowRecord, type Project, type Task, type Workspace } from "../ipc";
import { EditRecord, newRecord } from "./EditRecord";
import { Empty, ErrorState } from "./shared";
import { Tasks } from "./Tasks";

type Editable = Extract<FlowRecord, { kind: "task" | "rule" }>;

const folderName = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;

export function App() {
  const [projectId, setProjectId] = useState(localStorage.getItem("task-flow-project") ?? "");
  const [workspace, setWorkspace] = useState<Workspace>();
  const [registerMode, setRegisterMode] = useState<"project" | "demo">();
  const [initializing, setInitializing] = useState(desktop);
  const [selectedTask, setSelectedTask] = useState("");
  const [editor, setEditor] = useState<Editable>();
  const [error, setError] = useState("");
  const [toast, setToast] = useState("");

  const getProjects = useCallback(async () => {
    const projects = await call<Project[]>("project_list");
    setProjectId((id) => projects.some((project) => project.id === id) ? id : projects[0]?.id ?? "");
  }, []);

  const getWorkspace = useCallback(async () => {
    if (!projectId) return;
    const result = await call<Workspace>("workspace", { project_id: projectId });
    if (localStorage.getItem("task-flow-project") === projectId) setWorkspace(result);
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
    if (!toast) return;
    const timer = setTimeout(() => setToast(""), 3200);
    return () => clearTimeout(timer);
  }, [toast]);

  function changeProject(id: string) {
    localStorage.setItem("task-flow-project", id);
    setProjectId(id);
    setSelectedTask("");
    setEditor(undefined);
    setError("");
  }

  const current = workspace?.project.id === projectId ? workspace : undefined;

  return <div className="shell">
    <main className="stage" id="workspace">
      {error && <div className="stage-error"><ErrorState message={error} /></div>}
      {!desktop ? <div className="welcome"><Empty icon={<Workflow />} title="在桌面端打开 Task Flow"><p>从仓库根目录运行 <code>pnpm dev</code>，访问任务树。</p></Empty></div> :
        initializing ? <div className="loading-line" role="status">正在打开任务树…</div> :
        !projectId ? <div className="welcome"><div className="welcome-content">
          <div className="welcome-art" aria-hidden="true"><Workflow size={41} strokeWidth={1.7} /></div>
          <h1>任务树</h1>
          <p>打开一个 Git 仓库，管理任务及其子任务。</p>
          <div className="actions"><Button variant="primary" onClick={() => setRegisterMode("project")}><FolderOpen />打开仓库</Button>
            <Button onClick={() => setRegisterMode("demo")}>试用演示数据<ArrowRight /></Button></div>
        </div></div> :
        !current ? <div className="loading-line" role="status">正在读取任务…</div> :
        <Tasks key={current.project.id} workspace={current} selected={selectedTask} onSelect={setSelectedTask}
          edit={setEditor} add={(parent) => {
            const task = newRecord(current, "task");
            const parentTask = current.records.find((record): record is Task => record.kind === "task" && record.id === parent);
            setEditor({ ...task, list_id: parentTask?.list_id || task.list_id, parent_id: parent || null });
          }}
          editRule={(rule) => setEditor(rule || newRecord(current, "rule"))}
          openRepository={() => setRegisterMode("project")} refresh={refresh} onNotice={setToast} />}
    </main>
    {toast && <div className="toast" role="status">{toast}</div>}
    {registerMode && <Register demo={registerMode === "demo"} close={() => setRegisterMode(undefined)} done={(project) => {
      changeProject(project.id);
      setRegisterMode(undefined);
      setToast("任务列表已打开。");
    }} />}
    {editor && current && <div className="overlay" onMouseDown={(event) => { if (event.target === event.currentTarget) setEditor(undefined); }}>
      <section className="editor-dialog" role="dialog" aria-modal="true" aria-label="编辑记录">
        <EditRecord initial={editor} workspace={current} onClose={() => setEditor(undefined)} onSaved={(record) => {
          setWorkspace((previous) => {
            if (previous?.project.id !== record.project_id) return previous;
            const records = editor.id ? previous.records.map((item) => item.id === record.id ? record : item) : [...previous.records, record];
            return { ...previous, records };
          });
          setEditor(undefined);
          if (record.kind === "task") setSelectedTask(record.id);
          refresh();
          setToast("记录已保存。");
        }} />
      </section>
    </div>}
  </div>;
}

function Register({ close, done, demo }: { close: () => void; done: (project: Project) => void; demo: boolean }) {
  const [path, setPath] = useState("");
  const [dragging, setDragging] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!desktop || demo) return;
    let disposed = false;
    let stop: (() => void) | undefined;
    void getCurrentWebview().onDragDropEvent((event) => {
      const payload = event.payload;
      if (payload.type === "enter" || payload.type === "over") setDragging(true);
      else if (payload.type === "leave") setDragging(false);
      else if (payload.type === "drop") {
        setDragging(false);
        const [first] = payload.paths;
        if (first) { setPath(first); setError(""); }
      }
    }).then((unlisten) => { if (disposed) unlisten(); else stop = unlisten; });
    return () => { disposed = true; stop?.(); };
  }, [demo]);

  async function pick() {
    setError("");
    try {
      const selected = await open({ directory: true, multiple: false, title: "选择 Git 仓库目录" });
      if (typeof selected === "string") setPath(selected);
    } catch (reason) { setError(String(reason)); }
  }

  async function register() {
    setBusy(true);
    setError("");
    try {
      const project = demo ? await call<Project>("demo_project") : await call<Project>("project_register", { path: path.trim(), title: null });
      done(project);
    } catch (reason) { setError(String(reason)); }
    finally { setBusy(false); }
  }

  return <div className="overlay" onMouseDown={(event) => { if (event.target === event.currentTarget && !busy) close(); }}>
    <section className="register-dialog" role="dialog" aria-modal="true" aria-label={demo ? "打开演示数据" : "打开仓库"} onKeyDown={(event) => { if (event.key === "Escape" && !busy) close(); }}>
      <header className="inspector-heading"><h2><FolderGit2 size={18} />{demo ? "打开演示数据" : "打开仓库"}</h2><Button variant="ghost" className="icon-only" aria-label="关闭" onClick={close} disabled={busy}><X /></Button></header>
      <form onSubmit={(event: FormEvent) => { event.preventDefault(); void register(); }}>
        <div className="editor-body">
          {error && <ErrorState message={error} />}
          {demo ? <p>在本机创建一份独立的演示任务数据。</p> : <div className="field">
            <span>本地 Git 仓库</span>
            <div className={"folder-drop" + (dragging ? " folder-drop-active" : "")} aria-live="polite">
              <span className="folder-drop-icon">{dragging ? <FolderOpen size={20} /> : <FolderGit2 size={20} />}</span>
              <span className="folder-drop-copy">
                <strong>{path ? folderName(path) : dragging ? "松开以载入文件夹" : "拖拽 Git 仓库文件夹到这里"}</strong>
                <span title={path}>{path || "也可以点击右侧按钮从磁盘选择"}</span>
              </span>
              <Button onClick={() => void pick()} disabled={busy || !desktop}><FolderOpen />选择文件夹</Button>
            </div>
          </div>}
        </div>
        <footer className="editor-footer"><Button disabled={busy} onClick={close}>取消</Button><Button variant="primary" type="submit" disabled={busy || (!demo && !path.trim())}>{busy ? "正在处理…" : demo ? "打开演示数据" : "打开仓库"}</Button></footer>
      </form>
    </section>
  </div>;
}
