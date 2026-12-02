# Arc agent automation

Arc's `.codex/agents` profiles provide architecture, defensive security, Rust, native desktop, GitHub delivery, product design, agentic interfaces, and independent verification. Each profile includes primary references and returns evidence to its parent. The parent assigns scope, resolves conflicting findings, and integrates only within granted authority.

| Event | Behavior |
| --- | --- |
| SessionStart | Load the repository workflow and Linux delivery context. |
| SubagentStart | Remind each specialist to keep its scope and report evidence. |
| PreToolUse | Block straightforward explicit Git pushes to Arc's integration branches. |
| PostToolUse | Remind the parent to verify edits and call the relevant specialist. |
| Stop | Run a bounded whitespace check and report problems before integration. |

Codex loads project hooks in a trusted workspace and may request approval of the hook configuration. The command hook currently assumes Git and `/usr/bin/python3` on Linux. It does not record transcripts or tool output. The push check is a guardrail for common shell commands. Repository branch protection remains the enforcement boundary. [Codex hooks](https://learn.chatgpt.com/docs/hooks) · [Codex subagents](https://learn.chatgpt.com/docs/agent-configuration/subagents)

## PR monitoring and integration

The Arc PR watch workflow reports current checks for open PRs targeting `develop`. It runs after the named CI workflows complete and on an hourly schedule. Findings appear in the GitHub Actions job summary and failed or cancelled checks are annotated. It reads PR metadata from GitHub without checking out or executing contribution code. GitHub runs scheduled and workflow-run triggers from the default branch once the workflow is present there.

During an active Codex session, the delivery specialist can review the diff, inspect CI details, and merge authorized PRs with the expected head SHA. For unattended merges, use GitHub's native auto-merge on reviewed PRs where the repository has it enabled and required checks and reviews are configured. The watcher has read-only permissions. Release promotion continues to follow AGENTS.md. [GitHub auto-merge](https://docs.github.com/en/pull-requests/how-tos/merge-and-close-pull-requests/automatically-merging-a-pull-request)
