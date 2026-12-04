import { useEffect, useState, type FormEvent } from "react";
import { Archive, ArrowUpRight, BookOpen, FileText, FolderGit2, GitBranch, Map, Plus, RotateCcw, ScanLine } from "lucide-react";
import { Button } from "../components/ui/button";
import { call, type Diagnostic, type Feature, type Project, type Skill, type Source, type Workspace } from "../ipc";
import { ErrorState, Field, PageHeading, short } from "./shared";
import { ProjectFiles } from "./ProjectFiles";

export function Overview({ workspace, refresh, feature }: { workspace: Workspace; refresh: () => void; feature: (item?: Feature) => void }) {
  const project = workspace.project;
  const [editing, setEditing] = useState(false);
  const [fields, setFields] = useState(project);
  const [selected, setSelected] = useState<{ source: Source; text: string }>();
  const [sourcePath, setSourcePath] = useState("");
  const [heading, setHeading] = useState("");
  const [archive, setArchive] = useState("");
  const [includeEvidence, setIncludeEvidence] = useState(true);
  const [diagnostics, setDiagnostics] = useState<Diagnostic[]>();
  const [conflict, setConflict] = useState<{ path: string; app: string; external?: string | null; app_hash: string; external_hash?: string | null; can_import: boolean }>();
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");
  const [pending, setPending] = useState(false);
  const [sourceStates, setSourceStates] = useState<Record<string, string>>({});
  const [skills, setSkills] = useState<Skill[]>([]);
  const documentKey = project.documents.map((source) => [source.path, source.heading, source.sha256].join("|")).join("\n");

  useEffect(() => {
    let mounted = true;
    const refresh = () => void Promise.all(project.documents.map(async (source) => {
      try {
        const result = await call<{ source: Source }>("project_document_read", { project_id: project.id, ...source });
        return [source.path + (source.heading ?? ""), result.source.sha256 === source.sha256 ? "已登记" : "内容已修改"];
      } catch { return [source.path + (source.heading ?? ""), "资料或章节已失效"]; }
    })).then((items) => { if (mounted) setSourceStates(Object.fromEntries(items)); });
    refresh();
    const timer = setInterval(refresh, 5000);
    return () => { mounted = false; clearInterval(timer); };
  }, [project.id, documentKey]);

  async function perform(callback: () => Promise<void>) {
    setPending(true);
    setError("");
    setMessage("");
    try { await callback(); }
    catch (reason) { setError(String(reason)); }
    finally { setPending(false); }
  }

  async function update(record: Project) {
    const { root: _root, ...stored } = record;
    await call("project_update", { record: stored });
    refresh();
  }

  function register(event: FormEvent) {
    event.preventDefault();
    void perform(async () => {
      const source = { path: sourcePath.trim(), heading: heading.trim() || null, sha256: null };
      if (project.documents.some((item) => item.path === source.path && item.heading === source.heading)) {
        throw Error("资料或章节已登记");
      }
      await update({ ...project, documents: [...project.documents, source] });
      setSourcePath("");
      setHeading("");
    });
  }

  return <div className="page page-main overview">
    <PageHeading title="项目概览" icon={<FolderGit2 />}><Button onClick={() => { setFields(project); setEditing(!editing); }}>{editing ? "关闭编辑" : "编辑项目"}</Button></PageHeading>
    {error && <ErrorState message={error} />}
    {message && <p className="info" role="status">{message}</p>}
    <section className="overview-panel">
      {editing ? <form onSubmit={(event) => { event.preventDefault(); void perform(async () => { await update(fields); setEditing(false); }); }}>
        <div className="form-grid">
          <Field label="项目标题"><input required value={fields.title} onChange={(event) => setFields({ ...fields, title: event.target.value })} /></Field>
          <Field label="仓库相对路径"><input required value={fields.repo_path} onChange={(event) => setFields({ ...fields, repo_path: event.target.value })} /></Field>
          <Field label="默认拆分规则"><select value={fields.default_rule_id || ""} onChange={(event) => setFields({ ...fields, default_rule_id: event.target.value || null })}><option value="">无</option>{workspace.records.filter((item) => item.kind === "rule").map((rule) => <option key={rule.id} value={rule.id}>{rule.title}</option>)}</select></Field>
          <Field label="常用 Skill"><input list="project-skills" value={fields.preferred_skill ?? ""} placeholder="/…/SKILL.md" onFocus={() => { if (!skills.length) void call<Skill[]>("skills_list", { project_id: project.id }).then(setSkills).catch(() => {}); }} onChange={(event) => setFields({ ...fields, preferred_skill: event.target.value || null })} /></Field>
          <Field label="独立验证 Skill"><input list="project-skills" value={fields.verification_skill ?? ""} placeholder="/…/SKILL.md" onFocus={() => { if (!skills.length) void call<Skill[]>("skills_list", { project_id: project.id }).then(setSkills).catch(() => {}); }} onChange={(event) => setFields({ ...fields, verification_skill: event.target.value || null })} /></Field>
          <datalist id="project-skills">{skills.map((skill) => <option key={skill.path} value={skill.path}>{skill.name}</option>)}</datalist>
        </div>
        <Field label="项目简介"><textarea rows={3} value={fields.sections[0] ?? ""} onChange={(event) => setFields({ ...fields, sections: [event.target.value] })} /></Field>
        <Button variant="primary" type="submit" disabled={pending}>保存项目</Button>
      </form> : <>
        <h2>{project.title}</h2><div className="detail-meta"><FolderGit2 size={15} /><code>{project.root}</code></div>
        <div className="detail-meta"><GitBranch size={15} /><span>仓库</span><code>{project.repo_path}</code><span>项目版本 {project.revision}</span>{workspace.repository_head && <code title={workspace.repository_head}>HEAD {short(workspace.repository_head)}</code>}</div>
        {project.sections[0] && <p className="pre-wrap">{project.sections[0]}</p>}
      </>}
    </section>
    <section className="overview-panel">
      <div className="section-heading"><h2><BookOpen />项目资料</h2></div>
      {project.documents.map((source) => <div className="resource-row" key={source.path + (source.heading ?? "")}>
        <button className="doc-link" onClick={() => perform(async () => { setSelected(await call("project_document_read", { project_id: project.id, ...source })); })}>
          <FileText /><strong>{source.path}</strong>{source.heading && <span>{source.heading}</span>}<ArrowUpRight />
        </button>
        <span className="muted">{sourceStates[source.path + (source.heading ?? "")]}</span>
        {sourceStates[source.path + (source.heading ?? "")] === "内容已修改" && <Button variant="ghost" disabled={pending} onClick={() => perform(async () => {
          await update({ ...project, documents: project.documents.map((item) => item.path === source.path && item.heading === source.heading ? { ...source, sha256: null } : item) });
        })}><RotateCcw />更新摘要</Button>}
      </div>)}
      {!project.documents.length && <p className="muted">尚未登记需求或基础资料。</p>}
      {selected && <details open><summary>{selected.source.path} <code>{short(selected.source.sha256 || "")}</code></summary><pre className="source-text">{selected.text}</pre></details>}
      <form className="inline-form" onSubmit={register}>
        <Field label="资料路径"><input required value={sourcePath} placeholder="docs/requirements.md 或 task-flow:requirements.md" onChange={(event) => setSourcePath(event.target.value)} /></Field>
        <Field label="章节（可选）"><input value={heading} onChange={(event) => setHeading(event.target.value)} /></Field>
        <Button type="submit" disabled={pending}><Plus />登记资料</Button>
      </form>
    </section>
    <ProjectFiles key={project.id} projectId={project.id} />
    <section className="overview-panel">
      <div className="section-heading"><h2><Map />功能地图</h2><Button onClick={() => feature()}><Plus />新建功能</Button></div>
      {workspace.records.filter((row) => row.kind === "feature").map((item) => <button className="record-row" key={item.id} onClick={() => feature(item)}><strong>{item.title}</strong><span>{item.entrance}</span><ArrowUpRight size={16} /></button>)}
      {!workspace.records.some((row) => row.kind === "feature") && <p className="muted">尚未登记可复用的验证入口。</p>}
    </section>
    <section className="overview-panel">
      <div className="section-heading"><h2><Archive />项目文档与归档</h2><div className="actions">
        <Button disabled={pending} onClick={() => perform(async () => { setDiagnostics(await call("docs_lint", { project_id: project.id })); })}><ScanLine />文档检查</Button>
        <Button disabled={pending} onClick={() => perform(async () => {
          const result = await call<unknown[]>("docs_import", { project_id: project.id });
          setMessage("已导入 " + result.length + " 份记录。"); refresh();
        })}>导入外部修改</Button>
      </div></div>
      {workspace.export_errors.map((entry) => <div className="resource-row" key={entry.path}>
        <ErrorState message={entry.path + " " + entry.error} />
        <Button disabled={pending} onClick={() => perform(async () => { setConflict(await call("docs_conflict", { project_id: project.id, path: entry.path })); })}>比较内容</Button>
      </div>)}
      {conflict && <div className="conflict-review">
        <h3>{conflict.path}</h3>
        <div className="form-grid">
          <div><h3>应用版本</h3><pre className="source-text">{conflict.app}</pre></div>
          <div><h3>磁盘版本</h3><pre className="source-text">{conflict.external ?? "磁盘文件缺失。"}</pre></div>
        </div>
        <div className="actions">
          <Button variant="ghost" onClick={() => setConflict(undefined)}>关闭比较</Button>
          {[false, true].map((external) => <Button key={String(external)} disabled={pending || (external && !conflict.can_import)} onClick={() => perform(async () => {
            await call("docs_resolve", { project_id: project.id, path: conflict.path, app_hash: conflict.app_hash,
              external_hash: conflict.external_hash, use_external: external });
            setConflict(undefined); setDiagnostics(undefined); setMessage("文档冲突已解决。"); refresh();
          })}>{external ? "采用磁盘版本" : "采用应用版本"}</Button>)}
        </div>
      </div>}
      {diagnostics && (!diagnostics.length ? <p className="info">当前文档通过检查。</p> : diagnostics.map((diagnostic, i) => <ErrorState key={i} message={diagnostic.path + ":" + diagnostic.line + " " + diagnostic.rule_id + " " + diagnostic.message} />))}
      <div className="inline-form">
        <Field label="归档 ZIP 路径"><input value={archive} placeholder="/…/task-flow.zip" onChange={(event) => setArchive(event.target.value)} /></Field>
        <label className="checkbox"><input type="checkbox" checked={includeEvidence} onChange={(event) => setIncludeEvidence(event.target.checked)} />附带证据</label>
        <Button disabled={pending || !archive.trim()} onClick={() => perform(async () => {
          await call("docs_archive", { project_id: project.id, path: archive.trim(), include_evidence: includeEvidence });
          setMessage("归档已创建。");
        })}>导出 ZIP</Button>
        <Button disabled={pending || !archive.trim()} onClick={() => perform(async () => {
          const result = await call<{ runs: number }>("docs_restore", { project_id: project.id, path: archive.trim() });
          setMessage("已恢复 " + result.runs + " 条历史运行。"); refresh();
        })}>恢复归档</Button>
      </div>
    </section>
  </div>;
}
