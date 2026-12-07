use super::*;
use pulldown_cmark::{Event, HeadingLevel, Parser, Tag, TagEnd};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    io::{Read, Write},
};
use walkdir::WalkDir;

#[derive(Debug, Serialize, Deserialize)]
pub struct Diagnostic {
    pub rule_id: String,
    pub severity: String,
    pub path: String,
    pub line: usize,
    pub column: usize,
    pub message: String,
    pub fix: String,
}

fn diagnostic(
    rule: &str,
    path: &str,
    line: usize,
    message: impl Into<String>,
    fix: &str,
) -> Diagnostic {
    Diagnostic {
        rule_id: rule.into(),
        severity: "error".into(),
        path: path.into(),
        line,
        column: 1,
        message: message.into(),
        fix: fix.into(),
    }
}

fn headings(text: &str) -> Vec<(HeadingLevel, String, usize, usize)> {
    let mut result = Vec::new();
    let mut active = None;
    for (event, range) in Parser::new(text).into_offset_iter() {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                active = Some((level, String::new(), range.start))
            }
            Event::Text(value) | Event::Code(value) => {
                if let Some((_, text, _)) = &mut active {
                    text.push_str(&value);
                }
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some((level, title, start)) = active.take() {
                    result.push((level, title, start, range.end));
                }
            }
            _ => {}
        }
    }
    result
}

pub(crate) fn section<'a>(text: &'a str, heading: &str) -> Result<&'a str> {
    let all = headings(text);
    let mut matching = all
        .iter()
        .enumerate()
        .filter(|(_, (_, title, _, _))| title == heading);
    let (index, (level, _, start, _)) = matching
        .next()
        .with_context(|| format!("找不到资料章节 {heading}"))?;
    ensure!(matching.next().is_none(), "资料有重复章节 {heading}");
    let end = all[index + 1..]
        .iter()
        .find(|(next, _, _, _)| next <= level)
        .map_or(text.len(), |entry| entry.2);
    Ok(&text[*start..end])
}

fn managed_path(kind: &str, id: &str, revision: i64, run: Option<&str>) -> String {
    match kind {
        "project" => ".task-flow/project.md".into(),
        "rule" => format!(".task-flow/rules/{id}/{revision}.md"),
        "run" => format!(".task-flow/runs/{id}/run.md"),
        "review" => format!(".task-flow/runs/{}/review.md", run.unwrap_or_default()),
        _ => format!(".task-flow/{kind}s/{id}.md"),
    }
}

fn format_doc(
    mut fields: Value,
    title: &str,
    sections: &[&str],
    body: &[String],
) -> Result<String> {
    let fields = fields.as_object_mut().context("文档字段必须是对象")?;
    fields.insert("schema_version".into(), json!(1));
    fields.insert("title".into(), json!(title));
    let ordered: BTreeMap<_, _> = fields.iter().collect();
    let mut out = format!(
        "---\n{}---\n# {}\n",
        serde_yaml::to_string(&ordered)?,
        escape_heading(title)
    );
    for (index, heading) in sections.iter().enumerate() {
        out.push_str(&format!("\n## {heading}\n"));
        if let Some(section) = body.get(index).filter(|section| !section.is_empty()) {
            out.push_str(&format!("\n{}\n", section.trim()));
        }
    }
    Ok(out)
}

fn escape_heading(title: &str) -> String {
    title
        .chars()
        .flat_map(|ch| {
            if ch.is_ascii_punctuation() {
                vec!['\\', ch]
            } else {
                vec![ch]
            }
        })
        .collect()
}

pub(crate) fn validate_sections(record: &Record) -> Result<()> {
    ensure!(
        record.sections.iter().all(|section| headings(section)
            .iter()
            .all(|heading| heading.0 > HeadingLevel::H2)),
        "记录 {} 的正文请使用三级或更深的标题",
        record.id
    );
    Ok(())
}

pub(crate) fn format_record(record: &Record) -> Result<(String, String)> {
    let kind = record.details.kind();
    let mut fields = serde_json::to_value(record)?;
    let map = fields.as_object_mut().context("记录格式无效")?;
    map.remove("sections");
    if kind == "project" {
        map.remove("project_id");
    }
    if kind == "rule" {
        map.insert("version".into(), json!(record.revision));
    }
    Ok((
        managed_path(kind, &record.id, record.revision, None),
        format_doc(
            fields,
            &record.title,
            record.details.headings(),
            &record.sections,
        )?,
    ))
}

pub(crate) fn format_run(run: &Run) -> Result<(String, String)> {
    let mut fields = serde_json::to_value(run)?;
    fields
        .as_object_mut()
        .context("Run 格式无效")?
        .remove("summary");
    fields["kind"] = json!("run");
    let verification = run
        .checks
        .iter()
        .map(|check| {
            format!(
                "- {}：{}",
                check.acceptance_id,
                if check.passed { "通过" } else { "未通过" }
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let summary = plain_body(&run.summary);
    Ok((
        managed_path("run", &run.id, run.revision, None),
        format_doc(
            fields,
            &run.task.title,
            &["变更摘要", "验证说明"],
            &[summary, verification],
        )?,
    ))
}

pub(crate) fn format_review(run: &Run, review: &Review) -> Result<(String, String)> {
    let mut fields = serde_json::to_value(review)?;
    fields
        .as_object_mut()
        .context("审核格式无效")?
        .remove("note");
    fields["kind"] = json!("review");
    Ok((
        managed_path("review", &review.id, review.revision, Some(&run.id)),
        format_doc(
            fields,
            &run.task.title,
            &["审核意见"],
            &[plain_body(&review.input.note)],
        )?,
    ))
}

fn plain_body(text: &str) -> String {
    text.lines()
        .map(|line| format!("> {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn body_value(body: &str) -> String {
    body.trim()
        .lines()
        .map(|line| line.strip_prefix("> ").unwrap_or(line))
        .collect::<Vec<_>>()
        .join("\n")
}

enum Managed {
    Record(Record),
    Run(Box<Run>),
    Review(Review),
}

fn split_frontmatter(text: &str) -> Result<(&str, &str, usize)> {
    let mut lines = text.split_inclusive('\n');
    ensure!(
        lines.next().is_some_and(|line| line.trim_end() == "---"),
        "文件必须以 YAML frontmatter 开头"
    );
    let mut offset = 4;
    if text.starts_with("---\r\n") {
        offset += 1;
    }
    for line in lines {
        if line.trim_end() == "---" {
            let yaml = &text[if text.starts_with("---\r\n") { 5 } else { 4 }..offset];
            let body = &text[offset + line.len()..];
            return Ok((yaml, body, text[..offset + line.len()].lines().count()));
        }
        offset += line.len();
    }
    bail!("YAML frontmatter 缺少结束标记")
}

fn parse(path: &str, text: &str) -> std::result::Result<Managed, Diagnostic> {
    let field_error = |line, message| {
        diagnostic(
            "TF001",
            path,
            line,
            message,
            "检查 YAML 字段、类型和格式版本",
        )
    };
    let (yaml, body, body_offset) =
        split_frontmatter(text).map_err(|err| field_error(1, err.to_string()))?;
    let mut fields: Value = serde_yaml::from_str(yaml).map_err(|err| {
        let location = err.location();
        let mut diag = field_error(
            location.as_ref().map_or(2, |loc| loc.line() + 1),
            err.to_string(),
        );
        if let Some(location) = location {
            diag.column = location.column();
        }
        diag
    })?;
    let map = fields
        .as_object_mut()
        .ok_or_else(|| field_error(2, "YAML 必须为对象".into()))?;
    if map
        .remove("schema_version")
        .and_then(|value| value.as_u64())
        != Some(1)
    {
        return Err(field_error(2, "schema_version 必须为 1".into()));
    }
    let string = |key: &str| {
        map.get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let kind = string("kind");
    let id = string("id");
    let title = string("title");
    let revision = map
        .get("revision")
        .and_then(Value::as_i64)
        .filter(|revision| *revision >= 0)
        .ok_or_else(|| field_error(2, "缺少有效 revision".into()))?;
    if !valid_id(&id)
        || title.trim().is_empty()
        || (kind != "project" && !valid_id(&string("project_id")))
    {
        return Err(field_error(2, "ID、项目 ID 或标题无效".into()));
    }
    let specific = match kind.as_str() {
        "project" => &[
            "repo_path",
            "documents",
            "default_rule_id",
            "preferred_skill",
            "verification_skill",
        ][..],
        "list" => &["position"],
        "rule" => &[
            "version",
            "granularity",
            "require_source",
            "require_verification",
            "planning_skill",
        ],
        "feature" => &["entrance", "check"],
        "task" => &[
            "list_id",
            "parent_id",
            "position",
            "sources",
            "rule",
            "acceptance",
        ],
        "run" => &[
            "task",
            "baseline",
            "workspace",
            "repo_path",
            "candidate",
            "skill",
            "session",
            "phase",
            "created_at",
            "checks",
            "external",
            "verification",
            "input",
        ],
        "review" => &[
            "run_id",
            "task_revision",
            "run_revision",
            "candidate",
            "reviewer",
            "reviewed_at",
            "decision",
            "manual",
        ],
        _ => return Err(field_error(2, format!("未知 kind {kind}"))),
    };
    let common = ["kind", "id", "revision", "title"];
    for key in map.keys() {
        if !common.contains(&key.as_str())
            && (key != "project_id" || kind == "project")
            && !specific.contains(&key.as_str())
        {
            return Err(field_error(
                yaml.lines()
                    .position(|line| line.starts_with(&format!("{key}:")))
                    .map_or(2, |line| line + 2),
                format!("未知字段 {key}"),
            ));
        }
    }
    let expected_path = managed_path(&kind, &id, revision, Some(&string("run_id")));
    if expected_path != path {
        return Err(diagnostic(
            "TF003",
            path,
            2,
            format!("路径应为 {expected_path}"),
            "使文件位置与记录 ID 和版本一致",
        ));
    }
    let expected: &[&str] = match kind.as_str() {
        "project" => &["项目概述"],
        "list" => &["清单说明"],
        "rule" => &["拆分指令", "输出约束"],
        "feature" => &["使用入口", "操作步骤", "预期行为"],
        "task" => &["目标", "范围", "验收说明"],
        "run" => &["变更摘要", "验证说明"],
        _ => &["审核意见"],
    };
    let actual: Vec<_> = headings(body)
        .into_iter()
        .filter(|h| h.0 <= HeadingLevel::H2)
        .collect();
    let heading_error = |offset, message| {
        diagnostic(
            "TF002",
            path,
            body_offset + body[..offset].bytes().filter(|&b| b == b'\n').count() + 1,
            message,
            "使 H1 与 title 一致，并按文档规范排列 H2",
        )
    };
    if !actual
        .first()
        .is_some_and(|(level, text, _, _)| *level == HeadingLevel::H1 && text == &title)
    {
        return Err(heading_error(
            actual.first().map_or(0, |entry| entry.2),
            "H1 与标题字段不符",
        ));
    }
    if actual.len() != expected.len() + 1 {
        return Err(heading_error(0, "必需 H2 缺失或重复"));
    }
    for ((level, title, start, _), expected) in actual[1..].iter().zip(expected) {
        if *level != HeadingLevel::H2 || title != expected {
            return Err(heading_error(*start, "H2 章节名称或顺序不符"));
        }
    }
    let sections: Vec<String> = actual[1..]
        .iter()
        .enumerate()
        .map(|(index, heading)| {
            let end = actual.get(index + 2).map_or(body.len(), |entry| entry.2);
            body[heading.3..end].trim().to_owned()
        })
        .collect();
    map.remove("kind");
    match kind.as_str() {
        "run" => {
            map.remove("title");
            map.insert("summary".into(), json!(body_value(&sections[0])));
            serde_json::from_value(fields)
                .map(|run| Managed::Run(Box::new(run)))
                .map_err(|err| field_error(2, err.to_string()))
        }
        "review" => {
            map.remove("title");
            map.insert("note".into(), json!(body_value(&sections[0])));
            serde_json::from_value(fields)
                .map(Managed::Review)
                .map_err(|err| field_error(2, err.to_string()))
        }
        _ => {
            if kind == "project" {
                map.insert("project_id".into(), json!(id));
            }
            if kind == "rule"
                && map.remove("version").and_then(|value| value.as_i64()) != Some(revision)
            {
                return Err(field_error(2, "规则 version 必须与 revision 一致".into()));
            }
            map.insert("kind".into(), json!(kind));
            map.insert("sections".into(), json!(sections));
            serde_json::from_value(fields)
                .map(Managed::Record)
                .map_err(|err| field_error(2, err.to_string()))
        }
    }
}

#[derive(sqlx::FromRow)]
struct ExportRow {
    project_id: String,
    path: String,
    content: String,
    last_hash: Option<String>,
}

impl Core {
    pub(crate) async fn queue_export(
        conn: &mut SqliteConnection,
        project: &str,
        path: &str,
        content: &str,
    ) -> Result<()> {
        sqlx::query("INSERT INTO exports (project_id,path,content) VALUES (?,?,?) ON CONFLICT(project_id,path) DO UPDATE SET content=excluded.content,pending=1")
            .bind(project).bind(path).bind(content).execute(conn).await?;
        Ok(())
    }

    pub async fn flush_exports(&self) -> Result<()> {
        let Some(_guard) = lock(&self.home, "exports.lock")? else {
            return Ok(());
        };
        let projects: Vec<(String, String)> = sqlx::query_as("SELECT id,root FROM projects")
            .fetch_all(&self.db)
            .await?;
        for (id, legacy) in projects {
            self.migrate_documents(&id, Path::new(&legacy)).await?;
        }
        let rows: Vec<ExportRow> = sqlx::query_as("SELECT project_id,path,content,last_hash FROM exports WHERE pending=1 ORDER BY project_id,path")
            .fetch_all(&self.db).await?;
        for row in rows {
            let desired = hash(row.content.as_bytes());
            let result = (|| -> Result<()> {
                let destination = path_under(&self.project_directory(&row.project_id)?, &row.path)?;
                match fs::read(&destination) {
                    Ok(content) => {
                        let observed = hash(&content);
                        if observed == desired {
                            return Ok(());
                        }
                        ensure!(
                            row.last_hash.as_ref() == Some(&observed),
                            "外部修改冲突，磁盘与应用版本均已保留"
                        );
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        ensure!(row.last_hash.is_none(), "外部删除冲突，应用版本已保留");
                    }
                    Err(error) => return Err(error.into()),
                }
                let parent = destination.parent().context("无效文档路径")?;
                fs::create_dir_all(parent)?;
                let mut file = tempfile::NamedTempFile::new_in(parent)?;
                file.write_all(row.content.as_bytes())?;
                file.as_file().sync_all()?;
                file.persist(destination)?;
                Ok(())
            })();
            let (digest, error) = match result {
                Ok(()) => (Some(desired), None),
                Err(error) => (row.last_hash, Some(format!("{error:#}"))),
            };
            sqlx::query("UPDATE exports SET last_hash=?,error=?,pending=CASE WHEN content=? AND ? IS NULL THEN 0 ELSE 1 END WHERE project_id=? AND path=?")
                .bind(digest).bind(&error).bind(&row.content).bind(&error).bind(row.project_id).bind(row.path).execute(&self.db).await?;
        }
        Ok(())
    }

    async fn migrate_documents(&self, id: &str, legacy_root: &Path) -> Result<PathBuf> {
        let root = self.project_directory(id)?;
        fs::create_dir_all(&root)?;
        let marker = path_under(&root, ".legacy-documents-migrated")?;
        if marker.is_file() {
            return Ok(root);
        }
        let legacy = legacy_root.join(".task-flow");
        if legacy.exists() {
            for entry in WalkDir::new(&legacy).follow_root_links(false) {
                let entry = entry?;
                if !entry.file_type().is_file()
                    || entry.path().extension().and_then(|ext| ext.to_str()) != Some("md")
                {
                    continue;
                }
                let relative = entry.path().strip_prefix(legacy_root)?;
                let relative = relative.to_str().context("旧文档路径需要 UTF-8 编码")?;
                let destination = path_under(&root, relative)?;
                if destination.exists() {
                    continue;
                }
                let parent = destination.parent().context("无效文档路径")?;
                fs::create_dir_all(parent)?;
                let mut copy = tempfile::NamedTempFile::new_in(parent)?;
                copy.write_all(&fs::read(entry.path())?)?;
                match copy.persist_noclobber(destination) {
                    Ok(_) => {}
                    Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(error) => return Err(error.into()),
                }
            }
        }

        let mut tx = self.write().await?;
        let paths: Vec<String> =
            sqlx::query_scalar("SELECT path FROM exports WHERE project_id=? AND error IS NULL")
                .bind(id)
                .fetch_all(&mut *tx)
                .await?;
        for path in paths {
            if !path_under(&root, &path)?.exists() {
                sqlx::query("UPDATE exports SET last_hash=NULL WHERE project_id=? AND path=?")
                    .bind(id)
                    .bind(&path)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        sqlx::query("UPDATE exports SET pending=1 WHERE project_id=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        fs::write(marker, [])?;
        Ok(root)
    }

    fn read_documents(root: &Path) -> Result<(Vec<(String, String, Managed)>, Vec<Diagnostic>)> {
        let base = path_under(root, ".task-flow")?;
        let mut documents = Vec::new();
        let mut diagnostics = Vec::new();
        if !base.exists() {
            return Ok((documents, diagnostics));
        }
        for entry in WalkDir::new(base).sort_by_file_name().follow_links(false) {
            let entry = entry?;
            if entry.path().extension().and_then(|ext| ext.to_str()) != Some("md") {
                continue;
            }
            let path = entry
                .path()
                .strip_prefix(root)?
                .to_string_lossy()
                .replace('\\', "/");
            let content =
                match path_under(root, &path).and_then(|path| Ok(fs::read_to_string(path)?)) {
                    Ok(content) => content,
                    Err(error) => {
                        diagnostics.push(diagnostic(
                            "TF007",
                            &path,
                            1,
                            error.to_string(),
                            "检查文件路径及 UTF-8 编码",
                        ));
                        continue;
                    }
                };
            match parse(&path, &content) {
                Ok(item) => documents.push((path, content, item)),
                Err(error) => diagnostics.push(error),
            }
        }
        Ok((documents, diagnostics))
    }

    pub async fn lint(&self, id: &str) -> Result<Vec<Diagnostic>> {
        let project = self.project(id).await?;
        let _guard = lock(&self.home, "exports.lock")?.context("文档正在导出，请重试检查")?;
        let root = self.migrate_documents(id, Path::new(&project.root)).await?;
        let (docs, mut diagnostics) = Self::read_documents(&root)?;
        let mut latest = HashMap::<String, (&str, Record)>::new();
        let mut versions = Vec::new();
        let mut runs = HashMap::new();
        for (path, _, item) in &docs {
            match item {
                Managed::Record(record) => {
                    if record.details.kind() == "rule" {
                        versions.push((record.id.clone(), record.revision));
                    }
                    if latest
                        .get(&record.id)
                        .is_none_or(|(_, old)| old.revision < record.revision)
                    {
                        latest.insert(record.id.clone(), (path, record.clone()));
                    }
                }
                Managed::Run(run) => {
                    runs.insert(&run.id, run);
                }
                _ => {}
            }
        }
        let records: Vec<_> = latest.values().map(|(_, item)| item.clone()).collect();
        for (path, content, item) in &docs {
            match item {
                Managed::Record(record) => {
                    if record.project_id != id {
                        diagnostics.push(diagnostic(
                            "TF003",
                            path,
                            field_line(content, "project_id"),
                            "记录属于其他项目",
                            "修正项目 ID",
                        ));
                    }
                    let mut context = records.clone();
                    context.retain(|value| value.id != record.id);
                    context.insert(0, record.clone());
                    if let Err(error) = Self::validate_record_set(
                        Path::new(&project.root),
                        &context,
                        &versions,
                        &record.id,
                    ) {
                        let message = error.to_string();
                        let (rule, field) = if message.contains("验收")
                            || message.contains("资料")
                            || message.contains("规则版本")
                        {
                            (
                                "TF004",
                                if message.contains("资料") {
                                    "sources"
                                } else {
                                    "acceptance"
                                },
                            )
                        } else {
                            (
                                "TF003",
                                if message.contains("父任务") {
                                    "parent_id"
                                } else {
                                    "list_id"
                                },
                            )
                        };
                        diagnostics.push(diagnostic(
                            rule,
                            path,
                            field_line(content, field),
                            message,
                            "修正文档中的字段和引用",
                        ));
                    }
                }
                Managed::Run(run) if run.phase == Phase::AwaitingReview => {
                    if !latest.contains_key(&run.task.id)
                        || run.task.project_id != id
                        || run.project_id != id
                    {
                        diagnostics.push(diagnostic(
                            "TF003",
                            path,
                            field_line(content, "task"),
                            "Run 引用的任务不存在或项目不符",
                            "核对运行与任务引用",
                        ));
                    }
                    for error in self.evidence_errors(run, true) {
                        diagnostics.push(diagnostic(
                            "TF005",
                            path,
                            field_line(content, "checks"),
                            error,
                            "检查候选版本和证据摘要",
                        ));
                    }
                }
                Managed::Review(review) => {
                    let run = runs.get(&review.input.run_id);
                    let context_matches = run.is_some_and(|run| {
                        run.candidate == review.input.candidate
                            && run.task.revision == review.task_revision
                            && run.revision == review.input.run_revision
                            && run.project_id == review.project_id
                            && !review.input.reviewer.trim().is_empty()
                            && chrono::DateTime::parse_from_rfc3339(&review.reviewed_at).is_ok()
                    });
                    let approval_valid = run.is_some_and(|run| {
                        let Details::Task { acceptance, .. } = &run.task.details else {
                            return false;
                        };
                        let manual: HashSet<_> = acceptance
                            .iter()
                            .filter(|value| value.method == Method::Manual)
                            .map(|value| &value.id)
                            .collect();
                        manual == review.input.manual.iter().collect()
                            && run.phase == Phase::AwaitingReview
                            && self.evidence_errors(run, true).is_empty()
                    });
                    if !context_matches
                        || (matches!(review.input.decision, Decision::Approved) && !approval_valid)
                        || (matches!(review.input.decision, Decision::ChangesRequested)
                            && review.input.note.trim().is_empty())
                    {
                        diagnostics.push(diagnostic(
                            "TF006",
                            path,
                            field_line(content, "run_id"),
                            "审核上下文或验收证据不完整",
                            "核对 Run、候选、审核者及人工验收项",
                        ));
                    }
                }
                _ => {}
            }
        }
        let conflicts: Vec<(String, String)> = sqlx::query_as(
            "SELECT path,error FROM exports WHERE project_id=? AND error IS NOT NULL ORDER BY path",
        )
        .bind(id)
        .fetch_all(&self.db)
        .await?;
        diagnostics.extend(conflicts.into_iter().map(|(path, error)| {
            diagnostic(
                "TF007",
                &path,
                1,
                error,
                "比较两份内容，按当前基础版本导入或恢复文件",
            )
        }));
        diagnostics
            .sort_by(|a, b| (&a.path, a.line, &a.rule_id).cmp(&(&b.path, b.line, &b.rule_id)));
        Ok(diagnostics)
    }

    pub async fn document_conflict(&self, id: &str, path: &str) -> Result<Value> {
        let project = self.project(id).await?;
        let _guard = lock(&self.home, "exports.lock")?.context("文档正在导出，请重试")?;
        let root = self.migrate_documents(id, Path::new(&project.root)).await?;
        let (app,): (String,) = sqlx::query_as(
            "SELECT content FROM exports WHERE project_id=? AND path=? AND error IS NOT NULL",
        )
        .bind(id)
        .bind(path)
        .fetch_optional(&self.db)
        .await?
        .context("文档冲突已解决或不存在")?;
        let external = match fs::read_to_string(path_under(&root, path)?) {
            Ok(content) => Some(content),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        let external_hash = external.as_ref().map(|content| hash(content.as_bytes()));
        let app_hash = hash(app.as_bytes());
        let can_import = external
            .as_ref()
            .is_some_and(|content| matches!(parse(path, content), Ok(Managed::Record(_))));
        Ok(
            json!({"path":path,"app":app,"external":external,"app_hash":app_hash,"external_hash":external_hash,"can_import":can_import}),
        )
    }

    pub async fn resolve_document(
        &self,
        id: &str,
        path: &str,
        app_hash: &str,
        external_hash: Option<&str>,
        use_external: bool,
    ) -> Result<()> {
        let guard = lock(&self.home, "exports.lock")?.context("文档正在导出，请重试")?;
        let project = self.project(id).await?;
        let root = self.migrate_documents(id, Path::new(&project.root)).await?;
        let mut tx = self.write().await?;
        let app: String = sqlx::query_scalar(
            "SELECT content FROM exports WHERE project_id=? AND path=? AND error IS NOT NULL",
        )
        .bind(id)
        .bind(path)
        .fetch_optional(&mut *tx)
        .await?
        .context("文档冲突已解决或不存在")?;
        let external = match fs::read(path_under(&root, path)?) {
            Ok(content) => Some(content),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        ensure!(
            hash(app.as_bytes()) == app_hash
                && external.as_ref().map(|content| hash(content)).as_deref() == external_hash,
            "TF007 冲突内容已变化，请刷新后再选择"
        );
        if use_external {
            let content = std::str::from_utf8(external.as_deref().context("外部文件已删除")?)?;
            let Managed::Record(mut record) = parse(path, content)
                .map_err(|error| anyhow::anyhow!("{} {}", error.rule_id, error.message))?
            else {
                bail!("运行和审核文档由应用管理")
            };
            let current =
                Self::record_in(&mut tx, record.details.kind(), id, &record.id, None).await?;
            ensure!(record.project_id == id, "文件属于其他项目");
            record.revision = current.revision;
            self.save_batch(&mut tx, &project, vec![record]).await?;
        } else if let (Some(content), Some(observed)) = (external, external_hash) {
            let backup = self.home.join("document-conflicts").join(id).join(observed);
            fs::create_dir_all(backup.parent().context("备份路径无效")?)?;
            fs::write(&backup, content)?;
        }
        sqlx::query(
            "UPDATE exports SET last_hash=?, error=NULL, pending=1 WHERE project_id=? AND path=?",
        )
        .bind(external_hash)
        .bind(id)
        .bind(path)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        drop(guard);
        self.flush_exports().await
    }

    pub async fn import(&self, id: &str) -> Result<Vec<Record>> {
        let project = self.project(id).await?;
        let guard = lock(&self.home, "exports.lock")?.context("文档正在导出，请重试导入")?;
        let root = self.migrate_documents(id, Path::new(&project.root)).await?;
        let mut tx = self.write().await?;
        let (docs, diagnostics) = Self::read_documents(&root)?;
        ensure!(
            diagnostics.is_empty(),
            "{}",
            diagnostics
                .iter()
                .map(|diag| format!(
                    "{}:{} {} {}",
                    diag.path, diag.line, diag.rule_id, diag.message
                ))
                .collect::<Vec<_>>()
                .join("\n")
        );
        let mut changes = Vec::new();
        for (path, content, item) in docs {
            let mut exported: Option<(String, Option<String>)> = sqlx::query_as(
                "SELECT content,last_hash FROM exports WHERE project_id=? AND path=?",
            )
            .bind(id)
            .bind(&path)
            .fetch_optional(&mut *tx)
            .await?;
            let observed = hash(content.as_bytes());
            if exported
                .as_ref()
                .is_some_and(|(desired, _)| desired == &content)
            {
                continue;
            }
            if exported
                .as_ref()
                .is_some_and(|(_, old)| old.as_ref() == Some(&observed))
            {
                continue;
            }
            let Managed::Record(record) = item else {
                bail!("运行与审核记录仅可通过归档恢复：{path}")
            };
            if let Some((desired, Some(old))) = exported.as_ref() {
                ensure!(
                    hash(desired.as_bytes()) == *old,
                    "TF007 {path} 同时有应用和外部修改，应用版本与磁盘版本已保留"
                );
            }
            sqlx::query("INSERT INTO exports (project_id,path,content,last_hash,pending) VALUES (?,?,?,?,0) ON CONFLICT(project_id,path) DO UPDATE SET last_hash=excluded.last_hash,error=NULL")
                .bind(id).bind(&path).bind(&content).bind(observed).execute(&mut *tx).await?;
            if record.details.kind() == "rule"
                && let Some((historical, _)) = exported.take()
            {
                Self::queue_export(&mut tx, id, &path, &historical).await?;
            }
            changes.push(record);
        }
        let saved = self.save_batch(&mut tx, &project, changes).await?;
        tx.commit().await?;
        drop(guard);
        self.flush_exports().await?;
        Ok(saved)
    }

    pub async fn archive(&self, id: &str, path: &Path, include_evidence: bool) -> Result<()> {
        let project = self.project(id).await?;
        let workspace = self.workspace(id).await?;
        let mut entries = BTreeMap::new();
        let mut conn = self.db.acquire().await?;
        let documents: Vec<(String, String)> =
            sqlx::query_as("SELECT path,content FROM exports WHERE project_id=? ORDER BY path")
                .bind(id)
                .fetch_all(&mut *conn)
                .await?;
        for (relative, text) in documents {
            entries.insert(relative, text.into_bytes());
        }
        if include_evidence {
            for run in &workspace.runs {
                for item in run.checks.iter().flat_map(|check| &check.evidence) {
                    if let Ok(bytes) = self.read_evidence(item) {
                        entries.insert(item.path.clone(), bytes);
                    }
                }
            }
            let mut history = BTreeMap::new();
            for run in &workspace.runs {
                let events: Vec<RunEvent> = sqlx::query_as(
                    "SELECT seq,at,kind,message FROM run_events WHERE run_id=? ORDER BY seq",
                )
                .bind(&run.id)
                .fetch_all(&mut *conn)
                .await?;
                history.insert(&run.id, events);
            }
            entries.insert("events.json".into(), serde_json::to_vec(&history)?);
            drop(conn);
            let root = Self::repo_path(&project)?;
            let refs: Vec<_> = workspace
                .runs
                .iter()
                .filter(|run| run.candidate.is_some() && run.workspace.is_none())
                .map(Run::candidate_ref)
                .collect();
            if !refs.is_empty() {
                let temp = tempfile::tempdir()?;
                let bundle = temp.path().join("candidates.bundle");
                let mut args = vec!["bundle", "create", bundle.to_str().context("归档路径无效")?];
                args.extend(refs.iter().map(String::as_str));
                git(&root, &args).await?;
                entries.insert("candidates.bundle".into(), fs::read(bundle)?);
            }
            let mut trees = tempfile::tempfile()?;
            let mut has_trees = false;
            for run in &workspace.runs {
                if run.candidate.is_some() && run.workspace.is_some() {
                    let root = Self::run_root(&project, run)?;
                    Self::validate_candidate_refs(&root, run).await?;
                    writeln!(
                        trees,
                        "{}\n{}",
                        run.candidate_ref(),
                        run.baseline_tree_ref()
                    )?;
                    has_trees = true;
                }
            }
            if has_trees {
                std::io::Seek::rewind(&mut trees)?;
                let args = ["pack-objects", "--stdout", "--revs"];
                let output = git_command(&root, &args).stdin(trees).output().await?;
                entries.insert(
                    "workspace-snapshots.pack".into(),
                    git_stdout(&args, output)?,
                );
            }
        }
        let parent = path
            .parent()
            .filter(|value| !value.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
        {
            let mut archive = zip::ZipWriter::new(temporary.as_file_mut());
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            for (relative, bytes) in entries {
                archive.start_file(relative, options)?;
                archive.write_all(&bytes)?;
            }
            archive.finish()?;
        }
        temporary
            .persist_noclobber(path)
            .with_context(|| format!("无法创建归档 {}", path.display()))?;
        Ok(())
    }

    pub async fn restore(&self, id: &str, path: &Path) -> Result<usize> {
        let project = self.project(id).await?;
        let mut archive = zip::ZipArchive::new(fs::File::open(path)?)?;
        let mut contents = HashMap::new();
        for index in 0..archive.len() {
            let mut item = archive.by_index(index)?;
            if item.is_dir() {
                continue;
            }
            let key = item.name().to_owned();
            ensure!(
                item.enclosed_name().is_some() && !key.contains('\\'),
                "归档路径无效 {key}"
            );
            let mut bytes = Vec::new();
            item.read_to_end(&mut bytes)?;
            ensure!(contents.insert(key, bytes).is_none(), "归档包含重复条目");
        }
        let parsed = contents
            .iter()
            .filter(|(path, _)| path.starts_with(".task-flow/") && path.ends_with(".md"))
            .map(|(path, content)| {
                parse(path, std::str::from_utf8(content)?)
                    .map_err(|error| anyhow::anyhow!("{}:{} {}", path, error.line, error.message))
            })
            .collect::<Result<Vec<_>>>()?;
        let history: BTreeMap<String, Vec<RunEvent>> = contents
            .get("events.json")
            .map(|bytes| serde_json::from_slice(bytes))
            .transpose()?
            .unwrap_or_default();
        let mut tx = self.write().await?;
        let repo = Self::repo_path(&project)?;
        let repo_key = git(
            &repo,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )
        .await?;
        let bundled = if let Some(bytes) = contents.get("candidates.bundle") {
            let mut file = tempfile::NamedTempFile::new()?;
            file.write_all(bytes)?;
            Some(file)
        } else {
            None
        };
        let packed = contents.get("workspace-snapshots.pack");
        if let Some(bytes) = packed {
            let mut file = tempfile::tempfile()?;
            file.write_all(bytes)?;
            std::io::Seek::rewind(&mut file)?;
            let args = ["index-pack", "--stdin", "--strict"];
            git_stdout(&args, git_command(&repo, &args).stdin(file).output().await?)?;
        }
        let source_project = parsed
            .iter()
            .find_map(|entry| match entry {
                Managed::Record(record) if record.details.kind() == "project" => {
                    Some(record.id.clone())
                }
                _ => None,
            })
            .context("归档缺少项目记录")?;
        let existing = Self::records_in(&mut tx, id).await?;
        let mut records = existing.clone();
        let mut rule_versions = Vec::new();
        for item in &parsed {
            let Managed::Record(record) = item else {
                continue;
            };
            ensure!(record.project_id == source_project, "归档记录属于其他项目");
            if record.details.kind() == "project" {
                continue;
            }
            if existing.iter().any(|row| row.id == record.id) {
                continue;
            }
            let mut record = record.clone();
            record.project_id = id.into();
            if record.details.kind() == "rule" {
                rule_versions.push((record.id.clone(), record.revision));
            }
            if !records
                .iter()
                .any(|row| row.id == record.id && row.revision >= record.revision)
            {
                records.retain(|row| row.id != record.id);
                records.push(record.clone());
            }
            Self::insert_record(&mut tx, &record).await?;
        }
        let known_rules: Vec<(String, i64)> =
            sqlx::query_as("SELECT id,revision FROM records WHERE project_id=? AND kind='rule'")
                .bind(id)
                .fetch_all(&mut *tx)
                .await?;
        rule_versions.extend(known_rules);
        Self::validate_records(Path::new(&project.root), &records, &rule_versions)?;
        let mut count = 0;
        let mut restored = HashSet::new();
        for item in &parsed {
            let Managed::Run(archived) = item else {
                continue;
            };
            ensure!(
                archived.project_id == source_project
                    && archived.task.project_id == source_project
                    && archived.input.task_id == archived.task.id
                    && archived.input.project_id == source_project
                    && records
                        .iter()
                        .any(|record| record.id == archived.task.id
                            && record.details.kind() == "task"),
                "归档 Run 的任务或项目引用无效"
            );
            ensure!(restored.insert(archived.id.clone()), "重复的 Run ID");
            let mut run = (**archived).clone();
            run.project_id = id.into();
            run.task.project_id = id.into();
            run.input.project_id = id.into();
            run.input.request_id = None;
            run.repo_path = match &project.record.details {
                Details::Project { repo_path, .. } => Some(repo_path.clone()),
                _ => None,
            };
            if matches!(
                run.phase,
                Phase::Queued | Phase::Executing | Phase::Verifying
            ) {
                run.phase = Phase::Interrupted;
            }
            if let Some(candidate) = &run.candidate {
                ensure!(
                    git_oid(candidate) && git_oid(&run.baseline),
                    "归档 Git 对象标识无效"
                );
                if let Some(workspace) = &run.workspace {
                    ensure!(git_oid(&workspace.baseline_tree), "归档工作区基线标识无效");
                    if packed.is_some() {
                        for (reference, object) in [
                            (run.baseline_tree_ref(), workspace.baseline_tree.as_str()),
                            (run.candidate_ref(), candidate),
                        ] {
                            ensure!(
                                git(&repo, &["cat-file", "-t", object]).await? == "tree",
                                "归档工作区快照无效"
                            );
                            git(&repo, &["update-ref", &reference, object]).await?;
                        }
                    }
                } else if let Some(file) = &bundled {
                    let reference = run.candidate_ref();
                    let bundle = file.path().to_str().context("候选归档路径无效")?;
                    let advertised =
                        git(&repo, &["bundle", "list-heads", bundle, &reference]).await?;
                    ensure!(
                        advertised == format!("{candidate} {reference}"),
                        "归档候选与 Git bundle 不一致"
                    );
                    git(
                        &repo,
                        &[
                            "fetch",
                            "--no-tags",
                            bundle,
                            &format!("{reference}:{reference}"),
                        ],
                    )
                    .await?;
                    git(
                        &repo,
                        &["merge-base", "--is-ancestor", &run.baseline, candidate],
                    )
                    .await?;
                }
            }
            let result = sqlx::query("INSERT INTO runs (id,project_id,repo,task_id,request_id,phase,created_at,data) VALUES (?,?,?,?,NULL,?,?,?) ON CONFLICT(id) DO NOTHING")
                .bind(&run.id).bind(id).bind(&repo_key).bind(&run.task.id).bind(run.phase.as_str()).bind(&run.created_at).bind(encode(&run)?).execute(&mut *tx).await?;
            if result.rows_affected() == 0 {
                let stored = Self::run_in(&mut tx, &run.id).await?;
                ensure!(
                    stored.project_id == id && stored.candidate == run.candidate,
                    "归档 Run ID 与应用记录冲突"
                );
                continue;
            }
            for check in &run.checks {
                for evidence in &check.evidence {
                    ensure!(
                        evidence.path.starts_with(&format!("artifacts/{}/", run.id)),
                        "归档证据路径无效"
                    );
                    if let Some(bytes) = contents.get(&evidence.path) {
                        ensure!(
                            hash(bytes) == evidence.sha256,
                            "归档证据 {} 摘要不匹配",
                            evidence.id
                        );
                        let item = path_under(&self.home, &evidence.path)?;
                        fs::create_dir_all(item.parent().context("证据路径无效")?)?;
                        fs::write(item, bytes)?;
                    }
                }
            }
            let (relative, content) = format_run(&run)?;
            Self::queue_export(&mut tx, id, &relative, &content).await?;
            if let Some(events) = history.get(&run.id) {
                for event in events {
                    sqlx::query("INSERT INTO run_events (run_id,at,kind,message) VALUES (?,?,?,?)")
                        .bind(&run.id)
                        .bind(&event.at)
                        .bind(&event.kind)
                        .bind(&event.message)
                        .execute(&mut *tx)
                        .await?;
                }
            }
            count += 1;
        }
        for item in parsed {
            let Managed::Review(mut review) = item else {
                continue;
            };
            ensure!(
                review.project_id == source_project && restored.contains(&review.input.run_id),
                "归档审核引用无效"
            );
            let run = Self::run_in(&mut tx, &review.input.run_id).await?;
            ensure!(
                run.candidate == review.input.candidate
                    && run.task.revision == review.task_revision
                    && run.revision == review.input.run_revision
                    && chrono::DateTime::parse_from_rfc3339(&review.reviewed_at).is_ok()
                    && !review.input.reviewer.trim().is_empty(),
                "归档审核与 Run 或候选不匹配"
            );
            if matches!(review.input.decision, Decision::Approved) {
                let Details::Task { acceptance, .. } = &run.task.details else {
                    bail!("归档审核缺少验收项")
                };
                let manual: HashSet<_> = acceptance
                    .iter()
                    .filter(|item| item.method == Method::Manual)
                    .map(|item| &item.id)
                    .collect();
                ensure!(
                    run.phase == Phase::AwaitingReview
                        && manual == review.input.manual.iter().collect()
                        && self.evidence_errors(&run, false).is_empty(),
                    "归档通过结论缺少验收依据"
                );
            } else {
                nonempty(&review.input.note, "归档退回原因")?;
            }
            if Self::review_in(&mut tx, &run.id).await?.is_some() {
                continue;
            }
            review.project_id = id.into();
            sqlx::query("INSERT INTO reviews VALUES (?,?)")
                .bind(&run.id)
                .bind(encode(&review)?)
                .execute(&mut *tx)
                .await?;
            let (relative, content) = format_review(&run, &review)?;
            Self::queue_export(&mut tx, id, &relative, &content).await?;
        }
        tx.commit().await?;
        self.flush_exports().await?;
        Ok(count)
    }
}

fn git_oid(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn field_line(content: &str, field: &str) -> usize {
    content
        .lines()
        .position(|line| line.starts_with(&format!("{field}:")))
        .map_or(2, |index| index + 1)
}
