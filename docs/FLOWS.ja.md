# フロー

[English](FLOWS.md) · **日本語**

2 つのスキルの動きを図で示します。`spec-builder` は要件の契約書を書き、`harness-bootstrap` はそれを実装する
仕組みを作ります。各図はソース (`SKILL.md`、`reference/`、`scripts/scaffold.py`、`assets/`) から描いており、
細部は図の下の文章か表にあります。セクション 7 は図ではなくコマンド参照です。

## 凡例

**紫は無料、青は課金。** 紫の手順はスクリプトでトークンを使いません。青の手順はモデルが必要です。
`harness-bootstrap` は作業をできるだけ青から紫へ移します。資産は `scaffold.py` がコピーする本物のファイルで、
モデルが書き写す散文ではありません。

```mermaid
flowchart LR
    D["スクリプト: 無料"] ~~~ M["モデル: 課金"] ~~~ H["人"] ~~~ G["ガードレール"] ~~~ A[/"ファイル"/]

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033

    class D det
    class M mod
    class H hum
    class G gate
    class A art
```

Mermaid が色を付けるのはフローチャートだけです。セクション 4 と 5 のシーケンス図は、同じ意味を注記で表します。

## 1. システム全体のフロー - 2 つのスキルの関係

`spec-builder` は *何が真でなければならないか* に答えます。`harness-bootstrap` は *誰が、どのガードレールの下で、
いくらで作るか* に答えます。分かれ道は、`docs/specs/` に要件一式がすでにあるかどうかです。

```mermaid
flowchart TD
    START(["エージェント対応にするリポジトリ"])
    Q{"docs/specs/ に仕様あり?"}
    SB["spec-builder"]
    SPECS[/"要件の契約書"/]
    NOSPEC["メインセッションで着手"]
    HB["harness-bootstrap"]
    HARNESS[/"ハーネス"/]
    RUN["/task-resume"]

    START --> Q
    Q -->|"はい"| HB
    Q -->|"いいえ、未確定"| SB --> SPECS --> HB
    Q -->|"いいえ、すぐ実装"| NOSPEC --> HB
    HB --> HARNESS --> RUN

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033

    class SB,HB,NOSPEC mod
    class START,Q hum
    class SPECS,HARNESS art
    class RUN det
```

- **仕様は必須ではありません。** 仕様がなければ `harness-bootstrap` は小さな編成にします。`app-dev` を 1 つと、
  モジュールが見えてきたら分割するための登録済みタスクです。
- **インテークが spec-builder を呼びます。** 仕様がないと分かると、`Skill` ツールで `spec-builder` を起動し、
  確定した `purpose_*` フラグを渡します。目的を聞くのは 2 つのスキルを通して 1 回だけで、コードを出荷しない
  リポジトリは spec-builder の軽い契約になります。
- **依存は一方向です。** `spec-builder` は `harness-bootstrap` が作る docs ツリーに書き込みます。セクション 03 と
  05 が埋まると、`docs/requirements/PRD-FR-NN-*.md`、`docs/context/glossary.md`、
  `docs/context/business-rules.md` も種まきします。これらは仕様を複製せず、仕様へリンクします。

## 2. harness-bootstrap の全体

3 段階です。**決める** (モデルと利用者)、**作る** (ほぼスキャフォルダで無料)、**検証する** (スクリプト)。
リポジトリの目的 - コード、リサーチ、戦略、ドキュメントの 1 つ以上 - が最初のインテーク質問で、編成と検証を
決めます。リサーチのリポジトリにテストスイートが渡されることはありません。

### 2a. 決める: モード、分析、インテーク

```mermaid
flowchart TD
    START(["/harness-bootstrap"])
    MODE{"どのモード?"}
    UP["Update:<br/>/harness-update"]
    AU["Audit"]
    BF["Brownfield"]
    GF["Greenfield"]
    AN["コードベース分析"]
    INV[/"Inventory Report"/]
    OK1{"利用者が確認?"}
    IN["インテーク: 目的から"]
    SBK["spec-builder"]
    TT["対象ツールを検出"]
    PLAN{"セットアップ計画<br/>確認済み?"}
    NEXT(["作る - 2b"])

    START --> MODE
    MODE -->|"vars.json あり"| UP
    MODE -->|"エージェントは書かない"| AU
    MODE -->|"ソースあり"| BF
    MODE -->|"空のリポジトリ"| GF
    AU --> AN
    BF --> AN
    AN --> INV --> OK1
    OK1 -->|"訂正"| AN
    OK1 -->|"はい"| IN
    GF --> IN
    IN -.->|"仕様なし"| SBK -.-> IN
    IN -->|"コードあり"| CI{"質問 12b: ゲートを追加?"}
    CI -->|"いいえ（既定）"| TT
    CI -->|"ローカルのみ、または CI"| STACK["技術スタックを選択"] --> TT
    IN -->|"コードなし"| TT
    TT --> PLAN
    PLAN -->|"変更"| IN
    PLAN -->|"はい"| NEXT

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033

    class AN,IN,SBK,TT mod
    class CI,STACK,START,MODE,OK1,PLAN,UP,AU,BF,GF,NEXT hum
    class INV art
```

- **モードは上から順に判定し、最初に当てはまったものに決まります。** `vars.json` があれば update で、
  ブートストラップのやり直しはしません。エージェントがソースを変更しないなら、コードの量に関係なく audit です。
  ソースが少しでもあれば brownfield です。
- **Inventory Report がすべての関門です** (brownfield と audit)。その対応表 - モジュールから開発エージェント、
  規約からルール、危険な操作から deny ルールとフック - が後のすべての手順のパラメータになり、利用者が確認する
  まで何も生成しません。
- **インテークは短く。** 事前回答済みの質問票 1 つ、`AskUserQuestion` は最大 2 回、利用者が書いた言語で聞きます。
  brownfield では、コードで決まる回答をすべて事前に埋めます。
- **対象ツールは証拠の強さで判断します。** Strong は、フックを持つ `.claude/settings.json`、`.cursor/` 独自の形式、
  `.codex/` の設定、`.agents/` のフックかルール、`.opencode/` だけです。`CLAUDE.md` と `.claude/agents/` は Weak、`AGENTS.md` だけでは何も証明しません。
  回答は `target_*` フラグとして保存され、`/harness-update` は聞き直さずに移植します。

### 2b. 作る: 編成、スキャフォールド、記述

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 420}}}%%
flowchart TD
    ROSTER{"どの編成を使う?"}
    SK["スキル (希望時)"]
    OS["開発 OS を検出"]
    VARS[/"vars.json"/]
    DRY["scaffold.py --dry-run"]
    SC["scaffold.py"]
    ADDED[/"ADDED, UPDATED"/]
    KEPT[/"KEPT, YOURS"/]
    CONF[/"CONFLICT"/]
    MISS["未解決の変数"]
    REC["手で調整"]
    GAP["判断が要るファイルを記述"]
    WIRE["ボードを種まき"]

    ROSTER -->|"コード開発の既定"| LEAN["読み取り専用の reviewer のみ"] --> SK
    ROSTER -->|"split_review"| SPLIT["code-reviewer +<br/>security-reviewer"] --> SK
    ROSTER -->|"team_pack"| PACK["orchestrator、<br/>spec-guardian、<br/>開発・専門<br/>エージェントを追加"] --> SK
    ROSTER -->|"コード開発以外"| OTHER["目的別の担当と checker"] --> SK
    SK --> OS --> PY["Python を検出"] --> VARS --> DRY --> SC
    SC --> ADDED
    SC --> KEPT
    SC --> CONF
    SC --> MERGED[/"MERGED"/] --> GAP
    DRY --> MISS
    SC -.->|"mixed_os"| LA["launcher.bash"]
    LA -->|"Git Bash (Windows)"| PS["PowerShell 5.1"]
    LA -->|"POSIX / WSL"| SH["Bash 3.2+"]
    MISS -->|"追加して再実行"| VARS
    CONF --> REC
    ADDED --> GAP
    KEPT --> GAP
    REC --> GAP
    GAP --> WIRE

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033

    class ROSTER,LEAN,SPLIT,PACK,OTHER,SK,OS,REC,GAP,WIRE mod
    class DRY,SC,PY,LA,SH,PS det
    class MISS gate
    class VARS,ADDED,KEPT,CONF,MERGED art
```

| 手順 | 決めること |
|---|---|
| 編成 | 目的が土台を決めます。コード: 読み取り専用の `reviewer` 1 体。オーケストレーター、`spec-guardian`、開発エージェントなどの専門エージェントはオプトインのチームパック。リサーチ、戦略、ドキュメント: `checker` を含む 2 から 3 体。すべてのエージェントに `model`、`effort`、`tools`、`maxTurns` を明示します。 |
| スキル | 質問票で希望したときだけ。候補ごとにファイルを読み、個別のチェックなしには何も入れません。`/skill-wire` がスキルをエージェントに割り当て、合うものがなければ `/new-skill` で作ります。 |
| 開発 OS | Windows は `.ps1` のフック、macOS と Linux は `.sh`。`windows` / `posix` のどちらか 1 つだけを立てます。 |
| `vars.json` | `vars` (名前、コマンド、glob)、`flags`、`modules` (各モジュールに 40 行以内の `CLAUDE.md`)。フラグ: 4 つの `purpose_*`、続いて `ui`、`db`、`db_engineer`、`db_seeder`、`ai`、`audit`、`tdd`、`ddd`、`light`、`unit`、`e2e`、`tests`、`deploy_ask`、`long`、`team_pack`、`split_review`、`merge_gate`、`hooks_strict`、`terse`、`rtk`、`pr_cli`、`target_cursor`、`target_codex`、`target_antigravity`、`target_opencode`。 |
| 判断が要るファイル | テンプレートでは分からないもの: `AGENTS.md` の編成表とルーティング表、各開発エージェントの範囲、`tech-stack.md`、`coding-standards.md`、`git-workflow.md`、`settings.json` の実際の deny コマンド、`.env.example`。 |
| 配線 | `master-plan.md` の種まき (brownfield では分析のギャップ一覧から Phase 1)、入口としての `AGENTS.md`、薄い `@AGENTS.md` インポートとしての `CLAUDE.md`。 |

**CONFLICT は失敗ではなくキューです。** スキャフォルダは利用者が編集したファイルを上書きしません。該当する
ファイルを一覧にして終了コード 0 で終わり、それぞれを手で残す、適応する、フラグを立てる、のいずれかにします。
書き込んだあと誰も編集していないファイルは置き換えます (`UPDATED`)。判断の根拠は `.claude/harness.json` です (3a)。
実行を止めるのは未解決の `{{VAR}}` だけです。生きたルールに残ったプレースホルダーは何にも一致せず、黙って失敗する
からです。

### 2c. 検証して出す

```mermaid
flowchart TD
    GATE{"品質ゲート"}
    FIX["ファイルを直す"]
    HC["harness-check.py"]
    HK["各フックを発火"]
    SM["タスク 1 つで試験"]
    CI{"ci が有効?"}
    CI -->|"はい"| PROVE["gates.py prove"] --> OK{"RED か DEAD あり?"}
    OK -->|"はい"| RETRY["原因を報告して修正"] --> PROVE
    OK -->|"なし: SKIP を報告"| SM
    CI -->|"いいえ"| SM
    SM -.->|"依頼時"| CODE["/code-graph"]
    SM -.->|"仕様管理あり"| DOC["/docs-graph"]
    PORT["ほかの AI ツールへ移植"]
    DONE(["ハーネス導入完了"])

    GATE -->|"不合格"| FIX --> GATE
    GATE -->|"すべて合格"| HC --> HK --> CI
    SM --> PORT --> DONE

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033

    class GATE gate
    class FIX mod
    class OK gate
    class RETRY mod
    class CI,PROVE,CODE,DOC,HC,HK,SM,PORT det
    class DONE hum
```

どの確認も、出力を示した本物のコマンドです。実行していない確認は合格ではありません。

| 確認 | 合格の条件 |
|---|---|
| 品質ゲート | `SKILL.md` のチェックリスト: 各エージェントが 1 回ずつ埋まる、ルールにパス範囲がある、タイムスタンプがない、ガードレールの 4 層がそろう、deny リストがスタックに合っている。 |
| `harness-check.py` | すべてのエージェント、ティア、ルート、フック、引用、スキルのリンクが解決する。 |
| フック | このマシンでサンプルの入力に対して発火する: ブロックは終了コード 2、通過は 0。 |
| 試験 | 本物のタスクを 1 つ登録し、記録し、`/task-resume` で再開し、`board-check.py` が 0 で終わる。 |
| マップ | 必要に応じて `/code-graph` でモジュール境界を、`/docs-graph` で孤立 ID を調べます。セットアップ時に `docs-graph.py --check` を実行するのは仕様を管理する場合だけです。構成グラフは `harness-view scan` が書き、Harness View が表示します。エージェントは読みません。 |
| 移植 | 記録された対象だけ: `port.py --tool cursor`、`codex`、`antigravity`、`opencode`、`all` (Cursor と Codex)。移植できないものを表示します。 |

質問 12b の既定値は「いいえ」で、簡易設定でも無効です。`ci` を選ぶと、TypeScript/JavaScript、Python、
Go、Rust のうち該当するスタックの検査に、シークレット検出と静的解析（SAST）が加わります。
`/gates` でローカル実行でき、GitHub Actions や GitLab CI でも同じ `.claude/gates.json` を使えます。

`/gates prove` は各ゲートを個別に検証します。欠陥を仕込む前に失敗すれば RED、正常時に通り、
仕込んだ欠陥を検出して失敗すれば PROVEN、見逃せば DEAD です。RED と DEAD は修正して
再検証します。ツールやプロジェクトファイルがない SKIP はセットアップを止めませんが、未検証として名前を挙げて
報告します。CI を選んだ場合は、週次の実行がそこで検証します。

### 2d. Harness View の導入、更新、ロールバック

```mermaid
%%{init: {"flowchart": {"wrappingWidth": 420}}}%%
flowchart TD
    GET{"配布形式を選択"}
    GET -->|"Windows"| WIN["ユーザー単位で<br/>インストール"]
    GET -->|"全対応 OS"| ZIP["ポータブル版を<br/>展開"]
    WIN --> RUN["デスクトップ:<br/>harness-view-app<br/>CLI:<br/>harness-view"]
    ZIP --> RUN
    RUN --> CHECK["harness-view<br/>update --check"]
    CHECK --> OFFER{"署名が有効で、<br/>取り下げられていない<br/>この OS 向けの<br/>新版がある?"}
    OFFER -->|"いいえ"| KEEP["現在の版を維持"]
    OFFER -->|"利用者が更新を承認"| APPLY["harness-view<br/>update --apply"]
    APPLY --> VERIFY{"署名、サイズ、<br/>SHA-256、<br/>ファイル構成、<br/>展開後の版が<br/>すべて一致?"}
    VERIFY -->|"いいえ"| KEEP
    VERIFY -->|"はい"| SWAP["アプリと CLI を<br/>入れ替え、<br/>ポータブル設定を維持"]
    SWAP -->|"入れ替え失敗"| UNDO["元のファイルを<br/>復元"]
    SWAP -->|"成功"| NEW["更新済みの<br/>アプリと CLI"]
    NEW -->|"希望する場合"| BACK["harness-view<br/>update --rollback"]
    BACK --> VALID{"旧版の控えがあり、<br/>SHA-256 が<br/>一致?"}
    VALID -->|"いいえ"| KEEP
    VALID -->|"はい"| OLD["保存していた<br/>旧版に戻す"]

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033
    class GET,WIN,ZIP,APPLY,BACK hum
    class CHECK,SWAP,UNDO,OLD det
    class OFFER,VERIFY,VALID gate
    class RUN,KEEP,NEW art
```

### 各成果物がどこから来るか

フローチャートは手順で、下の図は *由来* です。上段は、生成された各ファイルがどのソース - コードベース、仕様、
インテークの回答 - にさかのぼるかを示します。下段は、生成されたもの同士がどう抑え合うかを示します。

<p align="center">
  <img src="assets/generation-and-constraint.ja.svg" alt="ハーネスの中身は三つの元から決まります。あなたのコード、契約、あなたの回答です。決定は vars.json という一つのファイルに書かれます。scaffold.py が実ファイルをコピーし、値を入れます。AI が書くのは残りだけで、担当の割り当てとプロジェクト固有のルールです。編集したファイルは置き換えないので、衝突はあなたが決めます。結果は、エージェント、ルール、コマンド、ガードと権限、スクリプト、タスクボードです。下段は部品どうしの抑え合いです。メインセッションが作業し、編集できないレビュアーが確認し、タスクボードは記録した検証だけを数え、報告は git とボードに照らして確かめます。ガードと権限は、メインセッションも含めてすべてに効きます。" width="820">
</p>

- **モデルが書くのは、テンプレートにできないものだけです。** ルーティング表、各開発エージェントの範囲、
  プロジェクト固有の 3 つのルールです。残りはすべてファイルのコピーです。
- **単独で信用されるエージェントはありません。** オプトインのオーケストレーターは計画とディスパッチをしますが `docs/` と `.claude/` の外には書けません。
  レビュアーはゲートを担いますが `Edit` も `Write` も持ちません。ボードはセッションログが証明できることだけを
  記録します。フックは、ディスパッチする側も含めてすべてのエージェントを縛ります。

## 3. スキャフォルダの詳細

`scripts/scaffold.py` は標準ライブラリだけで動き、スキルを安くしているものです。モデルに再生成させる代わりに、
本物の資産ファイルをコピーします。推測を拒む黄色い停止点を除けば、すべて紫です。

### 3a. マニフェストの各エントリ

```mermaid
flowchart TD
    START(["scaffold.py"])
    VAL{"フラグは有効?"}
    BAD["終了 1、何も書かない"]
    NEXT["マニフェストの各エントリ"]
    FIL{"フラグが合う?"}
    SKIP[/"SKIPPED"/]
    OFF[/"DISABLED"/]
    REN["ブロックを解決、<br/>変数を置換"]
    EX{"出力先がある?"}
    ADD[/"ADDED"/]
    KEPT[/"KEPT"/]
    CON[/"CONFLICT"/]
    MER[/"MERGED"/]

    START --> J{"未完了の処理あり?"}
    J -->|"はい"| R["--recover"] --> START
    J -->|"いいえ"| VAL
    VAL -->|"いいえ"| BAD
    VAL -->|"はい"| NEXT --> FIL
    FIL -->|"いいえ"| SKIP
    FIL -->|"無効化済み"| OFF
    FIL -->|"はい"| REN --> EX
    EX -->|"ない"| ADD
    EX -->|"同一"| KEPT
    EX -->|"差分あり"| REC{"書いたあと編集された?"}
    REC -->|"いいえ"| UPD[/"UPDATED"/]
    REC -->|"はい、新しい内容なし"| YRS[/"YOURS"/]
    REC -->|"はい、または記録なし"| CON
    EX -->|"settings.json"| MER
    REN -.->|"graph-stale 初回"| PARK["disabled/hooks/"] --> LED["disabled.json"]

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033

    class J,R,VAL,NEXT,FIL,REN,EX,REC det
    class START hum
    class BAD gate
    class PARK,LED,SKIP,OFF,ADD,KEPT,UPD,YRS,CON,MER art
```

| 結果 | 意味 |
|---|---|
| フラグが無効 | 未知のフラグ、OS フラグが 1 つでない、矛盾、`purpose_code` なしのコード専用フラグ。問題ごとに表示します。 |
| `SKIPPED` | エントリの `when` (すべて)、`when_any` (いずれか)、`when_not` (どれもない) を満たさない。例: `ui` なしの `frontend.md`。 |
| `DISABLED` | `/harness-toggle` が `.claude/disabled.json` に載せたもの。再実行しても復活しません。 |
| 解決、置換 | `{{#IF_X}}` のブロックはフラグ X があれば残り、`{{^IF_X}}` はなければ残ります。続いて `{{VAR}}` を `vars` から埋めます (出力先のパスも)。足りないキーは空にせず記録します。 |
| `ADDED` / `KEPT` | 存在しないので書き込み待ちに / すでにバイト単位で同一なので触らない。 |
| `UPDATED` | 新しい内容と差分があるが、`.claude/harness.json` に記録したハッシュとは一致する。誰も編集していないので新しい内容にします。 |
| `YOURS` | 編集されているが、このバージョンの内容は書き込んだときと同じ。取り込むものはありません。 |
| `CONFLICT` | 編集されている、または何を書いたかの記録がない。`--force` がなければ置き換えません。 |
| `MERGED` | フックの登録だけ (`settings.json` と、`disabled.json` に保管されたもの): このバージョンが出荷する不足分を追加し、古い版が書いた相対パスをプロジェクトのルートから始まる形に直します。何も削除しません。 |

ループの前に、フラグから導かれるものを決めます。目的がなければ `purpose_code`、コード以外の目的があれば
`checker` を追加、検出した Python コマンドを `{{PY}}` に設定します。`mixed_os` ではランチャーが実行時にフックを選びます。

**記録。** 実行のたびに `.claude/harness.json` を書きます。内容はスキルごとのバージョン、使ったフラグ、書いた各ファイルの
パスと SHA-256 (改行コードは正規化) です。コミットしてください。タイムスタンプはなく、キーは並べ替え済みです。マージで
壊れた場合はそう表示し、差分をすべて編集として扱い、削除か修復をするまでこのファイルには触りません。記録を書いた
ものより古いスキルは実行を拒みます。スキルを更新してください。記録にあって削除されたファイルは `RESTORED` として
戻ります。制御をオフのままにするには `/harness-toggle` を使います。

**2.0 より前のハーネスには記録がありません。** 代わりに、同じ `vars.json` から 1.25.0 が書いたはずの内容と比べます。
そのため最初の実行は `vars.json` を変えずに行い、値の変更はそのあとにします。先に変えると、古い値を含むファイルが
すべて `CONFLICT` になり、どの値が違うかを表示します。

**編成の変更は、すべてか無しかです。** `team_pack` や `split_review` の追加と削除は先にコピーの上で試し、そこで
`harness-check.py` を実行します。入っていないエージェントを名指しするファイルが残るなら、何も書かずに終了コード 1 で終わり、
先に解決することをそれぞれのコマンドとともに一覧にします。

### 3b. 実行の終わり

```mermaid
flowchart TD
    DONE["マニフェスト完了"]
    MOD["モジュールの CLAUDE.md"]
    MISS{"未解決の変数?"}
    FAIL["終了 1、何も書かない"]
    WR["一時保存"]
    COH{"ハーネスは整合?"}
    BAD["終了 1、ファイルと行"]
    OK(["終了 0"])

    DONE --> MOD --> MISS
    MISS -->|"はい"| FAIL
    MISS -->|"いいえ"| WR --> AP["記録して適用"] -->|"成功"| COH
    AP -->|"書き込み失敗"| RB["元に戻す"]
    AP -->|"中断"| RE["--recover"] --> RB
    COH -->|"いいえ"| BAD
    COH -->|"はい"| OK

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033

    class DONE,MOD,MISS,WR,AP,RE,RB,COH,OK det
    class FAIL,BAD gate
```

`--recover` は、中断した実行の前の状態にすべてのファイルを戻します。中断のあとに変更されたファイルはそのまま残し、
実行前の版を `<名前>.orig` として隣に置きます。リポジトリの外や `.git` の中を指すジャーナルは拒みます。

「整合」とは 3 つの確認に通ることです。`Agent` ツールを持つエージェントが 1 つ以下、入れた制御がすべて配線済み、
`harness-check.py --stage scaffold` がすべてのリンクを解決できる。マニフェストか資産が見つからなければ終了 2 です。

スキャフォルダは 3 つのことを意図的に拒みます。

- **編集を上書きしません。** brownfield のリポジトリでは、差分のあるファイルはたいてい人が書いたもので、そうでないと示す
  記録がなければ編集として扱います。置き換えると
  決めたファイルのために `--force` があります。
- **プレースホルダーを書きません。** deny ルールに残った `{{DB_RESET_CMD}}` は何にも一致しません。未解決のものが
  あれば何も書かないので、失敗した実行が作りかけのハーネスを残すことはありません。
- **整合しないハーネスを出しません。** どの拒否も、直すべきファイルと行を示します。

変更のないリポジトリで再実行しても冪等で、すべて `KEPT` になります。

## 4. 生成されたハーネスを通る 1 つの機能

<p align="center">
  <img src="assets/task-flow.ja.svg" alt="あなたが変更を頼みます。大きさで手間が決まり、小さな編集はすぐ作業に入り、リスクのある作業や記録したい作業は基準のあるタスクになります。メインセッションが、触れるファイルのルールに従って作業します。verify-plan.py が変更を読み、必要なテストとレビューを選びます。リスクのある変更は必ず、読み取り専用の独立したレビューを受け、指摘は最大二回まで作業に戻ります。マージするのはあなたです。途中ではガードがファイルの読み取り、編集、シェルのコマンドを確認し、タスクボードがタスクの手順と結果をディスクに残します。" width="830">
</p>

### 4a. まずティアを選ぶ

メインセッションは、どのティアでも 1 つのリポジトリ、1 つのドメインの中なら、認証やスキーマも含めて自分で作業
します。生成された `AGENTS.md` のティア表が、何かを書く前に、その依頼にどれだけの確認をかけるかを決めます。

```mermaid
flowchart TD
    REQ(["依頼"])
    T{"何に触れる?"}
    IN["Inline"]
    DI["Direct"]
    ST["Standard"]
    GU["Guarded"]
    WORK["メインセッションが作業する"]
    GATE["テストと独立レビュー、必須"]

    REQ --> T
    T -->|"小さく全体が見える"| IN
    T -->|"1 モジュール"| DI
    T -->|"1 ドメイン"| ST
    T -->|"スキーマ、認証、お金、契約、マイグレーション、デプロイ、個人データ"| GU
    IN --> WORK
    DI --> WORK
    ST --> WORK
    GU --> WORK
    WORK -.->|"Guarded のみ"| GATE

    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033

    class REQ,T hum
    class IN,DI,ST,WORK mod
    class GU,GATE gate
```

| ティア | 変更 | 加わるもの |
|---|---|---|
| Inline | 質問、調べもの、全体が見える小さな編集 | 変えたものを 1 回確かめる |
| Direct | 1 モジュール、元に戻せる | 各基準を自分で証明し、どう確かめたかを述べる |
| Standard | 1 ドメイン、複数ファイル、または背後に FR がある | 変更に触れるテスト (スイートがなければ手での確認)。圧縮をまたぐ必要があるときだけタスクファイル |
| Guarded | スキーマ、認証、お金、公開契約、マイグレーション、デプロイ、個人データ | 下のゲート - 必須で、省略しない |

変更に対して重すぎるティアは慎重さではなく欠陥です。Guarded の変更に軽いティアを当てるのは、この表が防ぐ
ために存在する失敗です。

サブエージェントを既定でディスパッチするのは 3 つの場合だけです。読み取り専用の独立したレビュアー (Guarded では
必須、頼まれたときも)、要約だけを返す大きな読み取り、互いに独立した並列のバッチです。メインセッションはすべての
ディスパッチを待ち、最終回答の前に結果を確かめます。書き込みできるエージェント (開発エージェント、`qa-test`、
`ba-analyst`、`data-modeler`、`writer`) は引き続き同梱されますが、利用者が名指ししたときだけ動きます。
`guard-agent-spawn` は、プロンプトに `TASK-NNN` か `TIER: direct` / `TIER: standard` がなければそうしたディスパッチを
拒みます。`orchestrator` はタスクを登録する側なので対象外です。

`orchestrator` はオプトイン (フラグ `team_pack`) です。利用者が求めたときだけ、複数のドメインやリポジトリにまたがるミッションのために
動きます。どのティアもここへは振り分けません。

このセクションの残りはコード向けの **Guarded** ゲートで、3 つのシーケンスに分けています。編成はチームパックに
レビュアー 2 人を加えたもの (`team_pack`、`split_review`、`tests` あり) です。既定の編成にあるエージェントは `reviewer` だけです。`reviewer` が
2 人のレビュアーと、コードのあとの `spec-guardian` の代わりになります。基準の確定は `/spec-lock`、テスト、
`root-cause` スキルによる原因調査は、メインセッションが行います。

### 4b. タスクを登録し、契約を固める

```mermaid
sequenceDiagram
    autonumber
    actor User as 利用者
    participant Main as メインセッション
    participant Board as タスクボード
    participant Spec as spec-guardian (team_pack)

    User->>Main: /implement-fr FR-07
    alt 既定の構成
        Main->>Main: /spec-lock FR-07 - 範囲と受け入れ基準を確定
    else team_pack を選択した場合
        Main->>Spec: 範囲と基準を固める
        Note over Spec: 読み取り専用、Bash なし
        Spec-->>Main: 契約確定、またはずれ
    end
    Note over Main: 受け入れ基準がない場合や検証できない場合は中断
    Main->>Board: /new-task - Planned
    Main->>Board: task.py move - Active
```

- 状態を動かすのは `task.py` だけです。タスクファイルのフロントマター、そのフォルダ、master-plan の行を一緒に
  書き、行を読み返します。`guard-board` は行の手編集をブロックします。
- `spec-guardian` は FR ごとに 1 回、コードより前に動きます。FR は `docs/specs/index.json` で
  `Confirmed` でなければなりません。

### 4c. ブランチで作る

```mermaid
sequenceDiagram
    autonumber
    participant Main as メインセッション
    participant Plan as verify-plan.py
    participant Hooks as フック
    participant Board as タスクボード

    Note over Main: モジュールの CLAUDE.md を読み、設計が先
    opt team_pack で委任する場合
        Note over Main: モジュールの実装を開発エージェントに委任
    end
    Main->>Hooks: Edit / Write
    Hooks-->>Main: 許可 - 終了 0
    Main->>Hooks: main で git commit
    Hooks-->>Main: ブロック - 終了 2
    Main->>Hooks: ブランチを切ってコミット
    Hooks-->>Main: メッセージ有効 - 終了 0
    Main->>Plan: /test で差分を確認
    Plan-->>Main: 影響を受けるテストまたは全件とその理由
    Note over Main: Guarded では全件を実行
    opt team_pack を使わない場合
        Main->>Main: /spec-lock FR-07 - 各基準と差分を照合
    end
    Main->>Board: task.py checkpoint
```

| フック | イベント | 役割 |
|---|---|---|
| `protect-adr`、`protect-secrets`、`guard-board` | PreToolUse、編集 | Accepted の ADR、秘密のファイル、ボードの行への編集をブロック |
| `guard-main-commit` | PreToolUse、Bash | 既定ブランチへのコミットをブロック |
| `check-commit-msg` | PreToolUse、Bash | Conventional Commits を強制 |
| `specs-reminder`、`graph-stale` (任意) | PostToolUse | 仕様を思い出させる、境界マップにないモジュール間インポートを指摘 |

ブロックしてくるフックは、破ろうとしていたルールです。シェルの同等コマンドで回り道をしてはいけません。ルーティング
表がその領域の担当を示します。メインセッションはそのモジュールの `CLAUDE.md` とそのパスのルールを読み、設計を
タスクファイルに書き、テストをコードと一緒に出します。スタック固有のコマンド、`test_map`、コードマップの順でテストを選びます。
対応が不明なパスがある場合、対象が 3 モジュールを超える場合、Guarded の場合は全件を実行します。

### 4d. ゲートは 1 回、そして引き渡し

```mermaid
sequenceDiagram
    autonumber
    participant Main as メインセッション
    participant Plan as verify-plan.py
    participant Rev as 読み取り専用レビュー
    participant Board as タスクボード
    actor Human as 人

    Main->>Plan: この差分のゲートは?
    Plan-->>Main: 必須かスキップか
    Note over Main: /secret-scan、常に
    Note over Main: HEAD の合格記録を引用、なければ全件実行
    alt 既定の reviewer
        Main->>Rev: reviewer - コード、安全性、受け入れ基準
    else split_review
        Main->>Rev: code-reviewer + security-reviewer
    else team_pack
        Main->>Rev: split_review なら二人で分担
        Main->>Rev: spec-guardian - 関連する FR と差分を照合
    end
    Note over Rev: 差分の前に .claude/review/ を読む
    Rev-->>Main: 合格か指摘
    Note over Main,Rev: 最大 2 ラウンド
    Main->>Board: task.py gate
    Main->>Human: レビュー済みの PR、証拠の対応表
    Note over Human: マージするのは人
```

- **ゲートはブランチで、プルリクエストの境界で 1 回だけ** 走ります。ステップごとではありません。
  ステップごとのレビュアーは同じファイルを読み直し、同じ指摘を毎回返します。
- **何を走らせるかは差分が決めます。** `verify-plan.py` は各ゲートを必須かスキップかに分け、理由を示します。
  ドキュメントだけの変更に必要なのは秘密スキャンだけです。検証台帳は、まったく同じバイトで合格したゲートを
  スキップし、ファイルが変わったゲートを変更分に絞ります。
- **独立レビューは Guarded の変更で必須です。** `/review-changes` は、どんなに小さくても Guarded の変更では省略
  しません。`/db-migration` も同じゲートで終わります。
- **`guard-agent-spawn` がディスパッチ時に強制します。** 合格済みの内容への再実行、3 ラウンド目のレビュー、
  同一の指示、タスクの予算 (`dispatch_budget`、既定 24) を超えるディスパッチを拒みます。
- **レビュアーは編集できません。** どちらも `Edit` も `Write` も持ちません。編集するレビュアーは開発エージェントに
  なっています。2 ラウンド目は修正の差分だけ、blocker と should-fix の指摘だけを対象にし、残りは利用者に
  渡します。
- **ゲートはその行があるときだけ数えます。** `task.py gate` は台帳の行とセッションログの行を 1 手で書きます。
  レビュアーの行がないログに「すべてのゲートが合格」と書くのが典型的な失敗です。
- **このフローの中でマージする者はいません。** `/review-changes` はマージもデプロイもしません。マージするのは人で、
  フラグ `merge_gate` があれば任意の `merge-manager` エージェントが、プルリクエストを 1 つずつ、メインラインの最新の先端に
  対して行います。
- **複数のドメインやリポジトリにまたがるミッション** で使うのが、オプトインの `orchestrator` です。セッション開始時に
  ボードを走査し (`task.py resume`、`task.py check`)、エージェントを計画してディスパッチし、状態を `docs/tasks/` に記録します。
  こちらもマージはしません。

**コスト:** レビュアーとデバッガーは Opus のエージェント、開発エージェント、`qa-test`、`spec-guardian` は Sonnet、機械的なエージェント
(`history-tracker`、`db-seeder`) は `low` effort の Haiku です。フックはシェルスクリプトで費用はかからず、「いいえ」
と言える唯一の参加者です。

## 5. spec-builder

同じ形で、契約が違います。利用者が持ち込んだものを読み、人にしか分からないことだけを聞き、セクションの骨組みは
スクリプトに敷かせ、トークンは中身に使います。**何も作り出しません。** 述べられていない要件は、担当者つきの
仮定 (`AS-nn`) か未解決の問い (`OI-nn`) になります。もっともらしく作られた要件は見積もられ、実装され、UAT で
発覚するからです。

### 5a. 読む、聞く、FR 一覧を確定する

```mermaid
sequenceDiagram
    autonumber
    actor User as 利用者
    participant SB as spec-builder
    participant Route as route_sources.py
    participant Specs as docs/specs/

    User->>SB: メモ、PRD、議事録、コード
    SB->>Route: ソースごとに読み手を選ぶ
    Route-->>SB: 計画、または UNREADABLE
    SB->>User: 読み取り計画を提示
    SB->>SB: ingest.py で資料を読み込む
    SB->>Specs: 読めない資料は第 11 章に記録
    Specs-->>SB: .elicitation.json の過去の回答
    SB->>User: 未解決の点だけ質問
    User-->>SB: 回答
    SB->>Specs: .elicitation.json を更新
    SB->>User: FR、優先度、役割、課題、章構成を提示
    User-->>SB: 確認または訂正
    opt 通常版
        SB->>Specs: .sections.json に選択と理由を記録
    end
```

- 読み取り計画は先に利用者に見せます。読めないソースは、直し方つきの `OI-nn` になります。
- 質問はコードで決まらないことに限ります: 優先度、権限の範囲、NFR の目標値、量、セキュリティの姿勢、出力言語。
  答えのないものは `AS-nn` か `OI-nn` になります。
- **ひな形を生成する前の関門は 1 つ:** MoSCoW の優先度案つきの FR 一覧、ロール、未解決の問い、資料が裏付ける任意の
  セクション。以降のすべてのセクションはこの一覧から導かれます。

### 5b. 骨組み、記入、検査

```mermaid
sequenceDiagram
    autonumber
    participant SB as spec-builder
    participant Scaffold as scaffold.py
    participant Specs as docs/specs/
    participant Check as spec-check.py

    SB->>Scaffold: vars.json とセクションフラグ
    Note over Scaffold: まずドライラン
    Note over Scaffold: 計画、検証、一時保存
    Note over Scaffold: 移動ごとに記録
    opt 適用中に中断
        SB->>Scaffold: --recover
        Scaffold->>Specs: 元に戻す
        SB->>Scaffold: 再実行
    end
    alt コードを含む場合
        Scaffold->>Specs: 基本の章と選択した章
    else 簡易版
        Scaffold->>Specs: README、05、11、13
    end
    Scaffold-->>SB: ADDED / KEPT / CONFLICT
    SB->>Specs: 各章を記入して参照を確認
    SB->>Check: spec-check.py --write
    Check->>Specs: confirmation.md と FR のハッシュ付き index.json
    Check-->>SB: エラーを修正し、警告を精査
    Note over SB: トレーサビリティの確認
```

| 手順 | 詳細 |
|---|---|
| 骨組み | 通常版ではコア (README、01、03、05、07、11、13) は常に、加えて関門で選んだ最大 8 つの任意のセクション。`.sections.json` がないか、フラグと矛盾すると拒みます。フラット、または `--module` でモジュールごと。 |
| 軽い契約 | コードが製品でないリポジトリ (リサーチ、戦略、ドキュメント) は README、05、11、13 だけで、各項目は `Done when` の基準を持つ `FR-nn`。harness-bootstrap と同じ `purpose_*` フラグで選ばれます。 |
| 記入 | 05、07、12 は該当する章をメインセッションで記入します。資料が多い場合は 05 の確定後に独立した章を並行して作成し、ID とリンクを 05 と照合します。05: 否定の受け入れケースを持つ観察可能な FR。07: セキュリティ NFR、「TBD」は不可。12: すべての FR に Yes、Partial、No。 |
| `spec-check.py` | 一意な ID、生きた FR すべてに検査可能な基準、担当者のいる未解決の問い、派生ファイルの同期。`confirmation.md` (プロダクトオーナー向け) と `index.json` (エージェント向け) を書きます。 |
| トレーサビリティ | 選択した章の間で対応を確認します。05 のすべての FR が 12 にあり、10 のすべての画面が FR を名指し、10 の各コンポーネントの `DS-nn` 行が 14 にあり、06 のロールとエンティティが 03 と 08 にあることです。 |

### 5c. 確認して引き渡す

```mermaid
sequenceDiagram
    autonumber
    actor User as 利用者
    participant SB as spec-builder
    participant Specs as docs/specs/
    participant HB as harness-bootstrap

    alt Markdown
        SB->>User: confirmation.md
        User-->>SB: FR ごとに yes / no / change
    else HTML
        SB->>User: confirmation.html
        User-->>SB: 回答ブロック
        SB->>Specs: --replies で confirmation.md に反映
    end
    SB->>Specs: 回答を保持して --write で再生成
    opt 変更依頼あり
        SB->>Specs: /spec-ingest で取り込み、影響を確認
    end
    SB->>Specs: yes のみ Confirmed にして改訂を記録
    opt docs 環境があり、03 と 05 が記入済み
        SB->>Specs: PRD、用語集、業務ルールの初稿を作成
    end
    SB-->>HB: FR_LIST と GLOSSARY_SEED の引き渡しを提案
```

単独で使える回答フォームは `spec-check.py --write --html` で作成します。日本語表示には `--lang ja` を指定します。
回答の原本は Markdown です。未解決課題と仮定を責任者と確認してから引き渡します。

### 5d. 仕様の更新と検証

```mermaid
flowchart TD
    A["新しい資料"] --> B["/spec-ingest"] --> C["spec-check.py --impact REF"]
    C --> D["影響を受ける FR、基準、タスク、テスト"]
    E["誤りのある資料"] --> F["/spec-retract"] --> G["不明点を記録し、関連タスクを停止"]
    H["確定した FR の完了タスク"] --> I["spec-check.py --evidence"]
    I --> J["各基準をテストまたはタスクの証跡と照合"]
    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033
    class A,D,E,H art
    class B,F,G mod
    class C,I,J det
```

## 6. コンテキストの読み込み - ハーネスが安い理由

`benchmark/RESULTS.md` の数値の裏にある仕組みです。`.claude/rules/` のルールで **`paths:` フロントマターがない**
ものは、起動時にすべてのエージェントのすべてのセッションに読み込まれます。一度きりの費用ではなく家賃です。
`paths:` があれば、Claude が一致するファイルに触れたときだけ読み込まれます。

```mermaid
flowchart LR
    CM[/"CLAUDE.md、AGENTS.md"/]
    UR[/"無条件のルール"/]
    REV[/".claude/review/"/] -->|"レビュー担当者が読む"| W
    BODY[/"エージェント本体"/]
    SCH[/"ツールのスキーマ"/]
    T{"触れたファイル"}
    PR[/"パス範囲のルール"/]
    MC[/"モジュールの CLAUDE.md"/]
    AS[/"assets/ のテンプレート"/]
    W["コンテキストウィンドウ"]

    CM --> W
    UR --> W
    DESC[/"公開される説明文"/] --> W
    BODY -->|"起動時"| W
    SCH --> W
    T -->|"glob に一致"| PR --> W
    T -->|"モジュール内"| MC --> W
    AS -.->|"決して入らない"| W

    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033

    class W mod
    class CM,UR,DESC,SCH,REV,PR,MC,BODY,AS,T art
```

`measure_context.py` は起動時の契約、無条件のルール、表示対象のエージェント、コマンド、スキルの説明文を集計します。ファイルの初回参照時に一致するルールと配下の指示は別に集計します。ツールのスキーマと起動したエージェント本体は集計対象外です。

| ルール | 読み込み | 出荷の条件 |
|---|---|---|
| `00-overview`、`agent-guardrails`、`task-tracking`、`model-policy`、`conventional-commits` | 常に | すべてのハーネス |
| `ai-governance` | 常に | `ai` |
| `output-style` | 常に | `terse` |
| `code-quality`、`performance`、`security-privacy` | ソースファイル | コードのリポジトリ |
| `testing` | テストとソース | `tests` |
| `frontend` | UI のファイル | `ui` |
| `data-model` | スキーマとマイグレーションのファイル | `db` |
| `ddd` | ソースファイル | `ddd` |
| `ip-compliance` | 依存マニフェスト | コードのリポジトリ |
| `docs-workflow` | `docs/**` | すべてのハーネス |
| `model-tiers` | `.claude/agents/**`、`settings.json` | すべてのハーネス |

`conventional-commits` が無条件なのは、ファイルではなくコミットメッセージを律するからで、どの glob でも範囲を
限れません。`model-policy` は、どのファイルに触れるより前に、何をどこへ送ってよいかを決めます。

無条件のルールが 7 つ、パス範囲のルールが 11 個: **ルール本文の 67% が既定のセッションの外に出ます**。
データベースのエージェントはもうフロントエンドのルールを抱えず、UI のエージェントはもうマイグレーションの
ルールを抱えません。

ソース向けの 3 つのルールには、書くときに必要なことだけを残しています。完全なチェックリストは `.claude/review/`
(`code-quality-review.md`、`security-review.md`、`performance-review.md`) にあります。自動では読み込まれず、
`reviewer`、`code-reviewer`、`security-reviewer` が差分の前に読みます。

ほかに 3 つのてこがあります。

- **モジュールの指針はモジュールに置きます。** モジュール自身の `CLAUDE.md` (40 行以内: 担当、範囲、不変条件、
  コマンド) は、Claude がそこのファイルを読んだときだけ読み込まれます。
- **すべてのツールが毎リクエスト費用になります。** エージェントの `tools:` にある各ツールは、呼び出しごとに JSON
  スキーマを運びます。`tools:` を省くとマシン上のすべての MCP サーバーを含むすべてのツールを継承し、品質ゲートは
  それをバグとして扱います。
- **タイムスタンプを入れません。** 常時読み込まれる帯はプロンプトキャッシュの前置部分なので、`Generated: <date>`
  の 1 行が、そのエージェントのキャッシュを毎回外させます。

## 7. デリバリーコマンドをコマンドごとに

メインセッションが製品を作る間に使うコマンドです。ハーネス自体を調整するコマンドは
[`TUNING.ja.md`](TUNING.ja.md) にあります。

```mermaid
flowchart LR
    P["計画"] --> B["実装"] --> G["ゲート"] --> S["出荷"] --> K["記憶を保つ"]

    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033

    class P,B,K mod
    class G gate
    class S hum
```

| 段階 | コマンド |
|---|---|
| 計画 | `/new-task`、`/new-adr`、`/new-spec-section`、`/scaffold-feature`、`/brainstorm` |
| 実装 | `/implement-fr`、`/db-migration`、`/seed-db` |
| ゲート | `/gates`、`/secret-scan`、`/test`、`/review-changes` |
| 出荷 | `/deploy` - 人が入力したときだけ |
| 記憶を保つ | `/sync-context`、`/task-resume` |
| 監査モードのみ | `/security-scan`、`/triage-findings` |

### 作業の登録と計画

#### `/new-task <short-title>`

タスクを登録します。ただし利用者が合意した作業だけです。まず、その作業が依頼されたものか、書類仕事より大きいかを
確かめます。誤字、名前の変更、登録済みの作業の 1 手順はタスクではなく、途中で気づいたことは報告すべき発見です。
断るのは普通の結果です。利用者のメッセージがすでに求めていない限り、`AskUserQuestion` で提案し、yes のときだけ
作ります。

残りは `task.py new` が 1 手で行います。`active/`、`pending/`、`done/` を通して次の `TASK-NNN` を割り当て、
`docs/templates/TASK.md` を `status: Planned` で埋め、ボードの行を追加して読み返し、最初のセッションログの行を
書きます。`--requested-by` は何を頼まれたかを記録し、観察可能な基準が 2 つ以上必要です。`--fr` で FR に結び付け、
`docs/specs/index.json` を更新します。コードグラフがあれば、影響範囲のヒントとして「関連モジュール」の行を加えます。

**書くもの:** タスクファイル、master-plan の行、最初のセッションログの行。**拒むもの:** 誰も頼んでいないタスク、
番号の再利用、2 つ未満の基準、タイトルなし。**出荷:** 常に。

#### `/new-adr <decision-title>`

`docs/templates/ADR.md` から `ADR-NNN` を作ります: 文脈、決定、選択肢、帰結 - 否定的なものも含めて (「欠点が
記録されていない ADR は広告です」)。`status: Proposed` のままにし、承認するのは利用者だけです。

**書くもの:** ADR とその索引の行。**拒むもの:** 英語以外の言語、Accepted の ADR の編集 (`protect-adr` が
ブロック) - 考えが変わったら、それを置き換える新しい ADR を書きます。**出荷:** 常に。

#### `/new-spec-section <section-number-or-name>`

プロジェクトの BA 構造で仕様のセクションの骨組みを作ります。書くのはメインセッションで、`docs/` の中だけです (チームパックでは `ba-analyst`)。引数がなければ
足りないセクションを一覧にして聞きます。すべての FR に ID、受け入れ基準、ユースケースが付きます。

**書くもの:** セクション、改訂履歴の行。**拒むもの:** 要件の作り出し - 答えのない問いは未解決として記録します
(「作られた要件は、欠けた要件より悪い」)。並行する番号体系。**出荷:** `purpose_code`。

#### `/scaffold-feature <feature-slug>`

`coding-standards.md` に沿って機能の骨組みを作ります。入口 (検証と委譲だけ)、ライブラリモジュール (ロジック、
トランスポートなしでテスト可能)、既存の部品から作る UI コンポーネント、受け入れ基準を名指す失敗するテスト。
構造だけで、振る舞いはありません。

**書くもの:** 骨組み、担当のいないドメインならルーティング表の行。**拒むもの:** ビジネスロジックを書くこと、
スラッグなし。**出荷:** `purpose_code`。

### 実装

#### `/spec-lock <FR-NN | TASK-NNN>`

メインセッションが実行し、何もディスパッチしません。最初の編集の前に、範囲、すべての受け入れ基準 (観察できる
確認の形で)、業務ルールを書き出します。変更のあとは、基準ごとに `met`、`not met`、`drifted` を根拠つきで報告し、
どの要件も求めていない振る舞いを指摘します。`/implement-fr` は手順 2 でこれを実行します。

**書き込むもの:** なし。**拒否:** 観察できる基準のない FR。**同梱:** `purpose_code`。

#### `/implement-fr <FR-id>`

1 つの FR に対するセクション 4 の Guarded ゲートを、メインセッションが実行します。作業が Direct だと分かれば、そう
言ってそのティアで行います。引数がなければ、Confirmed で yes と決まり、未解決の問いもタスクもない FR を一覧にして聞きます。

1. `docs/specs/index.json` の FR のエントリと、そのブロックだけを読みます。**`Confirmed` と `yes` でなければ
   止まります。**
2. `/spec-lock` (チームパックでは `spec-guardian`) が範囲と基準を固めます。観察可能な基準のない FR はここで止まります。
3. `/new-task` で登録し、Active に動かし、メインセッションで実装します。ルーティング表は領域の担当を示しますが、そのエージェントは利用者が頼んだ
   ときだけディスパッチします。
4. タスクファイルで設計してからコード: TDD ならテストが先、DDD なら同じ変更でテスト、スイートがなければ
   基準ごとの手作業の確認メモ。
5. FR 全体が終わってから、`/review-changes TASK-NNN` を 1 回。
6. 証拠マップ - `AC-nn.n` ごとにテスト、コマンド、画面を名指す 1 行 - とチェックポイントで閉じます。

**書くもの:** セッションログの行、チェックポイント、コード (メインセッション内)。**拒むもの:** Confirmed でない
FR、デプロイ、レビューゲートの省略 (Lightweight でも)、証拠のない基準。**出荷:** `purpose_code`。

#### `/db-migration <migration-name>`

スキーマを `docs/specs/` のデータモデルと比べ (設計が新しければ ERD とデータ辞書を更新)、**ローカルの開発用
データベースだけ** に対してマイグレーションを生成し、適用前に SQL を見直します。

**書くもの:** マイグレーション、ERD と辞書の更新、シードスクリプト、`tool-changelog.md` の項目。**拒むもの:**
共有、ステージング、本番のデータベース (完全に範囲外)。データのある列の `DROP`、既定値なしの `NOT NULL`、
破壊的な型変更の自動適用 (「生成されたことは安全を意味しない」)。**出荷:** `db`。

#### `/seed-db`

`db-seeder` をディスパッチし、ERD に沿った決定的な合成データでローカルのデータベースを埋めます。固定のシード、
upsert、テーブルごとの行数の確認。

**書くもの:** ローカルのデータベースの行。**拒むもの:** ローカルか開発用以外の接続先、本物や本番のデータ。
**出荷:** `db` と `db_seeder`。

### 品質ゲート

#### `/gates`

`ci` が有効な場合、設定したゲートをローカルで実行します。`/gates changed <ref>` で変更パスに
該当するゲートに絞れます。設定変更後は `/gates prove` で検証します（2c 節）。

#### `/test`

lint と、`verify-plan.py` がこの変更に対応づけたテストを走らせます。対応づけには、スタック自身の影響範囲コマンド、
`.claude/verify-map.json` の `test_map`、コードマップを使います。どれにも当たらないパス、Guarded の変更、3 つを
超えるモジュールにまたがる変更では完全なスイートを走らせ、計画に理由を示します。HEAD ですでに記録された合格は引用し、
繰り返しません。エンドツーエンドは計画が名指すフローだけ。本物のネットワーク呼び出しをするテストは、通っても
失敗です。カバレッジを目標と比べ、各失敗を担当エージェントと基準に対応させます。

**書くもの:** セッションログの行。完全なスイートが合格なら `task.py checkpoint --green` がコミットを記録します。
**拒むもの:** 通すためにテストを編集すること。**出荷:** `tests`。

#### `/review-changes`

現在の差分に対するレビューゲートです。`TASK-NNN` を付けることもできます。

1. `verify-plan.py --base <既定ブランチ>` が 3 点の差分を読み、各ゲートを必須かスキップかに分けて理由を示します。
   同じバイトで合格したゲートは台帳から引用し、ファイルが変わったゲートはそこに絞ります。
2. 最初に `/secret-scan`。本物の秘密は blocker です。
3. 必須のエージェントだけを並列で: `reviewer`、または `split_review` のとき `code-reviewer` と `security-reviewer`、
   結び付いた FR は同じレビュアーが基準ごとに確認し (チームパックでは `spec-guardian`)、変わったコード以外の主張には `checker`。
4. CI は終端状態で合格でなければなりません。pending は数えません。
5. 指摘は重大度別: blocker、should-fix、suggestion。走った各ゲートを `task.py gate` で記録します。
6. 最大 2 ラウンド。2 ラウンド目は修正の差分だけ。残りは利用者に渡します。

| ゲート | 差分が触れたら必須 |
|---|---|
| 秘密スキャン | 常に |
| 仕様の検証 | `docs/specs/` |
| コードレビュー | コード、テスト、スキーマ、依存、インフラ |
| セキュリティレビュー | 認証、秘密、入力の解析、データの扱い、依存、フック |
| テスト | 振る舞い - 作業中は影響を受けるテスト、完全なスイートはプルリクエストで |
| エンドツーエンド | `.claude/verify-map.json` が名指すフロー |
| 内容の確認 | 主張が変わった文章 |

**書くもの:** ゲートごとに台帳の行とセッションログの行。**拒むもの:** マージやデプロイ (「レビューは承認では
ない」)。**出荷:** 常に。

#### `/secret-scan`

`git diff` とステージ済みの変更を調べます。認証情報のパターン (`sk-`、`AKIA`、`AIza`、`ghp_`、`glpat-`、`xox`、
JWT、秘密鍵のヘッダー、ハードコードされた `password=` など)、禁止ファイル (`.env.example` 以外の `.env*`、`*.pem`、
`*.key`、`*.tfvars`、サービスアカウントの JSON)、フィクスチャの本物らしい個人データ、CI 設定、ロックファイル、
ドキュメント、コメントの秘密。

**書くもの:** なし - `file:line` とパターンの種類を報告します。**拒むもの:** 値の表示 (切り詰めても)、値が差分から
消えて *かつ* ローテーションされるまで先へ進むこと。**出荷:** 常に。

### リリース

#### `/deploy`

`disable-model-invocation: true` を持つ唯一のコマンドで、人が `/deploy` と入力したときだけ動きます。PR が承認されて
マージ済み、CI が終端状態で合格、接続先にすべての環境変数がある (存在を確認するだけで読まない)、マイグレーションが
きれい、のどれかが欠ければ理由を示して拒みます。そのあと: 前進のマイグレーション、マージ済みコミットからの
デプロイ、ヘルスエンドポイントの確認 (「デプロイされたことは健全であることと同じではない」)。

**書くもの:** `tool-changelog.md` の項目。**拒むもの:** 満たされない前提条件、利用者なしの再試行や前進修正 -
失敗したらロールバックして止まります。**出荷:** `purpose_code`。デプロイ権限は `/harness-tune` が動かすまで
`permissions.deny` で人だけに限られます。

このファイル自身の `allowed-tools` は狭く (`git status`、`git log`、`Read`)、説明しているデプロイ手順を実行する
ツールを名指していません。これはコマンドファイルの欠落で、推測した仕組みではありません。

### 記憶を最新に保つ

#### `/sync-context`

前回の同期以降に既定ブランチに入ったものを `docs/context/` に記録します。振る舞いの変化を FR か ADR に紐づいた
`BR-NN` の規則として、問題を回避策とともに、ツールとインフラの変化を、新しいドメイン用語を。

**書くもの:** `business-rules.md`、`known-issues.md`、`tool-changelog.md`、`glossary.md`。**拒むもの:** 履歴の
削除 (直った問題は解決済みにする)、秘密や本物の顧客データのコピー、差分の言い直し。**出荷:** 常に。

#### `/task-resume [TASK-NNN]`

引数がなければ、未完了のタスクを人のゲートを先にして一覧にし、何も再開しません。ID があれば、`task.py resume` が
ボードの行、チェックポイント、未達の基準、最後のログの行、HEAD と作業ツリーがチェックポイントと合うかを表示
します。この要約は会話の記憶より優先です。ずれがあれば先に調整します (`task.py check` が食い違いを示します)。

**書くもの:** ログの行 (`task.py log`)、状態の移動 (`task.py move`)、止まる前の新しいチェックポイント。
**拒むもの:** 見つけた未コミットの作業の stash や破棄。**出荷:** 常に。

### 決定を探る

#### `/brainstorm <topic>`

`strategist` をディスパッチし (選択肢に証拠が要るときは `researcher` の後で)、Accepted の ADR を含む制約とともに
決定を組み立て、トレードオフ表つきの本物の選択肢を 3 から 5 つ出し、1 つを推奨します。測っていない仮定には、
先に小さな時間制限つきの試行をします。

**書くもの:** 直接はなし - スタックの決定は `/new-adr` へ、製品の決定は PRD へ、残りはタスクの決定セクションへ。
**拒むもの:** わら人形の選択肢、利用者に代わって決めること。**出荷:** `long`。

### 監査専用の 2 つ

**監査モード** (`audit` フラグ) でだけ出荷されます。エージェントは走査して記録し、修正はすべて人が適用します。

#### `/security-scan [repo-slug]`

`sast-runner` をディスパッチし、固定した走査ツール群 (SAST、秘密、依存の CVE、インフラのポリシー) を Docker で
**読み取り専用のマウント** を通して走らせます。走査ツールが製品のソースに書き込むことは構造的にできません。
生の出力は `docs/findings/raw/` に入り、正規化され、`docs/findings/<repo>/` と重複を除かれ、秘密はディスクに
触れる前に伏せられます。

**書くもの:** 生の出力と、新しい結果ごとに `status: New` の発見ファイル。再発した発見は `Confirmed` に戻ります。
**拒むもの:** 重大度の付与 (それはトリアージの仕事)、落ちた走査ツールを隠すこと - カバレッジの欠落として報告
します。**出荷:** `audit`。

#### `/triage-findings [repo-slug]`

`New` の各発見を、確認、重大度、要件への結び付け、タスク登録へと進めます。却下した発見は理由を残したまま
`False-positive` になり、次の走査で議論が蒸し返されません。レビューするエージェント (チームパックでは `spec-guardian`) が確認済みの発見を検証済みの基準表に
結び付け、それぞれが `/new-task` で双方向にリンクしたタスクになります。

**書くもの:** 発見の状態の変更、タスクファイル。**拒むもの:** 未検証の基準表の行への結び付け、修正したという
主張だけで閉じること (`Verified` にするのはきれいな再確認だけ)、修正そのものの適用。**出荷:** `audit`。

### クイックリファレンス

| コマンド | 書く / 変えるもの | 出荷 |
|---|---|---|
| `/new-task` | タスクファイル、master-plan の行、最初のログの行 (合意した作業だけ) | 常に |
| `/new-adr` | ADR ファイル、ADR 索引の行 | 常に |
| `/new-spec-section` | 仕様のセクション、改訂履歴の行 | `purpose_code` |
| `/scaffold-feature` | 骨組みのファイル、新しいドメインのルーティング行 | `purpose_code` |
| `/implement-fr` | ログの行、チェックポイント、メインセッション内のコード | `purpose_code` |
| `/db-migration` | マイグレーション、ERD と辞書、シードスクリプト、tool-changelog | `db` |
| `/seed-db` | ローカルのデータベースの行だけ | `db` + `db_seeder` |
| `/gates` | ゲートの実行・検証 | `ci` |
| `/test` | ログの行 (合否、カバレッジ) | `tests` |
| `/review-changes` | ゲートごとに台帳の行とログの行 | 常に |
| `/secret-scan` | なし - `file:line` とパターンの種類 | 常に |
| `/deploy` | tool-changelog の項目 | `purpose_code`、人だけ |
| `/sync-context` | `docs/context/` の 4 ファイル | 常に |
| `/task-resume` | ログの行、チェックポイント、`task.py move` での状態 | 常に |
| `/brainstorm` | 直接はなし - 結果を振り分ける | `long` |
| `/security-scan` | `docs/findings/raw/`、`docs/findings/<repo>/` | `audit` |
| `/triage-findings` | 発見の状態、タスクファイル | `audit` |

## 正確さについての注記

- バイト数とファイル数はディスクから数えた正確な値です。`benchmark/RESULTS.md` のトークン数は 3.6 文字/トークンで
  **推定** したもので、桁の目安であって見積もりではありません。
- チームパックを入れた場合、オーケストレーターのセッション開始時の走査 (`task.py resume`、`task.py check`) はフックではなく、エージェント
  本体の手順です。常に登録されるのは `PreToolUse` (protect-adr、guard-agent-scope、guard-task-scope、guard-board、
  protect-secrets、guard-main-commit、check-commit-msg、guard-destructive、guard-agent-spawn)、`PostToolUse`
  (specs-reminder)、`SubagentStop` (agent-history) です。残りは、それを出荷するフラグのブロックの中で
  登録されます: `hooks_strict`、`db`、`long`、`purpose_research`、`purpose_docs`、`rtk`、`audit`。ブロックする
  ガードは `onFailure: block` で登録されるので、落ちたりタイムアウトしたりしたガードはツール呼び出しを通さずに
  止めます。全体の表は `assets/claude/hooks/README.md` です。
- `CONFLICT` はスキャフォルダの終了コードを **変えません**。未解決の `{{VAR}}`、無効なフラグの組み合わせ、`Agent`
  を持つ 2 つ目のエージェント、配線されていない制御、解決できないリンクは終了 1、マニフェストか資産がなければ終了 2 です。
