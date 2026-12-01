---
name: task-flow
description: Maintain a local Task Flow project, plan requirements into tasks, enqueue leaf tasks with explicit Skills, or inspect verification evidence and reviews.
---

Use the Task Flow MCP tools. Resolve the project with project_list or register its local Git root with project_register. Read the project and its indexed documents before editing. To maintain a record, get its complete current representation and send its current revision with the update. For new records, use an empty ID and revision zero.

For requirement planning, pick a rule and list from the project, then call plan_prepare with the requirement path and optional heading. Use the returned requirement text, rule, and existing tasks to prepare a structured draft. Each proposed task includes a local key, optional existing_id, optional parent key or task ID, title, goal, scope, verification and acceptance. Call plan_preview and show the user the new tasks, changes and overlaps. Apply the exact draft ID after the user explicitly confirms it. Regenerate if the service reports stale input.

For execution, pick a leaf task and the requested SKILL.md path. Provide a stable request_id when enqueueing. Retry that same request ID after transient failures. Use a fresh request ID for an intentional rerun. Use run_get to report the current stage, candidate and evidence. Human reviewers record their decisions in the Task Flow desktop app.
