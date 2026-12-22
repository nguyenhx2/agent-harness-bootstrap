//! On-screen text, English and Japanese. Spoken text and captions are not here: they come from
//! SCRIPT.md / SCRIPT.ja.md through data/timing.<lang>.json. Nothing here carries a figure; every
//! number on screen is read from data/figures.json where it is drawn.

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

pub struct Strings {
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
    pub roster_sub: &'static str,
    pub roster_never: &'static str,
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
    pub loop_back: &'static str,
    pub oracle: &'static str,
    pub tier_when: [(&'static str, &'static str); 4],
    pub who: [(&'static str, &'static str); 3],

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

    pub legend: [(&'static str, &'static str); 4],
    pub read_off: &'static str,
    pub ctl: [CtlRow; 4],
    pub off: &'static str,

    pub fix_first: &'static str,
    pub ordered_by: &'static str,
    pub effort: &'static str,
    pub one_click: &'static str,
    pub since: &'static str,
    pub since_rows: [&'static str; 3],
    pub finding: &'static str,
    pub at: &'static str,
    pub file_line: &'static str,
    pub fix: &'static str,
    pub fix_text: &'static str,
    pub no_model_loop: &'static str,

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
    pub fn legend(&self, k: &str) -> &'static str {
        find(&self.legend, k).unwrap_or("")
    }

    // The phrasings that carry a figure: the figure is an argument, never part of the string.
    pub fn question_of(&self, n: usize, of: usize) -> String {
        match self.lang {
            Lang::En => format!("question {n} of {of}"),
            Lang::Ja => format!("質問 {n} / {of}"),
        }
    }
    pub fn roster_big(&self, lo: u32, hi: u32) -> String {
        match self.lang {
            Lang::En => format!("{lo} to {hi}"),
            Lang::Ja => format!("{lo}〜{hi} 席"),
        }
    }
    pub fn roster_of(&self, n: u32) -> String {
        match self.lang {
            Lang::En => format!("of the {n} seats"),
            Lang::Ja => format!("全 {n} 席のうち"),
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
    pub fn arithmetic(&self, w: u32) -> String {
        format!("Safety  100 - SAF-01 1x{w} = {}", 100 - w as i64)
    }
    pub fn rubric_line(&self, r: u32, c: u32) -> String {
        match self.lang {
            Lang::En => format!("published rubric: {r} rules, {c} categories"),
            Lang::Ja => format!("公開された採点表: ルール {r} 件、カテゴリ {c} 個"),
        }
    }
    pub fn captured(&self, n: u32, e: u32, s: u32) -> String {
        match self.lang {
            Lang::En => format!("a real harness: {n} nodes, {e} edges, scored {s}/100"),
            Lang::Ja => format!("実際のハーネス: ノード {n}、エッジ {e}、{s}/100"),
        }
    }
}

pub static EN: Strings = Strings {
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
    roster_sub: "one dev seat per real module",
    roster_never: "never every seat by default",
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
    loop_back: "a wrong criterion goes back to the spec, not around it",
    oracle: "the spec is the oracle at every step",
    tier_when: [
        ("Inline", "a question, a lookup, a small edit"),
        ("Direct", "one module, reversible"),
        ("Standard", "several files, or an FR behind it"),
        ("Guarded", "schema, auth, money, migrations, deploys"),
    ],
    who: [
        ("main session", "main session"),
        ("owning agent", "owning agent"),
        ("orchestrator", "orchestrator"),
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

    legend: [
        ("agent", "agent"),
        ("rule", "rule"),
        ("hook", "hook"),
        ("module", "module"),
    ],
    read_off: "read off disk, live",
    ctl: [
        CtlRow {
            icon: "power",
            text: "toggle any part off, safely",
            sub: "/harness-toggle, restored exactly",
        },
        CtlRow {
            icon: "archive-box",
            text: "every finished subagent run archived",
            sub: "agent-history, always on",
        },
        CtlRow {
            icon: "link",
            text: "harness-check: every link is real",
            sub: "hooks exist, named seats exist",
        },
        CtlRow {
            icon: "eye",
            text: "which rule loaded, and why",
            sub: "agent-trace, with the long flag",
        },
    ],
    off: "off",

    fix_first: "fix these first",
    ordered_by: "ordered by weight x count / effort",
    effort: "effort",
    one_click: "one-click fix",
    since: "since the last check",
    since_rows: ["score before and after", "findings fixed", "findings new"],
    finding: "review seat `reviewer` holds `Edit`",
    at: "at",
    file_line: ".claude/agents/reviewer.md:<line>",
    fix: "fix",
    fix_text: "remove `Edit` from `tools:`, list it in `disallowedTools:`",
    no_model_loop: "no model in the loop",

    url: "github.com/nguyenhx2/agent-harness-bootstrap",
};

pub static JA: Strings = Strings {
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
    roster_sub: "開発担当は\n実在するモジュールごとに一人",
    roster_never: "既定で全員は入れない",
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
    loop_back: "誤った基準は、回り道せず仕様に戻す",
    oracle: "どの段階でも仕様が判定基準",
    tier_when: [
        ("Inline", "質問、調べもの、小さな編集"),
        ("Direct", "一つのモジュール、元に戻せる変更"),
        ("Standard", "複数ファイル、または FR に基づく変更"),
        ("Guarded", "スキーマ、認証、お金、移行、デプロイ"),
    ],
    who: [
        ("main session", "メインセッション"),
        ("owning agent", "担当エージェント"),
        ("orchestrator", "オーケストレーター"),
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

    legend: [
        ("agent", "エージェント"),
        ("rule", "ルール"),
        ("hook", "フック"),
        ("module", "モジュール"),
    ],
    read_off: "ディスクから読む、ライブで",
    ctl: [
        CtlRow {
            icon: "power",
            text: "どの部品も安全に無効化",
            sub: "/harness-toggle、元どおりに戻せる",
        },
        CtlRow {
            icon: "archive-box",
            text: "終わったサブエージェントの実行を記録",
            sub: "agent-history、常時有効",
        },
        CtlRow {
            icon: "link",
            text: "harness-check: すべての参照が実在する",
            sub: "登録されたフックも、名前の出る席も",
        },
        CtlRow {
            icon: "eye",
            text: "どのルールが、なぜ読み込まれたか",
            sub: "agent-trace、long フラグで",
        },
    ],
    off: "オフ",

    fix_first: "まずこれを直す",
    ordered_by: "重み x 件数 / 手間 の順",
    effort: "手間",
    one_click: "ワンクリック修正",
    since: "前回からの変化",
    since_rows: ["前後のスコア", "解消した指摘", "新しい指摘"],
    finding: "レビュー担当 `reviewer` が `Edit` を持っている",
    at: "根拠",
    file_line: ".claude/agents/reviewer.md:<line>",
    fix: "修正",
    fix_text: "`tools:` から `Edit` を削除し、`disallowedTools:` に加える",
    no_model_loop: "モデルは介在しない",

    url: "github.com/nguyenhx2/agent-harness-bootstrap",
};
