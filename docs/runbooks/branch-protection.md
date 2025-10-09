# Branch Governance & Emergency Patch Runbook

This runbook explains how we protect the `main` branch, which status checks are required, and how to handle urgent fixes without sacrificing traceability.

## Protection checklist

Configure GitHub branch protection for `main` with the following settings:

1. **Require a pull request before merging**
   - Minimum reviews: **1** (from a code owner).
   - Dismiss stale approvals when new commits are pushed.
   - Require approvals from code owners.
2. **Require status checks to pass before merging**
   - Enable branch rule → Require status checks → add:
     - `CI`
     - `Coverage`
     - `Security`
   - Check “Require branches to be up to date before merging”.
3. **Require linear history**
   - Prevent merge commits, allowing only fast-forward or squash merges.
4. **Restrict direct pushes**
   - Allow direct pushes only for designated maintainers (listed below).
   - Block force pushes except during the emergency procedure.
5. **Signed commits (optional, recommended)**
   - If your team prefers signed commits, enable “Require signed commits”.

Current maintainers with admin/merge rights:

- @SteveFreeBSD (primary maintainer)

Review this list quarterly and update CODEOWNERS + branch rules when maintainers change.

## Labels & automation

- Every pull request receives the `needs-review` label automatically via `.github/workflows/pr-labels.yml`. Remove it once review is complete.
- Maintainers may add the `automerge` label after all required checks pass; it signals that a merger can use the green-merge button without further pinging.
- Additional labels: `blocked`, `security`, `documentation`, `release`. Apply them manually to aid triage.

## Emergency patch procedure

Occasionally we may need to bypass the usual review flow (for example, to fix a broken release or critical security issue). Use this process:

1. **Announce intent** in the project chat and open an issue describing the emergency.
2. **Create a hotfix branch** off `main` (`hotfix/<summary>`). Commit the minimal fix and run `./scripts/check.sh` locally.
3. **Open a pull request** marked `[HOTFIX]`. Request review from another maintainer even if it will merge under the two-person rule.
4. **If time-critical** and no reviewer is available, an admin may temporarily allow direct pushes:
   - Update the branch protection rule to allow the admin user to push while keeping status checks enforced.
   - Push the hotfix with a signed commit, immediately restore the protection rule, and document the action in the PR.
5. **Post-incident follow-up**
   - Merge (or confirm) the hotfix PR after the fact, ensuring `main` reflects the final commit.
   - Add a retrospective entry in `docs/milestone-log.md` or `docs/work-notes/` highlighting timeline, root cause, and prevention steps.

## Verification

After configuring branch protection, capture a screenshot or textual summary of the rule and store it in the current work notes file. Revisit this runbook whenever status checks or workflows change.
