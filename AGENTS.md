# Working on Arc

- Use English for branch names, commit titles, pull requests, and project documentation.
- Start each feature from the current `develop` branch. Use one `feature/<short-description>` branch per feature and open a pull request back to `develop`.
- Use separate `fix/<short-description>` and `docs/<short-description>` branches from `develop` for standalone fixes and documentation.
- Write commit titles as `type(scope): imperative description`. Use Conventional Commit types such as `feat`, `fix`, `docs`, `test`, `refactor`, `perf`, and `ci`. Use a concrete scope, for example `feat(workspace): associate repositories with work items`.
- Keep commits focused on one reviewable change. Link the issue or work item in the pull request and record the checks run, their results, and any pending verification.
- Integrate through pull requests. Preserve individual feature commits and avoid direct pushes to `develop` or `master`.
- When a version is ready, open a release pull request from `develop` to `master`. Include the version, release notes, and verification results. Tag the merge after the release is approved and integrated.

## Specialist review

- Use the scoped Codex roles under [.codex/agents](.codex/agents) for specialist work. Delegate architecture and defensive security review for changes to process, credential or isolation boundaries. Delegate verification independently of implementation when acceptance is consequential.
- Use the GitHub delivery specialist for PR review and CI follow-up. Integrate only reviewed changes with the checks required by this repository. Linux is the product acceptance platform and macOS CI remains deferred during Linux delivery.
- See [agent automation](docs/agent-automation.md) for hook behavior, PR monitoring and merge ownership.
