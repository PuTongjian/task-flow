mod mcp;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use serde::de::DeserializeOwned;
use std::path::PathBuf;
use task_flow_core::{Core, Operation, data_dir, model::*};

#[derive(Parser)]
#[command(version, about = "Task Flow 本地项目、任务与运行")]
struct Args {
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,
    #[arg(long, value_enum, default_value = "json", global = true)]
    format: Format,
    #[command(subcommand)]
    command: Command,
}

#[derive(Clone, ValueEnum)]
enum Format {
    Json,
    Text,
}

#[derive(Subcommand)]
enum Command {
    Project {
        #[command(subcommand)]
        action: ProjectAction,
    },
    Task {
        #[command(subcommand)]
        action: RecordsAction,
    },
    Rule {
        #[command(subcommand)]
        action: RecordsAction,
    },
    List {
        #[command(subcommand)]
        action: RecordsAction,
    },
    Feature {
        #[command(subcommand)]
        action: RecordsAction,
    },
    Run {
        #[command(subcommand)]
        action: RunAction,
    },
    Plan {
        #[command(subcommand)]
        action: PlanAction,
    },
    Docs {
        #[command(subcommand)]
        action: DocsAction,
    },
    Mcp,
    CodexStatus,
}

#[derive(Subcommand)]
enum ProjectAction {
    Register {
        path: String,
        #[arg(long)]
        title: Option<String>,
    },
    List,
    Get {
        project_id: String,
    },
    Update {
        record: String,
    },
    DocumentRead {
        project_id: String,
        path: String,
        #[arg(long)]
        heading: Option<String>,
    },
    Files {
        project_id: String,
    },
    FileRead {
        project_id: String,
        path: String,
    },
    FileWrite {
        project_id: String,
        path: String,
        input: PathBuf,
        #[arg(long)]
        expected_sha256: Option<String>,
    },
}

#[derive(Subcommand)]
enum RecordsAction {
    List {
        #[arg(long)]
        project: String,
    },
    Get {
        #[arg(long)]
        project: String,
        id: String,
    },
    Save {
        record: String,
    },
}

#[derive(Subcommand)]
enum RunAction {
    Enqueue {
        #[arg(long)]
        project: String,
        task_id: String,
        #[arg(long)]
        skill: Option<String>,
        #[arg(long)]
        request_id: Option<String>,
    },
    /// 开始由当前 Agent 执行的任务，并返回当前分支的项目目录。
    Start {
        #[arg(long)]
        project: String,
        task_id: String,
        #[arg(long)]
        revision: i64,
        #[arg(long)]
        request_id: String,
        #[arg(long)]
        skill: Option<String>,
    },
    /// 记录当前分支的工作区快照，等待 Task Flow 运行验收检查。
    Submit {
        run_id: String,
        #[arg(long)]
        summary: String,
    },
    /// 将外部运行标记为执行失败并记录原因。
    Fail {
        run_id: String,
        #[arg(long)]
        summary: String,
    },
    Get {
        run_id: String,
    },
    Cancel {
        run_id: String,
    },
}

#[derive(Subcommand)]
enum PlanAction {
    Prepare {
        #[arg(long)]
        project: String,
        #[arg(long)]
        rule: String,
        #[arg(long)]
        list: String,
        path: String,
        #[arg(long)]
        heading: Option<String>,
        #[arg(long, help = "使用本机 Codex 生成草稿预览")]
        generate: bool,
    },
    Preview {
        draft_id: String,
        #[arg(long)]
        tasks: Option<String>,
    },
    Apply {
        draft_id: String,
    },
}

#[derive(Subcommand)]
enum DocsAction {
    Lint {
        #[arg(long)]
        project: String,
    },
    Import {
        #[arg(long)]
        project: String,
    },
    Archive {
        #[arg(long)]
        project: String,
        path: String,
        #[arg(long)]
        with_evidence: bool,
    },
    Restore {
        #[arg(long)]
        project: String,
        path: String,
    },
}

fn json_input<T: DeserializeOwned>(value: &str) -> Result<T> {
    let text = if let Some(path) = value.strip_prefix('@') {
        std::fs::read_to_string(path)?
    } else {
        value.to_owned()
    };
    serde_json::from_str(&text).context("JSON 输入无效")
}

impl RecordsAction {
    fn operation(self, kind: &str) -> Result<Operation> {
        Ok(match self {
            Self::List { project } => Operation::RecordList {
                project_id: project,
                kind: kind.into(),
            },
            Self::Get { project, id } => Operation::RecordGet {
                project_id: project,
                kind: kind.into(),
                id,
            },
            Self::Save { record } => {
                let record: Record = json_input(&record)?;
                anyhow::ensure!(record.details.kind() == kind, "记录类型应为 {kind}");
                Operation::RecordSave { record }
            }
        })
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    if std::env::var_os("TASK_FLOW_INTERNAL_RUN").is_some() {
        bail!("Task Flow 内部执行会话只能访问当前 Run 上下文");
    }
    let core = Core::open(match args.data_dir {
        Some(dir) => dir,
        None => data_dir()?,
    })
    .await?;
    let operation = match args.command {
        Command::Mcp => return mcp::serve(core).await,
        Command::CodexStatus => Operation::CodexStatus,
        Command::Project { action } => match action {
            ProjectAction::Register { path, title } => Operation::ProjectRegister { path, title },
            ProjectAction::List => Operation::ProjectList,
            ProjectAction::Get { project_id } => Operation::ProjectGet { project_id },
            ProjectAction::Update { record } => Operation::ProjectUpdate {
                record: json_input(&record)?,
            },
            ProjectAction::DocumentRead {
                project_id,
                path,
                heading,
            } => Operation::ProjectDocumentRead {
                project_id,
                path,
                heading,
            },
            ProjectAction::Files { project_id } => Operation::ProjectFiles { project_id },
            ProjectAction::FileRead { project_id, path } => {
                Operation::ProjectFileRead { project_id, path }
            }
            ProjectAction::FileWrite {
                project_id,
                path,
                input,
                expected_sha256,
            } => Operation::ProjectFileWrite {
                project_id,
                path,
                text: std::fs::read_to_string(input)?,
                expected_sha256,
            },
        },
        Command::Task { action } => action.operation("task")?,
        Command::List { action } => action.operation("list")?,
        Command::Rule { action } => action.operation("rule")?,
        Command::Feature { action } => action.operation("feature")?,
        Command::Run { action } => match action {
            RunAction::Enqueue {
                project,
                task_id,
                skill,
                request_id,
            } => Operation::RunEnqueue(RunInput {
                project_id: project,
                task_id,
                skill_path: skill,
                request_id,
                fixture: false,
            }),
            RunAction::Start {
                project,
                task_id,
                revision,
                request_id,
                skill,
            } => Operation::RunStart {
                input: RunInput {
                    project_id: project,
                    task_id,
                    skill_path: skill,
                    request_id: Some(request_id),
                    fixture: false,
                },
                task_revision: revision,
            },
            RunAction::Submit { run_id, summary } => Operation::RunSubmit { run_id, summary },
            RunAction::Fail { run_id, summary } => Operation::RunFail { run_id, summary },
            RunAction::Get { run_id } => Operation::RunGet { run_id },
            RunAction::Cancel { run_id } => Operation::RunCancel { run_id },
        },
        Command::Plan { action } => match action {
            PlanAction::Prepare {
                project,
                rule,
                list,
                path,
                heading,
                generate,
            } => {
                let input = DraftInput {
                    project_id: project,
                    rule_id: rule,
                    list_id: list,
                    source: Source {
                        path,
                        heading,
                        sha256: None,
                    },
                };
                if generate {
                    Operation::PlanGenerate(input)
                } else {
                    Operation::PlanPrepare(input)
                }
            }
            PlanAction::Preview { draft_id, tasks } => Operation::PlanPreview {
                draft_id,
                tasks: tasks.as_deref().map(json_input).transpose()?,
            },
            PlanAction::Apply { draft_id } => Operation::PlanApply { draft_id },
        },
        Command::Docs { action } => match action {
            DocsAction::Lint { project } => Operation::DocsLint {
                project_id: project,
            },
            DocsAction::Import { project } => Operation::DocsImport {
                project_id: project,
            },
            DocsAction::Archive {
                project,
                path,
                with_evidence,
            } => Operation::DocsArchive {
                project_id: project,
                path,
                include_evidence: with_evidence,
            },
            DocsAction::Restore { project, path } => Operation::DocsRestore {
                project_id: project,
                path,
            },
        },
    };
    let lint = matches!(operation, Operation::DocsLint { .. });
    let value = core.dispatch(operation, &Default::default()).await?;
    if lint && matches!(args.format, Format::Text) {
        let diagnostics: Vec<task_flow_core::Diagnostic> = serde_json::from_value(value.clone())?;
        for item in diagnostics {
            println!(
                "{}:{}:{} {} {}",
                item.path, item.line, item.column, item.rule_id, item.message
            );
        }
    } else {
        println!("{}", serde_json::to_string_pretty(&value)?);
    }
    if lint && value.as_array().is_some_and(|items| !items.is_empty()) {
        std::process::exit(1);
    }
    Ok(())
}
