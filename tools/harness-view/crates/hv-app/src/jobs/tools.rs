//! The job of the Tools page (ADR 0013): one thread per plan, write or undo, for the tab it was
//! asked in. It hands `tools::port` what the user confirmed and posts the answer to the worker; it
//! never touches Slint. It takes the tab's place of an operation, so nothing else writes in the folder
//! meanwhile, the app is not replaced, and the tab is not closed unasked.

use super::ops;
use crate::worker::{Cmd, Post};
use hv_core::i18n::tr;
use hv_core::ops::Cancel;
use hv_core::tools::port::{self, Outcome, Plan};
use hv_core::view::Msg as PageMsg;
use hv_core::view::tools::{Msg, add};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Run `work` on its own thread and post what `answer` makes of its result. A tab that is busy gets
/// a refusal, and so does a run that broke: the page never waits for an answer that does not come.
fn run<T: Send + 'static>(
    post: Post,
    work: impl FnOnce(&Cancel) -> Result<T, String> + Send + 'static,
    answer: impl Fn(Result<T, String>) -> add::Msg + Send + Sync + 'static,
) {
    let answer = Arc::new(answer);
    let say = {
        let (post, answer) = (post.clone(), answer.clone());
        move |r| post.send(Cmd::Page(PageMsg::Tools(Msg::Add(answer(r)))))
    };
    let Some((cancel, over)) = ops::hold(&post) else {
        return say(Err(tr("Something else is running in this folder. Try again when it is done.")));
    };
    let told = say.clone();
    let spawned = std::thread::Builder::new().name("hv-tools".into()).spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&cancel)));
        // The place is free before the answer is there, so the next step is not refused.
        drop(over);
        told(result.unwrap_or_else(|_| Err(tr("The run broke off. Reload the folder to see what is there."))));
    });
    if let Err(e) = spawned {
        hv_core::log::error(format!("could not start the tools thread: {e}"));
        say(Err(tr("The run could not start.")));
    }
}

/// Look at what adding `tools` would write. Nothing is written.
pub fn plan(post: Post, id: u64, root: PathBuf, tools: Vec<String>, pointers: Option<bool>) {
    let work = move |cancel: &Cancel| {
        let ids: Vec<&str> = tools.iter().map(String::as_str).collect();
        port::plan(&root, &ids, pointers, cancel).map(Arc::new)
    };
    run(post, work, move |r| add::Msg::Planned(id, r));
}

/// Write the plan the user confirmed; `typed` is what was typed for it.
pub fn write(post: Post, id: u64, plan: Arc<Plan>, typed: String) {
    let reload = post.clone();
    let work = move |_: &Cancel| {
        let r = port::apply(&plan, &typed);
        note(&format!("adding {}", plan.tools.join(", ")), &plan.root, &r);
        reload.send(Cmd::Reload);
        r
    };
    run(post, work, move |r| add::Msg::Did(id, r));
}

/// Take the last change of the folder back.
pub fn undo(post: Post, id: u64, root: PathBuf) {
    let reload = post.clone();
    let work = move |_: &Cancel| {
        let r = port::undo(&root);
        note("undoing the last change", &root, &r);
        reload.send(Cmd::Reload);
        r
    };
    run(post, work, move |r| add::Msg::Did(id, r));
}

fn note(what: &str, root: &Path, r: &Result<Outcome, String>) {
    let at = hv_core::paths::shown(root);
    match r {
        Ok(Outcome { done, kept, failed: None }) => hv_core::log::log(format!("tools: {what} in {at}: {} files, {} kept", done.len(), kept.len())),
        Ok(Outcome { done, failed: Some((path, why)), .. }) => hv_core::log::warn(format!("tools: {what} in {at} stopped at {path} after {} files: {why}", done.len())),
        Err(why) => hv_core::log::warn(format!("tools: {what} in {at}: nothing written: {why}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::Mail;
    use hv_core::scan::Files;
    use hv_core::testkit::Sandbox;
    use hv_core::tools;
    use hv_core::view::tools::add::{Ask, Change, Known, Phase, update, view};
    use std::collections::BTreeMap;
    use std::fs;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Duration;

    type Tree = BTreeMap<String, Vec<u8>>;

    /// Every file and folder, apart from what the lock leaves in `.claude/state/`.
    fn tree(root: &Path) -> Tree {
        fn walk(root: &Path, dir: &Path, out: &mut Tree) {
            for e in fs::read_dir(dir).unwrap() {
                let p = e.unwrap().path();
                let rel = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                if rel == ".claude/state" {
                    continue;
                }
                if p.is_dir() {
                    out.insert(format!("{rel}/"), Vec::new());
                    walk(root, &p, out);
                } else {
                    out.insert(rel, fs::read(&p).unwrap());
                }
            }
        }
        let mut out = Tree::new();
        walk(root, root, &mut out);
        out
    }

    fn put(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn harness(root: &Path) {
        for (rel, text) in [
            ("AGENTS.md", "# Contract\n"),
            ("CLAUDE.md", "@AGENTS.md\n"),
            (".claude/settings.json", r#"{"hooks": {"PreToolUse": [{"matcher": "Read", "hooks": [{"type": "command", "command": "bash .claude/hooks/protect-secrets.sh"}]}]}}"#),
            (".claude/rules/api.md", "---\npaths:\n  - \"src/api/**\"\n---\n\n# API\n"),
            (".claude/agents/dev.md", "---\nname: dev\ndescription: Writes.\ntools: Read, Edit\n---\nWrite.\n"),
            (".claude/skills/notes/SKILL.md", "---\nname: notes\ndescription: Notes.\n---\nDraft.\n"),
            (".claude/commands/deploy.md", "Deploy.\n"),
            (".claude/hooks/protect-secrets.sh", "exit 0\n"),
        ] {
            put(root, rel, text);
        }
    }

    /// What the job posts, as the worker would hand it to the page. The tab is free again by then.
    fn answer(rx: &Receiver<Mail>, page: &mut Option<Change>, root: &Path) {
        loop {
            let mail = rx.recv_timeout(Duration::from_secs(120)).expect("the job answers");
            if let Cmd::Page(PageMsg::Tools(Msg::Add(m))) = mail.cmd {
                return update(page, m, root);
            }
        }
    }

    /// The whole way of the page with the real porter, for each tool: a plan writes nothing, a wrong
    /// word writes nothing, the confirmed plan writes its files and no other, and undo leaves the
    /// folder as it was.
    #[test]
    fn a_tool_is_added_after_the_confirmation_only_and_taken_back() {
        let sb = Sandbox::new();
        let root = sb.dir.join("made");
        fs::create_dir_all(&root).unwrap();
        harness(&root);
        let (tx, rx) = channel();
        let post = Post { tx, tab: None };
        let report = || tools::to_json(&tools::detect(&Files::new(&root)));
        let before = tree(&root);
        for (n, tool) in ["codex", "antigravity", "opencode"].into_iter().enumerate() {
            let id = 10 * n as u64;
            let mut page = None;
            let ask = Ask::Files { tools: vec![tool.into()], update: false, pointers: None };
            update(&mut page, add::Msg::Begin(id, ask), &root);
            plan(post.clone(), id, root.clone(), vec![tool.into()], None);
            answer(&rx, &mut page, &root);
            let v = view(&report(), page.as_ref().unwrap());
            assert_eq!((v.phase, v.ready), (Phase::Asking, true), "{tool}: {}", v.said_text);
            assert_eq!(tree(&root), before, "{tool}: written before the confirmation");
            assert!(v.sections[0].title.contains("does not get") && !v.sections[0].lines.is_empty(), "{tool}");
            assert_eq!(v.cautions.iter().any(|c| c.0 == "Nothing blocks a call of OpenCode"), tool == "opencode", "{:?}", v.cautions);
            assert_eq!(v.phrase.is_empty(), tool == "opencode");
            let the_plan = v.plan.clone().unwrap();

            if !v.phrase.is_empty() {
                update(&mut page, add::Msg::Confirmed(id), &root);
                write(post.clone(), id, the_plan.clone(), "yes".into());
                answer(&rx, &mut page, &root);
                assert_eq!(page.as_ref().unwrap().phase, Phase::Failed);
                assert_eq!(tree(&root), before, "{tool}: written without the words");
                page.as_mut().unwrap().phase = Phase::Asking;
            }
            update(&mut page, add::Msg::Confirmed(id), &root);
            write(post.clone(), id, the_plan.clone(), v.phrase.clone());
            answer(&rx, &mut page, &root);
            let v = view(&report(), page.as_ref().unwrap());
            assert_eq!((v.phase, v.can_undo), (Phase::Done, true), "{tool}: {}", v.said_text);
            let mut want: Tree = before.clone();
            want.extend(the_plan.files.iter().filter_map(|f| Some((f.path.clone(), f.bytes.clone()?))));
            let files = |t: Tree| t.into_iter().filter(|(k, _)| !k.ends_with('/')).collect::<Tree>();
            assert_eq!(files(tree(&root)), files(want), "{tool}: not what the page listed");
            assert_eq!(Known::of(&root, false).recorded, [tool]);

            update(&mut page, add::Msg::Leave, &root);
            update(&mut page, add::Msg::Begin(id + 1, Ask::Undo), &root);
            let v = view(&report(), page.as_ref().unwrap());
            assert!(v.ready && v.table.total == the_plan.files.len(), "{tool}: {:?}", v.table);
            update(&mut page, add::Msg::Confirmed(id + 1), &root);
            undo(post.clone(), id + 1, root.clone());
            answer(&rx, &mut page, &root);
            assert_eq!(page.as_ref().unwrap().phase, Phase::Done);
            assert_eq!(tree(&root), before, "{tool}: undo left something");
        }
    }

    /// A file that somebody has under a name of the plan stays, a folder that changed since the plan
    /// stops in words, and undo names what it keeps.
    #[test]
    fn what_somebody_wrote_stays_and_the_page_says_so() {
        let sb = Sandbox::new();
        let root = sb.dir.join("made");
        fs::create_dir_all(&root).unwrap();
        harness(&root);
        put(&root, ".codex/agents/dev.toml", "name = \"mine\"\n");
        let (tx, rx) = channel();
        let post = Post { tx, tab: None };
        let mut page = None;
        let ask = |page: &mut Option<Change>, id| {
            update(page, add::Msg::Begin(id, Ask::Files { tools: vec!["codex".into()], update: false, pointers: Some(false) }), &root);
            plan(post.clone(), id, root.clone(), vec!["codex".into()], Some(false));
            answer(&rx, page, &root);
            let report = tools::to_json(&tools::detect(&Files::new(&root)));
            view(&report, page.as_ref().unwrap())
        };
        let go = |page: &mut Option<Change>, id, v: &add::ChangeView| {
            update(page, add::Msg::Confirmed(id), &root);
            write(post.clone(), id, v.plan.clone().unwrap(), v.phrase.clone());
            answer(&rx, page, &root);
            let report = tools::to_json(&tools::detect(&Files::new(&root)));
            view(&report, page.as_ref().unwrap())
        };
        let v = ask(&mut page, 1);
        assert_eq!(v.pointers, Some(false));
        assert!(v.cautions.iter().any(|c| c.0 == "1 file is yours and stays as it is"), "{:?}", v.cautions);
        // The source of nothing planned, and one of the plan's own files.
        put(&root, ".codex/hooks.json", "{}\n");
        let v = go(&mut page, 1, &v);
        assert_eq!(v.phase, Phase::Failed);
        assert!(v.said_text.starts_with(".codex/hooks.json changed since the plan was made"), "{}", v.said_text);
        fs::remove_file(root.join(".codex/hooks.json")).unwrap();

        let v = ask(&mut page, 2);
        let v = go(&mut page, 2, &v);
        assert_eq!(v.phase, Phase::Done, "{}", v.said_text);
        assert_eq!(fs::read_to_string(root.join(".codex/agents/dev.toml")).unwrap(), "name = \"mine\"\n");
        put(&root, ".codex/hooks.json", "{\"mine\": 1}\n");
        update(&mut page, add::Msg::Begin(3, Ask::Undo), &root);
        let report = tools::to_json(&tools::detect(&Files::new(&root)));
        assert!(view(&report, page.as_ref().unwrap()).cautions[0].1.contains(".codex/hooks.json"));
        update(&mut page, add::Msg::Confirmed(3), &root);
        undo(post.clone(), 3, root.clone());
        answer(&rx, &mut page, &root);
        let v = view(&report, page.as_ref().unwrap());
        assert!(v.tone == "caution" && v.said_text.contains(".codex/hooks.json"), "{} {}", v.said, v.said_text);
        assert_eq!(fs::read_to_string(root.join(".codex/hooks.json")).unwrap(), "{\"mine\": 1}\n");
    }
}
