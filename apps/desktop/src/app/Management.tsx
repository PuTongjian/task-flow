import { useEffect, useRef, useState, type FormEvent } from "react";
import { confirm } from "@tauri-apps/plugin-dialog";
import { ArrowUpRight, BookOpenCheck, FileText, GitPullRequest, Plus, Puzzle, RefreshCw, Trash2, WandSparkles } from "lucide-react";
import { Button } from "../components/ui/button";
import { call, type DraftPreview, type DraftSummary, type Rule, type Skill, type Workspace } from "../ipc";
import { Empty, ErrorState, Field, PageHeading, short } from "./shared";

export function Planning({ workspace, edit, refresh }: { workspace: Workspace; edit: (rule?: Rule) => void; refresh: () => void }) {
  const rules = workspace.records.filter((row) => row.kind === "rule");
  const lists = workspace.records.filter((row) => row.kind === "list");
  const drafts = workspace.drafts ?? [];
  const [rule, setRule] = useState(workspace.project.default_rule_id || "");
  const [list, setList] = useState("");
  const [path, setPath] = useState("");
  const [heading, setHeading] = useState("");
  const [preview, setPreview] = useState<DraftPreview>();
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");
  const [pending, setPending] = useState(false);
  const previewHeading = useRef<HTMLHeadingElement>(null);

  useEffect(() => {
    if (preview) previewHeading.current?.focus();
  }, [preview]);

  async function prepare(event: FormEvent) {
    event.preventDefault();
    setPending(true);
    setError("");
    setMessage("");
    setPreview(undefined);
    try {
      setPreview(await call("plan_generate", { project_id: workspace.project.id, rule_id: rule || rules[0]?.id,
        list_id: list || lists[0]?.id, source: { path, heading: heading || null } }));
    } catch (reason) { setError(String(reason)); }
    finally { setPending(false); }
  }

  async function openDraft(id: string) {
    setPending(true);
    setError("");
    setMessage("");
    setPreview(undefined);
    try {
      setPreview(await call<DraftPreview>("plan_preview", { draft_id: id }));
    } catch (reason) { setError(String(reason)); }
    finally { setPending(false); }
  }

  async function deleteDraft(draft: DraftSummary) {
    setPending(true);
    try {
      const { path, heading } = draft.source;
      const source = heading ? path + " · " + heading : path;
      if (!await confirm(`删除「${source}」的草稿 ${short(draft.id)}？此操作无法撤销。`, {
        title: "删除草稿", kind: "warning", okLabel: "删除草稿", cancelLabel: "取消",
      })) return;
      setError("");
      setMessage("");
      await call("plan_delete", { draft_id: draft.id });
      setPreview((current) => current?.draft.id === draft.id ? undefined : current);
      refresh();
      setMessage("草稿已删除。");
    } catch (reason) { setError(String(reason)); }
    finally { setPending(false); }
  }

  return <div className="page page-main overview">
    <PageHeading title="拆分规则" icon={<GitPullRequest />}><Button variant="primary" onClick={() => edit()}><Plus />新建规则</Button></PageHeading>
    {error && <ErrorState message={error} />}{message && <p className="info" role="status">{message}</p>}
    {!rules.length ? <Empty title="还没有拆分规则" icon={<BookOpenCheck />}><p>为项目定义拆分粒度与验收要求。</p><Button variant="primary" onClick={() => edit()}><Plus />新建规则</Button></Empty> : <>
      <section className="overview-panel">
        <div className="section-heading"><h2>规则库</h2></div>
        {rules.map((item) => <div className="resource-row" key={item.id}>
          <button className="doc-link" onClick={() => edit(item)}><BookOpenCheck /><strong>{item.title}</strong><span>版本 {item.revision}</span>{workspace.project.default_rule_id === item.id && <span>默认</span>}<ArrowUpRight /></button>
          <div className="actions"><Button variant="ghost" onClick={() => edit({ ...item, id: "", revision: 0, title: item.title + "（副本）" })}>复制</Button>
            {workspace.project.default_rule_id !== item.id && <Button variant="ghost" onClick={async () => {
              try {
                const { root: _root, ...record } = workspace.project;
                await call("project_update", { record: { ...record, default_rule_id: item.id } }); setRule(item.id); refresh();
              } catch (reason) { setError(String(reason)); }
            }}>设为默认</Button>}</div>
        </div>)}
      </section>
      <section className="overview-panel">
        <h2><WandSparkles />从需求生成草稿</h2>
        <form onSubmit={prepare}>
          <div className="form-grid">
            <Field label="需求文档"><input list="planning-documents" required placeholder="docs/requirements.md" value={path} onChange={(event) => setPath(event.target.value)} /></Field>
            <datalist id="planning-documents">{Array.from(new Set(workspace.project.documents.map((item) => item.path))).map((path) => <option key={path} value={path} />)}</datalist>
            <Field label="章节（可选）"><input value={heading} onChange={(event) => setHeading(event.target.value)} /></Field>
            <Field label="拆分规则"><select value={rule || rules[0]?.id || ""} onChange={(event) => setRule(event.target.value)}>{rules.map((item) => <option key={item.id} value={item.id}>{item.title}</option>)}</select></Field>
            <Field label="目标清单"><select value={list || lists[0]?.id || ""} onChange={(event) => setList(event.target.value)}>{lists.map((item) => <option key={item.id} value={item.id}>{item.title}</option>)}</select></Field>
          </div>
          <Button type="submit" variant="primary" disabled={pending || !lists.length}><WandSparkles />生成预览</Button>
        </form>
      </section>
    </>}
    {drafts.length > 0 && <section className="overview-panel">
      <h2><FileText />待确认草稿</h2>
      {drafts.map((draft) => {
        const draftRule = rules.find((item) => item.id === draft.rule.id);
        const draftList = lists.find((item) => item.id === draft.list_id);
        const ruleChanged = draftRule?.revision !== draft.rule.version;
        return <div className="resource-row" key={draft.id}>
          <button className="doc-link" disabled={pending || ruleChanged} onClick={() => void openDraft(draft.id)}>
            <strong>{draft.source.path}{draft.source.heading && " · " + draft.source.heading}</strong>
            <span>{draftList?.title ?? draft.list_id}</span>
            <span>{draftRule?.title ?? draft.rule.id} · 版本 {draft.rule.version}</span>
            {ruleChanged ? <span>规则已变更，请重新生成</span> : <ArrowUpRight />}
          </button>
          <div className="actions"><code title={draft.id}>{short(draft.id)}</code>
            <Button variant="ghost" disabled={pending} onClick={() => void deleteDraft(draft)}><Trash2 />删除草稿</Button>
          </div>
        </div>;
      })}
    </section>}
    {preview && <section className="overview-panel">
      <div className="section-heading"><h2 ref={previewHeading} tabIndex={-1}>草稿预览</h2><code title={preview.draft.id}>{short(preview.draft.id)}</code></div>
      {preview.draft.tasks.map((task) => {
        const previous = preview.updates.find((update) => update.after.id === task.id)?.before;
        return <details key={task.id} className="draft-row"><summary>{task.revision ? "更新" : "新增"} {task.title}</summary>
          {previous && <p>原任务 {previous.title}，版本 {previous.revision}，保留此前运行记录。</p>}
          <p>父任务 {task.parent_id ? preview.draft.tasks.find((parent) => parent.id === task.parent_id)?.title || task.parent_id : "顶层任务"}</p>
          {task.sections.map((section, index) => section && <p className="pre-wrap" key={index}>{section}</p>)}
          <ul>{task.acceptance.map((criterion) => <li key={criterion.id}>{criterion.id} {criterion.expected}</li>)}</ul>
        </details>;
      })}
      {preview.overlaps.map((overlap) => <ErrorState key={overlap.proposed_id + overlap.existing_id} message={"发现同名任务 " + overlap.title + "（" + short(overlap.existing_id) + "）"} />)}
      <div className="actions"><Button variant="ghost" disabled={pending} onClick={() => void deleteDraft(preview.draft)}><Trash2 />删除草稿</Button>
        <Button disabled={pending} onClick={() => setPreview(undefined)}>关闭预览</Button><Button variant="primary" disabled={pending} onClick={async () => {
        setPending(true);
        setError("");
        try {
          const applied = await call<unknown[]>("plan_apply", { draft_id: preview.draft.id });
          setPreview(undefined); setMessage("草稿已应用，共 " + applied.length + " 条任务。"); refresh();
        } catch (reason) { setError(String(reason)); }
        finally { setPending(false); }
      }}>应用草稿</Button></div>
    </section>}
  </div>;
}

const skillTemplate = "---\nname: my-skill\ndescription: Describe when this skill should be used.\n---\n\nWrite the procedure here.\n";

export function Extensions({ projectId }: { projectId?: string }) {
  const [skills, setSkills] = useState<Skill[]>([]);
  const [mode, setMode] = useState<"create" | "edit" | "import">();
  const [targetProject, setTargetProject] = useState(Boolean(projectId));
  const [name, setName] = useState("");
  const [content, setContent] = useState(skillTemplate);
  const [source, setSource] = useState("");
  const [plugins, setPlugins] = useState("");
  const [selector, setSelector] = useState("");
  const [pluginAction, setPluginAction] = useState("install");
  const [status, setStatus] = useState("");
  const [error, setError] = useState("");
  const [pending, setPending] = useState(false);

  async function load() {
    setPending(true);
    setError("");
    const results = await Promise.allSettled([
      call<Skill[]>("skills_list", { project_id: projectId }),
      call<{ output: string }>("plugins", { action: "list" }),
      call<{ account: unknown; requiresOpenaiAuth: boolean }>("codex_status"),
    ]);
    const [skillResult, pluginResult, account] = results;
    if (skillResult.status === "fulfilled") setSkills(skillResult.value);
    if (pluginResult.status === "fulfilled") setPlugins(pluginResult.value.output);
    if (account.status === "fulfilled") setStatus(account.value.account ? "已登录" : "未登录");
    const failures = results.flatMap((result) => result.status === "rejected" ? [String(result.reason)] : []);
    if (failures.length) setError(failures.join("\n"));
    setPending(false);
  }

  useEffect(() => { void load(); }, [projectId]);

  function reset(next: typeof mode) { setMode(next); setName(""); setContent(skillTemplate); setSource(""); setTargetProject(Boolean(projectId)); }

  async function save(event: FormEvent) {
    event.preventDefault();
    setPending(true);
    setError("");
    try {
      await call("skill_write", { project_id: targetProject ? projectId : null, name, content, from: mode === "import" ? source : null, editing: mode === "edit" });
      reset(undefined); await load();
    } catch (reason) { setError(String(reason)); }
    finally { setPending(false); }
  }

  async function updatePlugin(event: FormEvent) {
    event.preventDefault();
    setPending(true);
    setError("");
    try {
      await call("plugins", { action: pluginAction, value: selector.trim() });
      setSelector("");
      await load();
    } catch (reason) { setError(String(reason)); }
    finally { setPending(false); }
  }

  return <div className="page page-main overview">
    <PageHeading title="Skills 与 Plugins" icon={<Puzzle />}><Button disabled={pending} onClick={load}><RefreshCw />刷新</Button></PageHeading>
    {error && <ErrorState message={error} />}
    <section className="overview-panel">
      <div className="section-heading"><h2>Codex</h2><span className="muted" role="status">{status || (pending ? "正在读取…" : "状态未知")}</span></div>
    </section>
    <section className="overview-panel">
      <div className="section-heading"><h2>Skills</h2><div className="actions"><Button onClick={() => reset("import")}>导入 Skill</Button><Button variant="primary" onClick={() => reset("create")}><Plus />新建 Skill</Button></div></div>
      {mode && <form onSubmit={save} className="extension-form">
        <div className="form-grid">
          <Field label="目录名称"><input required readOnly={mode === "edit"} value={name} onChange={(event) => setName(event.target.value)} /></Field>
          <Field label="保存位置"><select disabled={mode === "edit"} value={targetProject ? "project" : "user"} onChange={(event) => setTargetProject(event.target.value === "project")}>
            {projectId && <option value="project">当前项目</option>}<option value="user">用户 Skills</option>
          </select></Field>
        </div>
        {mode === "import" ? <Field label="来源 SKILL.md 路径"><input required value={source} onChange={(event) => setSource(event.target.value)} /></Field> :
          <Field label="SKILL.md"><textarea required rows={7} value={content} onChange={(event) => setContent(event.target.value)} /></Field>}
        <div className="actions"><Button onClick={() => reset(undefined)}>取消</Button><Button variant="primary" disabled={pending} type="submit">保存 Skill</Button></div>
      </form>}
      {!skills.length && <p className="muted">{pending ? "正在读取 Skills…" : "没有可用的 Skills。"}</p>}
      {skills.map((skill) => <div className="resource-row" key={skill.path}><div className="doc-link"><FileText /><strong>{skill.name}</strong>
        <span title={skill.path}>{skill.plugin ? skill.plugin + (skill.plugin_version ? " " + skill.plugin_version : "") : skill.path}</span>
        <code>{short(skill.sha256)}</code></div>
        {!skill.plugin && <Button variant="ghost" onClick={async () => {
          try {
            const result = await call<{ content: string }>("skill_read", { path: skill.path });
            const parts = skill.path.replaceAll("\\", "/").split("/");
            const roots = projectId ? (await call<{ root: string }>("project_get", { project_id: projectId })).root : "";
            const normalized = skill.path.replaceAll("\\", "/");
            if (roots && normalized.startsWith(roots.replaceAll("\\", "/") + "/.agents/skills/")) setTargetProject(true);
            else if (normalized.includes("/.agents/skills/")) setTargetProject(false);
            else { reset("import"); setName(parts.at(-2) || skill.name); setSource(skill.path); return; }
            setMode("edit"); setName(parts.at(-2) || skill.name); setContent(result.content);
          } catch (reason) { setError(String(reason)); }
        }}>编辑</Button>}
      </div>)}
    </section>
    <section className="overview-panel">
      <div className="section-heading"><h2>Codex Plugins</h2></div>
      {plugins ? <pre className="source-text">{plugins}</pre> : <p className="muted">{pending ? "正在读取插件…" : "没有插件记录。"}</p>}
      <form className="inline-form" onSubmit={updatePlugin}>
        <Field label="操作"><select value={pluginAction} onChange={(event) => { setPluginAction(event.target.value); setSelector(""); }}>
          <option value="install">安装插件</option><option value="uninstall">卸载插件</option><option value="add_marketplace">添加来源</option>
        </select></Field>
        <Field label={pluginAction === "add_marketplace" ? "本地目录或 Git URL" : "插件选择器"}><input required value={selector} placeholder={pluginAction === "add_marketplace" ? "/…/marketplace" : "plugin@marketplace"} onChange={(event) => setSelector(event.target.value)} /></Field>
        <Button type="submit" disabled={pending}>{pluginAction === "uninstall" ? "卸载" : pluginAction === "add_marketplace" ? "添加" : "安装"}</Button>
      </form>
    </section>
  </div>;
}
