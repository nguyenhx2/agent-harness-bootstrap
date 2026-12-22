# Harness View

[[English|Harness-View]] · **日本語**

点検できないハーネスは、信じるしかないハーネスです。`harness-view` はディスク上にあるものを読み、
描画し、採点し、その一部をオフにできるようにします。

**モデルは一切使いません。** だからアプリと CI の実行が答えで食い違うことはありません。

## インストール

Windows、macOS、Linux 向けのビルド済みバイナリが、チェックサム付きで
[各リリース](https://github.com/nguyenhx2/agent-harness-bootstrap/releases/latest) に添付されて
います。Windows のユーザー単位インストーラー、プラットフォームごとのポータブル版
アーカイブがあります。macOS の `.app` と Linux の AppImage はありません。コード署名がないため、初回起動では
警告が出ます。ソースからビルドすることもできます:

```bash
cargo install --locked --path tools/harness-view/crates/hv-cli   # harness-view
cargo install --locked --path tools/harness-view/crates/hv-app   # harness-view-app
```

各リリースにはプログラムが二つ入っています。デスクトップのウィンドウである `harness-view-app`
(ダブルクリックするか `harness-view-app <path>` で起動)と、スクリプトや CI 向けのコマンドライン
`harness-view` です。1.x の `harness-view serve` は 2.0.0 で削除され、アプリを案内する一行を表示して
終了コード 2 で終わります。

## コマンド

```mermaid
flowchart TD
    R[/".claude/, docs/"/]
    S["scan / watch"]
    G[/"harness-graph.json"/]
    V["harness-view-app"]
    A["assess: 採点"]
    T["トグルパネル"]
    D[/"disabled.json"/]

    R --> S --> G
    G --> V
    G --> A
    V --> T --> L["ロックして復旧"] --> J["toggle-journal.json"] --> D

    classDef det fill:#2D6A4F,stroke:#081C15,stroke-width:1px,color:#D8F3DC
    classDef hum fill:#1D3557,stroke:#0B1B2B,stroke-width:1px,color:#A8DADC
    classDef art fill:#495057,stroke:#212529,stroke-width:1px,color:#F8F9FA
    class S,V,A,L det
    class T hum
    class R,G,J,D art
```

```bash
harness-view scan   .    # .claude/state/harness-graph.json を書いて終了
harness-view watch  .    # ファイルの変更に合わせてグラフを再構築
harness-view assess .    # 採点。重大な所見が残っていれば終了コード 1
harness-view rubric      # すべての採点の根拠になるルーブリックを表示
```

`assess` が非ゼロで終わるので、パイプラインで使えます。レビュアーがアプリで見るチェックが、
そのままビルドを落とせるチェックです。

## ビューに表示されるもの

- **グラフ** はハーネスのすべての部品とそのつながりを描きます。配置は五つです: 整列 (種類ごとの列)、
  階層、マインドマップ、グラフ、そしてノードを自分で動かせる自由配置。四つの線の種類、拡大・縮小、
  種類ごとの折りたたみは、下のツールバーにあります。
- **図の見方** はグラフのすべてのノードの色、バッジ、線の意味を説明します。
- **一覧** は同じノードを文字で表示します。
- **Plan** は `docs/tasks/master-plan.md` があるリポジトリでだけ現れ、各タスクのボード上の
  状態を示します。ボードが自己矛盾していれば `DRIFT` と出ます。

すべてのノードはファイルです。クリックすると整形済みまたは生の内容が出ます。エージェントを選ぶと、
`model`、`effort`、`tools`、`description` をピッカーで編集でき、コマンドのステップはその場で
並べ替え、無効化、タイトル変更ができます。

## アプリ

ページは Harness、Assess、Plan、Maps、Activity、Operations、Skills、Settings、About で、日本語と英語に
対応します。

- **Activity** は、リポジトリごとに有効にするまでオフです。プロンプト、応答、ツールの出力は保持しません。
- **Operations** が実行するのはアプリに同梱したスクリプトだけで、リポジトリ側のコピーは使いません。実行前に
  計画を表示します。
- **Skills** は、署名されたリリースから二つのスキルを導入・更新します。書き込む前にすべてのファイルを一覧します。

## 更新

アプリは新しいリリースを確認し、適用するのはあなたが確認したときだけです。ターミナルからは
`harness-view update --check`、`--apply`、`--rollback` を使います。受け付けるのは、プロジェクトの鍵で
署名されたリリースマニフェストだけです。

## Assess が採点するもの

所見は公開されたルーブリック (`tools/harness-view/RUBRIC.md`、または `harness-view rubric`) から
出ます。各所見はルール ID、`file:line` 形式の証拠、なぜ重要か、具体的な修正を示します。

- **六つのカテゴリ:** 安全性、コスト管理、トレーサビリティ、ボードの健全性、ドキュメントの品質、
  契約。それぞれ 100 から始まり所見ごとの重みが引かれるので、ルーブリックだけから点数を再計算
  できます。
- **目的に応じる:** ルールはすべてのリポジトリ、コードリポジトリ、非コードリポジトリのいずれかに
  適用され、目的はブートストラップが記録した `purpose_*` フラグから読みます。調査リポジトリに
  コードレビューコマンドを足せとは言いません。
- **作業リスト:** 所見をルールごとにまとめ、重み x 件数 / 手間の順に並べ、各ルールを解消した後の
  総合点を示します。
- **`--since prev.json`:** 直った所見、新しい所見、動いたすべての点数を示します。アプリも前回の
  チェックを覚えていて同じことをします。

よく出る所見:

- 毎セッション読み込まれるのに、どのファイルにも一致しないルール
- モジュールのない席、または持ち主のいないモジュール
- インストール済みなのに、どこにも配線されていないスキル
- 同梱されているのに `settings.json` に登録されていないフック
- 明示的な `model` や `effort` のないエージェント (呼び出し元の階層で黙って課金される)
- `Edit` や `Write` を持つレビュアー
- 持ち主が存在しないタスク
- 成果物を確認する読み取り専用の席がない調査やドキュメントのリポジトリ

三つの実在するハーネスで、生成されたものは 99、手で保守されている二つは 79 と 64 でした。主な原因は、
毎セッション読み込まれる 18 のルールと、ボードを追従させずに名前を変えた席です。

## データの出どころ

実行が書く `.claude/state/harness-graph.json` です。スキーマはバージョン付きで、このファイルを書くのは
harness-view だけです。生成されたハーネスは書き込みも読み取りもしません。

このファイルは実行への入力ではなく、実行が残したものです。概要図で `state` が入口ではなく下に
あるのはそのためです。

## オフにする

アプリのトグル操作と `/harness-toggle` は同じ契約を書きます。統制は `.claude/disabled/` に
移り、コミットされる `.claude/disabled.json` に変更が記録されます。フックの `settings.json` の
登録もそのまま保存されるので、有効化するとバイト単位で元に戻ります。

安全上重要な統制は、クリックではなく確認フレーズの入力が必要です。エージェントは何もトグルできません。

## 関連

- [[Hook Reference]] - 各フックが何をブロックするか
- [[テーラードビルド|Tailored-Build-ja]] - Assess が報告する所見と、それが重要な理由
