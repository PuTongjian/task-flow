mod api;
mod codex;
mod documents;
pub mod model;
mod planning;
mod project_files;
mod worker;

use anyhow::{Context, Result, bail, ensure};
pub use api::{ExtensionAction, Operation};
pub use documents::Diagnostic;
use fs2::FileExt;
use model::*;
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use sqlx::{Sqlite, SqliteConnection, SqlitePool, Transaction, sqlite::*};
use std::{
    collections::HashSet,
    fs,
    path::{Component, Path, PathBuf},
    time::Duration,
};
use tokio::process::Command;

#[derive(Clone)]
pub struct Core {
    db: SqlitePool,
    home: PathBuf,
}

pub fn data_dir() -> Result<PathBuf> {
    std::env::var_os("TASK_FLOW_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| dirs::data_local_dir().map(|path| path.join("dev.taskflow.desktop")))
        .context("无法定位本机应用数据目录")
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}
fn id(prefix: &str) -> String {
    format!("{prefix}-{}", uuid::Uuid::new_v4().simple())
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn decode<T: DeserializeOwned>(data: String) -> Result<T> {
    Ok(serde_json::from_str(&data)?)
}
fn encode(data: &impl Serialize) -> Result<String> {
    Ok(serde_json::to_string(data)?)
}

fn nonempty(value: &str, name: &str) -> Result<()> {
    ensure!(!value.trim().is_empty(), "{name}不能为空");
    Ok(())
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn relative_path(relative: &str) -> Result<&Path> {
    let path = Path::new(relative);
    ensure!(
        !relative.is_empty()
            && !relative.contains('\\')
            && path
                .components()
                .all(|part| matches!(part, Component::Normal(_) | Component::CurDir)),
        "无效相对路径 {relative}"
    );
    Ok(path)
}

fn path_under(root: &Path, relative: &str) -> Result<PathBuf> {
    let path = relative_path(relative)?;
    let root = root.canonicalize()?;
    let destination = root.join(path);
    let existing = destination
        .ancestors()
        .find(|path| path.symlink_metadata().is_ok())
        .context("找不到路径的上级目录")?;
    ensure!(
        existing.canonicalize()?.starts_with(&root),
        "路径越出工作区 {relative}"
    );
    Ok(destination)
}

async fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let output = git_command(dir, args).output().await?;
    let stdout = git_stdout(args, output)?;
    Ok(String::from_utf8_lossy(&stdout)
        .trim_end_matches(['\n', '\r'])
        .into())
}

fn git_command(dir: &Path, args: &[&str]) -> Command {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .kill_on_drop(true);
    command
}

fn git_stdout(args: &[&str], output: std::process::Output) -> Result<Vec<u8>> {
    ensure!(
        output.status.success(),
        "git {} 失败：{}",
        args.first().unwrap_or(&""),
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(output.stdout)
}

fn lock(directory: &Path, name: &str) -> Result<Option<fs::File>> {
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join(name))?;
    match FileExt::try_lock_exclusive(&file) {
        Ok(()) => Ok(Some(file)),
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => Ok(None),
        Err(error) => Err(error.into()),
    }
}

const LATEST: &str = "SELECT r.data FROM records r WHERE r.project_id = ? AND r.revision = (SELECT MAX(x.revision) FROM records x WHERE x.kind = r.kind AND x.id = r.id) ORDER BY r.kind, r.id";

impl Core {
    pub async fn open(path: impl AsRef<Path>) -> Result<Self> {
        fs::create_dir_all(path.as_ref())?;
        let home = path.as_ref().canonicalize()?;
        let db = SqlitePoolOptions::new()
            .max_connections(6)
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(home.join("task-flow.sqlite3"))
                    .create_if_missing(true)
                    .foreign_keys(true)
                    .journal_mode(SqliteJournalMode::Wal)
                    .busy_timeout(Duration::from_secs(8)),
            )
            .await?;
        sqlx::migrate!().run(&db).await?;
        Ok(Self { db, home })
    }

    async fn write(&self) -> Result<Transaction<'static, Sqlite>> {
        Ok(self.db.begin_with("BEGIN IMMEDIATE").await?)
    }

    pub async fn projects(&self) -> Result<Vec<Project>> {
        let ids = sqlx::query_scalar::<_, String>("SELECT id FROM projects ORDER BY rowid")
            .fetch_all(&self.db)
            .await?;
        let mut projects = Vec::new();
        for id in ids {
            projects.push(self.project(&id).await?);
        }
        Ok(projects)
    }

    pub async fn project(&self, id: &str) -> Result<Project> {
        let mut conn = self.db.acquire().await?;
        Self::project_in(&mut conn, id).await
    }

    async fn project_in(conn: &mut SqliteConnection, id: &str) -> Result<Project> {
        let root = sqlx::query_scalar("SELECT root FROM projects WHERE id=?")
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?
            .context("项目不存在")?;
        Ok(Project {
            root,
            record: Self::record_in(conn, "project", id, id, None).await?,
        })
    }

    pub async fn register_project(&self, path: &Path, title: Option<String>) -> Result<Project> {
        let root = path.canonicalize().context("项目目录不存在")?;
        ensure!(root.is_dir(), "请选择本地 Git 仓库目录");
        ensure!(
            Path::new(&git(&root, &["rev-parse", "--show-toplevel"]).await?).canonicalize()?
                == root,
            "请选择 Git 仓库根目录"
        );
        git(&root, &["rev-parse", "--verify", "HEAD"])
            .await
            .context("项目需要至少一个 Git 提交")?;
        let root = root.to_str().context("项目目录需要 UTF-8 路径")?.to_owned();
        let mut tx = self.write().await?;
        if let Some(id) = sqlx::query_scalar::<_, String>("SELECT id FROM projects WHERE root=?")
            .bind(&root)
            .fetch_optional(&mut *tx)
            .await?
        {
            return Self::project_in(&mut tx, &id).await;
        }
        let project_id = id("P");
        let title = title
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| {
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            });
        let project = Record {
            id: project_id.clone(),
            project_id: project_id.clone(),
            revision: 1,
            title,
            sections: vec![],
            details: Details::Project {
                repo_path: ".".into(),
                documents: vec![],
                default_rule_id: None,
                preferred_skill: None,
                verification_skill: None,
            },
        };
        sqlx::query("INSERT INTO projects VALUES (?,?)")
            .bind(&project_id)
            .bind(&root)
            .execute(&mut *tx)
            .await?;
        Self::insert_record(&mut tx, &project).await?;
        Self::insert_record(
            &mut tx,
            &Record {
                id: id("L"),
                project_id,
                revision: 1,
                title: "任务清单".into(),
                sections: vec![],
                details: Details::List { position: 0 },
            },
        )
        .await?;
        tx.commit().await?;
        Ok(Project {
            root,
            record: project,
        })
    }

    pub async fn delete_project(&self, id: &str) -> Result<()> {
        let mut tx = self.write().await?;
        Self::project_in(&mut tx, id).await?;
        let active: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM runs WHERE project_id=? AND phase IN ('executing','verifying')",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        ensure!(active == 0, "项目有正在执行的运行，请先等待其结束或取消");
        for statement in [
            "DELETE FROM reviews WHERE run_id IN (SELECT id FROM runs WHERE project_id=?)",
            "DELETE FROM run_events WHERE run_id IN (SELECT id FROM runs WHERE project_id=?)",
            "DELETE FROM runs WHERE project_id=?",
            "DELETE FROM drafts WHERE project_id=?",
            "DELETE FROM exports WHERE project_id=?",
            "DELETE FROM records WHERE project_id=?",
            "DELETE FROM projects WHERE id=?",
        ] {
            sqlx::query(statement).bind(id).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    async fn record_in(
        conn: &mut SqliteConnection,
        kind: &str,
        project: &str,
        id: &str,
        revision: Option<i64>,
    ) -> Result<Record> {
        decode(sqlx::query_scalar("SELECT data FROM records WHERE project_id=? AND kind=? AND id=? AND (? IS NULL OR revision=?) ORDER BY revision DESC LIMIT 1")
            .bind(project).bind(kind).bind(id).bind(revision).bind(revision)
            .fetch_optional(conn).await?.with_context(|| format!("{kind} {id} 不存在"))?)
    }

    pub async fn record(&self, kind: &str, project: &str, id: &str) -> Result<Record> {
        let mut conn = self.db.acquire().await?;
        Self::record_in(&mut conn, kind, project, id, None).await
    }

    pub async fn records(&self, project: &str) -> Result<Vec<Record>> {
        let mut conn = self.db.acquire().await?;
        Self::records_in(&mut conn, project).await
    }

    async fn records_in(conn: &mut SqliteConnection, project: &str) -> Result<Vec<Record>> {
        sqlx::query_scalar(LATEST)
            .bind(project)
            .fetch_all(conn)
            .await?
            .into_iter()
            .map(decode)
            .collect()
    }

    pub async fn save(&self, record: Record) -> Result<Record> {
        let mut tx = self.write().await?;
        let project = Self::project_in(&mut tx, &record.project_id).await?;
        let saved = self
            .save_batch(&mut tx, &project, vec![record])
            .await?
            .remove(0);
        tx.commit().await?;
        Ok(saved)
    }

    async fn save_batch(
        &self,
        conn: &mut SqliteConnection,
        project: &Project,
        mut changes: Vec<Record>,
    ) -> Result<Vec<Record>> {
        let mut records = Self::records_in(conn, &project.record.id).await?;
        let mut seen = HashSet::new();
        for changed in &mut changes {
            ensure!(changed.project_id == project.record.id, "记录属于其他项目");
            if changed.id.is_empty() {
                changed.id = id(match changed.details {
                    Details::List { .. } => "L",
                    Details::Rule { .. } => "R",
                    Details::Feature { .. } => "F",
                    Details::Task { .. } => "T",
                    _ => bail!("项目需先登记"),
                });
            }
            ensure!(
                seen.insert(changed.id.clone()),
                "同一批次包含重复 ID {}",
                changed.id
            );
            let previous = records.iter().find(|record| record.id == changed.id);
            if let Some(old) = previous {
                ensure!(
                    old.details.kind() == changed.details.kind()
                        && old.revision == changed.revision,
                    "记录 {} 的基础版本已变化，当前为 {}，提交为 {}",
                    old.id,
                    old.revision,
                    changed.revision
                );
            } else {
                ensure!(
                    changed.revision == 0 && !matches!(changed.details, Details::Project { .. }),
                    "不存在的记录或版本 {}",
                    changed.id
                );
            }
            match &mut changed.details {
                Details::Project { documents, .. }
                | Details::Task {
                    sources: documents, ..
                } => {
                    for source in documents {
                        if source.sha256.is_none() {
                            *source = self.read_source(project, source)?.0;
                        }
                    }
                }
                _ => {}
            }
            if let Details::Project { repo_path, .. } = &changed.details {
                let root = path_under(Path::new(&project.root), repo_path)?.canonicalize()?;
                ensure!(
                    Path::new(&git(&root, &["rev-parse", "--show-toplevel"]).await?)
                        .canonicalize()?
                        == root,
                    "仓库路径必须指向 Git 根目录"
                );
                git(&root, &["rev-parse", "--verify", "HEAD"]).await?;
            }
            changed.revision += 1;
            records.retain(|record| record.id != changed.id);
            records.push(changed.clone());
        }
        let versions = sqlx::query_as::<_, (String, i64)>(
            "SELECT id,revision FROM records WHERE project_id=? AND kind='rule'",
        )
        .bind(&project.record.id)
        .fetch_all(&mut *conn)
        .await?;
        Self::validate_records(Path::new(&project.root), &records, &versions)?;
        for item in &changes {
            Self::insert_record(conn, item).await?;
        }
        Ok(changes)
    }

    fn validate_records(
        root: &Path,
        records: &[Record],
        old_rules: &[(String, i64)],
    ) -> Result<()> {
        Self::validate_records_where(root, records, old_rules, None)
    }

    fn validate_record_set(
        root: &Path,
        records: &[Record],
        old_rules: &[(String, i64)],
        id: &str,
    ) -> Result<()> {
        Self::validate_records_where(root, records, old_rules, Some(id))
    }

    fn validate_records_where(
        root: &Path,
        records: &[Record],
        old_rules: &[(String, i64)],
        only: Option<&str>,
    ) -> Result<()> {
        let find = |id: &str, kind: &str| {
            records
                .iter()
                .find(|item| item.id == id && item.details.kind() == kind)
        };
        for record in records
            .iter()
            .filter(|record| only.is_none_or(|id| id == record.id))
        {
            ensure!(valid_id(&record.id), "无效 ID {}", record.id);
            nonempty(&record.title, "标题")?;
            ensure!(
                !record.title.contains(['\n', '\r'])
                    && record.sections.len() <= record.details.headings().len(),
                "记录 {} 的标题或章节无效",
                record.id
            );
            documents::validate_sections(record)?;
            match &record.details {
                Details::Project {
                    repo_path,
                    documents,
                    default_rule_id,
                    ..
                } => {
                    path_under(root, repo_path)?;
                    for src in documents {
                        Self::validate_source(root, src)?;
                    }
                    if let Some(rule) = default_rule_id {
                        ensure!(find(rule, "rule").is_some(), "默认规则不存在 {rule}");
                    }
                }
                Details::Rule { granularity, .. } => nonempty(granularity, "规则粒度")?,
                Details::Feature { entrance, check } => {
                    nonempty(entrance, "功能入口")?;
                    if let Some(program) = check.first() {
                        nonempty(program, "检查命令")?;
                    }
                }
                Details::Task {
                    list_id,
                    parent_id,
                    sources,
                    rule,
                    acceptance,
                    ..
                } => {
                    ensure!(
                        find(list_id, "list").is_some(),
                        "任务 {} 引用的清单不存在 {list_id}",
                        record.id
                    );
                    let mut visited = HashSet::from([record.id.as_str()]);
                    let mut parent = parent_id.as_deref();
                    while let Some(parent_id) = parent {
                        ensure!(
                            visited.insert(parent_id),
                            "任务 {} 的父任务形成环",
                            record.id
                        );
                        let item = find(parent_id, "task")
                            .with_context(|| format!("父任务 {parent_id} 不存在"))?;
                        let Details::Task {
                            list_id: parent_list,
                            parent_id: next,
                            ..
                        } = &item.details
                        else {
                            unreachable!()
                        };
                        ensure!(list_id == parent_list, "父任务 {parent_id} 属于其他清单");
                        parent = next.as_deref();
                    }
                    for src in sources {
                        Self::validate_source(root, src)?;
                    }
                    if let Some(rule) = rule {
                        ensure!(
                            find(&rule.id, "rule")
                                .is_some_and(|item| item.revision == rule.version)
                                || old_rules.contains(&(rule.id.clone(), rule.version)),
                            "任务 {} 引用的规则版本不存在",
                            record.id
                        );
                    }
                    let mut ids = HashSet::new();
                    for item in acceptance {
                        ensure!(
                            valid_id(&item.id) && ids.insert(&item.id),
                            "任务 {} 有无效或重复验收 ID {}",
                            record.id,
                            item.id
                        );
                        nonempty(&item.expected, "验收预期")?;
                        if let Some(feature) = &item.feature_id {
                            ensure!(
                                find(feature, "feature").is_some(),
                                "验收项 {} 引用的功能不存在 {feature}",
                                item.id
                            );
                        }
                        if let Some(program) = item.command.first() {
                            nonempty(program, "检查命令")?;
                        }
                        ensure!(
                            item.required_evidence.iter().all(|kind| valid_id(kind)),
                            "无效的证据类型"
                        );
                    }
                }
                Details::List { .. } => {}
            }
        }
        Ok(())
    }

    fn validate_source(root: &Path, source: &Source) -> Result<()> {
        if let Some(path) = source.path.strip_prefix(project_files::FILE_REFERENCE) {
            project_files::validate_file_path(path)?;
        } else {
            path_under(root, &source.path)?;
        }
        if let Some(heading) = &source.heading {
            nonempty(heading, "引用章节")?;
        }
        ensure!(
            source
                .sha256
                .as_deref()
                .is_some_and(|digest| digest.len() == 64
                    && digest.bytes().all(|byte| byte.is_ascii_hexdigit())),
            "资料 {} 缺少有效摘要",
            source.path
        );
        Ok(())
    }

    fn read_source(&self, project: &Project, source: &Source) -> Result<(Source, String)> {
        let path = match source.path.strip_prefix(project_files::FILE_REFERENCE) {
            Some(path) => self.project_file_path(&project.record.id, path)?,
            None => path_under(Path::new(&project.root), &source.path)?,
        };
        let text =
            fs::read_to_string(&path).with_context(|| format!("无法读取资料 {}", source.path))?;
        let selected = if let Some(heading) = &source.heading {
            documents::section(&text, heading)?
        } else {
            &text
        };
        let source = Source {
            sha256: Some(hash(text.as_bytes())),
            ..source.clone()
        };
        Ok((source, selected.to_owned()))
    }

    pub async fn document_read(&self, project: &str, source: &Source) -> Result<(Source, String)> {
        self.read_source(&self.project(project).await?, source)
    }

    async fn insert_record(conn: &mut SqliteConnection, record: &Record) -> Result<()> {
        sqlx::query("INSERT INTO records VALUES (?,?,?,?,?)")
            .bind(record.details.kind())
            .bind(&record.id)
            .bind(&record.project_id)
            .bind(record.revision)
            .bind(encode(record)?)
            .execute(&mut *conn)
            .await?;
        let (path, content) = documents::format_record(record)?;
        Self::queue_export(conn, &record.project_id, &path, &content).await
    }

    pub async fn workspace(&self, project: &str) -> Result<Workspace> {
        let project = self.project(project).await?;
        let id = &project.record.id;
        let records = self.records(id).await?;
        let drafts = self.ready_drafts(id).await?;
        let runs = sqlx::query_scalar(
            "SELECT data FROM runs WHERE project_id=? ORDER BY created_at DESC,id DESC",
        )
        .bind(id)
        .fetch_all(&self.db)
        .await?
        .into_iter()
        .map(decode)
        .collect::<Result<_>>()?;
        let reviews = sqlx::query_scalar(
            "SELECT v.data FROM reviews v JOIN runs r ON r.id=v.run_id WHERE r.project_id=?",
        )
        .bind(id)
        .fetch_all(&self.db)
        .await?
        .into_iter()
        .map(decode)
        .collect::<Result<_>>()?;
        let export_errors = sqlx::query_as(
            "SELECT path,error FROM exports WHERE project_id=? AND error IS NOT NULL ORDER BY path",
        )
        .bind(id)
        .fetch_all(&self.db)
        .await?;
        let repository_head = match Self::repo_path(&project) {
            Ok(root) => git(&root, &["rev-parse", "--verify", "HEAD"]).await.ok(),
            Err(_) => None,
        };
        Ok(Workspace {
            data_dir: self.home.clone(),
            project,
            records,
            drafts,
            runs,
            reviews,
            export_errors,
            repository_head,
        })
    }

    pub async fn demo_project(&self) -> Result<Project> {
        let path = self.home.join("demo-repository");
        fs::create_dir_all(&path)?;
        if !path.join(".git").is_dir() {
            git(&path, &["init", "-b", "main"]).await?;
            fs::write(path.join("README.md"), "# Demo repository\n")?;
            fs::write(
                path.join("requirements.md"),
                "# 项目需求\n\n## 人工审核\n\n用户可以对照检查结果审核候选版本。\n",
            )?;
            git(&path, &["add", "README.md", "requirements.md"]).await?;
            git(
                &path,
                &[
                    "-c",
                    "user.name=Task Flow",
                    "-c",
                    "user.email=task-flow@localhost",
                    "commit",
                    "-m",
                    "Initial demo repository",
                ],
            )
            .await?;
        }
        let project = self
            .register_project(&path, Some("演示项目".into()))
            .await?;
        let records = self.records(&project.record.id).await?;
        if !records
            .iter()
            .any(|item| matches!(item.details, Details::Task { .. }))
        {
            let list = records
                .iter()
                .find(|item| matches!(item.details, Details::List { .. }))
                .context("清单不存在")?;
            let source = Source {
                path: "requirements.md".into(),
                heading: Some("人工审核".into()),
                sha256: None,
            };
            let task = Record {
                id: String::new(),
                project_id: project.record.id.clone(),
                revision: 0,
                title: "验证人工审核流程".into(),
                sections: vec![
                    "将一份交付提交到人工审核。".into(),
                    "审核收件箱、候选 diff、运行检查。".into(),
                    "复查候选版本并确认人工验收项。".into(),
                ],
                details: Details::Task {
                    list_id: list.id.clone(),
                    parent_id: None,
                    position: 0,
                    sources: vec![source.clone()],
                    rule: None,
                    acceptance: vec![
                        Acceptance {
                            id: "AC-001".into(),
                            method: Method::Automated,
                            expected: "候选快照包含交付文件。".into(),
                            command: vec![],
                            feature_id: None,
                            required_evidence: vec!["test_report".into()],
                        },
                        Acceptance {
                            id: "AC-002".into(),
                            method: Method::Manual,
                            expected: "可以从审核收件箱打开候选并检查差异。".into(),
                            command: vec![],
                            feature_id: None,
                            required_evidence: vec![],
                        },
                    ],
                },
            };
            let mut tx = self.write().await?;
            let mut updated = project.record.clone();
            if let Details::Project { documents, .. } = &mut updated.details {
                documents.push(source);
            }
            self.save_batch(&mut tx, &project, vec![updated, task])
                .await?;
            tx.commit().await?;
        }
        self.flush_exports().await?;
        self.project(&project.record.id).await
    }
}
