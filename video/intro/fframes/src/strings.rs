//! On-screen text, English and Japanese. Spoken text and captions are not here: they come from
//! SCRIPT.md / SCRIPT.ja.md through data/timing.<lang>.json. Nothing here carries a figure; every
//! number on screen is read from data/figures.json where it is drawn.

use crate::data::CategoryScore;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    Ja,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Ja => "ja",
        }
    }
}

pub struct LeanRow {
    pub icon: &'static str,
    pub title: &'static str,
    pub text: &'static str,
    pub sub: &'static str,
}

pub struct CtlRow {
    pub icon: &'static str,
    pub text: &'static str,
    pub sub: &'static str,
}

/// The words of the harness-view window: the app's own strings (its English source texts and
/// tools/harness-view/i18n/ja), so the picture says what the app says.
pub struct App {
    lang: Lang,
    pub repo: &'static str,
    pub nav: [&'static str; 9],
    pub reload: &'static str,
    pub flow: &'static str,
    pub force: &'static str,
    pub list: &'static str,
    pub find: &'static str,
    /// instruction, agent, rule, command, hook, module
    pub kinds: [&'static str; 6],
    pub off: &'static str,
    pub ask_body: &'static str,
    pub cancel: &'static str,
    pub disable: &'static str,
    pub purposes: &'static str,
    pub overall: &'static str,
    /// high, medium, low, info
    pub severity: [&'static str; 4],
    pub categories: &'static str,
    pub fix_first: &'static str,
    pub findings: &'static str,
    pub all: &'static str,
    pub compare: &'static str,
    pub fix_label: &'static str,
    pub show_in: &'static str,
    pub how: &'static str,
    pub no_model: &'static str,
}

impl App {
    pub fn nodes(&self, n: usize) -> String {
        match self.lang {
            Lang::En => format!("{n} nodes"),
            Lang::Ja => format!("{n}個のノード"),
        }
    }
    pub fn ask(&self, name: &str) -> String {
        match self.lang {
            Lang::En => format!("Disable {name}?"),
            Lang::Ja => format!("{name} を無効にしますか?"),
        }
    }
    pub fn findings_n(&self, n: u32) -> String {
        match self.lang {
            Lang::En if n == 1 => format!("{n} finding"),
            Lang::En => format!("{n} findings"),
            Lang::Ja => format!("指摘 {n}件"),
        }
    }
    /// What follows a "fix these first" line: one finding of the rule, its effort, the score after.
    pub fn fix_note(&self, effort: u32, after: u32) -> String {
        match self.lang {
            Lang::En => format!(" (x1, effort {effort}, overall after {after})"),
            Lang::Ja => format!(" (1件、effort {effort}、修正後の総合 {after})"),
        }
    }
    pub fn rubric_line(&self, r: u32, c: u32) -> String {
        match self.lang {
            Lang::En => format!("published rubric: {r} rules, {c} categories"),
            Lang::Ja => format!("公開された採点表: ルール {r} 件、カテゴリ {c} 個"),
        }
    }
    pub fn arithmetic(&self, c: &CategoryScore, rule: &str, w: u32) -> String {
        let name = if self.lang == Lang::Ja { &c.name_ja } else { &c.name };
        format!("{name}: 100 - {rule} 1x{w} = {}", c.score)
    }
}

pub struct Strings {
    pub app: App,
    pub lang: Lang,
    pub title: &'static str,
    pub soul1: &'static str,
    pub soul2: &'static str,
    pub close_a: &'static str,
    pub close_b: &'static str,
    pub you: &'static str,

    pub frame_title: &'static str,
    pub frame_sub: &'static str,
    /// team, safe, keys, loop, spec, control, assess
    pub topic: [(&'static str, &'static str); 7],
    pub kicker: [(&'static str, &'static str); 8],

    pub reads_code: &'static str,
    pub reads_code_sub: &'static str,
    pub purpose_q: &'static str,
    pub profile: [(&'static str, &'static str); 4],
    /// The default roster: who does the work, who checks it, and what is opt-in.
    pub main_session: (&'static str, &'static str),
    pub reviewer: (&'static str, &'static str),
    pub pack: (&'static str, &'static str),
    pub pack_seats: &'static str,
    pub skill_find: &'static str,
    pub skill_find_sub: &'static str,
    pub skill_wire_sub: &'static str,

    pub blocked: &'static str,
    pub blocked_by: &'static str,
    pub never_lands: &'static str,
    pub by_default: &'static str,
    pub no_model: &'static str,
    pub eval_sub: &'static str,

    pub lean: [LeanRow; 4],

    pub protect_secrets: &'static str,
    pub always: &'static str,
    pub allowed: &'static str,
    pub blocked_word: &'static str,
    pub env_read: &'static str,
    pub env_out: &'static str,
    pub env_note: &'static str,
    pub secret_scan: &'static str,
    pub secret_scan_sub: &'static str,
    pub strict: &'static str,
    pub strict_sub: &'static str,

    pub loop_steps: [&'static str; 6],
    /// Who or what carries each step.
    pub loop_subs: [&'static str; 6],
    pub loop_back: &'static str,
    pub oracle: &'static str,
    pub tier_when: [(&'static str, &'static str); 4],
    pub who: [(&'static str, &'static str); 2],

    pub contract: &'static str,
    pub sheet: &'static str,
    pub sheet_for: &'static str,
    pub sheet_rows: [&'static str; 3],
    pub yes: &'static str,
    pub no: &'static str,
    pub change: &'static str,
    pub index: &'static str,
    pub index_for: &'static str,
    pub index_keys: [&'static str; 5],
    pub gwt: &'static str,
    pub as_: &'static str,
    pub oi: &'static str,
    pub never_invented: &'static str,

    pub ctl: [CtlRow; 5],

    pub url: &'static str,
}

fn find<'a>(table: &[(&'static str, &'a str)], key: &str) -> Option<&'a str> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

impl Strings {
    pub fn topic(&self, id: &str) -> &'static str {
        find(&self.topic, id).unwrap_or("")
    }
    pub fn kicker(&self, id: &str) -> &'static str {
        find(&self.kicker, id).unwrap_or("")
    }
    pub fn profile(&self, p: &str) -> String {
        find(&self.profile, p).unwrap_or(p).to_string()
    }
    pub fn tier_when(&self, name: &str) -> &'static str {
        find(&self.tier_when, name).unwrap_or("")
    }
    pub fn who(&self, who: &str) -> String {
        find(&self.who, who).unwrap_or(who).to_string()
    }

    // The phrasings that carry a figure: the figure is an argument, never part of the string.
    pub fn question_of(&self, n: usize, of: usize) -> String {
        match self.lang {
            Lang::En => format!("question {n} of {of}"),
            Lang::Ja => format!("質問 {n} / {of}"),
        }
    }
    pub fn roster_range(&self, lo: u32, hi: u32, n: u32) -> String {
        match self.lang {
            Lang::En => format!("{lo} to {hi} of the {n} seats, as you choose"),
            Lang::Ja => format!("全 {n} 席のうち {lo}〜{hi} 席、選び方しだい"),
        }
    }
    pub fn hooks_line(&self, n: u32) -> String {
        match self.lang {
            Lang::En => format!("{n} hooks,\ndecided by exit code"),
            Lang::Ja => format!("フック {n} 本\n終了コードで判定"),
        }
    }
    pub fn eval_line(&self, n: u32) -> String {
        match self.lang {
            Lang::En => format!("guardrail eval {n}/{n}"),
            Lang::Ja => format!("ガードレール評価 {n}/{n}"),
        }
    }
    pub fn rounds(&self, n: u32) -> String {
        match self.lang {
            Lang::En => format!("{n} review rounds, then stop and ask"),
            Lang::Ja => format!("レビューは {n} ラウンドまで、その先は人に確認"),
        }
    }
    pub fn rounds_sub(&self, n: u32) -> String {
        match self.lang {
            Lang::En => format!("round {} on the same content is refused", n + 1),
            Lang::Ja => format!("同じ内容への {} ラウンド目は拒否される", n + 1),
        }
    }
    pub fn depth(&self, n: u32) -> String {
        match self.lang {
            Lang::En => format!("spawn depth {n}"),
            Lang::Ja => format!("起動の深さ {n}"),
        }
    }
    pub fn concurrent(&self, n: u32) -> String {
        match self.lang {
            Lang::En => format!("{n} subagents at once"),
            Lang::Ja => format!("同時実行 {n}"),
        }
    }
    pub fn sections(&self, core: u32, opt: u32) -> String {
        match self.lang {
            Lang::En => format!("{core} core sections,\nup to {opt} optional"),
            Lang::Ja => format!("コア {core} セクション\n任意セクションは最大 {opt}"),
        }
    }
}

pub static EN: Strings = Strings {
    app: App {
        lang: Lang::En,
        repo: "example-repo",
        nav: [
            "Harness",
            "Assess",
            "Plan",
            "Maps",
            "Activity",
            "Operations",
            "Skills",
            "Settings",
            "About",
        ],
        reload: "Reload",
        flow: "Flow",
        force: "Force",
        list: "List",
        find: "Find a node by name",
        kinds: ["instruction", "agent", "rule", "command", "hook", "module"],
        off: "OFF",
        ask_body: "It is parked in .claude/disabled/ and recorded in disabled.json, so enabling it restores it exactly.",
        cancel: "Cancel",
        disable: "Disable",
        purposes: "Purposes: code (read from the roster)",
        overall: "overall, out of 100",
        severity: ["high", "medium", "low", "info"],
        categories: "Categories",
        fix_first: "Fix these first",
        findings: "Findings",
        all: "All",
        compare: "Compare with a saved report",
        fix_label: "Fix:",
        show_in: "Show in the harness",
        how: "How the score is computed",
        no_model: "no model in the loop",
    },
    lang: Lang::En,
    title: "Agent Harness Bootstrap",
    soul1: "a repo it can actually understand",
    soul2: "a harness it cannot escape",
    close_a: "A repo it can actually understand.",
    close_b: "A harness it cannot escape.",
    you: "you",

    frame_title: "The questions teams keep asking",
    frame_sub: "and what answers each one",
    topic: [
        ("team", "A team that fits"),
        ("safe", "Safe, without the waste"),
        ("keys", "Keys stay secret"),
        ("loop", "A loop that holds"),
        ("spec", "Specs both sides can read"),
        ("control", "See it, control it"),
        ("assess", "A score you can act on"),
    ],
    kicker: [
        ("team", "a team that fits"),
        ("safe", "safe by default"),
        ("lean", "safe, without the waste"),
        ("keys", "keys stay secret"),
        ("loop", "the agentic loop"),
        ("spec", "spec-builder"),
        ("control", "see and control it"),
        ("assess", "harness-view assess"),
    ],

    reads_code: "reads the code first",
    reads_code_sub: "pre-fills every answer it can",
    purpose_q: "what is the repo for?",
    profile: [
        ("code", "code"),
        ("research", "research"),
        ("strategy", "strategy"),
        ("docs", "docs"),
    ],
    main_session: ("main session", "does the work"),
    reviewer: ("reviewer", "read-only, checks the risky changes"),
    pack: ("team_pack", "opt-in"),
    pack_seats: "orchestrator, debugger, qa-test, dev seats",
    skill_find: "skill discovery",
    skill_find_sub: "skills that match your stack",
    skill_wire_sub: "wired to the seat that needs it",

    blocked: "BLOCKED",
    blocked_by: "guard-destructive - exit 2",
    never_lands: "the push never runs",
    by_default: "ships by default",
    no_model: "no model decides",
    eval_sub: "per hook flavour, on a strict scaffold",

    lean: [
        LeanRow {
            icon: "document-check",
            title: "verify-plan",
            text: "the diff decides which checks run",
            sub: "a README edit does not earn a security review",
        },
        LeanRow {
            icon: "archive-box",
            title: "verification ledger",
            text: "no re-review of content that already passed",
            sub: "only a human can override, once",
        },
        LeanRow {
            icon: "arrow-path",
            title: "bounded review",
            text: "",
            sub: "",
        },
        LeanRow {
            icon: "adjustments-horizontal",
            title: "effort per seat",
            text: "every seat pins model, effort, tools, maxTurns",
            sub: "",
        },
    ],

    protect_secrets: "protect-secrets",
    always: "always on",
    allowed: "allowed",
    blocked_word: "blocked",
    env_read: "env-read.py run",
    env_out: "connected to",
    env_note: "values loaded, then redacted from the output",
    secret_scan: "/secret-scan before review",
    secret_scan_sub: "always on - a hit blocks until rotated",
    strict: "secret-guard, guard-egress",
    strict_sub: "with hooks_strict - keys in a prompt, uploads to unknown hosts",

    loop_steps: ["FR", "task", "implement", "verify-plan", "review", "done"],
    loop_subs: [
        "docs/specs/",
        "/spec-lock",
        "main session",
        "picks the checks",
        "reviewer",
        "you merge",
    ],
    loop_back: "a wrong criterion goes back to the spec, not around it",
    oracle: "the spec is the oracle at every step",
    tier_when: [
        ("Inline", "a question, a lookup, a small edit"),
        ("Direct", "one module, reversible"),
        ("Standard", "one domain, several files, or an FR behind it"),
        ("Guarded", "schema, auth, money, migrations, deploys"),
    ],
    who: [
        ("main session", "main session"),
        ("main session, then reviewer", "main session, then reviewer"),
    ],

    contract: "one contract",
    sheet: "confirmation.md",
    sheet_for: "for the client",
    sheet_rows: [
        "users sign in with email",
        "an admin can export orders",
        "large orders need approval",
    ],
    yes: "yes",
    no: "no",
    change: "change",
    index: "index.json",
    index_for: "agents read it first",
    index_keys: ["status", "decision", "criteria", "open issues", "file#anchor"],
    gwt: "Given / When / Then, with a negative case",
    as_: "assumption, with its impact",
    oi: "open issue, with an owner",
    never_invented: "flagged, never invented",

    ctl: [
        CtlRow {
            icon: "computer-desktop",
            text: "a native desktop app",
            sub: "installer, archive or portable copy",
        },
        CtlRow {
            icon: "command-line",
            text: "harness-view scan",
            sub: "the only writer of the graph",
        },
        CtlRow {
            icon: "power",
            text: "any part off, safely",
            sub: "restored exactly as it was",
        },
        CtlRow {
            icon: "archive-box",
            text: "every finished run archived",
            sub: "agent-history, always on",
        },
        CtlRow {
            icon: "arrow-path",
            text: "signed updates",
            sub: "verified first, with rollback",
        },
    ],

    url: "github.com/nguyenhx2/agent-harness-bootstrap",
};

pub static JA: Strings = Strings {
    app: App {
        lang: Lang::Ja,
        repo: "example-repo",
        nav: [
            "ハーネス",
            "評価",
            "計画",
            "マップ",
            "アクティビティ",
            "操作",
            "スキル",
            "設定",
            "バージョン情報",
        ],
        reload: "再読み込み",
        flow: "Flow",
        force: "Force",
        list: "一覧",
        find: "名前でノードを検索",
        kinds: [
            "指示ファイル",
            "エージェント",
            "ルール",
            "コマンド",
            "フック",
            "モジュール",
        ],
        off: "無効",
        ask_body: ".claude/disabled/ に退避して disabled.json に記録するので、\n有効にすれば元どおりに戻ります。",
        cancel: "キャンセル",
        disable: "無効にする",
        purposes: "目的: コード (席の構成から判定)",
        overall: "総合 (100点満点)",
        severity: ["高", "中", "低", "情報"],
        categories: "カテゴリー",
        fix_first: "まず直すもの",
        findings: "指摘",
        all: "すべて",
        compare: "保存したレポートと比較",
        fix_label: "直し方:",
        show_in: "ハーネスで表示",
        how: "スコアの計算方法",
        no_model: "モデルは介在しない",
    },
    lang: Lang::Ja,
    title: "Agent Harness Bootstrap",
    soul1: "本当に理解できるリポジトリ",
    soul2: "抜け出せないハーネス",
    close_a: "本当に理解できるリポジトリと、",
    close_b: "抜け出せないハーネス。",
    you: "あなた",

    frame_title: "チームがいつも聞くこと",
    frame_sub: "それぞれに、答えがあります",
    topic: [
        ("team", "合ったチーム"),
        ("safe", "安全に、無駄なく"),
        ("keys", "キーを守る"),
        ("loop", "回り続けるループ"),
        ("spec", "双方が読める仕様"),
        ("control", "見て、制御する"),
        ("assess", "直せる採点"),
    ],
    kicker: [
        ("team", "合ったチーム"),
        ("safe", "既定で安全"),
        ("lean", "安全に、無駄なく"),
        ("keys", "キーを守る"),
        ("loop", "エージェント的なループ"),
        ("spec", "spec-builder"),
        ("control", "見て、制御する"),
        ("assess", "harness-view assess"),
    ],

    reads_code: "まずコードを読む",
    reads_code_sub: "分かる答えは先に埋めておく",
    purpose_q: "このリポジトリの目的は?",
    profile: [
        ("code", "コード"),
        ("research", "リサーチ"),
        ("strategy", "戦略"),
        ("docs", "ドキュメント"),
    ],
    main_session: ("メインセッション", "作業を担当"),
    reviewer: ("reviewer", "読み取り専用、リスクのある変更を確認"),
    pack: ("team_pack", "任意で追加"),
    pack_seats: "orchestrator、debugger、qa-test、開発担当",
    skill_find: "スキル探索",
    skill_find_sub: "スタックに合うスキル",
    skill_wire_sub: "必要な担当につなぐ",

    blocked: "ブロック",
    blocked_by: "guard-destructive - 終了コード 2",
    never_lands: "プッシュは実行されない",
    by_default: "既定で有効",
    no_model: "判定にモデルは関与しない",
    eval_sub: "フックの系統ごと、厳格な構成で",

    lean: [
        LeanRow {
            icon: "document-check",
            title: "verify-plan",
            text: "差分が、必要な検証を決める",
            sub: "README の編集にセキュリティレビューは要らない",
        },
        LeanRow {
            icon: "archive-box",
            title: "検証の台帳",
            text: "合格済みの内容は再レビューしない",
            sub: "上書きできるのは人だけ、一度だけ",
        },
        LeanRow {
            icon: "arrow-path",
            title: "レビューの上限",
            text: "",
            sub: "",
        },
        LeanRow {
            icon: "adjustments-horizontal",
            title: "エージェントごとの effort",
            text: "model・effort・tools・maxTurns を固定",
            sub: "",
        },
    ],

    protect_secrets: "protect-secrets",
    always: "常時有効",
    allowed: "許可",
    blocked_word: "ブロック",
    env_read: "env-read.py run",
    env_out: "connected to",
    env_note: "値は読み込むが、出力では伏せる",
    secret_scan: "レビュー前に /secret-scan",
    secret_scan_sub: "常時有効 - 検出したらローテーションまで止める",
    strict: "secret-guard、guard-egress",
    strict_sub: "hooks_strict で有効 - プロンプト中のキー、未登録ホストへの送信",

    loop_steps: ["FR", "タスク", "実装", "verify-plan", "レビュー", "完了"],
    loop_subs: [
        "docs/specs/",
        "/spec-lock",
        "メインセッション",
        "検証を選ぶ",
        "reviewer",
        "マージは人",
    ],
    loop_back: "誤った基準は、回り道せず仕様に戻す",
    oracle: "どの段階でも仕様が判定基準",
    tier_when: [
        ("Inline", "質問、調べもの、小さな編集"),
        ("Direct", "一つのモジュール、元に戻せる変更"),
        ("Standard", "一つの領域で複数ファイル、または FR に基づく変更"),
        ("Guarded", "スキーマ、認証、お金、移行、デプロイ"),
    ],
    who: [
        ("main session", "メインセッション"),
        ("main session, then reviewer", "メインセッション、次に reviewer"),
    ],

    contract: "一つの契約",
    sheet: "confirmation.md",
    sheet_for: "顧客向け",
    sheet_rows: [
        "メールアドレスでサインインできる",
        "管理者は注文を出力できる",
        "高額の注文には承認が要る",
    ],
    yes: "はい",
    no: "いいえ",
    change: "変更",
    index: "index.json",
    index_for: "エージェントが最初に読む",
    index_keys: ["status", "decision", "criteria", "open issues", "file#anchor"],
    gwt: "Given / When / Then、否定ケース付き",
    as_: "前提: 外れたときの影響付き",
    oi: "未解決課題: 担当者付き",
    never_invented: "明示する。でっち上げない",

    ctl: [
        CtlRow {
            icon: "computer-desktop",
            text: "ネイティブアプリ",
            sub: "インストーラー、ポータブル版",
        },
        CtlRow {
            icon: "command-line",
            text: "harness-view scan",
            sub: "グラフを書くのはこれだけ",
        },
        CtlRow {
            icon: "power",
            text: "どの部品も安全にオフ",
            sub: "元どおりに戻せる",
        },
        CtlRow {
            icon: "archive-box",
            text: "終わった実行はすべて記録",
            sub: "agent-history、常時有効",
        },
        CtlRow {
            icon: "arrow-path",
            text: "署名付きの更新",
            sub: "導入前に検証、元の版にも戻せる",
        },
    ],

    url: "github.com/nguyenhx2/agent-harness-bootstrap",
};
