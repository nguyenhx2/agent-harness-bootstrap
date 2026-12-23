//! The page's presets (ADR 0009): a comparison written out by hand that has every state, and in
//! test builds the two large folders of the testkit.

use super::*;
use crate::compare::Summary;
use crate::config::{Config, TabPrefs};

pub enum Kind {
    Loading,
    Empty,
    Normal,
    Error,
    Detail,
    Text,
    Changed,
    Same,
    #[cfg(any(test, feature = "testkit"))]
    Large,
    #[cfg(any(test, feature = "testkit"))]
    LargeDetail,
}

const A: &str = "/home/user/work/example-repo";
const B: &str = "/home/user/work/docs-site";

fn env() -> Env {
    let tab = |p: &str| TabPrefs { root: p.into(), ..TabPrefs::default() };
    let recent_roots = [A, B, "/home/user/work/billing-api", "/home/user/archive/docs-site"].map(PathBuf::from).to_vec();
    Env::new(Arc::new(Config { open_tabs: Some(vec![tab(A), tab(B)]), recent_roots, ..Config::default() }))
}

fn digest(root: &str, overall: i64) -> HarnessDigest {
    let mut d = HarnessDigest::default();
    d.root = root.into();
    d.name = root.rsplit('/').next().unwrap_or_default().into();
    d.generation = 1;
    d.overall = Some(overall);
    d
}

fn text(s: &str) -> Option<Value> {
    Some(Value::Text(s.into()))
}

fn set(l: &[&str]) -> Option<Value> {
    Some(Value::Set(l.iter().map(|s| s.to_string()).collect()))
}

/// Rows in the order `diff` gives them.
fn sample() -> Vec<Row> {
    use Property as P;
    use RowState as S;
    let node = |kind: &str, name: &str, file: &str| Some(Place { node: Some(format!("{kind}:{name}")), file: Some(file.into()) });
    let row = |domain, object: &str, property, a: Option<Value>, b: Option<Value>, state, place: Option<Place>| {
        let strings = |v: &Option<Value>| match v {
            Some(Value::Set(s)) => s.clone(),
            _ => BTreeSet::new(),
        };
        let (x, y) = (strings(&a), strings(&b));
        Row {
            domain,
            object: object.into(),
            label: [object.into(), if domain == Domain::Score { crate::rubric::category_ja(object).into() } else { object.into() }],
            property,
            state,
            added: y.difference(&x).cloned().collect(),
            removed: x.difference(&y).cloned().collect(),
            place_a: place.clone().filter(|_| state != S::OnlyB),
            place_b: place.filter(|_| state != S::OnlyA),
            a,
            b,
        }
    };
    let num = |n| Some(Value::Number(n));
    let object = |l: &[(P, Value)]| Some(Value::Object(l.to_vec()));
    let word = |s: &str| Value::Text(s.into());
    let dev = || node("agent", "app-dev", ".claude/agents/app-dev.md");
    let reviewer = || node("agent", "code-reviewer", ".claude/agents/code-reviewer.md");
    let settings = || node("settings", "settings", ".claude/settings.json");
    let here = || Some(Place::default());
    let severity = |s: &str| object(&[(P::Severity, word(s))]);
    vec![
        row(Domain::Score, "Overall", Some(P::Score), num(92), num(97), S::Changed, here()),
        row(Domain::Score, "Safety", Some(P::Score), num(88), num(100), S::Changed, here()),
        row(Domain::Score, "Board health", Some(P::Score), num(100), Some(Value::NotAssessed), S::NotAssessed, here()),
        row(Domain::Seats, "app-dev", Some(P::Model), text("sonnet"), text("opus"), S::Changed, dev()),
        row(Domain::Seats, "app-dev", Some(P::Effort), text("high"), text("high"), S::Identical, dev()),
        row(Domain::Seats, "app-dev", Some(P::Tools), set(&["Bash", "Edit", "Glob", "Grep", "Read", "Write"]), set(&["Agent", "Bash", "Edit", "Grep", "Read", "WebFetch"]), S::Changed, dev()),
        row(Domain::Seats, "code-reviewer", None, object(&[(P::Model, word("sonnet")), (P::Effort, word("medium")), (P::Tools, Value::Number(4))]), None, S::OnlyA, reviewer()),
        row(Domain::Seats, "release-manager", None, None, object(&[(P::Model, word("opus")), (P::Effort, word("high")), (P::Tools, Value::Number(7))]), S::OnlyB, node("agent", "release-manager", ".claude/agents/release-manager.md")),
        row(Domain::Rules, "testing", Some(P::Loads), text("always"), text("by path"), S::Changed, node("rule", "testing", ".claude/rules/testing.md")),
        row(Domain::Rules, "testing", Some(P::Content), Some(Value::Hash("3f2a9c1be07d".repeat(5))), Some(Value::Hash("b81e44d0a96f".repeat(5))), S::Changed, node("rule", "testing", ".claude/rules/testing.md")),
        row(Domain::Rules, "translations", Some(P::Content), Some(Value::Unavailable), Some(Value::Hash("77c0d2f1b35e".repeat(5))), S::Unavailable, node("rule", "translations", ".claude/rules/translations.md")),
        row(Domain::Hooks, "PostToolUse Edit|Write", Some(P::Command), Some(Value::Unnamed(vec!["npm run lint".into(), "npm test".into()])), Some(Value::Unnamed(vec!["pnpm check".into(), "pnpm format".into()])), S::Ambiguous, settings()),
        row(Domain::Hooks, "guard-secrets", None, object(&[(P::Events, word("PreToolUse Edit|Write")), (P::Command, word("bash .claude/hooks/guard-secrets.sh"))]), None, S::OnlyA, node("hook", "guard-secrets", ".claude/hooks/guard-secrets.sh")),
        row(Domain::Gates, "PreToolUse", Some(P::GatedBy), set(&["PreToolUse Edit|Write -> guard-secrets"]), set(&["PreToolUse Bash -> guard-push"]), S::Changed, settings()),
        row(Domain::Skills, "release-notes", Some(P::Enabled), Some(Value::Flag(true)), Some(Value::Flag(true)), S::Identical, node("skill", "release-notes", ".claude/skills/release-notes/SKILL.md")),
        row(Domain::Settings, "settings.json", Some(P::Deny), set(&["Bash(rm -rf *)", "Read(.env)"]), set(&["Bash(git push --force *)", "Bash(rm -rf *)", "Read(.env)"]), S::Changed, settings()),
        row(Domain::Settings, "settings.json", Some(P::DefaultMode), text("plan"), None, S::Changed, settings()),
        row(Domain::Findings, "Hook guard-push is not registered", None, None, severity("medium"), S::OnlyB, node("hook", "guard-push", ".claude/hooks/guard-push.sh")),
        row(Domain::Findings, "No permission rule denies a forced push", None, severity("high"), None, S::OnlyA, settings()),
    ]
}

fn chosen() -> State {
    let mut s = State::default();
    s.choose(Which::A, A.into());
    s.choose(Which::B, B.into());
    s
}

fn compared() -> State {
    let mut s = chosen();
    let (a, b) = (digest(A, 92), digest(B, 97));
    for (source, d) in [(&mut s.a, a), (&mut s.b, b)] {
        source.reading = None;
        source.digest = Some(d);
    }
    let rows = sample();
    s.result = Some(Comparison { summary: Summary::of(&rows, Some(92), Some(97)), rows });
    s
}

fn select(s: &mut State, domain: Domain, p: Property) {
    let c = s.result.as_ref();
    s.selected = c.and_then(|c| c.rows.iter().find(|r| r.domain == domain && r.property == Some(p) && r.state == RowState::Changed)).map(key).unwrap_or_default();
}

pub fn view(kind: Kind) -> View {
    let env = env();
    let s = match kind {
        Kind::Empty => State::default(),
        Kind::Loading => {
            let mut s = chosen();
            s.a.reading = Some(Step::Scanning);
            s
        }
        Kind::Error => {
            let mut s = chosen();
            s.a.reading = None;
            s.a.digest = Some(digest(A, 92));
            s.b.reading = None;
            s.b.problem = trf("{} has no .claude/ in it. Choose the folder Harness Bootstrap ran in.", &[&B]);
            s
        }
        Kind::Normal => compared(),
        Kind::Detail => {
            let mut s = compared();
            select(&mut s, Domain::Seats, Property::Tools);
            s
        }
        Kind::Text => {
            let mut s = compared();
            select(&mut s, Domain::Rules, Property::Content);
            let old = "# Testing\n\nEvery change comes with a test.\nRun the whole suite before a commit.\n\nA flaky test is a bug.\n";
            let new = "---\npaths: [\"src/**\"]\n---\n# Testing\n\nEvery change comes with a test.\nRun the tests of the package you changed.\n\nA flaky test is a bug.\n";
            let lines = super::super::editors::diff(old, new, 2);
            s.lines = Some(Ok(Arc::new(Code::of_diff(&lines, old, new, Lang::Markdown))));
            s
        }
        Kind::Changed => {
            let mut s = compared();
            s.a.changed = true;
            s.b.problem = trf("{} does not exist or cannot be read.", &[&B]);
            s
        }
        Kind::Same => {
            let mut s = compared();
            let mut rows = sample();
            rows.retain(|r| r.state == RowState::Identical);
            s.result = Some(Comparison { summary: Summary::of(&rows, Some(92), Some(92)), rows });
            s
        }
        #[cfg(any(test, feature = "testkit"))]
        Kind::Large => large(false),
        #[cfg(any(test, feature = "testkit"))]
        Kind::LargeDetail => large(true),
    };
    build(&s, &env)
}

#[cfg(any(test, feature = "testkit"))]
fn large(detail: bool) -> State {
    let mut s = State::default();
    let (a, b) = crate::testkit::large::compare_sides();
    for (w, side) in [(Which::A, a), (Which::B, b)] {
        let Side::Ready(d) = side else { continue };
        s.choose(w, PathBuf::from(&d.root));
        let ticket = s.tickets;
        update(&mut s, Msg::Loaded(ticket, Box::new(d)), Path::new(""), &env());
    }
    if detail {
        select(&mut s, Domain::Seats, Property::Tools);
    }
    s
}
