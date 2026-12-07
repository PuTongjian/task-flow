use task_flow_core::{Core, Operation, model::*};
use tokio_util::sync::CancellationToken;

#[tokio::test]
async fn external_agent_submits_unstaged_changes_from_the_active_branch() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let state = dir.path().join("state with spaces");
    let core = Core::open(&state).await?;
    let project = core.demo_project().await?;
    let project_id = &project.record.id;
    let mut task = core
        .records(project_id)
        .await?
        .into_iter()
        .find(|item| item.details.kind() == "task")
        .unwrap();
    let Details::Task { acceptance, .. } = &mut task.details else {
        unreachable!()
    };
    let check = acceptance
        .iter_mut()
        .find(|item| item.method == Method::Automated)
        .unwrap();
    check.command = vec![
        "git".into(),
        "symbolic-ref".into(),
        "--short".into(),
        "HEAD".into(),
    ];
    let task = core.save(task).await?;
    let start = |revision, request: &str| Operation::RunStart {
        input: RunInput {
            project_id: project_id.clone(),
            task_id: task.id.clone(),
            request_id: Some(request.into()),
            skill_path: None,
            fixture: false,
        },
        task_revision: revision,
    };
    let root = std::path::Path::new(&project.root);
    let git = |args: &[&str]| -> anyhow::Result<String> {
        let output = std::process::Command::new("git")
            .current_dir(root)
            .args(args)
            .output()?;
        anyhow::ensure!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(String::from_utf8(output.stdout)?)
    };
    let baseline = git(&["rev-parse", "HEAD"])?;
    let worktrees = git(&["worktree", "list", "--porcelain"])?;
    std::fs::write(root.join("already-staged.txt"), "existing staged change\n")?;
    git(&["add", "already-staged.txt"])?;
    std::fs::write(root.join("already-here.txt"), "existing untracked change\n")?;
    let index = git(&["ls-files", "--stage"])?;
    let stop = CancellationToken::new();
    assert!(
        core.dispatch(start(task.revision - 1, "old"), &stop)
            .await
            .is_err()
    );
    let started = core.dispatch(start(task.revision, "first"), &stop).await?;
    assert_eq!(
        core.dispatch(start(task.revision, "first"), &stop).await?,
        started
    );
    let id = started["run"]["id"].as_str().unwrap();
    assert_eq!(
        std::path::Path::new(started["working_directory"].as_str().unwrap()).canonicalize()?,
        root.canonicalize()?
    );
    assert!(started.get("worktree").is_none());
    assert_eq!(started["run"]["workspace"]["branch"], "refs/heads/main");
    let desktop = Core::open(&state).await?;
    assert!(!desktop.work_once(&stop).await?);
    assert_eq!(
        desktop.workspace(project_id).await?.runs[0].phase,
        Phase::Executing
    );
    assert!(
        core.dispatch(start(task.revision, "parallel"), &stop)
            .await
            .is_err()
    );

    let submit = |id: &str| Operation::RunSubmit {
        run_id: id.into(),
        summary: "已交付外部变更".into(),
    };
    std::fs::write(root.join("external.txt"), "external delivery\n")?;
    git(&["switch", "-c", "other"])?;
    assert!(core.dispatch(submit(id), &stop).await.is_err());
    git(&["switch", "main"])?;
    git(&["add", "external.txt"])?;
    assert!(core.dispatch(submit(id), &stop).await.is_err());
    git(&["restore", "--staged", "--", "external.txt"])?;
    let submitted = core.dispatch(submit(id), &stop).await?;
    assert_eq!(submitted["phase"], "queued");
    assert_eq!(core.dispatch(submit(id), &stop).await?, submitted);
    assert!(
        core.dispatch(start(task.revision, "pending-verification"), &stop)
            .await
            .is_err()
    );
    assert!(desktop.work_once(&stop).await?);
    let detail = desktop.run_detail(id).await?;
    assert_eq!(detail.run.phase, Phase::AwaitingReview);
    assert_eq!(
        detail.run.candidate.as_deref(),
        submitted["candidate"].as_str()
    );
    assert!(detail.diff.contains("+external delivery"));
    assert!(!detail.diff.contains("already-staged.txt"));
    assert!(!detail.diff.contains("already-here.txt"));
    assert_eq!(detail.run.checks[0].summary.trim(), "main");
    assert_eq!(
        std::fs::read_to_string(root.join("external.txt"))?,
        "external delivery\n"
    );
    assert_eq!(git(&["rev-parse", "HEAD"])?, baseline);
    assert_eq!(git(&["ls-files", "--stage"])?, index);
    assert_eq!(git(&["worktree", "list", "--porcelain"])?, worktrees);
    assert!(detail.review.is_none());

    let next = core.dispatch(start(task.revision, "second"), &stop).await?;
    let failed_id = next["run"]["id"].as_str().unwrap();
    let recorded = core
        .dispatch(
            Operation::RunFail {
                run_id: failed_id.into(),
                summary: "缺少本地依赖".into(),
            },
            &stop,
        )
        .await?;
    assert_eq!(recorded["phase"], "failed");
    assert_eq!(
        desktop.run_detail(failed_id).await?.run.summary,
        "缺少本地依赖"
    );
    let rerun = core.dispatch(start(task.revision, "rerun"), &stop).await?;
    let id = rerun["run"]["id"].as_str().unwrap();
    std::fs::write(root.join("external.txt"), "candidate version\n")?;
    core.dispatch(submit(id), &stop).await?;
    std::fs::write(root.join("external.txt"), "later edit\n")?;
    assert!(desktop.work_once(&stop).await?);
    let detail = desktop.run_detail(id).await?;
    assert_eq!(detail.run.phase, Phase::Failed);
    assert!(detail.run.summary.contains("工作区已偏离交付时的快照"));
    assert!(detail.diff.contains("+candidate version"));
    assert!(detail.run.checks.is_empty());
    assert_eq!(
        std::fs::read_to_string(root.join("external.txt"))?,
        "later edit\n"
    );
    Ok(())
}

#[tokio::test]
async fn workspace_lists_persisted_drafts_until_applied_or_deleted() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let state = dir.path().join("state");
    let desktop = Core::open(&state).await?;
    let project = desktop.demo_project().await?;
    let project_id = &project.record.id;
    let rule = desktop
        .save(Record {
            id: String::new(),
            project_id: project_id.clone(),
            revision: 0,
            title: "页面拆分".into(),
            sections: vec![],
            details: Details::Rule {
                granularity: "一页一个任务".into(),
                require_source: true,
                require_verification: true,
                planning_skill: None,
            },
        })
        .await?;
    let workspace = desktop.workspace(project_id).await?;
    let initial_records = workspace.records.len();
    let list_id = workspace
        .records
        .iter()
        .find(|row| row.details.kind() == "list")
        .unwrap()
        .id
        .clone();
    let cli = Core::open(&state).await?;
    let input = DraftInput {
        project_id: project_id.clone(),
        rule_id: rule.id.clone(),
        list_id: list_id.clone(),
        source: Source {
            path: "requirements.md".into(),
            heading: Some("人工审核".into()),
            sha256: None,
        },
    };
    let (draft, _, _) = cli.prepare(input.clone()).await?;
    assert!(desktop.workspace(project_id).await?.drafts.is_empty());
    let stop = CancellationToken::new();
    let proposal = serde_json::json!([{
        "key": "example",
        "title": "草稿任务",
        "goal": "完成示例",
        "scope": "README.md",
        "verification": "人工复查",
        "acceptance": [{"id": "AC-001", "method": "manual", "expected": "可复查"}]
    }]);
    cli.dispatch(
        serde_json::from_value(serde_json::json!({
            "op": "plan_preview",
            "args": {"draft_id": &draft.id, "tasks": &proposal}
        }))?,
        &stop,
    )
    .await?;

    let workspace = desktop.workspace(project_id).await?;
    assert_eq!(workspace.records.len(), initial_records);
    assert_eq!(workspace.drafts.len(), 1);
    let summary = &workspace.drafts[0];
    assert_eq!(summary.id, draft.id);
    assert_eq!(summary.source, draft.source);
    assert_eq!(summary.rule.id, rule.id);
    assert_eq!(summary.list_id, list_id);
    let preview = desktop
        .dispatch(
            Operation::PlanPreview {
                draft_id: summary.id.clone(),
                tasks: None,
            },
            &stop,
        )
        .await?;
    assert_eq!(preview["draft"]["tasks"][0]["title"], "草稿任务");

    let (discarded, _, _) = cli.prepare(input).await?;
    assert!(
        desktop
            .dispatch(
                Operation::PlanDelete {
                    draft_id: discarded.id.clone(),
                },
                &stop,
            )
            .await
            .is_err()
    );
    cli.preview(&discarded.id, Some(serde_json::from_value(proposal)?))
        .await?;
    desktop
        .dispatch(
            Operation::PlanApply {
                draft_id: summary.id.clone(),
            },
            &stop,
        )
        .await?;
    assert!(
        desktop
            .dispatch(Operation::PlanDelete { draft_id: draft.id }, &stop)
            .await
            .is_err()
    );
    let workspace = desktop.workspace(project_id).await?;
    assert_eq!(workspace.drafts.len(), 1);
    assert_eq!(workspace.drafts[0].id, discarded.id);
    assert!(desktop.preview(&discarded.id, None).await.is_err());
    desktop
        .dispatch(
            serde_json::from_value(serde_json::json!({
                "op": "plan_delete",
                "args": {"draft_id": &discarded.id}
            }))?,
            &stop,
        )
        .await?;

    let reopened = Core::open(&state).await?;
    let workspace = reopened.workspace(project_id).await?;
    assert!(workspace.drafts.is_empty());
    assert_eq!(
        reopened.apply(&discarded.id).await.unwrap_err().to_string(),
        "规划草稿不存在"
    );
    assert_eq!(workspace.records.len(), initial_records + 1);
    assert!(workspace.records.iter().any(|row| row.title == "草稿任务"));
    Ok(())
}

#[tokio::test]
async fn deleting_project_unregisters_records_and_keeps_repository() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let state = dir.path().join("state");
    let core = Core::open(&state).await?;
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
    assert!(!root.join(".task-flow").exists());
    assert!(
        state
            .join("projects")
            .join(&project.record.id)
            .join(".task-flow")
            .is_dir()
    );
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
    let reopened = Core::open(&state).await?;
    assert!(reopened.run_detail(&first.id).await?.review.is_some());
    assert!(
        state
            .join("projects")
            .join(&project.record.id)
            .join(format!(".task-flow/runs/{}/review.md", first.id))
            .is_file()
    );
    Ok(())
}

#[tokio::test]
async fn migrates_legacy_markdown_and_keeps_external_conflict() -> anyhow::Result<()> {
    use std::{fs, path::Path};

    let dir = tempfile::tempdir()?;
    let state = dir.path().join("state");
    let core = Core::open(&state).await?;
    let project = core.demo_project().await?;
    let id = &project.record.id;
    let storage = state.join("projects").join(id);
    let legacy = Path::new(&project.root).join(".task-flow");
    fs::rename(storage.join(".task-flow"), &legacy)?;
    fs::remove_file(storage.join(".legacy-documents-migrated"))?;

    let path = ".task-flow/project.md";
    let legacy_project = Path::new(&project.root).join(path);
    let external = fs::read_to_string(&legacy_project)? + "\n外部修改\n";
    fs::write(&legacy_project, &external)?;
    let central_project = storage.join(path);

    let mut updated = project.record.clone();
    updated.sections = vec!["应用修改".into()];
    core.save(updated).await?;
    core.flush_exports().await?;

    assert_eq!(fs::read_to_string(&central_project)?, external);
    let conflict = core.document_conflict(id, path).await?;
    assert_eq!(conflict["external"], external);
    assert!(conflict["app"].as_str().unwrap().contains("应用修改"));
    assert!(
        core.lint(id)
            .await?
            .iter()
            .any(|entry| entry.rule_id == "TF007")
    );
    core.resolve_document(
        id,
        path,
        conflict["app_hash"].as_str().unwrap(),
        conflict["external_hash"].as_str(),
        false,
    )
    .await?;
    assert!(fs::read_to_string(central_project)?.contains("应用修改"));
    assert_eq!(fs::read_to_string(legacy_project)?, external);
    assert!(core.lint(id).await?.is_empty());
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
