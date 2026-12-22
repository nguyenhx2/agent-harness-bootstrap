## Criteria

When the brief links a task or an FR, check the diff against each of its acceptance criteria and
report, per criterion: `met` / `not met` / `drifted`, with the evidence (test name, file:line, the
command and its output). Drifted means defensible but not what the spec says: a finding for a human,
never quietly accepted. Behaviour in the diff that no criterion asks for is unreviewed scope: report
it as a finding. Sources of truth, in order: the FR's entry in `docs/specs/index.json` and its
block, the task file, then `docs/requirements/`.

