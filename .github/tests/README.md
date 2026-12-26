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
bash, git, jq, perl, Node.js, for the scripts of `actions/github-script`
steps, and GNU find, as `find` or `gfind`, whose `-printf` the fuzz corpus
action uses. `uv` installs PyYAML, which the scripts' tests use
too. CI runs it on Python 3.12, the oldest that it supports.

## Checks

| Check | What it runs | Fixture |
|---|---|---|
| `actionlint` | actionlint, with ShellCheck, of every workflow | |
| `action-inputs` | each local action's inputs, as its callers give them and as it reads them | |
| `action-scripts` | ShellCheck of the composite actions' scripts, which actionlint doesn't read | |
| `dependency-config` | each of `dependabot.yml`'s directories holds its ecosystem's manifests | `dependabot-config.yml` |
| `cache-cleanup` | the Caches workflow's wrapper, which forwards `--report-only` only for `true`, with `python3` stubbed, and `prune_caches.plan()` of each fixture's caches | `cache-cleanup.yml` |
| `fuzz-commands` | the weekly fuzzing's commands, rendered for each matrix entry | `fuzz-commands.yml` |
| `fuzz-corpus-lookup` | the fuzz corpus action's lookup, its github-script run with Node against a stubbed API: which runs' artifacts it trusts, the size bound, the older one, and the API's errors | `fuzz-corpus.yml` |
| `fuzz-corpus-restore` | the fuzz corpus action's restore and save around a target's run, with each download's outcome, one that fails after extracting files included, for Rust's corpus, Go's at an absolute path and Swift's under `.build` | `fuzz-corpus.yml` |
| `ccache` | the ccache action's discard of another build's restored cache, and its save on main only after a miss, with `ccache` stubbed | `ccache.yml` |
| `dependabot-merge` | who the auto-merge runs for, and its `gh` commands | `dependabot-merge.yml` |
| `planning` | each workflow's paths filter, on one path at a time | `planning.yml` |
| `filter-coverage` | each tracked file of a rule, by path or header, such as the conformance suite and every file that tafla-gen generated, selects the outputs that the rule lists | `filter-coverage.yml` |
| `changes-outputs` | each changes job's outputs, with each filter set alone, and with a call's `all_paths` | |
| `job-selection` | which jobs a change runs, through the filter, the outputs and each job's `if` | `job-selection.yml` |
| `aggregate` | each required result, found by name, with its jobs' results set, and any observer beside it | `aggregate.yml` |
| `workflow-run-names` | each `workflow_run` trigger's names, as GitHub's filter patterns, such as `C\+\+` | |
| `release-plan` | the release's plan of a pull request, on a commit of each change | `release-plan.yml` |
| `dispatch-plan` | the release's plan of a manual run, for each package, ref, dry run and version | `dispatch-plan.yml` |
| `release-jobs` | which release jobs a run executes, a manual run's with its plan step's outputs, and that none that can publish runs unless it publishes | `release-jobs.yml` |
| `artifacts` | each artifact that a release job downloads comes from a job that it waits on | `artifacts.yml` |
| `release-tag` | the release-tag action, against a local origin | `release-tag.yml` |
| `npm-artifact` | which tarball the npm publish action publishes, with `npm` stubbed | `npm-artifact.yml` |
| `script-tests` | the unit tests of the CI's scripts in `.github/scripts`, with PyYAML, none skipped | |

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
action from the marketplace does with them. A composite action's steps that
use one are answered by its check's fixture, as a download that fails after
extracting a file is. A job's `if:` is evaluated with
every job before it succeeding, but those that a fixture fails.
