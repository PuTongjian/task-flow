import { useState, type FormEvent } from "react";
import { Plus, Trash2, X } from "lucide-react";
import { Button } from "../components/ui/button";
import { call, type Acceptance, type FlowRecord, type Project, type Source, type Workspace } from "../ipc";
import { ErrorState, Field, short } from "./shared";

type Editable = Exclude<FlowRecord, Project>;

export const fresh = {
  list: { kind: "list", position: 0 },
  task: { kind: "task", list_id: "", parent_id: null, position: 0, sources: [], acceptance: [] },
  rule: { kind: "rule", granularity: "", require_verification: true, require_source: true },
  feature: { kind: "feature", entrance: "", check: [] },
} as const;

const labels = { list: ["清单说明"], task: ["目标", "范围", "验收说明"], rule: ["拆分指令", "输出约束"], feature: ["使用入口", "操作步骤", "预期行为"] };
const kindLabels = { list: "清单", task: "任务", rule: "拆分规则", feature: "功能" };
const blankItem = (id: string): Acceptance => ({ id, expected: "", method: "manual", command: [], required_evidence: [] });

export function newRecord<K extends keyof typeof fresh>(workspace: Workspace, kind: K): Extract<Editable, { kind: K }> {
  const data = { id: "", project_id: workspace.project.id, revision: 0, title: "", sections: [], ...fresh[kind] };
  if (data.kind === "task") {
    return { ...data, list_id: workspace.records.find((r) => r.kind === "list")?.id || "", acceptance: [blankItem("AC-001")] } as unknown as Extract<Editable, { kind: K }>;
  }
  return data as unknown as Extract<Editable, { kind: K }>;
}

export function EditRecord({ initial, workspace, onClose, onSaved }: {
  initial: Editable; workspace: Workspace; onClose: () => void; onSaved: (record: Editable) => void;
}) {
  const [record, setRecord] = useState(initial);
  const [commands, setCommands] = useState(Object.fromEntries(initial.kind === "task" ? initial.acceptance.map((item, i) => [i, item.command.join("\n")]) : []));
  const [featureCheck, setFeatureCheck] = useState(initial.kind === "feature" ? initial.check.join("\n") : "");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const lists = workspace.records.filter((row) => row.kind === "list");
  const features = workspace.records.filter((row) => row.kind === "feature");
  const otherTasks = workspace.records.filter((row) => row.kind === "task").filter((row) => row.id !== record.id);
  const selectedList = record.kind === "task" ? record.list_id : "";
  const args = (text: string) => text.split("\n").map((line) => line.trim()).filter(Boolean);

  async function submit(event: FormEvent) {
    event.preventDefault();
    setSaving(true);
    setError("");
    try {
      let data = record;
      if (data.kind === "feature") data = { ...data, check: args(featureCheck) };
      if (data.kind === "task") data = {
        ...data,
        acceptance: data.acceptance.map((item, index) => ({ ...item, command: args(commands[index] || "") })),
      };
      onSaved(await call<Editable>("record_save", { record: data }));
    } catch (reason) { setError(String(reason)); }
    finally { setSaving(false); }
  }

  function setAcceptance(index: number, changes: Partial<Acceptance>) {
    if (record.kind !== "task") return;
    setRecord({ ...record, acceptance: record.acceptance.map((item, i) => i === index ? { ...item, ...changes } : item) });
  }

  function setSource(index: number, changes: Partial<Source>) {
    if (record.kind !== "task") return;
    setRecord({ ...record, sources: record.sources.map((item, i) => i === index ? { ...item, ...changes, sha256: null } : item) });
  }

  return <form className="editor" onSubmit={submit}>
    <header className="inspector-heading"><h2>{initial.revision ? "编辑" : "新建"}{kindLabels[record.kind]}</h2><Button variant="ghost" className="icon-only" aria-label="关闭编辑" onClick={onClose}><X /></Button></header>
    <div className="editor-body">
      {error && <ErrorState message={error} />}
      <Field label="标题"><input required value={record.title} onChange={(event) => setRecord({ ...record, title: event.target.value })} /></Field>
      {record.kind === "task" && <>
        <div className="form-grid">
          <Field label="清单"><select value={record.list_id} required onChange={(event) => setRecord({ ...record, list_id: event.target.value, parent_id: null })}>
            <option value="">选择清单</option>{lists.map((list) => <option key={list.id} value={list.id}>{list.title}</option>)}
          </select></Field>
          <Field label="父任务"><select value={record.parent_id ?? ""} onChange={(event) => setRecord({ ...record, parent_id: event.target.value || null })}>
            <option value="">顶层任务</option>{otherTasks.filter((task) => task.list_id === selectedList).map((task) => <option key={task.id} value={task.id}>{task.title}</option>)}
          </select></Field>
        </div>
      </>}
      {labels[record.kind].map((label, index) => <Field key={label} label={label}><textarea rows={3} value={record.sections[index] || ""} onChange={(event) => {
        const sections = labels[record.kind].map((_, i) => index === i ? event.target.value : record.sections[i] || "");
        setRecord({ ...record, sections });
      }} /></Field>)}
      {record.kind === "list" && <Field label="排序位置"><input type="number" value={record.position} onChange={(event) => setRecord({ ...record, position: Number(event.target.value) })} /></Field>}
      {record.kind === "rule" && <>
        <Field label="任务粒度"><input required value={record.granularity} onChange={(event) => setRecord({ ...record, granularity: event.target.value })} /></Field>
        <Field label="规划 Skill 路径"><input value={record.planning_skill ?? ""} placeholder="/…/SKILL.md" onChange={(event) => setRecord({ ...record, planning_skill: event.target.value || null })} /></Field>
        <label className="checkbox"><input type="checkbox" checked={record.require_source} onChange={(event) => setRecord({ ...record, require_source: event.target.checked })} />要求需求来源</label>
        <label className="checkbox"><input type="checkbox" checked={record.require_verification} onChange={(event) => setRecord({ ...record, require_verification: event.target.checked })} />要求叶子任务声明验证方式</label>
      </>}
      {record.kind === "feature" && <>
        <Field label="验证入口类型"><input required value={record.entrance} onChange={(event) => setRecord({ ...record, entrance: event.target.value })} /></Field>
        <Field label="可复用检查，每行一个命令参数"><textarea value={featureCheck} onChange={(event) => setFeatureCheck(event.target.value)} /></Field>
      </>}
      {record.kind === "task" && <>
        <div className="section-heading"><h3>需求来源</h3><Button variant="ghost" onClick={() => setRecord({ ...record, sources: [...record.sources, { path: "" }] })}><Plus />添加</Button></div>
        {record.sources.map((source, index) => <div className="form-item" key={index}>
          <Field label="项目相对路径"><input required value={source.path} onChange={(event) => setSource(index, { path: event.target.value })} /></Field>
          <Field label="章节"><input value={source.heading || ""} onChange={(event) => setSource(index, { heading: event.target.value || null })} /></Field>
          <Button variant="ghost" className="icon-only" aria-label="移除需求来源" onClick={() => setRecord({ ...record, sources: record.sources.filter((_, i) => i !== index) })}><Trash2 /></Button>
        </div>)}
        {!record.sources.length && <p className="muted">手动建立</p>}
        <div className="section-heading"><h3>验收标准</h3><Button variant="ghost" onClick={() => {
          let next = record.acceptance.length + 1;
          while (record.acceptance.some((item) => item.id === "AC-" + String(next).padStart(3, "0"))) next += 1;
          setRecord({ ...record, acceptance: [...record.acceptance, blankItem("AC-" + String(next).padStart(3, "0"))] });
        }}><Plus />添加</Button></div>
        {record.acceptance.map((item, i) => <div className="criteria-editor" key={i}>
          <div className="form-item">
            <Field label="验收项 ID"><input required value={item.id} onChange={(event) => setAcceptance(i, { id: event.target.value })} /></Field>
            <Field label="验证方式"><select value={item.method} onChange={(event) => setAcceptance(i, { method: event.target.value === "manual" ? "manual" : "automated" })}><option value="manual">人工</option><option value="automated">自动</option></select></Field>
            <Button variant="ghost" className="icon-only" aria-label="移除验收项" onClick={() => {
              setCommands(Object.fromEntries(record.acceptance.flatMap((_, j) => j === i ? [] : [[j > i ? j - 1 : j, commands[j]]])));
              setRecord({ ...record, acceptance: record.acceptance.filter((_, j) => i !== j) });
            }}><Trash2 /></Button>
          </div>
          <Field label="预期行为"><textarea rows={2} value={item.expected} required onChange={(event) => setAcceptance(i, { expected: event.target.value })} /></Field>
          {item.method === "automated" && <>
            <Field label="检查命令，每行一个参数"><textarea rows={3} value={commands[i] || ""} placeholder={"pnpm\n test"} onChange={(event) => setCommands({ ...commands, [i]: event.target.value })} /></Field>
            <Field label="功能地图检查"><select value={item.feature_id || ""} onChange={(event) => setAcceptance(i, { feature_id: event.target.value || null })}>
              <option value="">使用上方检查命令</option>{features.map((feature) => <option key={feature.id} value={feature.id}>{feature.title} ({short(feature.id)})</option>)}
            </select></Field>
            <div className="actions">{["test_report", "screenshot", "video"].map((kind) => <label key={kind} className="checkbox">
              <input type="checkbox" checked={item.required_evidence.includes(kind)} onChange={(event) => setAcceptance(i, { required_evidence: event.target.checked ? [...item.required_evidence, kind] : item.required_evidence.filter((value) => value !== kind) })} />
              {{ test_report: "报告", screenshot: "截图", video: "录像" }[kind]}
            </label>)}</div>
          </>}
        </div>)}
      </>}
    </div>
    <footer className="editor-footer"><Button onClick={onClose}>取消</Button><Button type="submit" variant="primary" disabled={saving}>{saving ? "正在保存…" : "保存"}</Button></footer>
  </form>;
}
