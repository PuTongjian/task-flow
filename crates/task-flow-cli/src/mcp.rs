use anyhow::Result;
use rmcp::{
    ErrorData, ServerHandler, ServiceExt,
    handler::server::{tool::ToolRouter, wrapper::Parameters},
    model::{CallToolResult, Content, ServerCapabilities, ServerInfo},
    schemars::{self, JsonSchema},
    tool, tool_handler, tool_router,
    transport::stdio,
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use task_flow_core::{Core, Operation, model::*};

type Object = Map<String, Value>;
type ToolResult = std::result::Result<CallToolResult, ErrorData>;

fn from_value<T: DeserializeOwned>(object: Object) -> std::result::Result<T, ErrorData> {
    serde_json::from_value(Value::Object(object))
        .map_err(|error| ErrorData::invalid_params(error.to_string(), None))
}

fn record_operation(object: Object, kind: &str) -> std::result::Result<Operation, ErrorData> {
    let record: Record = from_value(object)?;
    if record.details.kind() != kind {
        return Err(ErrorData::invalid_params(
            format!("Expected {kind} record"),
            None,
        ));
    }
    Ok(Operation::RecordSave { record })
}

#[derive(Clone)]
struct Server {
    core: Core,
    tool_router: ToolRouter<Self>,
}

#[derive(Deserialize, JsonSchema)]
struct ProjectRegisterArgs {
    path: String,
    title: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct ProjectGetArgs {
    project_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct ProjectUpdateArgs {
    record: Object,
}

#[derive(Deserialize, JsonSchema)]
struct ProjectDocumentReadArgs {
    project_id: String,
    path: String,
    heading: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct ProjectFileReadArgs {
    project_id: String,
    path: String,
}

#[derive(Deserialize, JsonSchema)]
struct ProjectFileWriteArgs {
    project_id: String,
    path: String,
    text: String,
    expected_sha256: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct PlanPrepareArgs {
    project_id: String,
    rule_id: String,
    list_id: String,
    path: String,
    heading: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct PlanPreviewArgs {
    draft_id: String,
    tasks: Option<Vec<Object>>,
}

#[derive(Deserialize, JsonSchema)]
struct PlanApplyArgs {
    draft_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct RunEnqueueArgs {
    project_id: String,
    task_id: String,
    request_id: Option<String>,
    skill_path: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct RunGetArgs {
    run_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct RunCancelArgs {
    run_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct DocsLintArgs {
    project_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct DocsImportArgs {
    project_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct DocsArchiveArgs {
    project_id: String,
    path: String,
    include_evidence: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
struct DocsRestoreArgs {
    project_id: String,
    path: String,
}

#[derive(Deserialize, JsonSchema)]
struct RuleListArgs {
    project_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct RuleGetArgs {
    project_id: String,
    id: String,
}

#[derive(Deserialize, JsonSchema)]
struct RuleSaveArgs {
    record: Object,
}

#[derive(Deserialize, JsonSchema)]
struct TaskListArgs {
    project_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct TaskGetArgs {
    project_id: String,
    id: String,
}

#[derive(Deserialize, JsonSchema)]
struct TaskSaveArgs {
    record: Object,
}

#[derive(Deserialize, JsonSchema)]
struct ListListArgs {
    project_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct ListGetArgs {
    project_id: String,
    id: String,
}

#[derive(Deserialize, JsonSchema)]
struct ListSaveArgs {
    record: Object,
}

#[derive(Deserialize, JsonSchema)]
struct FeatureListArgs {
    project_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct FeatureGetArgs {
    project_id: String,
    id: String,
}

#[derive(Deserialize, JsonSchema)]
struct FeatureSaveArgs {
    record: Object,
}

#[tool_router]
impl Server {
    async fn call(&self, operation: Operation) -> ToolResult {
        match self.core.dispatch(operation, &Default::default()).await {
            Ok(value) => Ok(CallToolResult::structured(value)),
            Err(error) => Ok(CallToolResult::error(vec![Content::text(format!(
                "{error:#}"
            ))])),
        }
    }

    #[tool(description = "List local Task Flow projects.")]
    async fn project_list(&self) -> ToolResult {
        self.call(Operation::ProjectList).await
    }

    #[tool(description = "Register the root directory of an existing local Git repository.")]
    async fn project_register(
        &self,
        Parameters(ProjectRegisterArgs { path, title }): Parameters<ProjectRegisterArgs>,
    ) -> ToolResult {
        self.call(Operation::ProjectRegister { path, title }).await
    }

    #[tool(description = "Read local project registration and document index.")]
    async fn project_get(
        &self,
        Parameters(ProjectGetArgs { project_id }): Parameters<ProjectGetArgs>,
    ) -> ToolResult {
        self.call(Operation::ProjectGet { project_id }).await
    }

    #[tool(description = "Update project metadata using the record’s current revision.")]
    async fn project_update(
        &self,
        Parameters(ProjectUpdateArgs { record }): Parameters<ProjectUpdateArgs>,
    ) -> ToolResult {
        self.call(Operation::ProjectUpdate {
            record: from_value(record)?,
        })
        .await
    }

    #[tool(
        description = "Read Markdown or a unique heading with its digest. Use a repository-relative path or a task-flow: managed file reference."
    )]
    async fn project_document_read(
        &self,
        Parameters(ProjectDocumentReadArgs {
            project_id,
            path,
            heading,
        }): Parameters<ProjectDocumentReadArgs>,
    ) -> ToolResult {
        self.call(Operation::ProjectDocumentRead {
            project_id,
            path,
            heading,
        })
        .await
    }

    #[tool(description = "List a project's centrally managed files and their storage directory.")]
    async fn project_files(
        &self,
        Parameters(ProjectGetArgs { project_id }): Parameters<ProjectGetArgs>,
    ) -> ToolResult {
        self.call(Operation::ProjectFiles { project_id }).await
    }

    #[tool(description = "Read a centrally managed text file and its content digest.")]
    async fn project_file_read(
        &self,
        Parameters(ProjectFileReadArgs { project_id, path }): Parameters<ProjectFileReadArgs>,
    ) -> ToolResult {
        self.call(Operation::ProjectFileRead { project_id, path })
            .await
    }

    #[tool(
        description = "Create a managed text file, or edit one by passing its current digest as expected_sha256."
    )]
    async fn project_file_write(
        &self,
        Parameters(ProjectFileWriteArgs {
            project_id,
            path,
            text,
            expected_sha256,
        }): Parameters<ProjectFileWriteArgs>,
    ) -> ToolResult {
        self.call(Operation::ProjectFileWrite {
            project_id,
            path,
            text,
            expected_sha256,
        })
        .await
    }

    #[tool(
        description = "Take a snapshot of the requirement, rule version, and existing tasks before generating a draft."
    )]
    async fn plan_prepare(
        &self,
        Parameters(PlanPrepareArgs {
            project_id,
            rule_id,
            list_id,
            path,
            heading,
        }): Parameters<PlanPrepareArgs>,
    ) -> ToolResult {
        self.call(Operation::PlanPrepare(DraftInput {
            project_id,
            rule_id,
            list_id,
            source: Source {
                path,
                heading,
                sha256: None,
            },
        }))
        .await
    }

    #[tool(
        description = "Preview proposed tasks with key, existing_id, parent, title, goal, scope, verification, and acceptance. Omit tasks to reread the preview."
    )]
    async fn plan_preview(
        &self,
        Parameters(PlanPreviewArgs { draft_id, tasks }): Parameters<PlanPreviewArgs>,
    ) -> ToolResult {
        self.call(Operation::PlanPreview {
            draft_id,
            tasks: tasks
                .map(|items| {
                    items
                        .into_iter()
                        .map(from_value)
                        .collect::<Result<Vec<_>, _>>()
                })
                .transpose()?,
        })
        .await
    }

    #[tool(
        description = "Apply the exact reviewed draft ID using the original prerequisite versions."
    )]
    async fn plan_apply(
        &self,
        Parameters(PlanApplyArgs { draft_id }): Parameters<PlanApplyArgs>,
    ) -> ToolResult {
        self.call(Operation::PlanApply { draft_id }).await
    }

    #[tool(description = "Enqueue a leaf task. Use request_id to safely retry the same enqueue.")]
    async fn run_enqueue(
        &self,
        Parameters(RunEnqueueArgs {
            project_id,
            task_id,
            request_id,
            skill_path,
        }): Parameters<RunEnqueueArgs>,
    ) -> ToolResult {
        self.call(Operation::RunEnqueue(RunInput {
            project_id,
            task_id,
            request_id,
            skill_path,
            fixture: false,
        }))
        .await
    }

    #[tool(description = "Read the Run, candidate diff, check evidence manifest and any review.")]
    async fn run_get(
        &self,
        Parameters(RunGetArgs { run_id }): Parameters<RunGetArgs>,
    ) -> ToolResult {
        self.call(Operation::RunGet { run_id }).await
    }

    #[tool(description = "Cancel a queued or active Run.")]
    async fn run_cancel(
        &self,
        Parameters(RunCancelArgs { run_id }): Parameters<RunCancelArgs>,
    ) -> ToolResult {
        self.call(Operation::RunCancel { run_id }).await
    }

    #[tool(description = "Return diagnostics for the project’s managed Markdown.")]
    async fn docs_lint(
        &self,
        Parameters(DocsLintArgs { project_id }): Parameters<DocsLintArgs>,
    ) -> ToolResult {
        self.call(Operation::DocsLint { project_id }).await
    }

    #[tool(
        description = "Import a batch of current-version external Markdown edits into Task Flow."
    )]
    async fn docs_import(
        &self,
        Parameters(DocsImportArgs { project_id }): Parameters<DocsImportArgs>,
    ) -> ToolResult {
        self.call(Operation::DocsImport { project_id }).await
    }

    #[tool(
        description = "Create a new ZIP archive containing managed documents and optional evidence."
    )]
    async fn docs_archive(
        &self,
        Parameters(DocsArchiveArgs {
            project_id,
            path,
            include_evidence,
        }): Parameters<DocsArchiveArgs>,
    ) -> ToolResult {
        self.call(Operation::DocsArchive {
            project_id,
            path,
            include_evidence: include_evidence.unwrap_or(false),
        })
        .await
    }

    #[tool(description = "Restore historical records from a Task Flow archive.")]
    async fn docs_restore(
        &self,
        Parameters(DocsRestoreArgs { project_id, path }): Parameters<DocsRestoreArgs>,
    ) -> ToolResult {
        self.call(Operation::DocsRestore { project_id, path }).await
    }

    #[tool(description = "List current rule records in a project.")]
    async fn rule_list(
        &self,
        Parameters(RuleListArgs { project_id }): Parameters<RuleListArgs>,
    ) -> ToolResult {
        self.call(Operation::RecordList {
            project_id,
            kind: "rule".into(),
        })
        .await
    }

    #[tool(description = "Read a current rule record by its stable ID.")]
    async fn rule_get(
        &self,
        Parameters(RuleGetArgs { project_id, id }): Parameters<RuleGetArgs>,
    ) -> ToolResult {
        self.call(Operation::RecordGet {
            project_id,
            id,
            kind: "rule".into(),
        })
        .await
    }

    #[tool(
        description = "Save a complete rule record with its expected revision. Use revision zero to create a record."
    )]
    async fn rule_save(
        &self,
        Parameters(RuleSaveArgs { record }): Parameters<RuleSaveArgs>,
    ) -> ToolResult {
        self.call(record_operation(record, "rule")?).await
    }

    #[tool(description = "List current task records in a project.")]
    async fn task_list(
        &self,
        Parameters(TaskListArgs { project_id }): Parameters<TaskListArgs>,
    ) -> ToolResult {
        self.call(Operation::RecordList {
            project_id,
            kind: "task".into(),
        })
        .await
    }

    #[tool(description = "Read a current task record by its stable ID.")]
    async fn task_get(
        &self,
        Parameters(TaskGetArgs { project_id, id }): Parameters<TaskGetArgs>,
    ) -> ToolResult {
        self.call(Operation::RecordGet {
            project_id,
            id,
            kind: "task".into(),
        })
        .await
    }

    #[tool(
        description = "Save a complete task record with its expected revision. Use revision zero to create a record."
    )]
    async fn task_save(
        &self,
        Parameters(TaskSaveArgs { record }): Parameters<TaskSaveArgs>,
    ) -> ToolResult {
        self.call(record_operation(record, "task")?).await
    }

    #[tool(description = "List current list records in a project.")]
    async fn list_list(
        &self,
        Parameters(ListListArgs { project_id }): Parameters<ListListArgs>,
    ) -> ToolResult {
        self.call(Operation::RecordList {
            project_id,
            kind: "list".into(),
        })
        .await
    }

    #[tool(description = "Read a current list record by its stable ID.")]
    async fn list_get(
        &self,
        Parameters(ListGetArgs { project_id, id }): Parameters<ListGetArgs>,
    ) -> ToolResult {
        self.call(Operation::RecordGet {
            project_id,
            id,
            kind: "list".into(),
        })
        .await
    }

    #[tool(
        description = "Save a complete list record with its expected revision. Use revision zero to create a record."
    )]
    async fn list_save(
        &self,
        Parameters(ListSaveArgs { record }): Parameters<ListSaveArgs>,
    ) -> ToolResult {
        self.call(record_operation(record, "list")?).await
    }

    #[tool(description = "List current feature records in a project.")]
    async fn feature_list(
        &self,
        Parameters(FeatureListArgs { project_id }): Parameters<FeatureListArgs>,
    ) -> ToolResult {
        self.call(Operation::RecordList {
            project_id,
            kind: "feature".into(),
        })
        .await
    }

    #[tool(description = "Read a current feature record by its stable ID.")]
    async fn feature_get(
        &self,
        Parameters(FeatureGetArgs { project_id, id }): Parameters<FeatureGetArgs>,
    ) -> ToolResult {
        self.call(Operation::RecordGet {
            project_id,
            id,
            kind: "feature".into(),
        })
        .await
    }

    #[tool(
        description = "Save a complete feature record with its expected revision. Use revision zero to create a record."
    )]
    async fn feature_save(
        &self,
        Parameters(FeatureSaveArgs { record }): Parameters<FeatureSaveArgs>,
    ) -> ToolResult {
        self.call(record_operation(record, "feature")?).await
    }
}

#[tool_handler]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerInfo {
        ServerInfo {
            capabilities: ServerCapabilities::builder().enable_tools().build(),
            instructions: Some("Maintain Task Flow project records, preview requirement drafts, and queue leaf tasks. Review and approval happen in the desktop app.".into()),
            ..Default::default()
        }
    }
}

pub async fn serve(core: Core) -> Result<()> {
    Server {
        core,
        tool_router: Server::tool_router(),
    }
    .serve(stdio())
    .await?
    .waiting()
    .await?;
    Ok(())
}
