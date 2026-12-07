use super::*;
use serde_json::json;
use tokio_util::sync::CancellationToken;

const MANAGED_FILE_PREFIX: &str = "task-flow:";

impl Core {
    pub async fn enqueue(&self, input: RunInput) -> Result<Run> {
        self.create_run(input, None).await
    }

    pub(crate) async fn start_external(
        &self,
        input: RunInput,
        task_revision: i64,
    ) -> Result<serde_json::Value> {
        ensure!(
            !input.fixture && input.request_id.is_some(),
            "外部运行需要请求 ID"
        );
        let run = self.create_run(input, Some(task_revision)).await?;
        let skill_file = run.skill.as_ref().map(|_| {
            self.home
                .join("artifacts")
                .join(&run.id)
                .join("skill/SKILL.md")
        });
        if run.workspace.is_none() {
            return Ok(
                json!({"worktree": self.external_worktree(&run), "run":run, "skill_file":skill_file}),
            );
        }
        let working_directory = Self::run_root(&self.project(&run.project_id).await?, &run)?;
        Ok(json!({"run":run,"working_directory":working_directory,"skill_file":skill_file}))
    }

    async fn create_run(&self, input: RunInput, task_revision: Option<i64>) -> Result<Run> {
        let external = task_revision.is_some();
        let mut tx = self.write().await?;
        if let Some(key) = &input.request_id {
            nonempty(key, "请求 ID")?;
            if let Some(data) =
                sqlx::query_scalar("SELECT data FROM runs WHERE project_id=? AND request_id=?")
                    .bind(&input.project_id)
                    .bind(key)
                    .fetch_optional(&mut *tx)
                    .await?
            {
                let previous: Run = decode(data)?;
                ensure!(
                    previous.input.task_id == input.task_id
                        && previous.input.skill_path == input.skill_path
                        && previous.input.fixture == input.fixture
                        && previous.external == external
                        && task_revision.is_none_or(|revision| previous.task.revision == revision),
                    "请求 ID 已用于另一次执行"
                );
                return Ok(previous);
            }
        }
        let project = Self::project_in(&mut tx, &input.project_id).await?;
        let mut task =
            Self::record_in(&mut tx, "task", &input.project_id, &input.task_id, None).await?;
        ensure!(
            task_revision.is_none_or(|revision| task.revision == revision),
            "任务版本已变化，请重新读取任务"
        );
        let records = Self::records_in(&mut tx, &input.project_id).await?;
        ensure!(!records.iter().any(|item| matches!(&item.details, Details::Task { parent_id: Some(parent), .. } if parent == &task.id)), "只有叶子任务可以执行");
        if let Details::Task {
            sources,
            acceptance,
            ..
        } = &mut task.details
        {
            ensure!(!acceptance.is_empty(), "任务至少需要一条验收项");
            for source in sources {
                *source = self.read_source(&project, source)?.0;
            }
            for item in acceptance {
                if item.command.is_empty()
                    && let Some(feature_id) = &item.feature_id
                    && let Some(Record {
                        details: Details::Feature { check, .. },
                        ..
                    }) = records.iter().find(|record| record.id == *feature_id)
                {
                    item.command.clone_from(check);
                }
            }
        }
        let root = Self::repo_path(&project)?;
        if input.fixture {
            ensure!(
                root.canonicalize()? == self.home.join("demo-repository"),
                "固定结果适配器只能用于演示仓库"
            );
        }
        let repo = git(
            &root,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )
        .await?;
        if external {
            let active: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM runs WHERE repo=? AND (phase IN ('executing','verifying') OR (phase='queued' AND json_extract(data,'$.external')=1)))")
                .bind(&repo).fetch_one(&mut *tx).await?;
            ensure!(!active, "仓库已有执行中或验证中的 Run");
        }
        let baseline = git(&root, &["rev-parse", "--verify", "HEAD"]).await?;
        let Details::Project {
            repo_path,
            verification_skill,
            ..
        } = &project.record.details
        else {
            unreachable!()
        };
        let run_id = id("RUN");
        if !input.fixture {
            self.snapshot_check_files(&input.project_id, &run_id, &task)?;
        }
        let skill = if let Some(path) = &input.skill_path {
            Some(codex::snapshot_skill(
                Path::new(path),
                &self.home.join("artifacts").join(&run_id).join("skill"),
            )?)
        } else {
            None
        };
        let verification = verification_skill
            .as_deref()
            .filter(|_| !input.fixture)
            .map(|path| {
                let skill = codex::snapshot_skill(
                    Path::new(path),
                    &self
                        .home
                        .join("artifacts")
                        .join(format!("{run_id}-verification"))
                        .join("skill"),
                )?;
                Ok::<_, anyhow::Error>(AgentVerification {
                    skill,
                    candidate: None,
                    session: None,
                    passed: None,
                    summary: String::new(),
                })
            })
            .transpose()?;
        let mut run = Run {
            id: run_id,
            project_id: input.project_id.clone(),
            revision: 1,
            task,
            baseline,
            repo_path: Some(repo_path.clone()),
            candidate: None,
            workspace: None,
            skill,
            session: None,
            phase: if external {
                Phase::Executing
            } else {
                Phase::Queued
            },
            created_at: now(),
            summary: String::new(),
            checks: vec![],
            external,
            verification,
            input,
        };
        if external {
            Self::start_workspace(&root, &mut run).await?;
        }
        sqlx::query("INSERT INTO runs (id,project_id,repo,task_id,request_id,phase,created_at,data) VALUES (?,?,?,?,?,?,?,?)")
            .bind(&run.id).bind(&run.project_id).bind(repo).bind(&run.task.id).bind(&run.input.request_id)
            .bind(run.phase.as_str()).bind(&run.created_at).bind(encode(&run)?).execute(&mut *tx).await?;
        Self::save_run(&mut tx, &run).await?;
        let message = if external {
            "已记录当前分支的工作区，等待 Agent 交付"
        } else {
            "已排队，任务输入已固定"
        };
        Self::event_in(&mut tx, &run.id, run.phase.as_str(), message).await?;
        tx.commit().await?;
        Ok(run)
    }

    fn external_worktree(&self, run: &Run) -> PathBuf {
        self.home
            .join("worktrees")
            .join(format!("{}-agent", run.id))
    }

    async fn start_workspace(root: &Path, run: &mut Run) -> Result<()> {
        let branch = git(root, &["symbolic-ref", "HEAD"])
            .await
            .context("请先在项目目录检出一个分支")?;
        run.baseline = git(root, &["rev-parse", "--verify", "HEAD"]).await?;
        run.workspace = Some(RunWorkspace {
            branch,
            index_sha256: Self::index_digest(root).await?,
            baseline_tree: Self::workspace_tree(root).await?,
        });
        Self::ensure_workspace(root, run).await
    }

    async fn index_digest(root: &Path) -> Result<String> {
        let args = ["ls-files", "--stage", "-z"];
        let bytes = git_stdout(&args, git_command(root, &args).output().await?)?;
        Ok(hash(&bytes))
    }

    async fn workspace_tree(root: &Path) -> Result<String> {
        let temp = tempfile::tempdir()?;
        let index = temp.path().join("index");
        let source = git(
            root,
            &["rev-parse", "--path-format=absolute", "--git-path", "index"],
        )
        .await?;
        if Path::new(&source).is_file() {
            fs::copy(source, &index)?;
        }
        // Only the temporary index records working files, including untracked files.
        let add = [
            "add",
            "-A",
            "--",
            ".",
            ":(exclude).task-flow",
            ":(exclude).agents/skills/task-flow-run-*",
        ];
        git_stdout(
            &add,
            git_command(root, &add)
                .env("GIT_INDEX_FILE", &index)
                .output()
                .await?,
        )?;
        let write = ["write-tree"];
        let tree = git_stdout(
            &write,
            git_command(root, &write)
                .env("GIT_INDEX_FILE", &index)
                .output()
                .await?,
        )?;
        Ok(String::from_utf8(tree)?.trim_end().into())
    }

    async fn ensure_workspace(root: &Path, run: &Run) -> Result<()> {
        let workspace = run.workspace.as_ref().context("运行缺少工作区记录")?;
        ensure!(
            git(root, &["symbolic-ref", "-q", "HEAD"])
                .await
                .ok()
                .as_ref()
                == Some(&workspace.branch)
                && git(root, &["rev-parse", "--verify", "HEAD"]).await? == run.baseline,
            "当前分支或 HEAD 已变化，请回到运行开始时的分支和提交"
        );
        ensure!(
            Self::index_digest(root).await? == workspace.index_sha256,
            "Git 暂存区在运行期间发生变化"
        );
        Ok(())
    }

    async fn capture_candidate(root: &Path, run: &Run) -> Result<String> {
        Self::ensure_workspace(root, run).await?;
        let candidate = Self::workspace_tree(root).await?;
        Self::ensure_workspace(root, run).await?;
        let workspace = run.workspace.as_ref().context("运行缺少工作区记录")?;
        git(
            root,
            &[
                "update-ref",
                &run.baseline_tree_ref(),
                &workspace.baseline_tree,
            ],
        )
        .await?;
        git(root, &["update-ref", &run.candidate_ref(), &candidate]).await?;
        Ok(candidate)
    }

    pub(crate) async fn submit_external(&self, id: &str, summary: &str) -> Result<Run> {
        nonempty(summary, "交付摘要")?;
        let mut tx = self.write().await?;
        let mut run = Self::run_in(&mut tx, id).await?;
        ensure!(run.external, "只有外部运行可以提交 Agent 交付");
        if run.candidate.is_some() {
            return Ok(run);
        }
        ensure!(run.phase == Phase::Executing, "外部 Run 当前无法提交");
        let project = Self::project_in(&mut tx, &run.project_id).await?;
        let root = Self::run_root(&project, &run)?;
        let candidate = if run.workspace.is_some() {
            Self::capture_candidate(&root, &run).await?
        } else {
            Self::legacy_candidate(&root, &self.external_worktree(&run), &run).await?
        };
        run.candidate = Some(candidate);
        run.summary = summary.into();
        run.phase = Phase::Queued;
        run.revision += 1;
        Self::save_run(&mut tx, &run).await?;
        Self::event_in(&mut tx, id, "queued", "Agent 已交付变更，等待验收检查").await?;
        tx.commit().await?;
        Ok(run)
    }

    async fn legacy_candidate(root: &Path, worktree: &Path, run: &Run) -> Result<String> {
        let worktree_root = git(worktree, &["rev-parse", "--show-toplevel"]).await?;
        ensure!(
            Path::new(&worktree_root).canonicalize()? == worktree.canonicalize()?,
            "外部 Run 工作树已变化"
        );
        ensure!(
            git(
                worktree,
                &["status", "--porcelain", "--untracked-files=normal"]
            )
            .await?
            .is_empty(),
            "请在外部工作树中提交本次交付后重试"
        );
        let candidate = git(worktree, &["rev-parse", "HEAD"]).await?;
        git(
            root,
            &["merge-base", "--is-ancestor", &run.baseline, &candidate],
        )
        .await?;
        git(root, &["update-ref", &run.candidate_ref(), &candidate]).await?;
        Ok(candidate)
    }

    pub(crate) async fn fail_external(&self, id: &str, summary: &str) -> Result<Run> {
        nonempty(summary, "失败原因")?;
        let mut tx = self.write().await?;
        let mut run = Self::run_in(&mut tx, id).await?;
        ensure!(
            run.external && run.candidate.is_none(),
            "只有未交付的外部运行可以报告执行失败"
        );
        if run.phase == Phase::Failed && run.summary == summary {
            return Ok(run);
        }
        ensure!(
            run.phase == Phase::Executing,
            "外部 Run 当前无法报告执行失败"
        );
        run.phase = Phase::Failed;
        run.summary = summary.into();
        run.revision += 1;
        Self::save_run(&mut tx, &run).await?;
        Self::event_in(&mut tx, id, "failed", summary).await?;
        tx.commit().await?;
        Ok(run)
    }

    fn check_files_dir(&self, run_id: &str) -> PathBuf {
        self.home.join("artifacts").join(run_id).join("check-files")
    }

    fn snapshot_check_files(&self, project_id: &str, run_id: &str, task: &Record) -> Result<()> {
        let Details::Task { acceptance, .. } = &task.details else {
            return Ok(());
        };
        let files: HashSet<_> = acceptance
            .iter()
            .filter(|item| item.method == Method::Automated)
            .flat_map(|item| &item.command)
            .filter_map(|arg| arg.strip_prefix(MANAGED_FILE_PREFIX))
            .collect();
        if files.is_empty() {
            return Ok(());
        }

        let managed = self.project_directory(project_id)?.join("files");
        let destination = self.check_files_dir(run_id);
        let parent = destination.parent().context("无效验收文件快照路径")?;
        fs::create_dir_all(parent)?;
        let staged = tempfile::tempdir_in(parent)?;
        for file in files {
            let original =
                path_under(&managed, file).with_context(|| format!("无法读取验收文件 {file}"))?;
            ensure!(original.is_file(), "验收文件不存在 {file}");
            let copy = path_under(staged.path(), file)?;
            fs::create_dir_all(copy.parent().context("无效验收文件路径")?)?;
            fs::copy(original, copy).with_context(|| format!("无法固定验收文件 {file}"))?;
        }
        fs::rename(staged.path(), destination)?;
        Ok(())
    }

    pub(crate) fn repo_path(project: &Project) -> Result<PathBuf> {
        let Details::Project { repo_path, .. } = &project.record.details else {
            unreachable!()
        };
        path_under(Path::new(&project.root), repo_path)
    }

    pub(crate) fn run_root(project: &Project, run: &Run) -> Result<PathBuf> {
        match &run.repo_path {
            Some(repo) => path_under(Path::new(&project.root), repo),
            None => Self::repo_path(project),
        }
    }

    pub(crate) async fn run_in(conn: &mut SqliteConnection, run: &str) -> Result<Run> {
        decode(
            sqlx::query_scalar("SELECT data FROM runs WHERE id=?")
                .bind(run)
                .fetch_optional(conn)
                .await?
                .context("Run 不存在")?,
        )
    }

    pub(crate) async fn review_in(
        conn: &mut SqliteConnection,
        run: &str,
    ) -> Result<Option<Review>> {
        sqlx::query_scalar("SELECT data FROM reviews WHERE run_id=?")
            .bind(run)
            .fetch_optional(conn)
            .await?
            .map(decode)
            .transpose()
    }

    pub async fn run_detail(&self, id: &str) -> Result<RunDetail> {
        let (run, review, events) = {
            let mut tx = self.db.begin().await?;
            let run = Self::run_in(&mut tx, id).await?;
            let review = Self::review_in(&mut tx, id).await?;
            let events = sqlx::query_as(
                "SELECT seq,at,kind,message FROM run_events WHERE run_id=? ORDER BY seq",
            )
            .bind(id)
            .fetch_all(&mut *tx)
            .await?;
            tx.commit().await?;
            (run, review, events)
        };
        let diff = if let Some(candidate) = &run.candidate {
            let path = Self::run_root(&self.project(&run.project_id).await?, &run)?;
            git(
                &path,
                &[
                    "diff",
                    "--no-ext-diff",
                    "--no-textconv",
                    run.workspace
                        .as_ref()
                        .map_or(&run.baseline, |workspace| &workspace.baseline_tree),
                    candidate,
                    "--",
                ],
            )
            .await
            .unwrap_or_else(|error| format!("无法读取候选差异：{error}"))
        } else {
            String::new()
        };
        let evidence_errors = self.evidence_errors(&run, true);
        Ok(RunDetail {
            run,
            review,
            events,
            diff,
            evidence_errors,
        })
    }

    pub async fn evidence(&self, run: &str, evidence: &str) -> Result<(String, Vec<u8>)> {
        let mut conn = self.db.acquire().await?;
        let run = Self::run_in(&mut conn, run).await?;
        let item = run
            .checks
            .iter()
            .flat_map(|check| &check.evidence)
            .find(|item| item.id == evidence)
            .context("证据不存在")?;
        Ok((item.kind.clone(), self.read_evidence(item)?))
    }

    pub(crate) fn read_evidence(&self, item: &Evidence) -> Result<Vec<u8>> {
        let bytes = fs::read(path_under(&self.home, &item.path)?)
            .with_context(|| format!("证据 {} 缺失", item.id))?;
        ensure!(hash(&bytes) == item.sha256, "证据 {} 的摘要不匹配", item.id);
        Ok(bytes)
    }

    pub(crate) fn evidence_errors(&self, run: &Run, check_files: bool) -> Vec<String> {
        let Details::Task { acceptance, .. } = &run.task.details else {
            return vec!["Run 缺少任务快照".into()];
        };
        let mut errors = Vec::new();
        let Some(candidate) = &run.candidate else {
            if run.phase == Phase::AwaitingReview {
                errors.push("缺少候选".into());
            }
            return errors;
        };
        if let Some(verification) = &run.verification
            && (verification.candidate.as_ref() != Some(candidate)
                || verification.passed != Some(true)
                || verification
                    .session
                    .as_ref()
                    .is_none_or(|session| session.is_empty()))
        {
            errors.push("当前候选的独立验证尚未通过".into());
        }
        for item in acceptance
            .iter()
            .filter(|item| item.method == Method::Automated)
        {
            let Some(check) = run
                .checks
                .iter()
                .find(|check| check.acceptance_id == item.id && &check.candidate == candidate)
            else {
                errors.push(format!("{} 缺少当前候选的检查结果", item.id));
                continue;
            };
            if !check.passed {
                errors.push(format!("{} 检查未通过", item.id));
            }
            if check.evidence.is_empty() {
                errors.push(format!("{} 缺少检查证据", item.id));
            }
            for required in &item.required_evidence {
                if !check
                    .evidence
                    .iter()
                    .any(|evidence| &evidence.kind == required)
                {
                    errors.push(format!("{} 缺少 {required} 证据", item.id));
                }
            }
            if check_files {
                errors.extend(check.evidence.iter().filter_map(|evidence| {
                    self.read_evidence(evidence).err().map(|e| e.to_string())
                }));
            }
        }
        errors
    }

    pub async fn review(&self, input: ReviewInput) -> Result<Review> {
        nonempty(&input.reviewer, "审核者")?;
        let mut tx = self.write().await?;
        let run = Self::run_in(&mut tx, &input.run_id).await?;
        ensure!(
            Self::review_in(&mut tx, &run.id).await?.is_none(),
            "该 Run 已有审核结论"
        );
        ensure!(
            run.revision == input.run_revision && run.candidate == input.candidate,
            "Run 或候选版本已变化，请刷新后审核"
        );
        ensure!(
            matches!(
                run.phase,
                Phase::AwaitingReview | Phase::Blocked | Phase::Failed | Phase::Interrupted
            ),
            "Run 尚未结束"
        );
        let Details::Task { acceptance, .. } = &run.task.details else {
            bail!("Run 缺少任务快照")
        };
        let manual: HashSet<_> = acceptance
            .iter()
            .filter(|item| item.method == Method::Manual)
            .map(|item| &item.id)
            .collect();
        let confirmed: HashSet<_> = input.manual.iter().collect();
        ensure!(
            confirmed.len() == input.manual.len() && confirmed.is_subset(&manual),
            "人工确认项无效"
        );
        match input.decision {
            Decision::Approved => {
                ensure!(
                    run.phase == Phase::AwaitingReview,
                    "只有待审核 Run 可以通过"
                );
                let task =
                    Self::record_in(&mut tx, "task", &run.project_id, &run.task.id, None).await?;
                ensure!(
                    task.revision == run.task.revision,
                    "任务版本已变化，请重新运行"
                );
                ensure!(manual == confirmed, "请逐项确认人工验收条件");
                let errors = self.evidence_errors(&run, true);
                ensure!(errors.is_empty(), "{}", errors.join("；"));
                let project = Self::project_in(&mut tx, &run.project_id).await?;
                let root = Self::run_root(&project, &run)?;
                Self::validate_candidate_refs(&root, &run).await?;
            }
            Decision::ChangesRequested => nonempty(&input.note, "退回原因")?,
        }
        let review = Review {
            id: id("REV"),
            project_id: run.project_id.clone(),
            revision: 1,
            task_revision: run.task.revision,
            reviewed_at: now(),
            input,
        };
        sqlx::query("INSERT INTO reviews VALUES (?,?)")
            .bind(&run.id)
            .bind(encode(&review)?)
            .execute(&mut *tx)
            .await?;
        let (path, content) = documents::format_review(&run, &review)?;
        Self::queue_export(&mut tx, &run.project_id, &path, &content).await?;
        Self::event_in(
            &mut tx,
            &run.id,
            "review",
            match review.input.decision {
                Decision::Approved => "人工审核通过",
                Decision::ChangesRequested => "人工审核退回",
            },
        )
        .await?;
        tx.commit().await?;
        Ok(review)
    }

    pub(crate) async fn validate_candidate_refs(root: &Path, run: &Run) -> Result<()> {
        let candidate = run.candidate.as_deref().context("缺少候选")?;
        ensure!(
            git(root, &["rev-parse", "--verify", &run.candidate_ref()]).await? == candidate,
            "候选引用已变化"
        );
        if let Some(workspace) = &run.workspace {
            ensure!(
                git(root, &["rev-parse", "--verify", &run.baseline_tree_ref()]).await?
                    == workspace.baseline_tree,
                "工作区基线引用已变化"
            );
            ensure!(
                git(root, &["cat-file", "-t", candidate]).await? == "tree"
                    && git(root, &["cat-file", "-t", &workspace.baseline_tree]).await? == "tree",
                "工作区快照无效"
            );
        } else {
            git(
                root,
                &["merge-base", "--is-ancestor", &run.baseline, candidate],
            )
            .await?;
        }
        Ok(())
    }

    pub async fn cancel(&self, id: &str) -> Result<Run> {
        let mut tx = self.write().await?;
        let mut run = Self::run_in(&mut tx, id).await?;
        ensure!(
            matches!(
                run.phase,
                Phase::Queued | Phase::Executing | Phase::Verifying
            ),
            "此阶段不能取消"
        );
        run.phase = Phase::Cancelled;
        run.revision += 1;
        run.summary = "用户取消运行".into();
        Self::save_run(&mut tx, &run).await?;
        Self::event_in(&mut tx, id, "cancelled", &run.summary).await?;
        tx.commit().await?;
        Ok(run)
    }

    pub(crate) async fn save_run(conn: &mut SqliteConnection, run: &Run) -> Result<()> {
        sqlx::query("UPDATE runs SET phase=?,data=? WHERE id=?")
            .bind(run.phase.as_str())
            .bind(encode(run)?)
            .bind(&run.id)
            .execute(&mut *conn)
            .await?;
        let (path, content) = documents::format_run(run)?;
        Self::queue_export(conn, &run.project_id, &path, &content).await
    }

    async fn event_in(
        conn: &mut SqliteConnection,
        run: &str,
        kind: &str,
        message: &str,
    ) -> Result<()> {
        sqlx::query("INSERT INTO run_events (run_id,at,kind,message) VALUES (?,?,?,?)")
            .bind(run)
            .bind(now())
            .bind(kind)
            .bind(message)
            .execute(conn)
            .await?;
        Ok(())
    }

    pub(crate) async fn event(&self, run: &str, kind: &str, message: &str) -> Result<()> {
        let mut conn = self.db.acquire().await?;
        Self::event_in(&mut conn, run, kind, message).await
    }

    async fn update_run(&self, run: &mut Run, phase: Phase, message: &str) -> Result<()> {
        let mut tx = self.write().await?;
        let stored = Self::run_in(&mut tx, &run.id).await?;
        ensure!(stored.phase != Phase::Cancelled, "Run 已取消");
        run.revision = stored.revision + 1;
        run.phase = phase;
        Self::save_run(&mut tx, run).await?;
        if !message.is_empty() {
            Self::event_in(&mut tx, &run.id, phase.as_str(), message).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    async fn recover_runs(&self) -> Result<()> {
        let stranded =
            sqlx::query_scalar("SELECT data FROM runs WHERE phase IN ('executing','verifying')")
                .fetch_all(&self.db)
                .await?;
        for data in stranded {
            let mut run: Run = decode(data)?;
            if run.external && run.phase == Phase::Executing {
                continue;
            }
            run.summary = "桌面进程中断，运行时的工作目录已保留。".into();
            if let Err(error) = self
                .update_run(&mut run, Phase::Interrupted, "恢复了上次中断的运行")
                .await
            {
                let mut conn = self.db.acquire().await?;
                if Self::run_in(&mut conn, &run.id).await?.phase != Phase::Cancelled {
                    return Err(error);
                }
            }
        }
        Ok(())
    }

    pub async fn serve_worker(&self, stop: CancellationToken) -> Result<()> {
        let _guard = lock(&self.home, "worker.lock")?.context("此数据目录已有桌面 Worker")?;
        self.recover_runs().await?;
        loop {
            if stop.is_cancelled() {
                break;
            }
            match self.process_one(&stop).await {
                Ok(true) => {}
                Ok(false) => {
                    tokio::select! { _ = stop.cancelled() => break, _ = tokio::time::sleep(Duration::from_millis(400)) => {} }
                }
                Err(error) => {
                    eprintln!("Task Flow Worker: {error:#}");
                    tokio::select! { _ = stop.cancelled() => break, _ = tokio::time::sleep(Duration::from_secs(2)) => {} }
                }
            }
            if let Err(error) = self.flush_exports().await {
                eprintln!("Task Flow export: {error:#}");
            }
        }
        self.flush_exports().await?;
        Ok(())
    }

    pub async fn work_once(&self, stop: &CancellationToken) -> Result<bool> {
        let _guard = lock(&self.home, "worker.lock")?.context("此数据目录已有桌面 Worker")?;
        self.recover_runs().await?;
        self.process_one(stop).await
    }

    async fn process_one(&self, stop: &CancellationToken) -> Result<bool> {
        let mut tx = self.write().await?;
        if stop.is_cancelled() {
            return Ok(false);
        }
        let next: Option<String> = sqlx::query_scalar(
            "SELECT q.data FROM runs q WHERE q.phase='queued' AND NOT EXISTS (
                SELECT 1 FROM runs a WHERE a.repo=q.repo AND (
                    a.phase IN ('executing','verifying') OR (
                        a.phase='queued' AND json_extract(a.data,'$.external')=1
                        AND COALESCE(json_extract(q.data,'$.external'),0)=0
                    )
                )
            ) ORDER BY q.created_at,q.id LIMIT 1",
        )
        .fetch_optional(&mut *tx)
        .await?;
        let Some(data) = next else { return Ok(false) };
        let mut run: Run = decode(data)?;
        run.phase = if run.external {
            Phase::Verifying
        } else {
            Phase::Executing
        };
        run.revision += 1;
        Self::save_run(&mut tx, &run).await?;
        Self::event_in(
            &mut tx,
            &run.id,
            run.phase.as_str(),
            if run.external {
                "开始执行验收检查"
            } else {
                "正在读取当前分支的工作区"
            },
        )
        .await?;
        tx.commit().await?;

        let token = stop.child_token();
        let monitor = tokio::spawn({
            let core = self.clone();
            let token = token.clone();
            let id = run.id.clone();
            async move {
                loop {
                    tokio::select! { _ = token.cancelled() => break, _ = tokio::time::sleep(Duration::from_millis(250)) => {} }
                    let state =
                        sqlx::query_scalar::<_, String>("SELECT phase FROM runs WHERE id=?")
                            .bind(&id)
                            .fetch_one(&core.db)
                            .await;
                    if state.is_ok_and(|state| state == "cancelled") {
                        token.cancel();
                        break;
                    }
                }
            }
        });
        let result = self.execute(&mut run, &token).await;
        monitor.abort();
        let mut conn = self.db.acquire().await?;
        if Self::run_in(&mut conn, &run.id).await?.phase == Phase::Cancelled {
            return Ok(true);
        }
        drop(conn);
        let phase = if stop.is_cancelled() {
            run.summary = "应用退出，运行已停止。".into();
            Phase::Interrupted
        } else if let Err(error) = result {
            run.summary = format!("{error:#}");
            Phase::Failed
        } else {
            let errors = self.evidence_errors(&run, true);
            if errors.is_empty() {
                Phase::AwaitingReview
            } else {
                run.summary = format!("{}\n{}", run.summary, errors.join("\n"));
                Phase::Blocked
            }
        };
        let message = match phase {
            Phase::AwaitingReview => "候选与检查证据已提交人工审核".into(),
            _ => run.summary.clone(),
        };
        self.update_run(&mut run, phase, &message).await?;
        Ok(true)
    }

    async fn execute(&self, run: &mut Run, stop: &CancellationToken) -> Result<()> {
        let project = self.project(&run.project_id).await?;
        let root = Self::run_root(&project, run)?;
        let details = run.task.clone();
        let Details::Task {
            acceptance,
            sources,
            ..
        } = &details.details
        else {
            bail!("运行缺少任务定义")
        };

        if !run.external {
            Self::start_workspace(&root, run).await?;
            self.update_run(run, Phase::Executing, "已记录当前分支的工作区")
                .await?;
            ensure!(!stop.is_cancelled(), "运行已停止");
            if run.input.fixture {
                fs::write(
                    root.join("task-flow-delivery.txt"),
                    format!("{}\n{}\n", run.task.title, run.id),
                )?;
                run.summary = "固定结果适配器已生成候选交付。".into();
            } else {
                let mut documents = Vec::new();
                for source in sources {
                    let (current, text) = self.read_source(&project, source)?;
                    ensure!(
                        current.sha256 == source.sha256,
                        "资料 {} 在排队后已改动，请重新排队",
                        source.path
                    );
                    documents.push(json!({"source":source,"text":text}));
                }
                let prompt = format!(
                    "在当前项目目录和已检出的分支上交付以下任务。只修改本任务所需的文件，保留现有改动。把改动留在工作区，禁止切换分支、创建 worktree、暂存、提交或推送。完成时给出简短摘要。\n任务：{}\n资料：{}",
                    encode(&run.task)?,
                    encode(&documents)?
                );
                run.summary = codex::execute(self, run, &root, &prompt, stop).await?;
            }
            ensure!(!stop.is_cancelled(), "运行已停止");
            run.candidate = Some(Self::capture_candidate(&root, run).await?);
            self.update_run(run, Phase::Verifying, "已记录候选差异，开始执行验收检查")
                .await?;
        }

        let candidate = run.candidate.clone().context("运行缺少候选")?;
        let cwd = if run.workspace.is_some() {
            root
        } else {
            self.external_worktree(run)
        };
        Self::ensure_candidate_workspace(&cwd, run, &candidate).await?;
        for item in acceptance
            .iter()
            .filter(|item| item.method == Method::Automated)
        {
            ensure!(!stop.is_cancelled(), "运行已停止");
            let check = self
                .execute_check(run, item, &cwd, &candidate, stop)
                .await?;
            Self::ensure_candidate_workspace(&cwd, run, &candidate).await?;
            let message = format!(
                "{} {}",
                item.id,
                if check.passed { "通过" } else { "未通过" }
            );
            run.checks.push(check);
            self.update_run(run, Phase::Verifying, &message).await?;
        }
        if let Some(verification) = &mut run.verification {
            ensure!(!stop.is_cancelled(), "运行已停止");
            let prompt = format!(
                "在当前项目目录独立核对候选 {candidate} 的验收条件。通过只读检查收集依据，返回结论及摘要。任务：{}",
                encode(&run.task)?
            );
            let key = format!("{}-verification", run.id);
            let result = codex::verify(self, &key, &cwd, &prompt, &verification.skill, stop).await;
            verification.candidate = Some(candidate.clone());
            match result {
                Ok((session, passed, summary)) => {
                    verification.session = Some(session);
                    verification.passed = Some(passed);
                    verification.summary = summary;
                }
                Err(error) => verification.summary = format!("独立验证无法完成：{error:#}"),
            }
            Self::ensure_candidate_workspace(&cwd, run, &candidate).await?;
            self.update_run(run, Phase::Verifying, "已记录独立验证结果")
                .await?;
        }
        Ok(())
    }

    async fn ensure_candidate_workspace(cwd: &Path, run: &Run, candidate: &str) -> Result<()> {
        if run.workspace.is_some() {
            Self::ensure_workspace(cwd, run).await?;
            ensure!(
                Self::workspace_tree(cwd).await? == candidate,
                "工作区已偏离交付时的快照，无法将验收结果归属到该候选"
            );
            Self::ensure_workspace(cwd, run).await?;
        } else {
            ensure!(
                git(cwd, &["rev-parse", "HEAD"]).await? == candidate
                    && git(cwd, &["status", "--porcelain", "--untracked-files=normal"])
                        .await?
                        .is_empty(),
                "旧版运行的候选工作树已变化"
            );
        }
        Ok(())
    }

    async fn execute_check(
        &self,
        run: &Run,
        item: &Acceptance,
        cwd: &Path,
        candidate: &str,
        stop: &CancellationToken,
    ) -> Result<Check> {
        let output_dir = tempfile::tempdir_in(&self.home)?;
        let (exit_code, output) = if run.input.fixture {
            let exists = cwd.join("task-flow-delivery.txt").is_file();
            (
                Some(i32::from(!exists)),
                format!(
                    "fixture: task-flow-delivery.txt {}\n",
                    if exists { "exists" } else { "missing" }
                ),
            )
        } else if !item.command.is_empty() {
            let files = self.check_files_dir(&run.id);
            let resolve = |arg: &String| -> Result<std::ffi::OsString> {
                match arg.strip_prefix(MANAGED_FILE_PREFIX) {
                    Some(file) => {
                        let path = path_under(&files, file)
                            .with_context(|| format!("无法读取验收文件快照 {file}"))?;
                        ensure!(path.is_file(), "验收文件快照不存在 {file}");
                        Ok(path.into_os_string())
                    }
                    None => Ok(arg.into()),
                }
            };
            let resolved = item
                .command
                .iter()
                .map(resolve)
                .collect::<Result<Vec<_>>>()?;
            let (program, args) = resolved.split_first().context("验收命令为空")?;
            let mut command = Command::new(program);
            command
                .args(args)
                .current_dir(cwd)
                .env("TASK_FLOW_BASELINE", &run.baseline)
                .env("TASK_FLOW_EVIDENCE_DIR", output_dir.path())
                .kill_on_drop(true);
            if let Some(workspace) = &run.workspace {
                command
                    .env("TASK_FLOW_BASELINE_TREE", &workspace.baseline_tree)
                    .env("TASK_FLOW_CANDIDATE_TREE", candidate);
            }
            let result = tokio::select! {
                _ = stop.cancelled() => bail!("运行已停止"),
                result = tokio::time::timeout(Duration::from_secs(600), command.output()) => result,
            };
            match result {
                Ok(Ok(output)) => (
                    output.status.code(),
                    format!(
                        "{}\n{}",
                        String::from_utf8_lossy(&output.stdout),
                        String::from_utf8_lossy(&output.stderr)
                    ),
                ),
                Ok(Err(error)) => (None, format!("无法执行检查：{error}")),
                Err(_) => (None, "检查超时".into()),
            }
        } else {
            (None, "验收项没有配置可执行检查。".into())
        };
        let relative = format!("artifacts/{}/{}.txt", run.id, item.id);
        let destination = path_under(&self.home, &relative)?;
        fs::create_dir_all(destination.parent().context("无效证据路径")?)?;
        fs::write(destination, &output)?;
        let mut evidence = vec![Evidence {
            id: id("E"),
            kind: "test_report".into(),
            path: relative,
            sha256: hash(output.as_bytes()),
        }];
        for (kind, names) in [
            ("screenshot", &["screenshot.png", "screenshot.jpg"][..]),
            ("video", &["video.mp4", "video.webm"][..]),
        ] {
            for name in names {
                let expected = path_under(output_dir.path(), name)?;
                if !expected.is_file() {
                    continue;
                }
                let bytes = fs::read(expected)?;
                if bytes.is_empty() {
                    continue;
                }
                let relative = format!("artifacts/{}/{}-{name}", run.id, item.id);
                fs::write(path_under(&self.home, &relative)?, &bytes)?;
                evidence.push(Evidence {
                    id: id("E"),
                    kind: kind.into(),
                    path: relative,
                    sha256: hash(&bytes),
                });
                break;
            }
        }
        Ok(Check {
            acceptance_id: item.id.clone(),
            candidate: candidate.into(),
            passed: exit_code == Some(0),
            command: if run.input.fixture {
                vec!["fixture".into(), "task-flow-delivery.txt".into()]
            } else {
                item.command.clone()
            },
            exit_code,
            summary: output.chars().take(400).collect(),
            evidence,
        })
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn managed_checks_use_enqueue_snapshot_and_candidate_directory() -> Result<()> {
        let data = tempfile::tempdir()?;
        let core = Core::open(data.path()).await?;
        let project = core.demo_project().await?;
        let project_id = &project.record.id;
        let files = core
            .project_directory(project_id)?
            .join("files")
            .join("checks");
        fs::create_dir_all(&files)?;
        fs::write(
            files.join("scope.sh"),
            r#"set -eu
test "$(cat "$1")" = initial
test "$(git rev-parse HEAD^)" = "$TASK_FLOW_BASELINE"
test "$(git rev-parse HEAD)" = "$2"
test -d "$TASK_FLOW_EVIDENCE_DIR"
printf 'scope passed\n'
"#,
        )?;
        fs::write(files.join("allowed paths.json"), "initial")?;

        let mut task = core
            .records(project_id)
            .await?
            .into_iter()
            .find(|record| record.details.kind() == "task")
            .context("缺少测试任务")?;
        let Details::Task { acceptance, .. } = &mut task.details else {
            unreachable!();
        };
        acceptance[0].command = vec![
            "sh".into(),
            "task-flow:checks/scope.sh".into(),
            "task-flow:checks/allowed paths.json".into(),
        ];
        let task = core.save(task).await?;
        let input = RunInput {
            project_id: project_id.clone(),
            task_id: task.id,
            request_id: Some("managed-check".into()),
            skill_path: None,
            fixture: false,
        };
        let run = core.enqueue(input.clone()).await?;
        fs::write(files.join("scope.sh"), "exit 99")?;
        fs::remove_file(files.join("allowed paths.json"))?;
        assert_eq!(core.enqueue(input).await?.id, run.id);

        let cwd = Path::new(&project.root);
        git(
            cwd,
            &[
                "-c",
                "user.name=Task Flow",
                "-c",
                "user.email=task-flow@localhost",
                "commit",
                "--allow-empty",
                "-m",
                "Candidate",
            ],
        )
        .await?;
        let candidate = git(cwd, &["rev-parse", "HEAD"]).await?;
        let Details::Task { acceptance, .. } = &run.task.details else {
            unreachable!();
        };
        let mut item = acceptance[0].clone();
        item.command.push(candidate.clone());
        let check = core
            .execute_check(&run, &item, cwd, &candidate, &CancellationToken::new())
            .await?;
        assert!(check.passed, "{}", check.summary);
        assert_eq!(check.command, item.command);
        assert!(check.summary.contains("scope passed"));
        let missing = core
            .enqueue(RunInput {
                request_id: None,
                ..run.input
            })
            .await;
        assert!(
            missing
                .unwrap_err()
                .to_string()
                .contains("allowed paths.json")
        );
        Ok(())
    }
}
