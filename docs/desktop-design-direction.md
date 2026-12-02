# Desktop design direction

The final design phase brings Arc's native desktop workspace to a commercial product standard. Arc's primary navigation is the work item, with a persistent link to its projects, sessions, decisions, and review evidence. Validate the design in the native Rust application after the functional milestones.

## Desktop workflow references

| Reference | Arc workflow to prototype |
| --- | --- |
| [Cursor](https://cursor.com/changelog/3-0) | Switch between agent sessions and files with tabs. Restore the selected tab, pane and focus when returning to a work item. |
| [Codex desktop](https://openai.com/index/introducing-the-codex-app/) | Move from a run to its diff and back to the same point in the run. Make the reviewed revision visible. |
| [Claude Code desktop](https://claude.com/resources/articles/claude-code-desktop-redesign) | Find active and recent sessions, see which need input, and keep the active conversation visible while inspecting its output. |
| [Orca](https://github.com/stablyai/orca/blob/main/docs/site/content/docs/terminal.mdx) | Keep agent identity and state visible on terminal tabs. Use split panes and reuse existing tabs when jumping to a file. |

Prototype the journey from Home to a work item, through a running session and any approval, into a diff and verification, and back. Use an Arc-specific layout, labels, typography, and interaction system. Derive shared native controls from the existing [component inventory](component-inventory.md) and shadcn/ui reference patterns.

## Affect UI agent component inventory

The public catalog listed 30 routes beginning with `agent-` on 2026-12-01. Use the public demos to document states, interactions, and motion, then implement original native Rust components using Arc's design tokens and observed provider data. Review the upstream license before reusing licensed source or assets. [Public catalog](https://www.affectui.com/components)

| Priority | Native Arc use | References |
| --- | --- | --- |
| First | Run graph with branch expansion and synchronized details | [Agent Tree](https://www.affectui.com/components/agent-tree), [Agent Crew](https://www.affectui.com/components/agent-crew), [Agent Graph](https://www.affectui.com/components/agent-graph) |
| First | Attention queue with decisions and findings | [Agent Inbox](https://www.affectui.com/components/agent-inbox), [Agent Findings](https://www.affectui.com/components/agent-findings), [Agent Queue](https://www.affectui.com/components/agent-queue), [Agent Recap](https://www.affectui.com/components/agent-recap) |
| First | Trace and handoffs, with expandable details for steps, tools and attempts | [Agent Trail](https://www.affectui.com/components/agent-trail), [Agent Handoff](https://www.affectui.com/components/agent-handoff), [Agent Lanes](https://www.affectui.com/components/agent-lanes), [Agent Monitor](https://www.affectui.com/components/agent-monitor), [Agent Sequence](https://www.affectui.com/components/agent-sequence), [Agent Loop](https://www.affectui.com/components/agent-loop) |
| Next | Execution plan, run details, review provenance and activity | [Agent Plan](https://www.affectui.com/components/agent-plan), [Agent Workbench](https://www.affectui.com/components/agent-workbench), [Agent Ledger](https://www.affectui.com/components/agent-ledger), [Agent Checkpoints](https://www.affectui.com/components/agent-checkpoints), [Agent Finder](https://www.affectui.com/components/agent-finder), [Agent Fleet](https://www.affectui.com/components/agent-fleet) |
| Evaluate against actual data and workflows | Timing, debugging and coordination views | [Agent Cursors](https://www.affectui.com/components/agent-cursors), [Agent Flame Graph](https://www.affectui.com/components/agent-flame-graph), [Agent Issue Stack](https://www.affectui.com/components/agent-issue-stack), [Agent Metro Map](https://www.affectui.com/components/agent-metro-map), [Agent Org Chart](https://www.affectui.com/components/agent-org-chart), [Agent Overlap Map](https://www.affectui.com/components/agent-overlap-map), [Agent Router](https://www.affectui.com/components/agent-router), [Agent State Machine](https://www.affectui.com/components/agent-state-machine), [Agent Steering](https://www.affectui.com/components/agent-steering), [Agent Time Split](https://www.affectui.com/components/agent-time-split), [Agent Timing](https://www.affectui.com/components/agent-timing) |

In the agent tree, give each node a stable position during status updates. Support selection and branch expansion from the keyboard, along with an equivalent list for compact windows and assistive technology. Show the recorded role, current step and state. Present model, usage and context limits when reported. Link a selected node to the corresponding event, handoff, approval or diff.

The initial Firefox inspection of Agent Tree confirmed a rendered public demo with explicit branch-fold buttons and a reset control. Use those behaviors to define the Arc component's expanded and collapsed states and focus restoration. Audit the remaining demos and their transitions during the design phase.

## Design and motion verification

- Use Impeccable and its scripts for visual hierarchy and flow review. Use UI/UX Pro Max to cross-check desktop interaction, focus, density, and reduced motion.
- Use Emil Kowalski's `emil-design-eng`, `find-animation-opportunities`, `animate`, and `review-animations` for motion selection, implementation, and audit. Use motion to communicate state changes and spatial relationships. Ensure transitions can be interrupted and provide a reduced-motion mode with equivalent status feedback. [Motion skills](https://github.com/emilkowalski/skills)
- Use the existing accessibility and typography skills to review keyboard navigation, focus restoration, screen-reader announcements, contrast, truncation, and scaling.
- Inspect public demos in a real browser before implementing each prioritized component. Record the observed interaction, its keyboard equivalent, its reduced-motion behavior where available, and Arc's own acceptance criteria.
- Verify the packaged Arc workspace at minimum and regular window sizes on Linux. Apply the same acceptance to macOS during the later port. Cover normal use, empty data, retries, pending approvals, and background updates while the user is typing. Apply the [desktop performance requirements](contexto.md#desktop-performance-requirements).
