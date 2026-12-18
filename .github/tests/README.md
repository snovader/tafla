# CI tests

Tests of the CI itself, which the Workflows workflow runs on every change to
`.github/`: the workflows, the composite actions, Dependabot's configuration
and this harness. Most of the CI runs only on the event that it's written for:
the release's publish jobs on a release, the cache cleanup daily, the fuzzing
weekly and the auto-merge for Dependabot. A mistake in one of them would
otherwise meet its first test in a run that has credentials, or that no one
watches.

The harness reads the workflows and actions as they are, evaluates their
`if:` conditions and `${{ }}` expressions as GitHub does, and runs their
scripts with local fixtures in place of GitHub's contexts. Commands that
would write to GitHub or a registry, such as `gh` and `npm`, are stubs that
log their arguments, and a tag is pushed to a local repository.

```sh
uv run --script .github/tests/run.py              # every check, then the mutants
uv run --script .github/tests/run.py planning     # one check and its mutants
uv run --script .github/tests/run.py --no-mutants
```

It needs actionlint 1.7.12 and ShellCheck, which the workflow installs, and
bash, git, jq and perl.

## Checks

| Check | What it runs | Fixture |
|---|---|---|
| `actionlint` | actionlint, with ShellCheck, of every workflow | |
| `action-inputs` | each local action's inputs, as its callers give them and as it reads them | |
| `action-scripts` | ShellCheck of the composite actions' scripts, which actionlint doesn't read | |
| `dependency-config` | each of `dependabot.yml`'s directories holds its ecosystem's manifests | `dependabot-config.yml` |
| `cache-cleanup` | the Caches workflow's prune script, with `gh` stubbed | `cache-cleanup.yml` |
| `fuzz-commands` | the weekly fuzzing's commands, rendered for each matrix entry | `fuzz-commands.yml` |
| `dependabot-merge` | who the auto-merge runs for, and its `gh` commands | `dependabot-merge.yml` |
| `planning` | each workflow's paths filter, on one path at a time | `planning.yml` |
| `changes-outputs` | each changes job's outputs, with and without a call's `all_paths` | |
| `aggregate` | each required result, with its jobs' results set | `aggregate.yml` |
| `workflow-run-names` | each `workflow_run` trigger's names, as GitHub's filter patterns, such as `C\+\+` | |
| `release-plan` | the release's plan of a pull request, on a commit of each change | `release-plan.yml` |
| `release-jobs` | which release jobs a plan runs, and that none that can publish runs on a dry run | `release-jobs.yml` |
| `artifacts` | each artifact that a release job downloads comes from a job that it waits on | `artifacts.yml` |
| `release-tag` | the release-tag action, against a local origin | `release-tag.yml` |
| `npm-artifact` | which tarball the npm publish action publishes, with `npm` stubbed | `npm-artifact.yml` |

A change that means to change what the CI does changes the fixture that
records it, in the same commit, so that review sees both.

## Mutants

`mutants.yml` breaks the workflows and actions on purpose, one replacement
at a time, and each must fail its check: the unescaped `C++` that once failed
910 runs at startup, a publish job that runs on a dry run, a release tag of
another commit, and others. A mutant that passes shows a check that tests
nothing. When a workflow's text changes, a mutant whose text is gone fails
too, and needs the text that now breaks the same thing.

## Limits

The expressions support what the workflows use, and an expression or glob
that they don't support fails rather than evaluating differently from
GitHub. The harness doesn't run actions other than local composites'
scripts, so it checks which artifacts a job downloads, but not what an
action from the marketplace does with them. A job's `if:` is evaluated with
every job before it succeeding, but those that a fixture fails.
