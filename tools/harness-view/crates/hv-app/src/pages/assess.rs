//! The Assess page: callbacks to `view::assess::Msg`, and the view into `AssessState`.

use super::Ctx;
use crate::convert::{int, s, texts, txt};
use crate::state::UiState;
use crate::worker::Cmd;
use crate::{AppWindow, AssessCategory, AssessDetail, AssessFix, AssessRule, AssessState, AssessTool, Dialogs, Nav, PromptDialogState, Selection, table, toasts};
use hv_core::view::assess::{Msg, Status, Tab, View, What, rule_of_group};
use hv_core::view::{Msg as PageMsg, PageId, tools};
use slint::ComponentHandle;

/// What a copy button named: `AssessState.copy`.
fn what(kind: &str, key: &str) -> What {
    match kind {
        "one" => What::One(key.into()),
        "rule" => What::Rule(key.into()),
        "group" => What::Rule(rule_of_group(key).into()),
        "ticked" => What::Ticked,
        "board" => What::Board,
        _ => What::All,
    }
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<AssessState>();
    crate::state::with(|st| {
        g.set_categories(st.assess.categories.model());
        g.set_fix_first(st.assess.fix_first.model());
        g.set_tools(st.assess.tools.model());
        g.set_rubric(st.assess.rubric.model());
        g.set_not_measured(st.assess.not_measured.model());
    });
    // One closure per message: the page says what happened, hv-core decides.
    let c = ctx.clone();
    let tell = move |m: Msg| c.send(Cmd::Page(PageMsg::Assess(m)));
    let t = tell.clone();
    g.on_show_tab(move |i| t(Msg::Show(Tab::from_index(i))));
    let t = tell.clone();
    g.on_ask(move |what, value| {
        if let Some(m) = table::asked(&what, &value) {
            t(Msg::Table(m));
        }
    });
    let t = tell.clone();
    g.on_ask_changes(move |what, value| {
        if let Some(m) = table::asked(&what, &value) {
            t(Msg::ChangesTable(m));
        }
    });
    let t = tell.clone();
    g.on_find(move |words| t(Msg::Find(words.to_string())));
    let t = tell.clone();
    g.on_tick(move |k, on| t(Msg::Tick(k.to_string(), on)));
    let t = tell.clone();
    g.on_tick_shown(move |on| t(Msg::TickShown(on)));
    let t = tell.clone();
    g.on_clear_ticks(move || t(Msg::ClearTicks));
    let t = tell.clone();
    g.on_open(move |k| t(Msg::Open(k.to_string())));
    let t = tell.clone();
    g.on_preview(move |kind, key| t(Msg::Preview(Some(what(&kind, &key)))));
    let t = tell.clone();
    g.on_set_prompt_lang(move |i| t(Msg::PromptLang(if i == 1 { "ja" } else { "en" }.into())));
    let c = ctx.clone();
    g.on_copy(move |kind, key| c.send(Cmd::CopyPrompt(what(&kind, &key))));
    let d = ui.global::<PromptDialogState>();
    let weak = ui.as_weak();
    d.on_copy(move || {
        if let Some(ui) = weak.upgrade() {
            toasts::copy_shown(&ui);
            ui.global::<PromptDialogState>().invoke_close();
        }
    });
    let (t, weak) = (tell.clone(), ui.as_weak());
    d.on_close(move || {
        let Some(ui) = weak.upgrade() else { return };
        ui.global::<Dialogs>().set_open(s(""));
        if ui.global::<PromptDialogState>().get_live() {
            t(Msg::Preview(None));
        }
    });
    let c = ctx.clone();
    g.on_compare(move || {
        // The folder this was asked in, also when another tab is clicked beside the file dialog.
        let here = c.here();
        let picked = rfd::FileDialog::new()
            .set_title(hv_core::i18n::tr("Compare with a saved report"))
            .add_filter("JSON", &["json"])
            .pick_file();
        if let Some(path) = picked {
            here.send(Cmd::Page(PageMsg::Assess(Msg::Compare(path))));
        }
    });
    let t = tell.clone();
    g.on_clear_compare(move || t(Msg::ClearCompare));
    let weak = ui.as_weak();
    g.on_jump(move |node| {
        let Some(ui) = weak.upgrade() else { return };
        ui.global::<Selection>().set_node(node);
        ui.global::<Nav>().invoke_navigate(PageId::Harness.index());
    });
    let (c, weak) = (ctx.clone(), ui.as_weak());
    g.on_open_tool(move |id| {
        let Some(ui) = weak.upgrade() else { return };
        c.send(Cmd::Page(PageMsg::Tools(tools::Msg::Open(id.to_string()))));
        ui.global::<Nav>().invoke_navigate(PageId::Tools.index());
    });
    let weak = ui.as_weak();
    g.on_open_repo(move || {
        if let Some(ui) = weak.upgrade() {
            ui.global::<Dialogs>().set_open(s("repo"));
        }
    });
}

pub fn apply(ui: &AppWindow, st: &mut UiState, v: View) {
    let g = ui.global::<AssessState>();
    g.set_status(match v.status {
        Status::Loading => 0,
        Status::Empty => 1,
        Status::Normal => 2,
        Status::Error => 3,
    });
    g.set_message(txt(&v.message));
    g.set_has_overall(v.overall.is_some());
    g.set_overall(int(v.overall.unwrap_or(0)));
    g.set_capped(v.capped_by_safety);
    g.set_purposes(txt(&v.purposes));
    g.set_high(int(v.counts.high));
    g.set_medium(int(v.counts.medium));
    g.set_low(int(v.counts.low));
    g.set_info(int(v.counts.info));
    g.set_total_findings(int(v.findings.len() as i64));
    g.set_tab(v.tab.index());
    g.set_method(txt(&v.method));
    g.set_diagnostics(txt(v.diagnostics.join(" ")));
    g.set_prompt_lang(i32::from(v.prompt_ja));
    g.set_ticked(int(v.ticked as i64));
    g.set_ticked_hidden(int(v.ticked_hidden as i64));
    g.set_all_ticked(v.all_ticked);
    g.set_detail(v.detail.as_ref().map(detail).unwrap_or_default());
    match &v.preview {
        Some(p) => toasts::show_prompt(ui, &p.text, p.included, p.total, p.chars, true),
        // Its findings are gone, or another folder is on screen.
        None if ui.global::<Dialogs>().get_open() == "prompt" && ui.global::<PromptDialogState>().get_live() => ui.global::<Dialogs>().set_open(s("")),
        None => {}
    }
    g.set_has_changes(v.changes.is_some());
    let changes = v.changes.unwrap_or_default();
    g.set_changes_source(txt(&changes.source));
    g.set_changes_from(txt(&changes.overall_from));
    g.set_changes_to(txt(&changes.overall_to));
    g.set_changes_problem(txt(&changes.problem));
    g.set_findings(st.assess.findings.data(&v.table, &v.chips, 1));
    g.set_changes(st.assess.changes.data(&changes.table, &changes.chips, 1));

    let r = &st.assess;
    let w = &v.works_with;
    g.set_tools_not_set_up(txt(&w.not_set_up));
    g.set_tools_note(txt(&w.note));
    r.tools.sync(w.tools.iter().map(|t| AssessTool { id: s(&t.id), name: txt(&t.name), state: txt(&t.state), tone: s(&t.tone), hint: txt(&t.hint) }).collect());
    r.categories.sync(
        v.categories
            .iter()
            .map(|c| AssessCategory {
                key: s(&c.label),
                label: txt(&c.label),
                applies: c.score.is_some(),
                score: int(c.score.unwrap_or(0)),
                findings: int(c.findings),
            })
            .collect(),
    );
    r.fix_first.sync(
        v.fix_first
            .iter()
            .map(|x| AssessFix {
                rubric: s(&x.rubric),
                severity: s(&x.severity),
                text: txt(&x.text),
                count: int(x.count),
                effort: int(x.effort),
                after: int(x.overall_after),
            })
            .collect(),
    );
    r.rubric.sync(
        v.rubric
            .iter()
            .map(|x| AssessRule {
                id: txt(&x.id),
                category: txt(&x.category),
                severity: s(&x.severity),
                text: txt(&x.text),
            })
            .collect(),
    );
    r.not_measured.sync(texts(&v.not_measured));
}

fn detail(d: &hv_core::view::assess::Detail) -> AssessDetail {
    let f = &d.finding;
    AssessDetail {
        key: s(&f.key),
        severity: s(&f.severity),
        rubric: s(&f.rubric),
        category: txt(&f.category),
        title: txt(&f.title),
        why: txt(&f.why),
        fix: txt(&f.fix),
        evidence: txt(&f.evidence),
        file: s(f.evidence.rsplit_once(':').filter(|(_, line)| line.parse::<u32>().is_ok()).map_or(f.evidence.as_str(), |(file, _)| file)),
        node: s(&f.node),
        done: txt(&d.done),
        same_rule: int(d.same_rule as i64),
    }
}
