use task_flow_core::{Core, model::*};
use tokio_util::sync::CancellationToken;

#[tokio::test]
async fn approval_checks_evidence_and_retry_preserves_history() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let state = dir.path().join("state");
    let core = Core::open(&state).await?;
    let project = core.demo_project().await?;
    let workspace = core.workspace(&project.record.id).await?;
    let task = workspace.records.iter().find(|item| {
        matches!(&item.details, Details::Task { acceptance, .. } if acceptance.iter().any(|item| item.method == Method::Manual))
    }).unwrap();
    let request = RunInput {
        project_id: project.record.id.clone(),
        task_id: task.id.clone(),
        request_id: Some("same-request".into()),
        fixture: true,
        skill_path: None,
    };
    let first = core.enqueue(request.clone()).await?;
    assert_eq!(core.enqueue(request.clone()).await?.id, first.id);
    core.work_once(&CancellationToken::new()).await?;
    let run = core.run_detail(&first.id).await?.run;
    assert_eq!(run.phase, Phase::AwaitingReview);
    let mut approval = ReviewInput {
        run_id: run.id.clone(), candidate: run.candidate.clone(), run_revision: run.revision,
        reviewer: "测试审核者".into(), decision: Decision::Approved, note: String::new(), manual: vec![],
    };
    assert!(core.review(approval.clone()).await.is_err());
    approval.manual.push("AC-002".into());
    let path = state.join(&run.checks[0].evidence[0].path);
    let original = std::fs::read(&path)?;
    std::fs::write(&path, b"incorrect evidence")?;
    assert!(core.review(approval.clone()).await.is_err());
    std::fs::write(path, original)?;
    core.review(approval).await?;
    let second = core.enqueue(RunInput { request_id: Some("retry".into()), ..request }).await?;
    assert_ne!(first.id, second.id);
    core.flush_exports().await?;
    drop(core);
    let reopened = Core::open(state).await?;
    assert!(reopened.run_detail(&first.id).await?.review.is_some());
    assert!(std::path::Path::new(&project.root).join(format!(".task-flow/runs/{}/review.md", first.id)).is_file());
    Ok(())
}
