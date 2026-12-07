use super::*;
use serde_json::{Value, json};
use std::process::Stdio;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout},
};
use tokio_util::sync::CancellationToken;
use walkdir::WalkDir;

fn executable() -> PathBuf {
    std::env::var_os("TASK_FLOW_CODEX")
        .map(PathBuf::from)
        .or_else(|| {
            let path = std::env::var_os("PATH")?;
            std::env::split_paths(&path)
                .map(|dir| dir.join("codex"))
                .find(|path| path.is_file())
        })
        .or_else(|| {
            [
                "/opt/homebrew/bin/codex",
                "/usr/local/bin/codex",
                "/Applications/Codex.app/Contents/Resources/codex",
            ]
            .into_iter()
            .map(PathBuf::from)
            .find(|path| path.is_file())
        })
        .unwrap_or_else(|| "codex".into())
}

pub(crate) async fn cli(args: &[&str]) -> Result<String> {
    let result = Command::new(executable())
        .args(args)
        .kill_on_drop(true)
        .output()
        .await?;
    ensure!(
        result.status.success(),
        "Codex 命令失败：{}",
        String::from_utf8_lossy(&result.stderr).trim()
    );
    Ok(String::from_utf8_lossy(&result.stdout).into_owned())
}

fn read_skill(path: &Path) -> Result<Skill> {
    let file = path.canonicalize().context("Skill 路径不存在")?;
    ensure!(
        file.file_name().is_some_and(|name| name == "SKILL.md") && file.is_file(),
        "请选择 SKILL.md 文件"
    );
    let manifest = fs::read_to_string(&file)?;
    let fields = manifest
        .strip_prefix("---\n")
        .or_else(|| manifest.strip_prefix("---\r\n"))
        .context("SKILL.md 缺少 frontmatter")?;
    let end = fields
        .lines()
        .scan(0, |offset, line| {
            let start = *offset;
            *offset += line.len() + 1;
            Some((start, line))
        })
        .find(|(_, line)| *line == "---")
        .context("SKILL.md 缺少 frontmatter 结束标记")?
        .0;
    let metadata: Value = serde_yaml::from_str(&fields[..end])?;
    let name = metadata["name"].as_str().context("Skill 缺少名称")?;
    nonempty(name, "Skill 名称")?;
    let root = file.parent().context("Skill 缺少目录")?;
    let plugin = root.ancestors().find_map(|dir| {
        let manifest = fs::read(dir.join(".codex-plugin/plugin.json")).ok()?;
        let data: Value = serde_json::from_slice(&manifest).ok()?;
        Some((
            data["name"].as_str()?.to_owned(),
            data["version"].as_str()?.to_owned(),
        ))
    });
    let mut sha = Sha256::new();
    for entry in WalkDir::new(root).sort_by_file_name().follow_links(false) {
        let entry = entry?;
        ensure!(
            !entry.file_type().is_symlink(),
            "Skill 目录包含符号链接 {}",
            entry.path().display()
        );
        if entry.file_type().is_file() {
            sha.update(
                entry
                    .path()
                    .strip_prefix(root)?
                    .to_string_lossy()
                    .as_bytes(),
            );
            sha.update([0]);
            sha.update(Sha256::digest(fs::read(entry.path())?));
        }
    }
    Ok(Skill {
        name: name.into(),
        path: file.to_str().context("无效 Skill 路径")?.into(),
        sha256: format!("{:x}", sha.finalize()),
        plugin: plugin.as_ref().map(|entry| entry.0.clone()),
        plugin_version: plugin.map(|entry| entry.1),
    })
}

fn copy_skill(source: &Path, target: &Path) -> Result<()> {
    for item in WalkDir::new(source).follow_links(false) {
        let item = item?;
        let target = target.join(item.path().strip_prefix(source)?);
        if item.file_type().is_dir() {
            fs::create_dir_all(target)?;
        } else if item.file_type().is_file() {
            fs::copy(item.path(), target)?;
        } else {
            bail!("Skill 目录包含不支持的文件 {}", item.path().display());
        }
    }
    Ok(())
}

pub(crate) fn snapshot_skill(path: &Path, target: &Path) -> Result<Skill> {
    let skill = read_skill(path)?;
    copy_skill(
        Path::new(&skill.path).parent().context("Skill 路径无效")?,
        target,
    )?;
    ensure!(
        read_skill(&target.join("SKILL.md"))?.sha256 == skill.sha256,
        "Skill 在创建快照时发生变化"
    );
    Ok(skill)
}

fn install_snapshot(
    home: &Path,
    cwd: &Path,
    key: &str,
    skill: &Skill,
) -> Result<tempfile::TempDir> {
    let dir = home.join("artifacts").join(key).join("skill");
    ensure!(
        read_skill(&dir.join("SKILL.md"))?.sha256 == skill.sha256,
        "Skill 快照摘要不匹配"
    );
    let skills = path_under(cwd, ".agents/skills")?;
    fs::create_dir_all(&skills)?;
    let installed = tempfile::Builder::new()
        .prefix(&format!("task-flow-run-{key}-"))
        .tempdir_in(skills)?;
    copy_skill(&dir, installed.path())?;
    Ok(installed)
}

struct Session {
    _child: Child,
    input: ChildStdin,
    output: Lines<BufReader<ChildStdout>>,
}

impl Session {
    async fn start(cwd: &Path, isolated: bool) -> Result<Self> {
        let mut command = Command::new(executable());
        command
            .args(["app-server", "--listen", "stdio://"])
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        if isolated {
            command.env("TASK_FLOW_INTERNAL_RUN", "1");
        }
        let mut child = command.spawn().context("无法启动 Codex App Server")?;
        let input = child.stdin.take().context("Codex stdin 不可用")?;
        let output = BufReader::new(child.stdout.take().context("Codex stdout 不可用")?).lines();
        let mut session = Self {
            _child: child,
            input,
            output,
        };
        session.request(1, "initialize", json!({"clientInfo":{"name":"task-flow","title":"Task Flow","version":env!("CARGO_PKG_VERSION")}})).await?;
        session.send(&json!({"method":"initialized"})).await?;
        Ok(session)
    }

    async fn send(&mut self, value: &Value) -> Result<()> {
        self.input
            .write_all(format!("{value}\n").as_bytes())
            .await?;
        self.input.flush().await?;
        Ok(())
    }

    async fn read(&mut self) -> Result<Value> {
        let line = self
            .output
            .next_line()
            .await?
            .context("Codex App Server 已结束")?;
        Ok(serde_json::from_str(&line)?)
    }

    async fn request(&mut self, id: i32, method: &str, params: Value) -> Result<Value> {
        self.send(&json!({"id":id,"method":method,"params":params}))
            .await?;
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                let message = self.read().await?;
                if message["id"] == id {
                    if let Some(error) = message.get("error") {
                        bail!("{method}：{error}");
                    }
                    return message
                        .get("result")
                        .cloned()
                        .context("Codex 响应缺少 result");
                }
                self.reply_to_server(&message).await?;
            }
        })
        .await
        .with_context(|| format!("Codex {method} 响应超时"))?
    }

    async fn reply_to_server(&mut self, message: &Value) -> Result<()> {
        if let (Some(id), Some(method)) = (message.get("id"), message["method"].as_str()) {
            let response = if method.ends_with("requestApproval") {
                json!({"id":id,"result":{"decision":"decline"}})
            } else {
                json!({"id":id,"error":{"code":-32601,"message":"Task Flow does not handle this request"}})
            };
            self.send(&response).await?;
        }
        Ok(())
    }

    async fn turn(
        &mut self,
        cwd: &Path,
        prompt: &str,
        skill: Option<(&Skill, &Path)>,
        schema: Option<Value>,
        stop: &CancellationToken,
        log: Option<(&Core, &str)>,
    ) -> Result<(String, String)> {
        let thread = self.request(2, "thread/start", json!({
            "cwd":cwd,"approvalPolicy":"never","sandbox":if schema.is_some() { "read-only" } else { "workspace-write" },
            "config":{"mcp_servers.task-flow.command":"task-flow","mcp_servers.task-flow.enabled":false}
        })).await?;
        let thread = thread["thread"]["id"]
            .as_str()
            .context("Codex 未提供 thread ID")?;
        if let Some((core, run)) = log {
            core.set_session(run, thread).await?;
            core.event(run, "codex", &format!("Codex 会话 {thread}"))
                .await?;
        }
        let mut input = vec![json!({"type":"text","text":prompt,"text_elements":[]})];
        if let Some((skill, path)) = skill {
            input.push(json!({"type":"skill","name":skill.name,"path":path}));
            if let Some((core, run)) = log {
                core.event(
                    run,
                    "skill",
                    &format!("{} {} {}", skill.name, skill.sha256, path.display()),
                )
                .await?;
            }
        }
        let turn = self
            .request(
                3,
                "turn/start",
                json!({"threadId":thread,"input":input,"outputSchema":schema}),
            )
            .await?;
        let turn = turn["turn"]["id"]
            .as_str()
            .context("Codex 未提供 turn ID")?;
        let mut final_text = String::new();
        let timeout = tokio::time::sleep(Duration::from_secs(1800));
        tokio::pin!(timeout);
        loop {
            let event = tokio::select! {
                _ = stop.cancelled() => {
                    let _ = tokio::time::timeout(Duration::from_secs(3), self.request(4, "turn/interrupt", json!({"threadId":thread,"turnId":turn}))).await;
                    bail!("Codex turn 已停止");
                }
                _ = &mut timeout => bail!("Codex turn 超时"),
                result = self.read() => result?,
            };
            self.reply_to_server(&event).await?;
            let params = &event["params"];
            if params.get("threadId").is_some_and(|value| value != thread)
                || params.get("turnId").is_some_and(|value| value != turn)
            {
                continue;
            }
            let Some(method) = event["method"].as_str() else {
                continue;
            };
            if method == "item/completed" && params["item"]["type"] == "agentMessage" {
                if let Some(text) = params["item"]["text"].as_str() {
                    final_text = text.into();
                }
            }
            if let Some((core, run)) = log {
                if matches!(
                    method,
                    "item/started" | "item/completed" | "turn/completed" | "error" | "warning"
                ) {
                    core.event(
                        run,
                        method,
                        &params.to_string().chars().take(18000).collect::<String>(),
                    )
                    .await?;
                }
            }
            if method == "turn/completed" && params["turn"]["id"] == turn {
                ensure!(
                    params["turn"]["status"] == "completed",
                    "Codex 执行未完成：{}",
                    params["turn"]["error"]
                );
                return Ok((thread.to_owned(), final_text));
            }
        }
    }
}

pub(crate) async fn execute(
    core: &Core,
    run: &mut Run,
    cwd: &Path,
    prompt: &str,
    stop: &CancellationToken,
) -> Result<String> {
    let installed = run
        .skill
        .as_ref()
        .map(|skill| install_snapshot(&core.home, cwd, &run.id, skill))
        .transpose()?;
    let entry = installed.as_ref().map(|dir| dir.path().join("SKILL.md"));
    let mut app = Session::start(cwd, true).await?;
    let result = app
        .turn(
            cwd,
            prompt,
            run.skill.as_ref().zip(entry.as_deref()),
            None,
            stop,
            Some((core, &run.id)),
        )
        .await;
    let mut conn = core.db.acquire().await?;
    run.session = Core::run_in(&mut conn, &run.id).await?.session;
    result.map(|(_, text)| text)
}

pub(crate) async fn plan(
    core: &Core,
    key: &str,
    cwd: &Path,
    prompt: &str,
    skill: Option<&Skill>,
    schema: Value,
    stop: &CancellationToken,
) -> Result<String> {
    let installed = skill
        .map(|skill| install_snapshot(&core.home, cwd, key, skill))
        .transpose()?;
    let entry = installed.as_ref().map(|dir| dir.path().join("SKILL.md"));
    Session::start(cwd, true)
        .await?
        .turn(
            cwd,
            prompt,
            skill.zip(entry.as_deref()),
            Some(schema),
            stop,
            None,
        )
        .await
        .map(|(_, text)| text)
}

pub(crate) async fn verify(
    core: &Core,
    key: &str,
    cwd: &Path,
    prompt: &str,
    skill: &Skill,
    stop: &CancellationToken,
) -> Result<(String, bool, String)> {
    #[derive(serde::Deserialize)]
    struct ResultBody {
        passed: bool,
        summary: String,
    }

    let installed = install_snapshot(&core.home, cwd, key, skill)?;
    let entry = installed.path().join("SKILL.md");
    let schema = json!({"type":"object","additionalProperties":false,"required":["passed","summary"],
        "properties":{"passed":{"type":"boolean"},"summary":{"type":"string"}}});
    let (session, reply) = Session::start(cwd, true)
        .await?
        .turn(cwd, prompt, Some((skill, &entry)), Some(schema), stop, None)
        .await?;
    let result: ResultBody =
        serde_json::from_str(&reply).context("Codex 未返回有效的独立验证结论")?;
    nonempty(&result.summary, "独立验证摘要")?;
    Ok((session, result.passed, result.summary))
}

impl Core {
    async fn set_session(&self, id: &str, session: &str) -> Result<()> {
        let mut tx = self.write().await?;
        let mut run = Self::run_in(&mut tx, id).await?;
        ensure!(run.phase == Phase::Executing, "Run 已停止");
        run.session = Some(session.into());
        Self::save_run(&mut tx, &run).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn skills(&self, cwd: &Path) -> Result<Vec<Skill>> {
        let items = Session::start(cwd, false)
            .await?
            .request(2, "skills/list", json!({"cwds":[cwd],"forceReload":true}))
            .await?;
        let mut result = Vec::new();
        for entry in items["data"].as_array().into_iter().flatten() {
            for skill in entry["skills"].as_array().into_iter().flatten() {
                if skill["enabled"] == true
                    && let Some(path) = skill["path"].as_str()
                    && let Ok(mut detected) = read_skill(Path::new(path))
                {
                    if detected.plugin.is_none() {
                        detected.plugin = skill["pluginId"].as_str().map(str::to_owned);
                    }
                    result.push(detected);
                }
            }
        }
        result.sort_by(|a, b| (&a.name, &a.path).cmp(&(&b.name, &b.path)));
        result.dedup_by(|a, b| a.path == b.path);
        Ok(result)
    }

    pub async fn codex_status(&self) -> Result<Value> {
        let mut session = Session::start(&self.home, false).await?;
        session
            .request(2, "account/read", json!({"refreshToken":false}))
            .await
    }

    pub fn skill_write(
        &self,
        project: Option<&Project>,
        name: &str,
        content: &str,
        from: Option<&Path>,
        editing: bool,
    ) -> Result<Skill> {
        ensure!(
            valid_id(name),
            "Skill 目录名称只允许字母、数字、连字符和下划线"
        );
        let base = if let Some(project) = project {
            path_under(Path::new(&project.root), ".agents/skills")?
        } else {
            let home = dirs::home_dir().context("无法定位用户目录")?;
            path_under(&home, ".agents/skills")?
        };
        fs::create_dir_all(&base)?;
        let destination = path_under(&base, name)?;
        if let Some(source) = from {
            ensure!(!destination.exists(), "同名 Skill 已存在");
            let skill = read_skill(source)?;
            let staged = tempfile::tempdir_in(&base)?;
            copy_skill(
                Path::new(&skill.path).parent().context("源 Skill 无效")?,
                staged.path(),
            )?;
            fs::rename(staged.path(), &destination)?;
        } else {
            ensure!(
                editing == destination.is_dir(),
                if editing {
                    "Skill 不存在"
                } else {
                    "同名 Skill 已存在"
                }
            );
            let staged = tempfile::tempdir_in(&base)?;
            let path = staged.path().join("SKILL.md");
            fs::write(&path, content)?;
            read_skill(&path)?;
            if editing {
                fs::rename(path, path_under(&destination, "SKILL.md")?)?;
            } else {
                fs::rename(staged.path(), &destination)?;
            }
        }
        read_skill(&destination.join("SKILL.md"))
    }

    pub fn skill_content(&self, path: &Path) -> Result<String> {
        let skill = read_skill(path)?;
        Ok(fs::read_to_string(skill.path)?)
    }
}
