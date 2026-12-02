use task_flow_core::{Core, Operation, model::*};
use tokio_util::sync::CancellationToken;

#[tokio::test]
async fn deleting_project_unregisters_records_and_keeps_repository() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let core = Core::open(dir.path().join("state")).await?;
    let project = core.demo_project().await?;
    let root = std::path::PathBuf::from(&project.root);
    core.dispatch(
        Operation::ProjectDelete {
            project_id: project.record.id.clone(),
        },
        &CancellationToken::new(),
    )
    .await?;
    assert!(core.projects().await?.is_empty());
    assert!(core.project(&project.record.id).await.is_err());
    assert!(core.workspace(&project.record.id).await.is_err());
    assert!(root.join("README.md").is_file());
    assert!(root.join(".task-flow").is_dir());
    let again = core.register_project(&root, None).await?;
    assert_ne!(again.record.id, project.record.id);
    assert_eq!(again.record.revision, 1);
    Ok(())
}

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
        run_id: run.id.clone(),
        candidate: run.candidate.clone(),
        run_revision: run.revision,
        reviewer: "测试审核者".into(),
        decision: Decision::Approved,
        note: String::new(),
        manual: vec![],
    };
    assert!(core.review(approval.clone()).await.is_err());
    approval.manual.push("AC-002".into());
    let path = state.join(&run.checks[0].evidence[0].path);
    let original = std::fs::read(&path)?;
    std::fs::write(&path, b"incorrect evidence")?;
    assert!(core.review(approval.clone()).await.is_err());
    std::fs::write(path, original)?;
    core.review(approval).await?;
    let second = core
        .enqueue(RunInput {
            request_id: Some("retry".into()),
            ..request
        })
        .await?;
    assert_ne!(first.id, second.id);
    core.flush_exports().await?;
    drop(core);
    let reopened = Core::open(state).await?;
    assert!(reopened.run_detail(&first.id).await?.review.is_some());
    assert!(
        std::path::Path::new(&project.root)
            .join(format!(".task-flow/runs/{}/review.md", first.id))
            .is_file()
    );
    Ok(())
}

#[tokio::test]
async fn archive_restores_candidate_evidence_and_review_in_another_data_directory()
-> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let sender = Core::open(dir.path().join("origin")).await?;
    let project = sender.demo_project().await?;
    let task = sender
        .workspace(&project.record.id)
        .await?
        .records
        .into_iter()
        .find(|record| record.details.kind() == "task")
        .unwrap();
    let run = sender
        .enqueue(RunInput {
            project_id: project.record.id.clone(),
            task_id: task.id,
            request_id: None,
            skill_path: None,
            fixture: true,
        })
        .await?;
    sender.work_once(&CancellationToken::new()).await?;
    let detail = sender.run_detail(&run.id).await?;
    sender
        .review(ReviewInput {
            run_id: run.id.clone(),
            run_revision: detail.run.revision,
            candidate: detail.run.candidate.clone(),
            reviewer: "Archive reviewer".into(),
            decision: Decision::Approved,
            note: "Evidence checked".into(),
            manual: vec!["AC-002".into()],
        })
        .await?;
    sender.flush_exports().await?;
    assert!(sender.lint(&project.record.id).await?.is_empty());
    let with_evidence = dir.path().join("with-evidence.zip");
    let records_only = dir.path().join("records-only.zip");
    sender
        .archive(&project.record.id, &with_evidence, true)
        .await?;
    sender
        .archive(&project.record.id, &records_only, false)
        .await?;
    for (index, path) in [with_evidence, records_only].iter().enumerate() {
        let checkout = dir.path().join(format!("checkout-{index}"));
        let command = std::process::Command::new("git")
            .args(["clone", "--quiet", &project.root])
            .arg(&checkout)
            .status()?;
        assert!(command.success());
        let receiver = Core::open(dir.path().join(format!("receiver-{index}"))).await?;
        let registered = receiver.register_project(&checkout, None).await?;
        assert_eq!(receiver.restore(&registered.record.id, path).await?, 1);
        let restored = receiver.run_detail(&run.id).await?;
        assert_eq!(restored.run.candidate, detail.run.candidate);
        assert!(restored.review.is_some());
        if index == 0 {
            assert!(restored.diff.contains("task-flow-delivery.txt"));
            assert!(restored.evidence_errors.is_empty());
        } else {
            assert!(!restored.evidence_errors.is_empty());
        }
    }
    Ok(())
}
