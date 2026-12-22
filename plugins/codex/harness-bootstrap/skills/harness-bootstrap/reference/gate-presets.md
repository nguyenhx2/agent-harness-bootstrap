# Gate presets - one gate per kind, per stack, each with a defect that proves it fires

Read at intake Q12b and at `/harness-tune` dial 9. A gate that matches nothing prints ok and exits
0, exactly like a clean codebase, so none counts as installed until `gates.py prove` has seen it
pass on the tree and fail with its known-bad fixture planted.

## What the flags install

| Flag | Installs |
|---|---|
| `ci` | `.claude/gates.json` (the one description), `.claude/scripts/gates.py`, `/gates`; secret scan and SAST |
| `ci_ts`, `ci_py`, `ci_go`, `ci_rust` | that stack's gates in `gates.json`, and its CI job when a platform is chosen |
| `ci_github` | `.github/workflows/gates.yml`: read-only token, actions pinned by SHA, a weekly run that proves instead of runs |
| `ci_gitlab` | `.gitlab-ci.yml`: the same jobs; the weekly run is a pipeline schedule the user adds in GitLab |
| `ci_deploy` | `.github/workflows/deploy.yml`: `workflow_dispatch` only, from the default branch, behind the `production` environment |

With no `ci` flag none of this exists, and the only trace is dial 9 of `/harness-tune`.

## Proven presets

`scripts/check_gates_prove.py` in the skill's repository holds a small passing project per stack
and requires every row below to go red on its planted defect.

| Stack | Lint | Format | Typecheck | Test |
|---|---|---|---|---|
| TypeScript, JavaScript | `eslint .` | - | `tsc --noEmit` | `npm test` |
| Python | `ruff check` | `ruff format --check` | `mypy .` | `pytest` |
| Go | `go vet ./...` | `gofmt -l .` (fails on output) | the compiler, in `go vet` | `go test ./...` |
| Rust | `cargo clippy --all-targets -- -D warnings` | `cargo fmt --all -- --check` | the compiler, in clippy | `cargo test --all-targets` |

Every stack also gets a secret scan (`gitleaks dir .`) and SAST (`semgrep scan --config p/default
--error`), proven the same way.

The project's own tools are used: `node_modules/.bin` and `.venv` before PATH. Lint, format and
type tools must therefore be development dependencies the install command brings in
(`{{CI_TS_INSTALL}}`, `{{CI_PY_INSTALL}}`). SAST and the Python gates leave `.claude/` out: those
scripts belong to the harness and are checked in its own repository.

## Fit a preset to the repository

- **Source is not where the plant lands.** TypeScript plants under `src/`; Python at the stack's
  root; Go in `gatesprove/`; Rust in `tests/`, so `{{CI_RUST_DIR}}` names a package, not a
  virtual workspace root. A plant outside the gate's scope comes back DEAD: change
  `prove.plant[].to` in `gates.json`, never the verdict.
- **The tree is already red.** `RED` means the gate has findings today. Fix them or narrow the
  tool's own config with the user's agreement; prove needs a passing tree to compare against.
- **A tool of the same kind is already in use** (biome for eslint, pyright for mypy). Keep the
  project's tool: change `cmd`, keep the plant, run `prove`.
- **An edited `gates.json` is the user's.** A later scaffold reports it CONFLICT and never
  overwrites it, so a new stack's gates are then merged by hand.

## Add a gate or a stack

One object in `gates.json`: `id`, `stack`, `kind`, `cwd`, `cmd` (an argv, no shell), `paths`, and
`prove` with `plant` (path and lines) and `expect` (what the red output must name). Set
`fail_on_output` for a tool that lists findings and exits 0. A new `stack` also needs a CI job that
runs `gates.py ... --stack <name>`; `gates.py check` fails until it has one.

Not shipped, because no fixture here has made them fail yet - add one only with its plant: Java,
Kotlin, .NET, PHP and Ruby gates, dependency audits, licence checks, container and IaC scans, end
to end tests.

## Versions

Never typed from memory. At setup, read both and record them with the date in
`docs/context/tech-stack.md`:

```
gh api repos/gitleaks/gitleaks/releases/latest --jq .tag_name    # GITLEAKS_VERSION
gh api repos/semgrep/semgrep/releases/latest --jq .tag_name      # SEMGREP_VERSION
```

The gitleaks archive is checked against that release's own checksums file. Linters and test
runners take the versions in the project's lockfile.
