//! The Assess page: callbacks to `view::assess::Msg`, and the view into `AssessState`.

use super::Ctx;
use crate::convert::{int, s, texts, txt};
use crate::state::UiState;
use crate::worker::Cmd;
use crate::{AppWindow, AssessCategory, AssessChange, AssessFinding, AssessFix, AssessRule, AssessState, Dialogs, Nav, Selection};
use hv_core::view::assess::{Msg, Status, View};
use hv_core::view::{Msg as PageMsg, PageId};
use slint::ComponentHandle;

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<AssessState>();
    crate::state::with(|st| {
        g.set_categories(st.assess.categories.model());
        g.set_fix_first(st.assess.fix_first.model());
        g.set_findings(st.assess.findings.model());
        g.set_changes(st.assess.changes.model());
        g.set_rubric(st.assess.rubric.model());
        g.set_not_measured(st.assess.not_measured.model());
    });
    let c = ctx.clone();
    g.on_set_filter(move |f| c.send(Cmd::Page(PageMsg::Assess(Msg::Filter(f.to_string())))));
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
    let c = ctx.clone();
    g.on_clear_compare(move || c.send(Cmd::Page(PageMsg::Assess(Msg::ClearCompare))));
    let c = ctx.clone();
    g.on_toggle_rubric(move |on| c.send(Cmd::Page(PageMsg::Assess(Msg::ShowRubric(on)))));
    let weak = ui.as_weak();
    g.on_jump(move |node| {
        let Some(ui) = weak.upgrade() else { return };
        ui.global::<Selection>().set_node(node);
        ui.global::<Nav>().invoke_navigate(PageId::Harness.index());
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
    g.set_total_findings(int(v.total_findings as i64));
    g.set_filter(s(&v.filter));
    g.set_method(txt(&v.method));
    g.set_show_rubric(v.show_rubric);
    g.set_diagnostics(txt(v.diagnostics.join(" ")));
    g.set_has_changes(v.changes.is_some());
    let changes = v.changes.unwrap_or_default();
    g.set_changes_source(txt(&changes.source));
    g.set_changes_from(txt(&changes.overall_from));
    g.set_changes_to(txt(&changes.overall_to));
    g.set_changes_problem(txt(&changes.problem));

    let r = &st.assess;
    r.categories.sync(
        v.categories
            .iter()
            .map(|c| AssessCategory {
                name: txt(&c.name),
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
                rubric: txt(&x.rubric),
                text: txt(&x.text),
                count: int(x.count),
                effort: int(x.effort),
                after: int(x.overall_after),
            })
            .collect(),
    );
    r.findings.sync(
        v.findings
            .iter()
            .map(|f| AssessFinding {
                severity: s(&f.severity),
                rubric: txt(&f.rubric),
                category: txt(&f.category),
                title: txt(&f.title),
                why: txt(&f.why),
                fix: txt(&f.fix),
                evidence: txt(&f.evidence),
                node: s(&f.node),
            })
            .collect(),
    );
    r.changes.sync(
        changes
            .items
            .iter()
            .map(|c| AssessChange { kind: s(&c.kind), rubric: txt(&c.rubric), title: txt(&c.title) })
            .collect(),
    );
    r.rubric.sync(
        v.rubric
            .iter()
            .map(|x| AssessRule {
                id: txt(&x.id),
                category: txt(&x.category),
                severity: s(&x.severity),
                weight: int(x.weight),
                text: txt(&x.text),
            })
            .collect(),
    );
    r.not_measured.sync(texts(&v.not_measured));
}
