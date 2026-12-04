use super::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProposedTask {
    pub key: String,
    pub existing_id: Option<String>,
    pub parent: Option<String>,
    pub title: String,
    pub goal: String,
    pub scope: String,
    pub verification: String,
    pub acceptance: Vec<Acceptance>,
}

impl Core {
    pub async fn prepare(&self, input: DraftInput) -> Result<(Draft, String, Record)> {
        let mut tx = self.write().await?;
        let project = Self::project_in(&mut tx, &input.project_id).await?;
        let (source, text) = self.read_source(&project, &input.source)?;
        let rule =
            Self::record_in(&mut tx, "rule", &input.project_id, &input.rule_id, None).await?;
        Self::record_in(&mut tx, "list", &input.project_id, &input.list_id, None).await?;
        let base_tasks = Self::records_in(&mut tx, &input.project_id)
            .await?
            .into_iter()
            .filter(|record| matches!(record.details, Details::Task { .. }))
            .map(|record| (record.id, record.revision))
            .collect();
        let draft_id = id("D");
        let Details::Rule { planning_skill, .. } = &rule.details else {
            unreachable!()
        };
        let skill = planning_skill
            .as_deref()
            .map(|path| {
                codex::snapshot_skill(
                    Path::new(path),
                    &self.home.join("artifacts").join(&draft_id).join("skill"),
                )
            })
            .transpose()?;
        let draft = Draft {
            id: draft_id,
            project_id: input.project_id,
            source,
            rule: RuleVersion {
                id: rule.id.clone(),
                version: rule.revision,
            },
            skill,
            list_id: input.list_id,
            base_tasks,
            tasks: vec![],
            applied: false,
        };
        sqlx::query("INSERT INTO drafts (id,project_id,data) VALUES (?,?,?)")
            .bind(&draft.id)
            .bind(&draft.project_id)
            .bind(encode(&draft)?)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok((draft, text, rule))
    }

    pub(crate) async fn ready_drafts(&self, project: &str) -> Result<Vec<DraftSummary>> {
        sqlx::query_scalar(
            "SELECT data FROM drafts WHERE project_id=? AND applied=0 \
             AND json_array_length(data, '$.tasks') > 0 ORDER BY rowid DESC",
        )
        .bind(project)
        .fetch_all(&self.db)
        .await?
        .into_iter()
        .map(decode)
        .collect()
    }

    pub(crate) async fn delete_draft(&self, id: &str) -> Result<()> {
        let result = sqlx::query(
            "DELETE FROM drafts WHERE id=? AND applied=0 \
             AND json_array_length(data, '$.tasks') > 0",
        )
        .bind(id)
        .execute(&self.db)
        .await?;
        ensure!(result.rows_affected() == 1, "此草稿已不在待确认状态");
        Ok(())
    }

    async fn draft_in(conn: &mut SqliteConnection, id: &str) -> Result<Draft> {
        let (applied, data): (bool, String) =
            sqlx::query_as("SELECT applied,data FROM drafts WHERE id=?")
                .bind(id)
                .fetch_optional(conn)
                .await?
                .context("规划草稿不存在")?;
        let mut draft: Draft = decode(data)?;
        draft.applied = applied;
        Ok(draft)
    }

    async fn ensure_current(
        &self,
        conn: &mut SqliteConnection,
        project: &Project,
        draft: &Draft,
    ) -> Result<Vec<Record>> {
        ensure!(!draft.applied, "此草稿已应用");
        let (source, _) = self.read_source(project, &draft.source)?;
        ensure!(source == draft.source, "需求资料已变化，请重新生成草稿");
        let rule = Self::record_in(conn, "rule", &draft.project_id, &draft.rule.id, None).await?;
        ensure!(
            rule.revision == draft.rule.version,
            "拆分规则版本已变化，请重新生成草稿"
        );
        let records = Self::records_in(conn, &draft.project_id).await?;
        let current: Vec<_> = records
            .iter()
            .filter(|record| record.details.kind() == "task")
            .map(|record| (record.id.clone(), record.revision))
            .collect();
        ensure!(
            current == draft.base_tasks,
            "任务版本已变化，请重新生成草稿"
        );
        Ok(records)
    }

    pub async fn preview(&self, id: &str, proposed: Option<Vec<ProposedTask>>) -> Result<Value> {
        let mut tx = self.write().await?;
        let mut draft = Self::draft_in(&mut tx, id).await?;
        let project = Self::project_in(&mut tx, &draft.project_id).await?;
        let records = self.ensure_current(&mut tx, &project, &draft).await?;
        if let Some(proposed) = proposed {
            ensure!(!proposed.is_empty(), "草稿至少需要一条任务");
            let mut keys = HashMap::new();
            let mut assigned = HashSet::new();
            let rule = Self::record_in(
                &mut tx,
                "rule",
                &draft.project_id,
                &draft.rule.id,
                Some(draft.rule.version),
            )
            .await?;
            let Details::Rule {
                require_verification,
                ..
            } = rule.details
            else {
                unreachable!()
            };
            for task in &proposed {
                ensure!(
                    valid_id(&task.key) && !keys.contains_key(&task.key),
                    "草稿任务标识无效或重复 {}",
                    task.key
                );
                let target = if let Some(existing) = &task.existing_id {
                    ensure!(records.iter().any(|record| record.id == *existing && matches!(&record.details, Details::Task { list_id, .. } if list_id == &draft.list_id)),
                        "现有任务 {existing} 不在该清单");
                    existing.clone()
                } else {
                    super::id("T")
                };
                ensure!(assigned.insert(target.clone()), "同一任务在草稿中出现多次");
                keys.insert(task.key.clone(), target);
            }
            let mut changes = Vec::new();
            for (index, task) in proposed.into_iter().enumerate() {
                let task_id = keys[&task.key].clone();
                let existing = records.iter().find(|record| record.id == task_id);
                let parent_id = task
                    .parent
                    .as_ref()
                    .map(|parent| {
                        keys.get(parent)
                            .cloned()
                            .or_else(|| {
                                records
                                    .iter()
                                    .find(|record| {
                                        record.id == *parent && record.details.kind() == "task"
                                    })
                                    .map(|record| record.id.clone())
                            })
                            .with_context(|| format!("草稿父任务 {parent} 不存在"))
                    })
                    .transpose()?;
                let position = existing
                    .and_then(|record| match record.details {
                        Details::Task { position, .. } => Some(position),
                        _ => None,
                    })
                    .unwrap_or(index as i64);
                let record = Record {
                    id: task_id,
                    project_id: draft.project_id.clone(),
                    revision: existing.map_or(0, |record| record.revision),
                    title: task.title,
                    sections: vec![task.goal, task.scope, task.verification],
                    details: Details::Task {
                        list_id: draft.list_id.clone(),
                        parent_id,
                        position,
                        sources: vec![draft.source.clone()],
                        rule: Some(draft.rule.clone()),
                        acceptance: task.acceptance,
                    },
                };
                changes.push(record);
            }
            let mut combined = records.clone();
            combined.retain(|old| !assigned.contains(&old.id));
            combined.extend(changes.clone());
            for record in &changes {
                if let Details::Task { acceptance, .. } = &record.details
                    && require_verification && !combined.iter().any(|row| matches!(&row.details, Details::Task{parent_id:Some(parent),..} if parent == &record.id)) {
                    ensure!(!acceptance.is_empty() && acceptance.iter().all(|item| item.method == Method::Manual || !item.command.is_empty() || item.feature_id.is_some()),
                        "规则要求叶子任务 {} 声明验证方式", record.title);
                }
            }
            let versions: Vec<(String, i64)> = sqlx::query_as(
                "SELECT id,revision FROM records WHERE project_id=? AND kind='rule'",
            )
            .bind(&draft.project_id)
            .fetch_all(&mut *tx)
            .await?;
            Self::validate_records(Path::new(&project.root), &combined, &versions)?;
            draft.tasks = changes;
            sqlx::query("UPDATE drafts SET data=? WHERE id=?")
                .bind(encode(&draft)?)
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        let overlaps: Vec<_> = draft.tasks.iter().flat_map(|proposal| records.iter()
            .filter(|old| old.details.kind()=="task" && old.id != proposal.id && old.title.trim() == proposal.title.trim())
            .map(move |old| json!({"proposed_id":proposal.id,"existing_id":old.id,"title":old.title}))).collect();
        let updates: Vec<_> = draft
            .tasks
            .iter()
            .filter(|task| task.revision > 0)
            .filter_map(|task| {
                records
                    .iter()
                    .find(|old| old.id == task.id)
                    .map(|old| json!({"before":old,"after":task}))
            })
            .collect();
        tx.commit().await?;
        Ok(json!({"draft":draft,"overlaps":overlaps,"updates":updates}))
    }

    pub async fn apply(&self, id: &str) -> Result<Vec<Record>> {
        let mut tx = self.write().await?;
        let draft = Self::draft_in(&mut tx, id).await?;
        let project = Self::project_in(&mut tx, &draft.project_id).await?;
        self.ensure_current(&mut tx, &project, &draft).await?;
        ensure!(!draft.tasks.is_empty(), "请预览草稿后应用");
        let saved = self.save_batch(&mut tx, &project, draft.tasks).await?;
        sqlx::query("UPDATE drafts SET applied=1 WHERE id=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(saved)
    }

    pub async fn generate(&self, input: DraftInput, stop: &CancellationToken) -> Result<Value> {
        let (draft, text, rule) = self.prepare(input).await?;
        let records = self.records(&draft.project_id).await?;
        let tasks: Vec<_> = records.iter().filter(|record| matches!(&record.details, Details::Task { list_id, .. } if list_id == &draft.list_id)).collect();
        let prompt = format!(
            "将需求拆分为结构化任务草稿。根据规则编写，使用用户需求的语言。只返回 schema 要求的内容。更新时给出确切的 existing_id。parent 是同草稿 key 或现有任务 ID。验收项需按任务赋唯一 ID。人工验收的 command 和 required_evidence 使用空数组。自动检查的 command 是命令参数数组，证据只可使用 test_report、screenshot 或 video。未使用的可选关系置 null。\n规则：{}\n需求：{}\n清单中的任务：{}",
            encode(&rule)?,
            text,
            encode(&tasks)?
        );
        let acceptance = json!({"type":"object","additionalProperties":false,
            "properties":{"id":{"type":"string"},"method":{"type":"string","enum":["manual","automated"]},"expected":{"type":"string"},
                "command":{"type":"array","items":{"type":"string"}},"feature_id":{"type":["string","null"]},"required_evidence":{"type":"array","items":{"type":"string","enum":["test_report","screenshot","video"]}}},
            "required":["id","method","expected","command","feature_id","required_evidence"]});
        let schema = json!({"type":"object","additionalProperties":false,"required":["tasks"],"properties":{"tasks":{"type":"array","items":{
            "type":"object","additionalProperties":false,"required":["key","existing_id","parent","title","goal","scope","verification","acceptance"],
            "properties":{"key":{"type":"string"},"existing_id":{"type":["string","null"]},"parent":{"type":["string","null"]},"title":{"type":"string"},
                "goal":{"type":"string"},"scope":{"type":"string"},"verification":{"type":"string"},"acceptance":{"type":"array","items":acceptance}}
        }}}});
        let directory = tempfile::tempdir_in(&self.home)?;
        let result = codex::plan(
            self,
            &draft.id,
            directory.path(),
            &prompt,
            draft.skill.as_ref(),
            schema,
            stop,
        )
        .await?;
        let mut result: Value =
            serde_json::from_str(&result).context("Codex 未返回有效规划草稿")?;
        self.preview(
            &draft.id,
            Some(serde_json::from_value(result["tasks"].take())?),
        )
        .await
    }
}
