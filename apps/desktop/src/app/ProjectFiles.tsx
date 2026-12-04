import { useEffect, useState, type FormEvent } from "react";
import { FileCode, FileText, Plus, RefreshCw } from "lucide-react";
import { Button } from "../components/ui/button";
import { call } from "../ipc";
import { ErrorState, Field } from "./shared";

type FileIndex = { directory: string; files: string[] };
type FileContent = { text: string; sha256: string };
type Draft = { path: string; text: string; sha256: string | null };

export function ProjectFiles({ projectId }: { projectId: string }) {
  const [index, setIndex] = useState<FileIndex>();
  const [draft, setDraft] = useState<Draft>();
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    let active = true;
    call<FileIndex>("project_files", { project_id: projectId })
      .then((result) => { if (active) setIndex(result); })
      .catch((reason) => { if (active) setError(String(reason)); });
    return () => { active = false; };
  }, [projectId]);

  async function perform(callback: () => Promise<void>) {
    setPending(true);
    setError("");
    try { await callback(); }
    catch (reason) { setError(String(reason)); }
    finally { setPending(false); }
  }

  async function load() {
    setIndex(await call("project_files", { project_id: projectId }));
  }

  async function open(path: string) {
    const saved = await call<FileContent>("project_file_read", { project_id: projectId, path });
    setDraft({ path, ...saved });
  }

  function save(event: FormEvent, file: Draft) {
    event.preventDefault();
    void perform(async () => {
      await call("project_file_write", {
        project_id: projectId, path: file.path.trim(), text: file.text, expected_sha256: file.sha256,
      });
      setDraft(undefined);
      await load();
    });
  }

  return <section className="overview-panel">
    <div className="section-heading">
      <h2><FileCode />项目文件</h2>
      <div className="actions">
        <Button variant="ghost" disabled={pending} onClick={() => void perform(load)}><RefreshCw />刷新</Button>
        <Button disabled={pending || !!draft} onClick={() => { setError(""); setDraft({ path: "", text: "", sha256: null }); }}><Plus />新建文件</Button>
      </div>
    </div>
    {error && <ErrorState message={error} />}
    {index && <div className="detail-meta"><code>{index.directory}</code></div>}
    {index?.files.map((path) => <div className="resource-row" key={path}>
      <button className="doc-link" disabled={pending || !!draft} onClick={() => void perform(() => open(path))}>
        <FileText /><strong>{path}</strong>
      </button>
      <code>task-flow:{path}</code>
    </div>)}
    {index?.files.length === 0 && <p className="muted">尚无托管文件。</p>}
    {draft && <form onSubmit={(event) => save(event, draft)}>
      <Field label="相对路径">
        <input required value={draft.path} placeholder="equity-investment/check-task-scope.mjs"
          readOnly={draft.sha256 !== null} disabled={pending} onChange={(event) => setDraft({ ...draft, path: event.target.value })} />
      </Field>
      <Field label="文件内容">
        <textarea rows={10} value={draft.text} disabled={pending} onChange={(event) => setDraft({ ...draft, text: event.target.value })} />
      </Field>
      <div className="actions">
        <Button disabled={pending} onClick={() => { setDraft(undefined); setError(""); }}>取消</Button>
        <Button variant="primary" type="submit" disabled={pending}>保存文件</Button>
      </div>
    </form>}
  </section>;
}
