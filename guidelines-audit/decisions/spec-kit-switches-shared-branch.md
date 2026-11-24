# The branch hook can switch the shared checkout

The shared checkout's local Spec Kit settings register a required feature-branch hook before
specification. The Bash script creates and checks out a branch in the checkout where it runs.
It has no worktree-creation step. If invoked normally from the shared checkout on `master`,
the hook can move that checkout to a feature branch. The repository asks agents to create a
separate worktree and leave the shared checkout on `master`. This was inspected from the local
settings and script. The audit did not execute the hook.
[Repository rule](../../AGENTS.md#working-with-the-user)

**Local evidence.** `.specify/extensions.yml` sets `before_specify` to the enabled
`speckit.git.feature` command with `optional: false` and no condition. The Bash script at
`.specify/extensions/git/scripts/bash/create-new-feature-branch.sh` calls `git checkout -q -b`
unless run in preview mode.

**Advice.** Create the worktree first and run specification work inside it. If this workflow
becomes a shared installation, have its default branch action use the same worktree rule or keep
branch setup outside the optional planning tools.
