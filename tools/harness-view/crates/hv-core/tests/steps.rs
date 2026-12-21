//! The Command Steps parser and editor logic, run against the fixture command files. A port of
//! hv-cli's `tests/steps_test.rs`, one test per JS test with the same name and the same expected
//! values, plus the round trip on both line endings and the three editor helpers the app adds.
//!
//! The fixture carries one command of each shape that breaks a naive parser:
//!   deploy.md         two numbered lists under two headings
//!   review-changes.md one plain numbered list, no headings
//!   sync-context.md   no numbered list at all
//! Those three files are the point of the fixture. Do not "tidy" them into the same shape.

use hv_core::steps::{self, Group, NodeRef, Parsed, Step, StepPart, SuggestCtx, Suggestion, TablePart};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

fn cmd_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixture/.claude/commands")
}

/// The bytes on disk, whatever line endings the checkout produced.
fn read_raw(name: &str) -> String {
    fs::read_to_string(cmd_dir().join(name)).unwrap()
}

/// LF, whatever the checkout did: several assertions pin a fixture excerpt as a "\n"-joined
/// literal, and a Windows clone may have CRLF. CRLF handling is asserted by the round trip tests.
fn read(name: &str) -> String {
    read_raw(name).replace("\r\n", "\n")
}

fn fixtures() -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(cmd_dir())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".md"))
        .collect();
    names.sort();
    assert!(!names.is_empty(), "no fixture commands found in {}", cmd_dir().display());
    names
}

fn with_steps(p: &Parsed) -> Vec<&Group> {
    p.groups.iter().filter(|g| !g.steps.is_empty()).collect()
}

fn first_with_steps(p: &mut Parsed) -> &mut Group {
    p.groups.iter_mut().find(|g| !g.steps.is_empty()).unwrap()
}

fn nums(g: &Group) -> Vec<&str> {
    g.steps.iter().map(|s| s.num.as_str()).collect()
}

fn ids(list: &[&str]) -> HashSet<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn table(parts: &[StepPart]) -> &TablePart {
    parts
        .iter()
        .find_map(|p| match p {
            StepPart::Table(t) => Some(t),
            _ => None,
        })
        .unwrap()
}

fn table_mut(parts: &mut [StepPart]) -> &mut TablePart {
    parts
        .iter_mut()
        .find_map(|p| match p {
            StepPart::Table(t) => Some(t),
            _ => None,
        })
        .unwrap()
}

/// `/^\d+\.\s/`
fn is_step_line(l: &str) -> bool {
    let d = l.bytes().take_while(u8::is_ascii_digit).count();
    d > 0 && l[d..].starts_with('.') && l[d + 1..].chars().next().is_some_and(char::is_whitespace)
}

/// `str.split(/\r?\n/)`
fn split_crlf(s: &str) -> Vec<&str> {
    s.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect()
}

fn sugg(ctx: SuggestCtx, value: &str) -> Suggestion {
    Suggestion { ctx, value: value.to_string(), kind: String::new(), detail: String::new() }
}

/// deploy.md has Preconditions and Steps. Merging them renumbers the steps and presents a check
/// to verify as an action to take, which is the failure this whole grouping exists to avoid.
#[test]
fn two_numbered_lists_stay_two_labelled_groups() {
    let p = steps::parse(&read("deploy.md"));
    assert!(p.has_steps, "deploy.md must parse as having steps");
    let ws = with_steps(&p);
    assert_eq!(ws.len(), 2, "expected two groups");
    assert_eq!(ws[0].heading.as_deref(), Some("Preconditions"));
    assert_eq!(ws[1].heading.as_deref(), Some("Steps"));
    assert_eq!(ws[0].steps.len(), 3);
    assert_eq!(ws[1].steps.len(), 3);
    // each list keeps its own numbering rather than being recounted end to end
    assert_eq!(nums(ws[0]), ["1", "2", "3"]);
    assert_eq!(nums(ws[1]), ["1", "2", "3"]);
    // the sentence introducing the preconditions is kept, not swallowed by a step
    assert!(ws[0].intro.contains("REFUSE the deploy"), "group intro was dropped");
    // an indented wrap belongs to the step above it, and loses the indentation it carried only
    // because it sat under a "2. " marker
    assert!(ws[0].steps[1].text.contains("presumed-green is not green"), "the wrapped continuation line was dropped");
    assert!(
        ws[0].steps[1].text.contains("\nand presumed-green is not green"),
        "the continuation line kept its source indentation: {:?}",
        ws[0].steps[1].text
    );
    // trailing unnumbered prose attaches to the last step rather than vanishing
    assert!(ws[1].steps[2].text.contains("roll back"), "the block after the last step was dropped");
}

/// Three of the twenty-two shipped commands have no numbered list. An empty panel would read as
/// "this command does nothing".
#[test]
fn a_command_with_no_numbered_list_keeps_its_prose() {
    let raw = read("sync-context.md");
    let p = steps::parse(&raw);
    assert!(!p.has_steps, "sync-context.md has no numbered list");
    assert!(p.body.len() > 100, "the prose must survive, got {} bytes", p.body.len());
    assert!(p.body.contains("Re-read the dependency manifests"), "body content was lost");
    // frontmatter is metadata about the command, not part of it
    assert!(!p.body.contains("description:"), "frontmatter leaked into the body");
    // every non-frontmatter line of the file is still there, in order
    let want = raw[raw[3..].find("---").unwrap() + 3 + 4..].trim();
    assert_eq!(p.body, want, "the prose was altered rather than shown as written");
}

/// The plain shape: one list, no headings, and a lead paragraph that is not a step.
#[test]
fn a_plain_numbered_list_parses_as_one_unlabelled_group() {
    let p = steps::parse(&read("review-changes.md"));
    let ws = with_steps(&p);
    assert_eq!(ws.len(), 1);
    assert_eq!(
        ws[0].heading.as_deref(),
        Some("/review-changes"),
        "the h1 is the only heading, so it labels the one group"
    );
    assert_eq!(ws[0].steps.len(), 3);
    assert!(ws[0].intro.contains("Run the reviewers"), "the lead paragraph was dropped");
}

/// The annotations. `requireNode` separates a reference from a coincidence, and it is asserted in
/// both directions: a backticked word naming a real agent links, one that does not is left alone.
#[test]
fn steps_are_annotated_with_what_they_touch() {
    let ids = ids(&[
        "agent:code-reviewer",
        "cmd:review-changes",
        "cmd:deploy",
        "script:code-graph",
        "script:graph-html",
        "rule:agent-guardrails",
    ]);
    let labels = |t: &str| steps::touches(t, &ids).into_iter().map(|x| x.label).collect::<Vec<_>>();
    let linked = |t: &str, label: &str| steps::touches(t, &ids).into_iter().find(|x| x.label == label).unwrap().id;

    let p = steps::parse(&read("review-changes.md"));
    let rc = with_steps(&p)[0];
    // `git diff` is backticked but names no agent, so it must not become a chip
    assert!(labels(&rc.steps[0].text).is_empty(), "a backticked non-agent was annotated");
    assert_eq!(labels(&rc.steps[1].text), ["code-reviewer"]);
    assert_eq!(linked(&rc.steps[1].text, "code-reviewer").as_deref(), Some("agent:code-reviewer"));
    assert_eq!(labels(&rc.steps[2].text), [".claude/scripts/code-graph.py", ".claude/scripts/graph-html.py"]);

    let p = steps::parse(&read("deploy.md"));
    let dep = with_steps(&p);
    // `main` is backticked and is not an agent; the rule file is, and links
    assert!(labels(&dep[0].steps[0].text).is_empty());
    assert_eq!(labels(&dep[0].steps[2].text), [".claude/rules/agent-guardrails.md"]);
    assert_eq!(
        linked(&dep[0].steps[2].text, ".claude/rules/agent-guardrails.md").as_deref(),
        Some("rule:agent-guardrails")
    );
}

/// A reference with no node behind it is still shown, just not as a control that lies about
/// where it would take you.
#[test]
fn a_reference_with_no_node_is_kept_as_plain_text() {
    let ids = ids(&["cmd:review-changes"]);
    let t = "Apply .claude/rules/ and run .claude/scripts/gone.py, then /review-changes.";
    let got = steps::touches(t, &ids);
    let by = |label: &str| got.iter().find(|x| x.label == label).map(|x| x.id.clone());
    assert_eq!(by(".claude/rules/"), Some(None), "a directory has nothing to select");
    assert_eq!(by(".claude/scripts/gone.py"), Some(None), "a missing script must not link, but must be shown");
    assert_eq!(by("/review-changes"), Some(Some("cmd:review-changes".to_string())));
    // the bare-directory pattern must not double-report a rule FILE
    let two = steps::touches("see .claude/rules/testing.md", &HashSet::new());
    assert_eq!(two.iter().map(|x| x.label.as_str()).collect::<Vec<_>>(), [".claude/rules/testing.md"]);
}

/// Nothing is dropped. A line that fits no rule comes back as text somewhere.
#[test]
fn an_unparseable_line_is_kept_rather_than_dropped() {
    let md = "Intro.\n\n1. First step.\n   1. nested, not a step\n1) also not a step\n\n2. Second step.\n";
    let p = steps::parse(md);
    let g = &p.groups[0];
    assert_eq!(g.steps.len(), 2, "invented or lost a step: {:?}", g.steps);
    // the nested item keeps its depth relative to the line above it
    assert!(g.steps[0].text.contains("1. nested, not a step"), "the nested item was dropped");
    assert!(g.steps[0].text.contains("1) also not a step"), "the unparseable line was dropped");
    assert_eq!(g.intro, "Intro.");
}

/// The property the whole editor rests on: parsing a command and serializing it straight back
/// returns the file unchanged, byte for byte, as it sits on disk.
#[test]
fn serializing_an_untouched_parse_returns_the_file_unchanged() {
    for name in fixtures() {
        let raw = read_raw(&name);
        assert_eq!(steps::serialize(&steps::parse(&raw)), raw, "{name} changed when nothing was edited");
    }
}

/// The same, on both line endings regardless of the checkout: a serializer that quietly
/// converted CRLF to LF would rewrite every line of every command on the first save.
#[test]
fn every_fixture_round_trips_byte_identical_as_lf_and_as_crlf() {
    for name in fixtures() {
        let lf = read(&name);
        let crlf = lf.replace('\n', "\r\n");
        let p = steps::parse(&lf);
        assert_eq!(p.eol, "\n");
        assert_eq!(steps::serialize(&p), lf, "{name} (LF) changed when nothing was edited");
        let p = steps::parse(&crlf);
        assert_eq!(p.eol, "\r\n");
        assert_eq!(steps::serialize(&p), crlf, "{name} (CRLF) changed when nothing was edited");
        assert!(!p.body.contains('\n') || p.body.contains("\r\n"), "{name}: the CRLF body was rejoined with LF");
    }
}

/// Switching a step off wraps it where it stands and switching it back on restores the original
/// bytes. Anything less makes "off" a one-way door.
#[test]
fn disabling_a_step_is_reversible() {
    let raw = read("review-changes.md");
    let mut p = steps::parse(&raw);
    let g = first_with_steps(&mut p);
    g.steps[1].disabled = true;
    g.dirty = true;
    let (count, text1) = (g.steps.len(), g.steps[1].text.clone());
    let off = steps::serialize(&p);
    assert!(off.contains("<!-- harness-view:disabled-step"), "no quarantine marker was written");

    // the disabled step is still parsed, still in place, and marked
    let mut rp = steps::parse(&off);
    let rg = first_with_steps(&mut rp);
    assert_eq!(rg.steps.len(), count, "a disabled step vanished from the parse");
    assert!(rg.steps[1].disabled, "the disabled step lost its mark");
    assert_eq!(rg.steps[1].text, text1, "the disabled step's text was altered");

    // the steps still standing renumber around it rather than skipping a number
    let live: Vec<&str> = rg.steps.iter().filter(|s| !s.disabled).map(|s| s.num.as_str()).collect();
    assert_eq!(live, ["1", "2"], "live steps did not renumber");

    rg.steps[1].disabled = false;
    rg.dirty = true;
    assert_eq!(steps::serialize(&rp), raw, "enabling did not restore the original");
}

/// A section's closing prose belongs to the section, not to whichever step the parser attached it
/// to. Moving deploy.md's last step must not carry "On failure: roll back..." up the page.
#[test]
fn reordering_leaves_the_closing_prose_at_the_end() {
    let raw = read("deploy.md");
    let mut p = steps::parse(&raw);
    let g = p.groups.iter_mut().filter(|g| !g.steps.is_empty()).last().unwrap();
    let last = g.steps.pop().unwrap(); // last step to the front
    g.steps.insert(0, last);
    g.dirty = true;
    let out = steps::serialize(&p);

    let prose = "On failure: roll back";
    assert!(out.contains(prose), "the closing prose was lost");
    let lines = split_crlf(&out);
    let prose_at = lines.iter().position(|l| l.starts_with(prose)).unwrap();
    let last_step_at = lines.iter().rposition(|l| is_step_line(l)).unwrap();
    assert!(prose_at > last_step_at, "the closing prose moved above the last step ({prose_at}, {last_step_at})");
    // nothing was invented or dropped on the way
    let count = |s: &str| split_crlf(s).iter().filter(|l| !l.trim().is_empty()).count();
    assert_eq!(count(&out), count(&raw), "a line was added or lost by the reorder");
}

/// A step containing the comment terminator cannot be wrapped in a comment, and the editor has to
/// know that BEFORE offering the control.
#[test]
fn a_step_containing_the_terminator_refuses_to_be_disabled() {
    let st = |t: &str| Step { text: t.to_string(), ..Step::default() };
    assert!(steps::can_disable_step(&st("ordinary step")));
    assert!(!steps::can_disable_step(&st("run `sed -e s/a/b/` --> done")));
}

/// Write a step, read the file back, get exactly the steps intended in exactly the order
/// intended - at the front, the middle and the end, three different splices.
#[test]
fn an_inserted_step_round_trips_at_any_position() {
    let raw = read("review-changes.md");
    let new = "Check `docs/architecture/decisions/` for an ADR that already answers this.";
    // compared on the words, not the leading spaces: appending changes which step owns the
    // section's closing prose and so how the one before it dedents
    let norm = |t: &str| t.split('\n').map(|l| l.trim_start_matches([' ', '\t'])).collect::<Vec<_>>().join("\n");
    let kept = "3. Rebuild the code graph with python .claude/scripts/code-graph.py and refresh\n   the HTML view with python .claude/scripts/graph-html.py.";
    assert!(raw.contains(kept), "the fixture no longer has the wrapped step this pins");

    for at in [0usize, 1, 3] {
        let mut p = steps::parse(&raw);
        let g = first_with_steps(&mut p);
        let before: Vec<String> = g.steps.iter().map(|s| norm(&s.text_body)).collect();
        steps::insert_step(g, at, new).unwrap();
        let out = steps::serialize(&p);

        let rp = steps::parse(&out);
        let rg = with_steps(&rp)[0];
        assert_eq!(rg.steps.len(), before.len() + 1, "insert at {at}");
        let mut want = before.clone();
        want.insert(at, new.to_string());
        let got: Vec<String> = rg.steps.iter().map(|s| norm(&s.text_body)).collect();
        assert_eq!(got, want, "insert at {at} did not round-trip to the intended order");
        let want_nums: Vec<String> = (1..=want.len()).map(|i| i.to_string()).collect();
        assert_eq!(nums(rg), want_nums, "the list did not renumber after insert at {at}");
        // the file grew by exactly the one line the step occupies
        assert_eq!(out.split('\n').count(), raw.split('\n').count() + 1, "insert at {at} moved other lines");
        // the wrapped step's own bytes, indentation included, wherever it now sits
        let moved = format!("{}{}", if at <= 2 { "4" } else { "3" }, &kept[1..]);
        assert!(out.contains(&moved), "insert at {at} rewrote the wrapped step:\n{out}");
        // the section's closing prose is still the last thing in the file
        assert!(out.trim_end().ends_with("Reviewing is not approving."), "the closing prose moved on insert at {at}");
    }
}

/// deploy.md's second precondition wraps onto an indented continuation line; adding a step in the
/// other group must leave that step's bytes exactly as they are.
#[test]
fn inserting_a_step_leaves_a_multi_line_step_byte_identical() {
    let raw = read("deploy.md");
    let wrapped = "2. The pipeline on `main` is green and in a terminal state. Pending is not green,\n   and presumed-green is not green.";
    assert!(raw.contains(wrapped), "the fixture no longer has the wrapped step this pins");

    let mut p = steps::parse(&raw);
    let g = p.groups.iter_mut().filter(|g| !g.steps.is_empty()).nth(1).unwrap();
    steps::insert_step(g, 1, "Announce the window in the release channel.").unwrap();
    let out = steps::serialize(&p);

    assert!(out.contains(wrapped), "the wrapped precondition was rewritten by an insert in another group:\n{out}");
    let rp = steps::parse(&out);
    let rg = with_steps(&rp);
    assert_eq!(rg[0].steps.len(), 3, "the untouched group changed step count");
    assert!(rg[0].steps[1].text.contains("\nand presumed-green is not green"), "indentation changed");
    let lines: Vec<&str> = out.split('\n').collect();
    let prose_at = lines.iter().position(|l| l.starts_with("On failure: roll back")).unwrap();
    let last_step = lines.iter().rposition(|l| is_step_line(l)).unwrap();
    assert!(prose_at > last_step, "the closing prose is no longer at the end");
}

/// A new step's continuation lines are always indented, so text that would have invented a step,
/// a heading or an unbalanced quarantine marker comes back as one step containing those characters.
#[test]
fn an_inserted_step_cannot_invent_steps_out_of_its_own_text() {
    let raw = read("review-changes.md");
    let mut p = steps::parse(&raw);
    let g = first_with_steps(&mut p);
    let n = g.steps.len();
    let nasty = "Do these in order:\n1. first\n2. second\n# not a heading\n--> not a terminator";
    steps::insert_step(g, 1, nasty).unwrap();
    let out = steps::serialize(&p);

    let rp = steps::parse(&out);
    let rg = with_steps(&rp);
    assert_eq!(rg[0].steps.len(), n + 1, "the inserted text was read back as more than one step");
    assert_eq!(rg[0].steps[1].text_body, nasty, "the step did not come back as written");
    // no heading was invented either, so the group did not split
    assert_eq!(rg.len(), 1);

    // and text that cannot be a step is refused before it is one
    assert!(steps::step_text_issue("   ").is_some(), "empty text must be refused");
    assert!(steps::step_text_issue("\nstarts blank").is_some(), "a leading blank line must be refused");
    assert_eq!(steps::step_text_issue("ordinary step"), None);
    let g = first_with_steps(&mut p);
    assert!(steps::insert_step(g, 0, "  ").unwrap_err().contains("needs some text"));
    assert!(steps::insert_step(&mut Group::default(), 0, "x").unwrap_err().contains("already has one"));
}

/// The separator between steps is the list's own, not a default. Inserting into a tight or a
/// loose list must not convert it to the other.
#[test]
fn an_inserted_step_copies_the_lists_own_spacing() {
    let tight = "Intro.\n\n1. one\n2. two\n3. three\n";
    let loose = "Intro.\n\n1. one\n\n2. two\n\n3. three\n";
    for (name, raw, gap) in [("tight", tight, false), ("loose", loose, true)] {
        let mut p = steps::parse(raw);
        steps::insert_step(first_with_steps(&mut p), 1, "inserted").unwrap();
        let out = steps::serialize(&p);
        let rp = steps::parse(&out);
        let bodies: Vec<&str> = with_steps(&rp)[0].steps.iter().map(|s| s.text_body.as_str()).collect();
        assert_eq!(bodies, ["one", "inserted", "two", "three"], "{name}: {out:?}");
        let blanks = out.split('\n').filter(|l| l.is_empty()).count();
        let want = raw.split('\n').filter(|l| l.is_empty()).count() + usize::from(gap);
        assert_eq!(blanks, want, "{name} list changed its spacing on insert:\n{out:?}");
    }
}

/// The suggestions are what the harness HAS, and the contexts are kept apart: a command for `/`,
/// a name for a backtick, a path for a path.
#[test]
fn suggestions_come_only_from_the_graph_and_the_path_list() {
    let node = |id: &str, kind: &str, file: &str| NodeRef { id: id.into(), kind: kind.into(), file: file.into() };
    let nodes = [
        node("agent:code-reviewer", "agent", ".claude/agents/code-reviewer.md"),
        node("cmd:review-changes", "command", ".claude/commands/review-changes.md"),
        node("rule:testing", "rule", ".claude/rules/testing.md"),
        node("hook:guard-main-commit", "hook", ".claude/hooks/guard-main-commit.ps1"),
        node("human", "human", ""),
    ];
    let paths: Vec<String> =
        ["docs/", "docs/templates/", "docs/templates/ADR.md.template"].iter().map(|s| s.to_string()).collect();
    let items = steps::merge_suggestions(&steps::suggestions_from_graph(&nodes), &steps::suggestions_from_paths(&paths));

    let offer = |text: &str| -> Option<Vec<String>> {
        let ctx = steps::completion_context(text, text.chars().count())?;
        Some(steps::rank_suggestions(&items, &ctx, 8).into_iter().map(|x| x.value).collect())
    };
    // a backtick offers names, and only names
    assert_eq!(offer("Dispatch `code").unwrap(), ["code-reviewer"]);
    assert!(!offer("ask `r").unwrap().iter().any(|v| v.starts_with('/')), "a command leaked into the name context");
    // a slash offers commands
    assert_eq!(offer("then run /rev").unwrap(), ["/review-changes"]);
    // a path prefix offers paths, files and directories alike
    assert_eq!(offer("see docs/temp").unwrap(), ["docs/templates/", "docs/templates/ADR.md.template"]);
    assert!(offer("apply .claude/ru").unwrap().contains(&".claude/rules/testing.md".to_string()));
    assert!(offer("run .claude/hoo").unwrap().contains(&".claude/hooks/guard-main-commit.ps1".to_string()));
    // a node with no file and no name class contributes nothing to invent
    assert!(!items.iter().any(|x| x.value == "human"), "a graph node became a name it is not");
    // ordinary prose opens nothing at all
    assert_eq!(steps::completion_context("Assign the special", 18), None);
    assert_eq!(steps::completion_context("", 0), None);
    // nor does a word that is already complete
    assert_eq!(offer("Dispatch `code-reviewer").unwrap(), Vec::<String>::new());
}

/// A completion replaces the token under the caret and nothing else: the surrounding sentence,
/// and anything after the caret, comes back byte for byte.
#[test]
fn a_completion_replaces_only_the_token_at_the_caret() {
    let apply = |t: &str, caret: usize, it: Suggestion| {
        let ctx = steps::completion_context(t, caret);
        steps::apply_completion(t, ctx.as_ref(), Some(&it))
    };

    // mid-sentence, with text on both sides
    let r1 = apply("Dispatch `code to review, then stop.", 14, sugg(SuggestCtx::Name, "code-reviewer"));
    assert_eq!(r1.text, "Dispatch `code-reviewer` to review, then stop.");
    assert_eq!(r1.caret, "Dispatch `code-reviewer`".len());

    // the author already closed the backtick: no second one is added
    let r2 = apply("Dispatch `code` now.", 14, sugg(SuggestCtx::Name, "code-reviewer"));
    assert_eq!(r2.text, "Dispatch `code-reviewer` now.");

    // a directory keeps its slash and stays open, so no tick is closed over it
    let t3 = "see `docs/temp";
    let r3 = apply(t3, t3.len(), sugg(SuggestCtx::Path, "docs/templates/"));
    assert_eq!(r3.text, "see `docs/templates/");

    // a command carries its own slash, and the one the author typed is replaced
    let r4 = apply("then run /rev and stop", 13, sugg(SuggestCtx::Cmd, "/review-changes"));
    assert_eq!(r4.text, "then run /review-changes and stop");
}

/// A step's body is sometimes real markdown - a routing table. It renders, and rendering is
/// display only: the stored text is not touched by any of it.
#[test]
fn a_step_that_is_a_table_parses_as_a_table_and_the_source_is_untouched() {
    let md = "Intro.\n\n1. Assign the specialist agent per the routing table:\n\n\
              | Work | Agent |\n|------|-------|\n\
              | Code review | `code-reviewer` |\n| Tests | `qa-test` |\n\n2. Then stop.\n";
    let p = steps::parse(md);
    let g = with_steps(&p)[0];
    assert_eq!(g.steps.len(), 2, "the table was read as steps");

    let blocks = steps::parse_step_markdown(&g.steps[0].text_body);
    assert_eq!(blocks.iter().map(|b| b.kind()).collect::<Vec<_>>(), ["text", "table"]);
    let steps::MdBlock::Table { head, rows, .. } = &blocks[1] else { panic!("not a table") };
    assert_eq!(head, &["Work", "Agent"]);
    assert_eq!(rows, &[vec!["Code review", "`code-reviewer`"], vec!["Tests", "`qa-test`"]]);
    assert!(steps::step_markdown_is_rich(&blocks));

    // display only: parsing the step's markdown changed nothing that is written back
    assert_eq!(steps::serialize(&steps::parse(md)), md, "the file changed though only its display was parsed");
    // and the step still holds the pipe-delimited source, byte for byte
    assert!(g.steps[0].text_body.contains("|------|-------|"), "the stored step text was rewritten");

    // a plain paragraph is left as the pre-wrap text it has always been
    assert!(!steps::step_markdown_is_rich(&steps::parse_step_markdown("Run the deploy and stop.")));
}

/// Fall back rather than mangle. A half-parsed table looks authoritative and is wrong.
#[test]
fn markdown_that_is_only_nearly_markdown_falls_back_to_text() {
    let kinds = |t: &str| steps::parse_step_markdown(t).iter().map(|b| b.kind()).collect::<Vec<_>>();
    // no delimiter row
    assert_eq!(kinds("| Work | Agent |\n| Code review | x |"), ["text"]);
    // delimiter row with the wrong number of columns
    assert_eq!(kinds("| a | b |\n|---|\n| 1 | 2 |"), ["text"]);
    // a ragged body row
    assert_eq!(kinds("| a | b |\n|---|---|\n| 1 | 2 | 3 |"), ["text"]);
    // header and delimiter with no body is not a table
    assert_eq!(kinds("| a | b |\n|---|---|"), ["text"]);
    // but a well-formed one is
    assert_eq!(kinds("| a | b |\n|---|---|\n| 1 | 2 |"), ["table"]);

    // lists, and the boundary where one ends
    assert_eq!(kinds("Do this:\n- one\n- two\nand then stop."), ["text", "list", "text"]);
    let ol = steps::parse_step_markdown("   1. one\n   2. two");
    let steps::MdBlock::List { ordered, items } = &ol[0] else { panic!("not a list") };
    assert!(*ordered);
    assert_eq!(items.iter().map(|i| i.text.as_str()).collect::<Vec<_>>(), ["one", "two"]);

    // underscores are never italics: these files are full of snake_case
    let rich = |t: &str| steps::step_markdown_is_rich(&steps::parse_step_markdown(t));
    assert!(!rich("set MAX_RETRIES from the_config value"));
    assert!(rich("run `cargo test`"));
    assert!(rich("this is **required**"));

    // a link's href is a closed set, because it is the one value a browser acts on
    assert_eq!(steps::safe_href("https://example.com/x").as_deref(), Some("https://example.com/x"));
    assert_eq!(steps::safe_href("http://127.0.0.1:7420/").as_deref(), Some("http://127.0.0.1:7420/"));
    for bad in ["javascript:alert(1)", "JavaScript:alert(1)", "data:text/html,x", "docs/specs/05.md", "#anchor", "", "vbscript:x"] {
        assert_eq!(steps::safe_href(bad), None, "{bad} was accepted as a link target");
    }
}

/// Switching off the FIRST step renumbers what is left from 1, and the step that went away keeps
/// the number it had. Renumbering it too wrote `0.` into the file.
#[test]
fn a_disabled_step_keeps_its_number_and_never_becomes_zero() {
    let raw = read("review-changes.md");
    let mut p = steps::parse(&raw);
    let g = first_with_steps(&mut p);
    g.steps[0].disabled = true;
    g.dirty = true;
    let out = steps::serialize(&p);
    assert!(
        !out.split('\n').any(|l| l.strip_prefix("0.").is_some_and(|r| r.starts_with(char::is_whitespace))),
        "a step was renumbered to 0:\n{out}"
    );

    let rp = steps::parse(&out);
    let rg = with_steps(&rp)[0];
    assert_eq!(rg.steps[0].num, "1", "the disabled step lost its original number");
    let live: Vec<&str> = rg.steps.iter().filter(|s| !s.disabled).map(|s| s.num.as_str()).collect();
    assert_eq!(live, ["1", "2"], "the steps still standing did not renumber from 1");
}

/// The cut into prose and table parts is a PARTITION: every line lands in exactly one part, in
/// order, as the bytes it arrived as, so opening a step and changing nothing gives back the step.
#[test]
fn splitting_a_step_into_parts_is_the_exact_inverse_of_joining_them() {
    let round = |t: &str| steps::join_step_parts(&steps::split_step_parts(t));
    let cases = [
        "One plain sentence.",
        "",
        "Assign the agent:\n\n| Work | Agent |\n|------|-------|\n| Review | `x` |\n| Tests | `y` |",
        // trailing blank lines, ragged spacing, a table between two paragraphs
        "Before.\n\n| a | b |\n|:--|--:|\n| 1 | 2 |\n\nAfter, with   odd   spacing.\n",
        // a run that is only NEARLY a table stays prose and is edited as text
        "| a | b |\n| 1 | 2 |",
        // two tables, separated
        "| a |\n|---|\n| 1 |\n\n| b |\n|---|\n| 2 |",
    ];
    for c in cases {
        assert_eq!(round(c), c, "the split lost bytes for: {c:?}");
    }

    // and for every step of every fixture command, which is the real input
    for name in ["deploy.md", "review-changes.md", "sync-context.md"] {
        let p = steps::parse(&read(name));
        for g in &p.groups {
            for st in &g.steps {
                assert_eq!(round(&st.text_body), st.text_body, "{name} step {} did not survive the split", st.num);
            }
        }
    }

    // the shape the editor branches on
    let with_table = steps::split_step_parts("Intro:\n\n| a | b |\n|---|---|\n| 1 | 2 |");
    assert_eq!(with_table.iter().map(|p| p.kind()).collect::<Vec<_>>(), ["prose", "table"]);
    assert!(steps::step_parts_have_table(&with_table));
    assert!(!steps::step_parts_have_table(&steps::split_step_parts("Just prose.")));
}

/// A table nobody edited is written back as the bytes it arrived as, and a table edited in ONE
/// cell comes back with one line changed.
#[test]
fn a_table_edit_rewrites_the_row_it_touched_and_no_other() {
    let src = "Assign the agent:\n\n\
               | Work        | Agent |\n\
               |-------------|-------|\n\
               | Code review | `code-reviewer` |\n\
               | Tests       | `qa-test` |\n\
               | Deploy      | `devops` |";
    let parts = steps::split_step_parts(src);
    let t = table(&parts);

    // untouched: the same bytes, delimiter row and column padding included
    assert_eq!(steps::render_table_part(t), t.lines, "an untouched table was rewritten");

    // one cell, on the copy the dialog works on - Cancel must cost nothing
    let mut work = steps::copy_table_part(t);
    work.rows[1][1] = "`qa-test` and `debugger`".to_string();
    steps::sync_table_part(&mut work);
    let changed: Vec<&String> = work.lines.iter().enumerate().filter(|(i, l)| t.lines.get(*i) != Some(*l)).map(|x| x.1).collect();
    assert_eq!(changed.len(), 1, "a one-cell edit rewrote {} lines: {}", changed.len(), work.lines.join(" / "));
    assert_eq!(changed[0], "| Tests | `qa-test` and `debugger` |");
    // the copy is a copy
    assert_eq!(t.rows[1][1], "`qa-test`", "the dialog's grid wrote through to the page");

    // and what comes out parses back as the table it claims to be
    let joined = steps::join_step_parts(&[parts[0].clone(), StepPart::Table(work)]);
    let back_parts = steps::split_step_parts(&joined);
    let back = table(&back_parts);
    assert_eq!(back.head, ["Work", "Agent"]);
    assert_eq!(back.rows.iter().map(|r| r[0].as_str()).collect::<Vec<_>>(), ["Code review", "Tests", "Deploy"]);
    assert_eq!(back.rows[1][1], "`qa-test` and `debugger`");
}

/// Add and remove, for rows and columns, and the result still reads back as a table. The
/// refusals are the operations that would turn the grid into pipes the next time it was opened.
#[test]
fn the_grid_adds_and_removes_and_refuses_to_leave_nothing_behind() {
    let reparse = |p: &TablePart| table(&steps::split_step_parts(&p.lines.join("\n"))).clone();
    let first_table = |s: &str| match steps::split_step_parts(s).remove(0) {
        StepPart::Table(t) => t,
        other => panic!("not a table: {other:?}"),
    };
    let mut t = first_table("| a | b |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |");

    steps::table_add_row(&mut t, 1);
    t.rows[1] = vec!["new".into(), "row".into()];
    steps::sync_table_part(&mut t);
    assert_eq!(reparse(&t).rows, [["1", "2"], ["new", "row"], ["3", "4"]]);

    steps::table_add_column(&mut t, 2);
    t.head[2] = "c".into();
    steps::sync_table_part(&mut t);
    let r = reparse(&t);
    assert_eq!(r.head, ["a", "b", "c"]);
    assert!(r.rows.iter().all(|x| x.len() == 3));

    assert!(steps::table_remove_column(&mut t, 2), "removing a spare column was refused");
    assert_eq!(reparse(&t).head, ["a", "b"]);
    assert!(steps::table_remove_row(&mut t, 1), "removing a spare row was refused");
    assert_eq!(reparse(&t).rows, [["1", "2"], ["3", "4"]]);

    // the refusals
    let mut one = first_table("| a |\n|---|\n| 1 |");
    assert!(!steps::table_remove_row(&mut one, 0), "the last row was removed");
    assert!(!steps::table_remove_column(&mut one, 0), "the last column was removed");
    assert!(!steps::table_remove_row(&mut one, 7), "a row that does not exist was removed");

    // a new table is a table
    let f = reparse(&steps::new_table_part());
    assert_eq!(f.head.len(), 2);
    assert_eq!(f.rows.len(), 1);

    // and a table needs a sentence in front of it
    assert!(steps::append_table_part(&mut Vec::new()).is_none());
    assert!(steps::append_table_part(&mut steps::split_step_parts("")).is_none());
    let mut after = steps::split_step_parts("Assign the agent:");
    assert!(steps::append_table_part(&mut after).is_some(), "a table was refused after real prose");
    assert_eq!(after.iter().map(|p| p.kind()).collect::<Vec<_>>(), ["prose", "table"]);
    assert!(
        steps::join_step_parts(&after).starts_with("Assign the agent:\n\n|"),
        "the new table did not get the blank line that makes it a block"
    );
}

/// A pipe inside a cell is escaped on the way out and unescaped on the way back, so the round
/// trip is lossless and a cell can hold `a | b` without ending the row.
#[test]
fn a_pipe_typed_into_a_cell_survives_the_round_trip() {
    let mut parts = steps::split_step_parts("| a | b |\n|---|---|\n| 1 | 2 |");
    let t = table_mut(&mut parts);
    t.rows[0][0] = "cargo test | tee log".to_string();
    steps::sync_table_part(t);
    assert_eq!(t.lines[2], "| cargo test \\| tee log | 2 |");
    let back_parts = steps::split_step_parts(&t.lines.join("\n"));
    assert_eq!(table(&back_parts).rows, [["cargo test | tee log", "2"]], "the escaped pipe did not read back as one cell");

    // a newline pasted into a cell is flattened rather than allowed to end the row
    assert_eq!(steps::cell_source("one\ntwo"), "one two");
    assert_eq!(steps::cell_source("  padded  "), "padded");

    // a row whose cell holds a pipe is still recognised as unchanged; padded, so a needless
    // re-render would be VISIBLE
    let same_parts = steps::split_step_parts("| a | b |\n|---|---|\n| x \\| y    |  2 |");
    let same = table(&same_parts);
    assert_eq!(steps::render_table_part(same), same.lines, "a row holding an escaped pipe was rewritten");

    // and the reader handles an escape it did not write
    let hand = steps::parse_step_markdown("| cmd | note |\n|---|---|\n| `a \\| b` | pipes |");
    assert_eq!(hand.iter().map(|b| b.kind()).collect::<Vec<_>>(), ["table"]);
    let steps::MdBlock::Table { rows, .. } = &hand[0] else { panic!("not a table") };
    assert_eq!(rows, &[vec!["`a | b`", "pipes"]]);
}

/// The whole path, end to end: read a file, edit one cell of a step's table, write it back. The
/// only line that moved is the row that was edited.
#[test]
fn editing_a_table_cell_leaves_every_other_line_of_the_file_alone() {
    let md = [
        "---",
        "description: Implement a functional requirement.",
        "---",
        "",
        "Implement **$1**.",
        "",
        "## Steps",
        "",
        "1. Read the FR in `docs/specs/05-functional-requirements.md`.",
        "2. Assign the specialist agent per the routing table:",
        "",
        "| Work        | Agent |",
        "|-------------|-------|",
        "| Code review | `code-reviewer` |",
        "| Tests       | `qa-test` |",
        "",
        "3. Run `/review-changes`.",
        "",
        "On failure: stop and report which acceptance criteria are unmet.",
        "",
    ]
    .join("\n");

    let mut p = steps::parse(&md);
    let st = &mut first_with_steps(&mut p).steps[1];

    // exactly what the editor does: split, edit the grid on a copy, apply, join, and hand the
    // text back through the one sanctioned setter
    let mut parts = steps::split_step_parts(&st.text_body);
    let t = table_mut(&mut parts);
    let mut work = steps::copy_table_part(t);
    work.rows[1][1] = "`qa-test`, then `code-reviewer`".to_string();
    steps::sync_table_part(&mut work);
    t.head = work.head;
    t.align = work.align;
    t.rows = work.rows;
    t.src = work.src;
    steps::sync_table_part(t);
    steps::set_step_text(st, &steps::join_step_parts(&parts));

    let out = steps::serialize(&p);
    let a: Vec<&str> = md.split('\n').collect();
    let b: Vec<&str> = out.split('\n').collect();
    assert_eq!(a.len(), b.len(), "the file changed length: {out}");
    let moved: Vec<usize> = (0..a.len()).filter(|i| a[*i] != b[*i]).collect();
    assert_eq!(moved, [14], "lines other than the edited row changed: {out}");
    assert_eq!(b[14], "| Tests | `qa-test`, then `code-reviewer` |");

    for keep in [
        "description: Implement a functional requirement.",
        "## Steps",
        "Implement **$1**.",
        "On failure: stop and report which acceptance criteria are unmet.",
    ] {
        assert!(out.contains(keep), "the serializer dropped: {keep}");
    }
    // and the step still numbers 2, because nothing reordered
    assert!(out.split('\n').any(|l| l.starts_with("2. Assign the specialist agent")), "the step lost its number");

    // opening the editor and changing NOTHING writes nothing
    let mut p2 = steps::parse(&md);
    let st2 = &mut first_with_steps(&mut p2).steps[1];
    let same = steps::join_step_parts(&steps::split_step_parts(&st2.text_body));
    steps::set_step_text(st2, &same);
    assert_eq!(steps::serialize(&p2), md, "applying a step unchanged rewrote the file");
}

// ---------------------------------------------------------------------------------------------
// The three editor helpers the desktop step dialog calls, on top of the JS.
// ---------------------------------------------------------------------------------------------

/// `reorder` is the panel's drop: same group only, renumbered on save, the closing prose stays
/// last, and moving a step back restores the file.
#[test]
fn reorder_moves_within_a_group_and_renumbers() {
    let raw = read("review-changes.md");
    let mut p = steps::parse(&raw);
    let gi = p.groups.iter().position(|g| !g.steps.is_empty()).unwrap();
    steps::reorder(&mut p, gi, 0, 2).unwrap();
    assert!(p.groups[gi].dirty);
    let out = steps::serialize(&p);
    let rp = steps::parse(&out);
    let rg = with_steps(&rp)[0];
    assert_eq!(nums(rg), ["1", "2", "3"]);
    assert!(rg.steps[0].text.starts_with("Dispatch"), "{out}");
    assert!(rg.steps[2].text_body.starts_with("Get the diff"), "{out}");
    assert!(out.trim_end().ends_with("Reviewing is not approving."));

    let mut back = steps::parse(&out);
    steps::reorder(&mut back, gi, 2, 0).unwrap();
    assert_eq!(steps::serialize(&back), raw, "moving the step back did not restore the file");

    // the no-op and the refusals
    let mut q = steps::parse(&raw);
    steps::reorder(&mut q, gi, 1, 1).unwrap();
    assert!(!q.groups[gi].dirty, "a drop onto itself dirtied the group");
    assert!(steps::reorder(&mut q, gi, 0, 3).is_err());
    assert!(steps::reorder(&mut q, 99, 0, 1).is_err());
}

/// `set_enabled` uses `can_disable_step`'s rule, and round-trips.
#[test]
fn set_enabled_refuses_a_terminator_and_round_trips() {
    let raw = read("review-changes.md");
    let mut p = steps::parse(&raw);
    let gi = p.groups.iter().position(|g| !g.steps.is_empty()).unwrap();
    steps::set_enabled(&mut p, gi, 1, true).unwrap();
    assert!(!p.groups[gi].dirty, "enabling an enabled step dirtied the group");
    steps::set_enabled(&mut p, gi, 1, false).unwrap();
    let off = steps::serialize(&p);
    assert!(off.contains("<!-- harness-view:disabled-step"));
    let mut rp = steps::parse(&off);
    steps::set_enabled(&mut rp, gi, 1, true).unwrap();
    assert_eq!(steps::serialize(&rp), raw);

    let mut q = steps::parse("1. one\n2. run x --> y\n");
    let err = steps::set_enabled(&mut q, 0, 1, false).unwrap_err();
    assert!(err.contains("-->"), "{err}");
    assert!(!q.groups[0].steps[1].disabled);
    assert!(steps::set_enabled(&mut q, 0, 9, false).is_err());
}

/// `retitle` is `set_step_text` behind `step_text_issue`, and keeps the closing prose with the
/// section.
#[test]
fn retitle_rewrites_one_step_and_refuses_empty_text() {
    let raw = read("review-changes.md");
    let mut p = steps::parse(&raw);
    let gi = p.groups.iter().position(|g| !g.steps.is_empty()).unwrap();
    steps::retitle(&mut p, gi, 2, "Rebuild the graph.\r\nThen stop.  \n").unwrap();
    let out = steps::serialize(&p);
    assert!(out.contains("3. Rebuild the graph.\n   Then stop.\n\nReviewing is not approving."), "{out}");
    assert!(out.starts_with(&raw[..raw.find("3. Rebuild").unwrap()]), "bytes before the step moved");

    assert_eq!(steps::retitle(&mut p, gi, 0, "  \n").unwrap_err(), "a step needs some text");
    assert_eq!(steps::retitle(&mut p, gi, 0, "\nx").unwrap_err(), "a step cannot begin with a blank line");
    assert!(steps::retitle(&mut p, gi, 5, "x").is_err());
}

/// Completion carets are char indices: a multi-byte character before the token moves nothing.
#[test]
fn completion_positions_are_char_indices() {
    let t = "日本 `code";
    let ctx = steps::completion_context(t, t.chars().count()).unwrap();
    assert_eq!((ctx.start, ctx.end), (4, 8));
    let r = steps::apply_completion(t, Some(&ctx), Some(&sugg(SuggestCtx::Name, "code-reviewer")));
    assert_eq!(r.text, "日本 `code-reviewer`");
    assert_eq!(r.caret, r.text.chars().count());
    // the mention opens on `@` alone and writes the citation the file uses
    let m = steps::completion_context("see @", 5).unwrap();
    assert_eq!(m.kind, steps::CtxKind::Mention);
    let r = steps::apply_completion("see @", Some(&m), Some(&sugg(SuggestCtx::Name, "code-reviewer")));
    assert_eq!(r.text, "see `code-reviewer`");
    assert_eq!(steps::completion_context("a@b", 2), None);
}
