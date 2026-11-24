# The optional commit script stages everything when enabled

The local Spec Kit extension advertises optional commits around commands. Its separate commit
configuration currently disables them. If enabled, the Bash implementation stages every change
under the project directory before committing. In a checkout used by several agents, that can
pick up a different agent's in-progress notes or unrelated local files and land work before its
owner has finished it. The project calls for isolated worktrees and commits of finished work.
The audit did not execute the hook.
[Repository rule](../../AGENTS.md#working-with-the-user)

**Local evidence.** `.specify/extensions.yml` registers optional `speckit.git.commit` hooks.
`.specify/extensions/git/git-config.yml` sets `auto_commit.default: false` and disables the
individual entries. `.specify/extensions/git/scripts/bash/auto-commit.sh` runs `git add .`
when the applicable entry is enabled.

**Advice.** Keep broad auto-committing disabled. If a command eventually owns a whole dedicated
worktree, review exactly what it will commit or give it an explicit set of paths. The current
setup needs no extra commit mechanism to land a coherent change.
