use super::*;
use planning::ProposedTask;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json, to_value};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionAction {
    List,
    AddMarketplace,
    Install,
    Uninstall,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "op", content = "args", rename_all = "snake_case")]
pub enum Operation {
    ProjectList,
    ProjectRegister {
        path: String,
        title: Option<String>,
    },
    ProjectGet {
        project_id: String,
    },
    ProjectUpdate {
        record: Record,
    },
    ProjectDelete {
        project_id: String,
    },
    ProjectDocumentRead {
        project_id: String,
        path: String,
        heading: Option<String>,
    },
    ProjectFiles {
        project_id: String,
    },
    ProjectFileRead {
        project_id: String,
        path: String,
    },
    ProjectFileWrite {
        project_id: String,
        path: String,
        text: String,
        expected_sha256: Option<String>,
    },
    Workspace {
        project_id: String,
    },
    DemoProject,
    RecordGet {
        project_id: String,
        kind: String,
        id: String,
    },
    RecordList {
        project_id: String,
        kind: String,
    },
    RecordSave {
        record: Record,
    },
    RunEnqueue(RunInput),
    RunStart {
        input: RunInput,
        task_revision: i64,
    },
    RunSubmit {
        run_id: String,
        summary: String,
    },
    RunFail {
        run_id: String,
        summary: String,
    },
    RunGet {
        run_id: String,
    },
    RunCancel {
        run_id: String,
    },
    RunReview(ReviewInput),
    Evidence {
        run_id: String,
        evidence_id: String,
    },
    PlanPrepare(DraftInput),
    PlanPreview {
        draft_id: String,
        tasks: Option<Vec<ProposedTask>>,
    },
    PlanGenerate(DraftInput),
    PlanApply {
        draft_id: String,
    },
    PlanDelete {
        draft_id: String,
    },
    DocsLint {
        project_id: String,
    },
    DocsImport {
        project_id: String,
    },
    DocsConflict {
        project_id: String,
        path: String,
    },
    DocsResolve {
        project_id: String,
        path: String,
        app_hash: String,
        external_hash: Option<String>,
        use_external: bool,
    },
    DocsArchive {
        project_id: String,
        path: String,
        include_evidence: bool,
    },
    DocsRestore {
        project_id: String,
        path: String,
    },
    SkillsList {
        project_id: Option<String>,
    },
    SkillRead {
        path: String,
    },
    SkillWrite {
        project_id: Option<String>,
        name: String,
        content: Option<String>,
        from: Option<String>,
        editing: bool,
    },
    Plugins {
        action: ExtensionAction,
        value: Option<String>,
    },
    CodexStatus,
}

impl Core {
    pub async fn dispatch(&self, operation: Operation, stop: &CancellationToken) -> Result<Value> {
        let (value, changed) = match operation {
            Operation::ProjectList => (to_value(self.projects().await?)?, false),
            Operation::ProjectRegister { path, title } => (
                to_value(self.register_project(Path::new(&path), title).await?)?,
                true,
            ),
            Operation::ProjectGet { project_id } => {
                (to_value(self.project(&project_id).await?)?, false)
            }
            Operation::ProjectUpdate { record } => {
                ensure!(record.details.kind() == "project", "需要项目记录");
                (to_value(self.save(record).await?)?, true)
            }
            Operation::ProjectDelete { project_id } => {
                self.delete_project(&project_id).await?;
                (Value::Null, true)
            }
            Operation::ProjectFiles { project_id } => {
                (to_value(self.project_files(&project_id).await?)?, false)
            }
            Operation::ProjectFileRead { project_id, path } => (
                to_value(self.project_file_read(&project_id, &path).await?)?,
                false,
            ),
            Operation::ProjectFileWrite {
                project_id,
                path,
                text,
                expected_sha256,
            } => (
                to_value(
                    self.project_file_write(&project_id, &path, &text, expected_sha256.as_deref())
                        .await?,
                )?,
                false,
            ),
            Operation::ProjectDocumentRead {
                project_id,
                path,
                heading,
            } => {
                let (source, text) = self
                    .document_read(
                        &project_id,
                        &Source {
                            path,
                            heading,
                            sha256: None,
                        },
                    )
                    .await?;
                (json!({"source":source,"text":text}), false)
            }
            Operation::Workspace { project_id } => {
                (to_value(self.workspace(&project_id).await?)?, false)
            }
            Operation::DemoProject => (to_value(self.demo_project().await?)?, true),
            Operation::RecordGet {
                project_id,
                kind,
                id,
            } => (
                to_value(self.record(&kind, &project_id, &id).await?)?,
                false,
            ),
            Operation::RecordList { project_id, kind } => {
                self.project(&project_id).await?;
                (
                    to_value(
                        self.records(&project_id)
                            .await?
                            .into_iter()
                            .filter(|record| record.details.kind() == kind)
                            .collect::<Vec<_>>(),
                    )?,
                    false,
                )
            }
            Operation::RecordSave { record } => (to_value(self.save(record).await?)?, true),
            Operation::RunEnqueue(input) => (to_value(self.enqueue(input).await?)?, true),
            Operation::RunStart {
                input,
                task_revision,
            } => (self.start_external(input, task_revision).await?, true),
            Operation::RunSubmit { run_id, summary } => (
                to_value(self.submit_external(&run_id, &summary).await?)?,
                true,
            ),
            Operation::RunFail { run_id, summary } => (
                to_value(self.fail_external(&run_id, &summary).await?)?,
                true,
            ),
            Operation::RunGet { run_id } => (to_value(self.run_detail(&run_id).await?)?, false),
            Operation::RunCancel { run_id } => (to_value(self.cancel(&run_id).await?)?, true),
            Operation::RunReview(input) => (to_value(self.review(input).await?)?, true),
            Operation::Evidence {
                run_id,
                evidence_id,
            } => {
                let (kind, bytes) = self.evidence(&run_id, &evidence_id).await?;
                (json!({"kind":kind,"bytes":bytes}), false)
            }
            Operation::PlanPrepare(input) => {
                let (draft, source, rule) = self.prepare(input).await?;
                let records = self.records(&draft.project_id).await?;
                let existing: Vec<_> = records.iter().filter(|record| matches!(&record.details, Details::Task { list_id, .. } if list_id == &draft.list_id)).collect();
                (
                    json!({"draft":draft,"source_text":source,"rule":rule,"existing":existing}),
                    false,
                )
            }
            Operation::PlanPreview { draft_id, tasks } => {
                (self.preview(&draft_id, tasks).await?, false)
            }
            Operation::PlanGenerate(input) => (self.generate(input, stop).await?, false),
            Operation::PlanApply { draft_id } => (to_value(self.apply(&draft_id).await?)?, true),
            Operation::PlanDelete { draft_id } => {
                self.delete_draft(&draft_id).await?;
                (Value::Null, false)
            }
            Operation::DocsLint { project_id } => {
                self.flush_exports().await?;
                (to_value(self.lint(&project_id).await?)?, false)
            }
            Operation::DocsImport { project_id } => {
                (to_value(self.import(&project_id).await?)?, false)
            }
            Operation::DocsConflict { project_id, path } => {
                (self.document_conflict(&project_id, &path).await?, false)
            }
            Operation::DocsResolve {
                project_id,
                path,
                app_hash,
                external_hash,
                use_external,
            } => {
                self.resolve_document(
                    &project_id,
                    &path,
                    &app_hash,
                    external_hash.as_deref(),
                    use_external,
                )
                .await?;
                (Value::Null, false)
            }
            Operation::DocsArchive {
                project_id,
                path,
                include_evidence,
            } => {
                self.archive(&project_id, Path::new(&path), include_evidence)
                    .await?;
                (json!({"path":path}), false)
            }
            Operation::DocsRestore { project_id, path } => (
                json!({"runs":self.restore(&project_id, Path::new(&path)).await?}),
                false,
            ),
            Operation::SkillsList { project_id } => {
                let root = if let Some(id) = project_id {
                    PathBuf::from(self.project(&id).await?.root)
                } else {
                    self.home.clone()
                };
                (to_value(self.skills(&root).await?)?, false)
            }
            Operation::SkillRead { path } => (
                json!({"content":self.skill_content(Path::new(&path))?}),
                false,
            ),
            Operation::SkillWrite {
                project_id,
                name,
                content,
                from,
                editing,
            } => {
                let project = if let Some(id) = project_id {
                    Some(self.project(&id).await?)
                } else {
                    None
                };
                (
                    to_value(self.skill_write(
                        project.as_ref(),
                        &name,
                        content.as_deref().unwrap_or_default(),
                        from.as_deref().map(Path::new),
                        editing,
                    )?)?,
                    false,
                )
            }
            Operation::Plugins { action, value } => {
                let arg = || {
                    value
                        .as_deref()
                        .filter(|arg| !arg.is_empty() && !arg.starts_with('-'))
                        .context("缺少有效的插件或来源")
                };
                let output = match action {
                    ExtensionAction::List => codex::cli(&["plugin", "list"]).await?,
                    ExtensionAction::AddMarketplace => {
                        codex::cli(&["plugin", "marketplace", "add", arg()?]).await?
                    }
                    ExtensionAction::Install => codex::cli(&["plugin", "add", arg()?]).await?,
                    ExtensionAction::Uninstall => codex::cli(&["plugin", "remove", arg()?]).await?,
                };
                (json!({"output":output}), false)
            }
            Operation::CodexStatus => (self.codex_status().await?, false),
        };
        if changed && let Err(error) = self.flush_exports().await {
            eprintln!("Task Flow export: {error:#}");
        }
        Ok(value)
    }
}
