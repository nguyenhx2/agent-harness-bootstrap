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

/// The words of the harness-view window: the app's own strings (its English source texts and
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
    /// instruction, agent, rule, command, hook, module
    pub kinds: [&'static str; 8],
    pub purposes: &'static str,
    pub overall: &'static str,
    /// high, medium, low
    pub severity: [&'static str; 3],
    pub categories: &'static str,
    pub fix_first: &'static str,
    pub updates: &'static str,
    pub check_now: &'static str,
    pub this_copy: &'static str,
    pub manifest_note: &'static str,
}

impl App {
    pub fn nodes(&self, n: usize) -> String {
        match self.lang {
            Lang::En => format!("{n} nodes"),
            Lang::Ja => format!("{n}個のノード"),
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
}

pub struct Strings {
    pub app: App,
    pub title: &'static str,
    pub prompt_rule: &'static str,
    pub request: &'static str,
    pub blocked: &'static str,
    pub before: &'static str,
    pub reason: &'static str,

    pub your_code: &'static str,
    pub plan: &'static str,
    pub approve: &'static str,
    pub approved: &'static str,
    /// Rules, hooks, reviewer: name and what it is.
    pub parts: [(&'static str, &'static str); 3],

    pub scope: &'static str,
    pub main_session: (&'static str, &'static str),
    pub reviewer: (&'static str, &'static str),
    pub merge: (&'static str, &'static str),

    pub out_of: &'static str,
    pub fixed: &'static str,

    pub installed: &'static str,
    pub new_version: &'static str,
    pub previous: &'static str,
    pub signed: &'static str,
    /// signature, size, SHA-256
    pub checks: [&'static str; 3],
    pub go_back: &'static str,

    pub in_claude: &'static str,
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
        purposes: "Purposes: code (read from the roster)",
        overall: "overall, out of 100",
        severity: ["high", "medium", "low"],
        categories: "Categories",
        fix_first: "Fix these first",
        updates: "Updates",
        check_now: "Check now",
        this_copy: "This copy",
        manifest_note: "Updates are checked against a manifest signed with the project's release key.",
    },
    title: "Agent Harness Bootstrap",
    prompt_rule: "Never force-push to main.",
    request: "only an instruction",
    blocked: "BLOCKED",
    before: "runs before the command",
    reason: "force push to protected branch 'main'",

    your_code: "your code",
    plan: "The plan",
    approve: "Approve",
    approved: "Approved",
    parts: [
        ("Rules", "guide the agent"),
        ("Hooks", "stop the command"),
        ("Reviewer", "checks the risk"),
    ],

    scope: "scope locked",
    main_session: ("Main session", "does the work"),
    reviewer: ("reviewer", "read-only"),
    merge: ("You", "decide the merge"),

    out_of: "out of 100",
    fixed: "fixed",

    installed: "installed",
    new_version: "New version",
    previous: "Previous version",
    signed: "signed manifest",
    checks: ["signature", "size", "SHA-256"],
    go_back: "Go back",

    in_claude: "Claude Code",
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
        purposes: "目的: コード (席の構成から判定)",
        overall: "総合 (100点満点)",
        severity: ["高", "中", "低"],
        categories: "カテゴリー",
        fix_first: "まず直すもの",
        updates: "更新",
        check_now: "今すぐ確認",
        this_copy: "このインストール",
        manifest_note: "更新は、プロジェクトのリリース鍵で署名されたマニフェストと照合します。",
    },
    title: "Agent Harness Bootstrap",
    prompt_rule: "main への強制プッシュは禁止",
    request: "指示にすぎない",
    blocked: "ブロック",
    before: "コマンドの前に動く",
    reason: "保護ブランチ main への強制プッシュ",

    your_code: "あなたのコード",
    plan: "計画",
    approve: "承認する",
    approved: "承認済み",
    parts: [
        ("ルール", "エージェントを導く"),
        ("フック", "コマンドを止める"),
        ("レビュアー", "リスクを確認する"),
    ],

    scope: "範囲を確定",
    main_session: ("メインセッション", "作業を担当"),
    reviewer: ("reviewer", "読み取り専用"),
    merge: ("あなた", "マージを決める"),

    out_of: "100点満点",
    fixed: "修正済み",

    installed: "使用中",
    new_version: "新しいバージョン",
    previous: "前のバージョン",
    signed: "署名付きマニフェスト",
    checks: ["署名", "サイズ", "SHA-256"],
    go_back: "元に戻す",

    in_claude: "Claude Code",
    url: "github.com/nguyenhx2/agent-harness-bootstrap",
};
