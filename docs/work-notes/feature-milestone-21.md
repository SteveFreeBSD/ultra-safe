# Work Notes – feature/milestone-21

## Context
- Milestone 21: Branch Governance & Compliance – enforce branch protections and document emergency procedures.
- Related docs: `docs/runbooks/branch-protection.md`, `CONTRIBUTING.md`, `.github/workflows/pr-labels.yml`.

## Todo (next actions)
- [ ] Capture screenshot/text summary of GitHub branch protection settings (Rules → main) and attach/link.
- [ ] Confirm secondary maintainer for emergency approvals and update runbook/CODEOWNERS if needed.
- [ ] Verify `needs-review` automation by opening a test PR once polish branch is ready, note result here.
- [ ] Close milestone entry after protections and verification are complete.

## Findings / Decisions
- Status checks to enforce: `CI`, `Coverage`, `Security` (per runbook).
- Linear history + required review should remain enabled to support signed releases.
- Automated workflow `pr-labels.yml` ensures `needs-review` label exists/applies on new PRs.

## Test History
- _(pending)_

## Hand-off Notes
- Branch protection settings must be toggled directly in GitHub (Settings → Branches). Document the exact configuration and paste output/screenshot link above.
- Coordinate with secondary maintainer before enabling direct-push restrictions to avoid lock-outs.
