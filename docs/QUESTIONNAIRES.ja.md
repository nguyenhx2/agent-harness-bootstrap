# 質問票

[English](QUESTIONNAIRES.md) · **日本語**

各スキルが何を、なぜ尋ねるのか。質問が来る前に分かるようにまとめています。完全なソースは、
`harness-bootstrap` については [`intake.md`](../harness-bootstrap/reference/intake.md)、`spec-builder` については
[`elicitation.md`](../spec-builder/reference/elicitation.md) と [`SKILL.md`](../spec-builder/SKILL.md) です。

両方のスキルを律するルールは一つです。**推測できることは推測し、決定、優先度、方針は必ず尋ねます。** 誰も答えを
知らなければ、その空白は担当者つきの未決事項として記録し、もっともらしい推測で埋めることはしません。

## `harness-bootstrap` のインテーク

最初にコードベースの分析が走ります。そのあと各質問は、次の 3 つのどれかで答えが決まります。

```mermaid
flowchart LR
    Q(["質問"]) --> A{"分析で<br/>答えが出た?"}
    A -->|"はい"| CF["計画の表示で<br/>確認"]
    A -->|"いいえ"| K{"選択式?"}
    K -->|"はい"| AQ["AskUserQuestion"]
    K -->|"いいえ"| CH["自由記述の chat"]

    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    class Q,A,K mod
    class CF,AQ,CH hum
```

- **確認**: 分析が強い根拠で答えを見つけたもの。質問はせず、計画の表示に一行として載り、一語で訂正できます。
- **AskUserQuestion**: 選択式の質問。選択肢は最大 4 つで、根拠のあるものを先頭に「(Recommended)」と付け、
  説明に根拠を引用します。
- **chat**: 名前、数値、安全な既定値のない方針。

質問はすべて、利用者が書いた言語で尋ねます。フラグ名とエージェント向けのファイルは英語のままです。

### インタビューの順序

```mermaid
%%{init: {"flowchart": {"rankSpacing": 30, "nodeSpacing": 20}}}%%
flowchart LR
    AN["分析"] --> C1["1 回目"]
    C1 --> C2["2 回目"]
    C2 -.-> C3["3 回目"]
    C3 -.-> CH["chat"]
    C2 -.->|"GitHub + pr_cli"| SY["12a · GitHub Projects"] --> CH
    C2 -.->|"コードのリポジトリ"| GT["12b · パイプラインとゲート"] -.-> CH
    C2 --> CH
    CH --> PL{"計画 OK?"}
    PL -->|"いいえ"| C1
    PL -->|"はい"| SC["足場生成"]

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    class AN mod
    class C1,C2,C3,SY,GT,CH,PL hum
    class SC det
```

#### GitHub Projects との同期

[公開テンプレート](https://github.com/users/nguyenhx2/projects/7) からビュー、フィールド、ワークフローをコピーします。アイテムは含みません。フェーズは親 Issue、タスクは子 Issue になります。

```mermaid
flowchart TD
    Q{"初期設定 12a または /harness-tune"}
    Q -->|"既定は無効"| OFF["同期ファイルも読み込みもなし"]
    Q -->|"gh_sync"| S["gh-sync.py setup"]
    S --> T["nguyenhx2 のプロジェクト 7 をコピー"]
    S --> E["既存のプロジェクトを使用"]
    T --> PLAN["gh-sync.py plan"] --> P["初回 push を承認"]
    E --> PLAN
    P --> R[/"docs/tasks/"/]
    R -->|"フェーズ、詳細、依存関係"| G[/"GitHub Issues + Projects"/]
    R <-->|"タスク名とステータス"| G

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033
    class Q,P hum
    class S,T,E,PLAN det
    class OFF,R,G art
```

#### パイプラインとゲート (12b)

コードのリポジトリでだけ尋ねます。先頭の推奨は「No」です。問いは「このリポジトリのパイプラインのゲートを
生成しますか。lint、format、型検査、テスト、秘密走査、SAST を、仕込んだ欠陥で失敗すると確認してから導入済みと
します」という趣旨です。

| 回答 | 導入されるもの |
|---|---|
| No (既定) | 何もなし。ゲートのファイルも、スクリプトも、ワークフローも入らない |
| CI でゲートを走らせる (GitHub か GitLab のときだけ選択肢に出る) | `.claude/gates.json`、その実行スクリプト、`/gates`、そして `.github/workflows/gates.yml` か `.gitlab-ci.yml`。週 1 回の実行で全ゲートを証明し直す (GitLab ではパイプラインスケジュールを自分で追加する) |
| ローカルのコマンドとしてのゲートだけ | ゲートのファイル、実行スクリプト、`/gates`。ワークフローはなし |

No 以外なら続けて 2 問あります。**スタック** (検出したものにチェック済み): TypeScript か JavaScript、Python、
Go、Rust。各スタックのフォルダと、TypeScript と Python ではインストールコマンドも確認します。それ以外の
スタックに入るのは秘密走査と SAST だけです。**手動デプロイのワークフロー** (GitHub でデプロイコマンドがある
場合のみ、既定は No): 人だけが起動でき、`production` 環境の承認を通るジョブです。

既存のパイプラインのファイルは `CONFLICT` と報告し、上書きしません。足場生成の最後にゲートを証明します。
失敗させられないゲートがあれば実行は止まり、このマシンにツールがないゲートはスキップとして報告します。
プリセットと限界は [`gate-presets.md`](../harness-bootstrap/reference/gate-presets.md) にあります。

#### 質問のまとめ方

選択式の質問は、**最大 2 回の `AskUserQuestion` 呼び出し**からなる一つの質問票にまとめ、3 回目は残った空白だけに
使います。自由記述 (識別情報、コミットの識別情報、ガバナンス) は chat で尋ねます。

| 呼び出し | 質問 |
|---|---|
| 1 - 形 | 目的、チームの形 (Lean / Split review / Long-running / Team pack)、フックの厳しさ、検証の程度 |
| 2 - 方針 | デプロイ権限、方法論 (DDD / TDD / 両方 / Lightweight)、配線するスキル、effort のプロファイル |
| 3 - 必要なときだけ | 検出で決まらなかったもの: DB のエージェント、データの機密度、任意のアドオン |

**目的 (Q0) は残りすべてを左右するので、呼び出し 1 の最初に来ます。** Code、Research、Strategy、Documentation から
一つ以上を選びます。Code がなければ、スタック、テスト、方法論、データベースの質問は飛ばし、コード専用のフラグは
立てません。紛れ込んだフラグは scaffolder が拒否します。コード以外のリポジトリでは、質問票全体が 6 問です。

### エクスプレスのインテーク

「既定値を使う」を選ぶと、確認済みの検出結果か推奨の選択肢があるものはすべてそれを採り、想定した値を一つの表に
まとめて確認を取ります。次の 4 つは決して既定値にしません。

- プロジェクトの識別情報 (Q1)
- デプロイ権限 (Q18 の半分)
- バッチ G、監査の範囲
- バッチ H、ガバナンス

Q12a (GitHub Projects との同期) と Q12b (パイプラインとゲート) の既定は No で、エクスプレスのインテークが
どちらかを有効にすることはありません。

### バッチ

質問は `intake.md` で Q1-Q27 と番号が振られ、バッチにまとめられています。

| バッチ | 尋ねること | なぜ重要か |
|---|---|---|
| A - 識別情報 | 名前、ドメイン、ドキュメントの言語、仕様の有無、対象の AI ツール | すべてのファイルの語彙を決める。仕様がなければ目的のフラグを持って `spec-builder` に引き継ぐ。対象ツールの回答は記録されるので (Cursor、Codex、Antigravity、OpenCode ごとの `target_*` フラグ。OpenCode では呼び出しを止めるものがない)、`/harness-update` は聞き直さずに再移植できる |
| B - スタック | 言語とフレームワーク、DB と ORM、連携先とその代替手段、製品のロケール、認可とテナンシー、環境、開発 OS | どのルールを読み込むか、`db` フラグ、Windows と POSIX のどちらのフックが発火するかを決める |
| C - git と CI | プラットフォームと CLI、コミットの識別情報、マージ権限を持つボット、既定ブランチ、コミットのスコープ | `guard-main-commit` と PR/MR の用語に使われる。申告されていない自動マージのボットはレビューゲートを迂回する |
| D - 品質と安全 | チームの形、テスト、方法論、データの機密度とコンプライアンス体制、effort のプロファイル、履歴の詳細度、運用の姿勢、デプロイ権限 | ロースターの規模、`/test` (チームパックでは `qa-test` も) を出荷するか、ガードレールの厳しさ、デプロイを `deny` と `ask` のどちらに置くかを決める |
| E - DB 運用 | DB のエージェント、シードの方針、実際の破壊的な DB コマンド | リセットコマンドを推測ではなく `permissions.deny` のエントリにする |
| F - ブランディング | ブランド資産、アイコンの方針、アクセシビリティの目標 | `rules/frontend.md` になる |
| G - 監査モード | 対象のリポジトリ、標準、スキャナーの戦略 | 読み取り専用の制御プレーンの境界を決める。エクスプレスにはしない |
| H - ガバナンス | データ分類ごとのモデル、データの所在地、依存のライセンス、ゲート付きの操作とインシデントの経路 | 組織だけが持てる方針。必ず chat で尋ね、既定値にしない |

## `spec-builder` の要件引き出し

これはビジネスアナリストの質問です。モデルは利用者が持ち込んだもの (アイデア、議事録、PRD、コードベース) から
*構造*を推測し、*決定*だけを尋ねます。

```mermaid
%%{init: {"flowchart": {"rankSpacing": 30, "nodeSpacing": 20}}}%%
flowchart TD
    subgraph ASK["1 - 引き出す"]
        direction LR
        S["ソースを読む"] --> E["バッチで尋ねる"]
        E --> SU["セクションを選ぶ"]
        SU --> G{"FR 一覧 OK?"}
        G -->|"いいえ"| E
    end
    subgraph WRITE["2 - 書く"]
        direction LR
        SC["足場生成"] --> F["順に埋める"]
        F --> CK["spec-check.py"]
        CK --> CS(["確認シート"])
    end
    ASK -->|"はい"| WRITE
    style ASK fill:transparent,stroke:#888
    style WRITE fill:transparent,stroke:#888

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033
    class S,E,F mod
    class SU,G hum
    class SC,CK det
    class CS art
```

- **読めないソースは未決事項 (`OI-nn`) になります。** ファイル名と直し方を記録します。
- **質問はバッチで尋ねます。** `AskUserQuestion` 1 回につき最大 4 つで、一人が一度に答えられるようにまとめます。
- **同じことは二度尋ねません。** 質問とその決着 (回答済み、仮定、未決) を `docs/specs/.elicitation.json` に
  記録し、後の実行では最初の質問の前に読みます。`spec-check.py --elicitation` は回答と仮定を並べて表示します。
  後から来たソースが回答と食い違う場合は、矛盾として示します。
- **セットアップのバッチ**で、出力の言語、素材が裏付ける任意のセクション、標準のプロファイルを選びます。選択は
  `docs/specs/.sections.json` に書かれ、これがないと scaffolder は動きません。
- **書く前のゲートは一つです。** MoSCoW の優先度案つきの FR 一覧、役割、ここまでの未決事項を確認します。
- **確認シート**には、すべての未決事項、前提、Partial/No の実現可能性の判定、提案した NFR の目標値が載ります。
  プロダクトオーナーは、前提とされたことをここで訂正できます。

| バッチ | 尋ねること | なぜ重要か |
|---|---|---|
| 範囲 | 目的、必須の機能、対象外、出力の言語 | FR 一覧の下書きになる。一覧が間違っていると、後のすべてのセクションが代償を払う |
| 人 | 利用者グループ、役割、認可モデルとテナンシー、誰が決めて誰が承認するか | 役割の名前は推測できるが、権限の範囲 (Own/Team/All) と緊急時の特権経路は推測できない |
| データとシステム | エンティティ、保持と削除、量、連携先とその代替手段、ID プロバイダー、ロケール、既存システムからの切り替え | データ辞書 (08) と連携の NFR (09) になる。推測した量は、隠れた設計上の決定になる |
| 制約 | 名前のついたセキュリティとコンプライアンスの体制、期限、予算、スタックの制約 | セクション 07 のセキュリティ NFR は決して「TBD」にしない。分からないものは担当者つきの未決事項になる |

**エクスプレスの要件引き出しで詰められるのは進め方だけで、中身は詰めません。** 次のバッチを開く前に 01-05 を
下書きする、ソースがすでに答えているバッチをまとめる、浅めの初回であることを明示する、のいずれかです。
優先度、NFR の目標値、セキュリティの姿勢、量は、どの進め方でも必ず尋ねます。
