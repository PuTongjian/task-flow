use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub path: String,
    #[serde(default)]
    pub heading: Option<String>,
    #[serde(default)]
    pub sha256: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RuleVersion {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    Automated,
    Manual,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Acceptance {
    pub id: String,
    pub method: Method,
    pub expected: String,
    #[serde(default)]
    pub command: Vec<String>,
    #[serde(default)]
    pub feature_id: Option<String>,
    #[serde(default)]
    pub required_evidence: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Details {
    Project {
        #[serde(default = "dot")]
        repo_path: String,
        #[serde(default)]
        documents: Vec<Source>,
        #[serde(default)]
        default_rule_id: Option<String>,
        #[serde(default)]
        preferred_skill: Option<String>,
        #[serde(default)]
        verification_skill: Option<String>,
    },
    List {
        #[serde(default)]
        position: i64,
    },
    Rule {
        granularity: String,
        #[serde(default)]
        require_source: bool,
        #[serde(default)]
        require_verification: bool,
        #[serde(default)]
        planning_skill: Option<String>,
    },
    Feature {
        entrance: String,
        #[serde(default)]
        check: Vec<String>,
    },
    Task {
        list_id: String,
        #[serde(default)]
        parent_id: Option<String>,
        #[serde(default)]
        position: i64,
        #[serde(default)]
        sources: Vec<Source>,
        #[serde(default)]
        rule: Option<RuleVersion>,
        #[serde(default)]
        acceptance: Vec<Acceptance>,
    },
}

fn dot() -> String {
    ".".into()
}

impl Details {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Project { .. } => "project",
            Self::List { .. } => "list",
            Self::Rule { .. } => "rule",
            Self::Feature { .. } => "feature",
            Self::Task { .. } => "task",
        }
    }

    pub fn headings(&self) -> &'static [&'static str] {
        match self {
            Self::Project { .. } => &["项目概述"],
            Self::List { .. } => &["清单说明"],
            Self::Rule { .. } => &["拆分指令", "输出约束"],
            Self::Feature { .. } => &["使用入口", "操作步骤", "预期行为"],
            Self::Task { .. } => &["目标", "范围", "验收说明"],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Record {
    pub id: String,
    pub project_id: String,
    pub revision: i64,
    pub title: String,
    #[serde(default)]
    pub sections: Vec<String>,
    #[serde(flatten)]
    pub details: Details,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub root: String,
    #[serde(flatten)]
    pub record: Record,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Skill {
    pub name: String,
    pub path: String,
    pub sha256: String,
    #[serde(default)]
    pub plugin: Option<String>,
    #[serde(default)]
    pub plugin_version: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunInput {
    pub project_id: String,
    pub task_id: String,
    #[serde(default)]
    pub request_id: Option<String>,
    #[serde(default)]
    pub skill_path: Option<String>,
    #[serde(default)]
    pub fixture: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Queued,
    Executing,
    Verifying,
    AwaitingReview,
    Blocked,
    Failed,
    Cancelled,
    Interrupted,
}

impl Phase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Executing => "executing",
            Self::Verifying => "verifying",
            Self::AwaitingReview => "awaiting_review",
            Self::Blocked => "blocked",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Interrupted => "interrupted",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Evidence {
    pub id: String,
    pub kind: String,
    pub path: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Check {
    pub acceptance_id: String,
    pub candidate: String,
    pub passed: bool,
    pub command: Vec<String>,
    pub exit_code: Option<i32>,
    pub summary: String,
    pub evidence: Vec<Evidence>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentVerification {
    pub skill: Skill,
    pub candidate: Option<String>,
    pub session: Option<String>,
    pub passed: Option<bool>,
    pub summary: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunWorkspace {
    pub branch: String,
    pub baseline_tree: String,
    pub index_sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub project_id: String,
    pub revision: i64,
    pub task: Record,
    pub baseline: String,
    #[serde(default)]
    pub repo_path: Option<String>,
    pub candidate: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<RunWorkspace>,
    pub skill: Option<Skill>,
    pub session: Option<String>,
    pub phase: Phase,
    pub created_at: String,
    pub summary: String,
    pub checks: Vec<Check>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub external: bool,
    #[serde(default)]
    pub verification: Option<AgentVerification>,
    pub input: RunInput,
}

impl Run {
    pub(crate) fn candidate_ref(&self) -> String {
        format!("refs/task-flow/runs/{}", self.id)
    }

    pub(crate) fn baseline_tree_ref(&self) -> String {
        format!("refs/task-flow/baselines/{}", self.id)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Approved,
    ChangesRequested,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReviewInput {
    pub run_id: String,
    pub candidate: Option<String>,
    pub run_revision: i64,
    pub reviewer: String,
    pub decision: Decision,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub manual: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Review {
    pub id: String,
    pub project_id: String,
    pub revision: i64,
    pub task_revision: i64,
    pub reviewed_at: String,
    #[serde(flatten)]
    pub input: ReviewInput,
}

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct RunEvent {
    pub seq: i64,
    pub at: String,
    pub kind: String,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunDetail {
    #[serde(flatten)]
    pub run: Run,
    pub events: Vec<RunEvent>,
    pub review: Option<Review>,
    pub diff: String,
    pub evidence_errors: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DraftInput {
    pub project_id: String,
    pub source: Source,
    pub rule_id: String,
    pub list_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Draft {
    pub id: String,
    pub project_id: String,
    pub source: Source,
    pub rule: RuleVersion,
    #[serde(default)]
    pub skill: Option<Skill>,
    pub list_id: String,
    pub base_tasks: Vec<(String, i64)>,
    pub tasks: Vec<Record>,
    pub applied: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct DraftSummary {
    pub id: String,
    pub source: Source,
    pub rule: RuleVersion,
    pub list_id: String,
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct ExportError {
    pub path: String,
    pub error: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Workspace {
    pub data_dir: std::path::PathBuf,
    pub project: Project,
    pub records: Vec<Record>,
    pub drafts: Vec<DraftSummary>,
    pub runs: Vec<Run>,
    pub reviews: Vec<Review>,
    pub export_errors: Vec<ExportError>,
    pub repository_head: Option<String>,
}
