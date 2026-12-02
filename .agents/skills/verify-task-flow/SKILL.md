---
name: verify-task-flow
description: Verify Task Flow task execution, review, persistence, or MCP changes through the corresponding entry point.
---

Run pnpm check, pnpm test and pnpm verify from the repository root. The verifier starts a temporary fixture and exercises MCP without touching the regular data directory.

For the desktop flow, set TASK_FLOW_DATA_DIR to a fresh absolute directory and launch pnpm dev. Create the demo project. Open its leaf task and choose 演示运行. Confirm the candidate diff includes task-flow-delivery.txt and the evidence output matches the same Run ID. In 审核收件箱 confirm the automated evidence, mark the manual item, enter a reviewer, and approve. Rerun, then include reviewed results in the inbox and confirm the two distinct Run IDs and original decision. Close the window to exercise the tray, reopen from the tray, and quit from the tray. Restart with the same directory to verify persistence.

For a signed-in Codex test, use a disposable Git project and an explicit Skill only used by the test project. Choose that Skill, queue a real Run, verify the recorded Skill digest and candidate diff, and confirm the declared checks operate on that candidate. Keep the Run ID, check output, and candidate reference together. Use the Task Flow desktop to explicitly approve any candidate.
