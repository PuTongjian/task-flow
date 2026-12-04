import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { mkdtemp, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

const repo = fileURLToPath(new URL("..", import.meta.url));
const binary = join(repo, "target", "debug", process.platform === "win32" ? "task-flow.exe" : "task-flow");
execFileSync("cargo", ["build", "--locked", "-p", "task-flow-cli"], { cwd: repo, stdio: "inherit" });
const temp = await mkdtemp(join(tmpdir(), "task-flow-verify-"));
const gitRoot = join(temp, "repository");
const state = join(temp, "state");
let child;

try {
  await mkdir(gitRoot);
  await writeFile(join(gitRoot, "requirements.md"), "# Requirements\n\n## Review\n\nReview the evidence for a candidate.\n");
  for (const args of [["init", "-b", "main"], ["add", "."], ["-c", "user.name=Task Flow", "-c", "user.email=task-flow@localhost", "commit", "-m", "Initial requirements"]]) {
    execFileSync("git", args, { cwd: gitRoot, stdio: "ignore" });
  }

  child = spawn(binary, ["--data-dir", state, "mcp"], { stdio: ["pipe", "pipe", "inherit"] });
  const stopped = new Promise((resolve) => child.once("close", resolve));
  const pending = new Map();
  let sequence = 0;
  createInterface({ input: child.stdout }).on("line", (line) => {
    const message = JSON.parse(line);
    pending.get(message.id)?.(message);
  });
  child.on("close", () => {
    for (const reply of pending.values()) reply({ error: { message: "MCP process closed" } });
  });

  function rpc(method, params) {
    const id = ++sequence;
    return new Promise((resolve, reject) => {
      const timeout = setTimeout(() => {
        pending.delete(id);
        reject(Error("MCP request timed out " + method));
      }, 8000);
      pending.set(id, (message) => {
        clearTimeout(timeout);
        pending.delete(id);
        if (message.error) reject(Error(message.error.message)); else resolve(message.result);
      });
      child.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
    });
  }

  async function tool(name, args = {}) {
    const result = await rpc("tools/call", { name, arguments: args });
    if (result.isError) throw Error(result.content[0].text);
    return result.structuredContent;
  }

  await rpc("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "task-flow-verify", version: "0.1.0" } });
  child.stdin.write('{"jsonrpc":"2.0","method":"notifications/initialized"}\n');
  const { tools } = await rpc("tools/list", {});
  assert(tools.some((entry) => entry.name === "run_enqueue"));
  assert(!tools.some((entry) => entry.name === "run_review"));

  const project = await tool("project_register", { path: gitRoot, title: "MCP verification" });
  const [list] = await tool("list_list", { project_id: project.id });
  const create = { id: "", project_id: project.id, revision: 0 };
  const rule = await tool("rule_save", { record: { ...create, kind: "rule", title: "One leaf", granularity: "one small leaf", require_source: true, require_verification: true } });
  const input = { project_id: project.id, rule_id: rule.id, list_id: list.id, path: "requirements.md", heading: "Review" };
  const plan = await tool("plan_prepare", input);
  assert.match(plan.source_text, /candidate/);
  const proposal = { key: "evidence", existing_id: null, parent: null, title: "Review evidence", goal: "See the evidence", scope: "", verification: "", acceptance: [{ id: "AC-001", method: "manual", expected: "Can review" }] };
  const preview = await tool("plan_preview", { draft_id: plan.draft.id, tasks: [proposal] });
  assert.equal(preview.draft.tasks[0].title, "Review evidence");
  const [task] = await tool("plan_apply", { draft_id: plan.draft.id });
  const request = { project_id: project.id, task_id: task.id, request_id: "request-1" };
  const [first, duplicate] = await Promise.all([tool("run_enqueue", request), tool("run_enqueue", request)]);
  assert.equal(first.id, duplicate.id);
  assert.equal((await tool("run_get", { run_id: first.id })).phase, "queued");
  const retry = await tool("run_enqueue", { ...request, request_id: "request-2" });
  assert.notEqual(first.id, retry.id);

  const secondPlan = await tool("plan_prepare", input);
  await tool("plan_preview", { draft_id: secondPlan.draft.id, tasks: [{ ...proposal, existing_id: task.id, title: "Review the selected candidate" }] });
  const [updated] = await tool("plan_apply", { draft_id: secondPlan.draft.id });
  assert.equal(updated.id, task.id);
  assert.equal(updated.revision, task.revision + 1);
  assert.equal((await tool("run_get", { run_id: first.id })).task.revision, task.revision);
  const expired = await tool("plan_prepare", input);
  await tool("plan_preview", { draft_id: expired.draft.id, tasks: [{ ...proposal, existing_id: task.id }] });
  await writeFile(join(gitRoot, "requirements.md"), "# Requirements\n\n## Review\n\nChanged since preview.\n");
  await assert.rejects(tool("plan_apply", { draft_id: expired.draft.id }), /需求资料已变化/);

  assert.deepEqual(await tool("docs_lint", { project_id: project.id }), []);
  const docs = join(state, "projects", project.id, ".task-flow", "tasks", task.id + ".md");
  const exported = await readFile(docs, "utf8");
  await writeFile(docs, exported.replace("list_id: " + list.id, "list_id: L-MISSING"));
  const diagnostics = await tool("docs_lint", { project_id: project.id });
  assert.equal(diagnostics[0].rule_id, "TF003");
  assert(diagnostics[0].line > 1);
  await writeFile(docs, exported.replaceAll(updated.title, "Review locally edited evidence"));
  const imported = await tool("docs_import", { project_id: project.id });
  assert.equal(imported[0].revision, updated.revision + 1);
  assert.equal(imported[0].title, "Review locally edited evidence");
  const current = await readFile(docs, "utf8");
  await writeFile(docs, current.replaceAll(imported[0].title, "External conflicting title"));
  await tool("task_save", { record: { ...imported[0], title: "Application conflicting title" } });
  assert.match(await readFile(docs, "utf8"), /External conflicting title/);
  assert((await tool("docs_lint", { project_id: project.id })).some((item) => item.rule_id === "TF007"));
  await assert.rejects(tool("docs_import", { project_id: project.id }), /TF007/);

  child.stdin.end();
  await stopped;
  console.log("MCP stdio, idempotent enqueue, stable task history, stale draft, Markdown lint, import and conflict passed.");
} finally {
  if (child && child.exitCode === null) child.kill();
  await rm(temp, { recursive: true, force: true });
}
