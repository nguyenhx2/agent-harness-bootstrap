//! On-screen text, English and Japanese. Spoken text and captions are not here: they come from
//! SCRIPT.md / SCRIPT.ja.md through data/timing.<lang>.json. Nothing here carries a figure. Paths,
//! seat names, requirement IDs and the Given / when / then keywords are the skills' own, so they are
//! the same in both languages.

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

/// The words of the Harness View window: the app's own strings (its English source texts and
/// tools/harness-view/i18n/ja), so the picture says what the app says.
pub struct App {
    lang: Lang,
    pub repo: &'static str,
    pub nav: [&'static str; 9],
    pub reload: &'static str,
    pub graph: &'static str,
    /// The toolbar's button that explains the colours, badges and lines.
    pub key: &'static str,
    pub list: &'static str,
    pub find: &'static str,
    /// instruction, agent, rule, command, hook, settings, gate, human
    pub kinds: [&'static str; 8],
}

impl App {
    pub fn nodes(&self, n: usize) -> String {
        match self.lang {
            Lang::En => format!("{n} nodes"),
            Lang::Ja => format!("{n}個のノード"),
        }
    }
}

pub struct Strings {
    pub app: App,
    pub title: &'static str,

    /// The sample requirement: its name, then what follows Given, when and then.
    pub requirement: &'static str,
    pub criterion: [&'static str; 3],
    pub question: &'static str,
    pub answer: &'static str,
    pub open: &'static str,
    pub resolved: &'static str,
    pub people: &'static str,

    pub your_code: &'static str,
    pub the_spec: &'static str,
    /// code, research, strategy, docs
    pub purposes: [&'static str; 4],
    pub main_session: (&'static str, &'static str),
    /// What a seat does: reviewer and checker, researcher, strategist, writer.
    pub read_only: &'static str,
    pub researcher: &'static str,
    pub strategist: &'static str,
    pub writer: &'static str,

    /// Rules, hooks, task board.
    pub parts: [&'static str; 3],
    pub plan: &'static str,
    pub team_pack: &'static str,
    pub optional: &'static str,
    pub approve: &'static str,
    pub approved: &'static str,
    pub you: &'static str,
    pub you_decide: &'static str,

    pub loaded: &'static str,
    pub blocked: &'static str,
    pub merge: &'static str,
    pub merged: &'static str,

    pub url: &'static str,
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
        graph: "Graph",
        key: "Key",
        list: "List",
        find: "Find a node by name",
        kinds: [
            "instruction",
            "agent",
            "rule",
            "command",
            "hook",
            "settings",
            "gate",
            "human",
        ],
    },
    title: "Agent Harness Bootstrap",

    requirement: "Reject a request",
    criterion: [
        "a pending request",
        "the approver rejects it with a reason",
        "its status is Rejected",
    ],
    question: "Is a reason mandatory for every rejection?",
    answer: "Yes, for every rejection.",
    open: "Open",
    resolved: "Resolved",
    people: "People",

    your_code: "Your code",
    the_spec: "Your spec",
    purposes: ["Code", "Research", "Strategy", "Docs"],
    main_session: ("Main session", "does the work"),
    read_only: "read-only",
    researcher: "finds the sources",
    strategist: "weighs the options",
    writer: "writes the docs",

    parts: ["Rules", "Hooks", "Task board"],
    plan: "The plan",
    team_pack: "Larger team",
    optional: "optional",
    approve: "Approve",
    approved: "Approved",
    you: "You",
    you_decide: "decide",

    loaded: "loaded here",
    blocked: "BLOCKED",
    merge: "Merge",
    merged: "Merged",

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
        graph: "グラフ",
        key: "図の見方",
        list: "一覧",
        find: "名前でノードを検索",
        kinds: [
            "指示ファイル",
            "エージェント",
            "ルール",
            "コマンド",
            "フック",
            "設定",
            "ゲート",
            "人",
        ],
    },
    title: "Agent Harness Bootstrap",

    requirement: "申請を却下する",
    criterion: [
        "承認待ちの申請がある",
        "承認者が理由を付けて却下する",
        "状態が「却下」になる",
    ],
    question: "却下の理由は、毎回必須ですか",
    answer: "はい、毎回必須です。",
    open: "未決",
    resolved: "解決済み",
    people: "人",

    your_code: "コード",
    the_spec: "仕様書",
    purposes: ["開発", "調査", "戦略", "ドキュメント"],
    main_session: ("メインセッション", "作業を担当"),
    read_only: "読み取り専用",
    researcher: "出典を集める",
    strategist: "選択肢を比べる",
    writer: "文書を書く",

    parts: ["ルール", "フック", "タスクボード"],
    plan: "計画",
    team_pack: "より大きなチーム",
    optional: "任意",
    approve: "承認する",
    approved: "承認済み",
    you: "あなた",
    you_decide: "決める人",

    loaded: "ここで読み込み",
    blocked: "ブロック",
    merge: "マージする",
    merged: "マージ済み",

    url: "github.com/nguyenhx2/agent-harness-bootstrap",
};
