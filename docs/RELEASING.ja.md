# リリース

[English](RELEASING.md) · **日本語**

2 つのスキル `harness-bootstrap` と `spec-builder`、そしてツール Harness View は、一つのバージョン (`vX.Y.Z`) で
まとめてリリースします。リリースは CHANGELOG 駆動です。GitHub のリリース本文は CHANGELOG ファイルから組み立て、
手では書きません。`.claude/skills/release/` の `release` スキルが、このページを実行できる形にしたものです。

```mermaid
%%{init: {"flowchart": {"rankSpacing": 30, "nodeSpacing": 20}}}%%
flowchart TD
    subgraph LOCAL["手元のマシン"]
        direction LR
        B["版を上げる"] --> C["CHANGELOG を書く"]
        C --> P["plugins/ を再生成"]
        P --> V{"ゲート<br/>通過?"}
        V -->|"いいえ"| C
    end
    subgraph CI["CI (タグで起動)"]
        direction LR
        G["ゲート再実行"] --> X["バイナリをビルドして動作確認"]
        X --> Z["zip を作る"]
        Z --> N["本文を生成"]
        N --> A["zip とバイナリを集める"] --> R(["公開"])
    end
    LOCAL -->|"タグを push"| CI
    style LOCAL fill:transparent,stroke:#888
    style CI fill:transparent,stroke:#888

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef mod fill:#EFF6FF,stroke:#2563EB,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033
    class B,C mod
    class P,Z,N,X,A det
    class V,G gate
    class R art
```

## バージョンが書かれている場所

以下のすべてが `X.Y.Z` でなければなりません。一つでも古いと、自分の版を偽って名乗るものが出荷されるか、
利用者に届きません。

| ファイル | なぜ重要か | 検査するもの |
|---|---|---|
| `harness-bootstrap/SKILL.md`、`spec-builder/SKILL.md` (`version:`) | インストールしたスキルが自分の版を名乗る | `validate_release.py`、`package.py --check` |
| `tools/harness-view/Cargo.toml` | バイナリに埋め込まれる (`--version`、Windows の VERSIONINFO、ステータスバー、バージョン情報ページ) | `validate_release.py`、`binaries` ジョブ |
| `tools/harness-view/Cargo.lock` | `binaries` ジョブは `--locked` でビルドするので、古いロックはタグの push 後に全プラットフォームで失敗する。`cargo update --workspace` を実行する | `validate_release.py` |
| `.claude-plugin/marketplace.json` | `/plugin update` が読む唯一のフィールド。上げないとプラグインの利用者にリリースが届かない | `validate_release.py X.Y.Z` |
| `plugins/` (生成物) | Cursor、Codex、Agent Plugins 向けのスキルのコピー | `build_plugins.py --check` |
| `docs/assets/CAPTURED.json` | UI のスクリーンショットはピクセルに版を焼き込む | `validate_release.py X.Y.Z` |

## 手順

1. **バージョンを上げます。** 上の表のファイルすべてです。ただし `plugins/` は生成物なので除きます。
   `docs/assets/CAPTURED.json` も手では書き換えません。キャプチャのスクリプトが書き込みます。
   バージョンを上げた後に次のコマンド一つで UI のスクリーンショットを撮り直し、コミットする前にすべての画像を
   目で確認します。

   ```bash
   py -3.13 scripts/capture/capture_screens.py <サンプルリポジトリ> --build
   ```

   アプリをデバッグビルドし (キャプチャ用の変数はリリースビルドにはありません)、リポジトリのコピーを開いて、
   フロー、評価、計画、設定の画像を英語、日本語、ダークテーマで、出どころの記録とともに書き出します。
   計画のタスク名はサンプルの持ち主の仕事なので、中立な名前に置き換えます。数値を比べられるように、
   `CAPTURED.json` の `target` にあるハーネスを使います。
2. **CHANGELOG のエントリを書きます。**
   - 各スキルの `CHANGELOG.md` と `tools/harness-view/CHANGELOG.md` の先頭に `## [X.Y.Z] - YYYY-MM-DD` を追加
     します ([Keep a Changelog](https://keepachangelog.com/en/1.1.0/) 形式、新しいものが先)。機能上の変更がない
     スキルにも、その旨の一行を書きます。
     詳細 (ファイル、フラグ、理由) はここに、Added、Changed、Fixed、Removed に分けて書きます。Fixed には修正内容
     ではなく、どう壊れていたかを、実際にリリースに入っていた不具合だけ書きます。
   - リポジトリ直下の `CHANGELOG.md` には `## vX.Y.Z` の節を追加します。これがリリースページとアプリの更新
     ダイアログになります。[リリースノート](#リリースノート)のとおり、利用者に向けて書きます。
   - em ダッシュは使わず、数値はすべてスクリプトに辿れるものにします。
3. **プラグインのツリーを再生成します**: `py -3.13 scripts/build_plugins.py`。前回以降にタグを付けたリリースを、
   公開済みスキルファイルの表にも加えます: `py -3.13 scripts/skill_hashes.py`
4. **ゲートを実行します。** すべて通る必要があります。

   ```bash
   py -3.13 scripts/validate_release.py X.Y.Z
   py -3.13 scripts/build_plugins.py --check
   py -3.13 scripts/package.py --version X.Y.Z --check
   py -3.13 scripts/release_notes.py --check
   py -3.13 scripts/check_release_assets.py --self-test
   py -3.13 eval/guardrail_eval.py
   py -3.13 benchmark/benchmark.py
   py -3.13 scripts/check_numbers.py
   py -3.13 scripts/check_mermaid.py
   ```

5. **タグを付けて push します。**

   ```bash
   git tag -a vX.Y.Z -m "vX.Y.Z"
   git push origin vX.Y.Z
   ```

6. **CI が公開します。** `release` ワークフローが eval、ベンチマーク、`package.py --check`、
   `validate_release.py X.Y.Z` を再実行し、zip を作り、`release_notes.py X.Y.Z` で本文を書きます。eval と
   ベンチマークの出力はワークフローの実行に残り、本文からリンクします。`binaries` ジョブが `harness-view` の
   プログラムをビルドし、ターゲットごとに一つのアーカイブと Windows のインストーラーを作り、それぞれを起動して確認します。
   `manifest` ジョブが `manifest.json` を書き出して確認し、`sign` ジョブがリリース鍵で署名します([更新マニフェスト](#更新マニフェスト)を参照)。
   最後に、すべてを添付してリリースを公開します。
7. **公開されたものを確認します**: `gh release view vX.Y.Z --json assets -q '.assets[].name'`。アセットのない
   リリースは、ただのタグです。

## リリースノート

スタイルは二つあり、どちらも `scripts/release_notes.py` が CHANGELOG から書きます。

| スタイル | 内容 | 使うとき |
|---|---|---|
| `concise` (既定) | 直下の `CHANGELOG.md` の `## vX.Y.Z` の節 | すべてのリリース。CI はこれを公開する |
| `detailed` | 二つのスキルとツールの `## [X.Y.Z]` の節を、それぞれ一つのブロックに | オーナーが求めたときだけ |

簡潔な節は、このプロジェクトを使う人のためのもので、作る人のためのものではありません。一、二文の要約のあとに、**Before you update** (壊れる変更。最初に置く)、**Added**、**Changed**、**Fixed**、**Removed** のうち必要なものだけを並べます。各項目は、利用者が気付くことを書いた平易な一文と、何かをする必要があるときのもう一文です。利用者が入力するものを除き、ファイル名、フラグ、ルール ID、内部の名前は書きません。全体で一画面ほどです。

変更前:

> - **`split_review` alone decides between one reviewer and two.** `solo_review` is accepted and does
>   nothing; `team_pack` no longer splits the review.

変更後:

> - The full agent team, and a second reviewer, are now choices you make during setup.

長すぎる節や内部の名前を含む節は `release_notes.py` が拒否します (push ごとの `--check` と、本文を書く直前)。そのときは文を短くし、詳細は各部分の CHANGELOG に書きます。どちらのスタイルでも、`<!-- end of notes -->` の行より下に「Which file do I need?」の表と CHANGELOG へのリンクを一つ加えます。アプリの更新ダイアログは GitHub のリリース本文を読み、その行より上だけをプレーンテキストで表示するので、ノートに太字、リンク、表は使いません。`manifest.json` にノートは入りません。アプリが読む GitHub の応答は最大 1 MiB です。

詳細なスタイルにするときは、いつもどおり公開してから本文を置き換えます。

```bash
py -3.13 scripts/release_notes.py X.Y.Z --style detailed --run-url <リリースの実行の URL> -o notes.md
gh release edit vX.Y.Z --notes-file notes.md
```

## リリースに含まれるもの

ページ上のどのファイルにも使う人がいて、名前は一つで変わりません。そのため `releases/latest/download/<name>` はいつでも使えます。一覧は `scripts/release_files.py` です。

| ファイル | マニフェストの kind | 必要な人 |
|---|---|---|
| `harness-view-windows-x64-setup.exe` | `installer` | Windows の利用者 |
| `harness-view-windows-x64-portable.zip` | `app` | インストールしたくない Windows の利用者、自己更新 |
| `harness-view-macos-apple-silicon-portable.tar.gz` | `app` | Mac の利用者、自己更新 |
| `harness-view-macos-intel-portable.tar.gz` | `app` | Mac の利用者、自己更新 |
| `harness-view-linux-x64-portable.tar.gz` | `app` | Linux の利用者、自己更新 |
| `agent-harness-bootstrap.zip` | `bundle` | 二つのスキルを手作業で入れる人 |
| `harness-bootstrap.zip`、`spec-builder.zip` | `skill` | アプリの Skills ページ、スキルを一つだけ使う人 |
| `SHA256SUMS` | - | ダウンロードを確認する人 |
| `manifest.json`、`manifest.json.minisig` | - | 自己更新 |

新しいファイルは `release_files.py`、`hv-release`、この表に加えます。加えなければリリースは失敗します。`check_release_assets.py` がアップロードの前にフォルダーと一覧を比べるためです。先に、誰がダウンロードするのかを考えてください。テストの出力はワークフローの実行にあります。紹介動画はリリースには入りません。`video/` にコミットされ、GitHub Pages が配信します。

## 何がこれを強制しているか

| ルール | 強制するもの |
| --- | --- |
| 各スキルとツールに、正しい形式の `## [X.Y.Z] - YYYY-MM-DD` が新しい順にある | `validate_release.py X.Y.Z` (リリースのゲート) |
| スキルの最新の CHANGELOG の版が `SKILL.md` と一致し、2 つのスキルが一致する | `validate_release.py`。push ごとにも実行 (`eval.yml` の `guardrails` ジョブ) |
| 直下の `CHANGELOG.md` に `## vX.Y.Z` があり、タグが `SKILL.md` と一致する | `package.py --version X.Y.Z --check` |
| プラグインのマニフェストが `LICENSE.md` のライセンスを示す | `validate_release.py` |
| 生成された `plugins/` がスキルと一致する | `build_plugins.py --check` (`eval.yml`) |
| リリース本文が CHANGELOG から作られる | `release.yml` から呼ばれる `release_notes.py`。エントリがなければ非ゼロで終了 |
| 簡潔なノートが短く、内部の名前を含まない | `release_notes.py --check` (`eval.yml`)。本文を書くときにもう一度 |
| 文書が挙げるのは、リリースに含まれるファイルだけである | `check_release_assets.py --self-test` (`eval.yml`) |
| すべてのアーカイブに、タグと一致する `VERSION` ファイルがある | `release.yml` の "Assert VERSION is inside every archive" |
| ビルドしたバイナリがリリースの版を名乗る | `binaries` ジョブが `harness-view --version` と exe のメタデータを確認 |
| 再実行しても既存のリリースで失敗しない | `gh release edit` と `gh release upload --clobber` |
| アプリケーションのアイコンがそろい、元の SVG と一致している | `make_icons.py --check` (`eval.yml`) |
| 本文に em ダッシュがない | 慣習。レビューで確認 |
| `manifest.json` がすべてのダウンロード (各ターゲットのアーカイブ、インストーラー、すべての zip) を、サイズと SHA-256 付きで列挙する | `manifest` ジョブの `hv-release manifest`。欠けたファイルや知らないファイルがあれば拒否 |
| リリースに含まれるのは `release_files.py` のファイルだけで、署名されたマニフェストと `SHA256SUMS` がすべてのダウンロードを挙げる | `check_release_assets.py`。`manifest` ジョブ (ドライランでも) と、`publish` のアップロード前にもう一度 |
| すべてのアプリのアーカイブが展開した場所から起動してデータを同じ場所に置き、目印を削除するとユーザーフォルダーに置く | `binaries` ジョブと、`eval.yml` の三つのシステムでの `package_app.py --check` |
| Windows のインストーラーがユーザー単位で、自分のファイルだけを削除し、インストール、アップグレード、拒否されるダウングレード、アンインストールを通る | `check_installer.py`。スクリプトは push ごと (`eval.yml`)、コンパイルしたインストーラーは `binaries` ジョブと `eval.yml` の Windows で |
| すべてのアプリのアーカイブが両方の実行ファイルとポータブル版の目印を持ち、更新機能が拒否するものを含まない | `hv-release verify --dir` が、クライアント自身のアーカイブ規則を各アーカイブに適用 |
| 2.0.0 のコピーがこのリリースにも更新できる | `check_release_assets.py` が、そのクライアントの規則を凍結した写し `client_2_0.py` を、マニフェストとすべてのアプリのアーカイブに適用 |
| 取り下げ一覧が、最後に公開したマニフェストの取り下げた版を落とさない | `hv-release manifest --previous` |
| マニフェストが署名され、配布するアプリがそれを検証できる | `sign` ジョブの `hv-release sign` のあと、`hv-core` に組み込まれた鍵で `hv-release verify` |
| リリース鍵で署名するのはタグの push だけで、`release-signing` 環境の中、そのジョブにビルドはなく、どのビルドの横にもシークレットがない | `check_workflows.py` |

## 以前のリリースの内容の凍結

`harness-bootstrap/assets/baseline/1.25.0.json.gz` は、`.claude/harness.json` のないハーネスで編集を見分けるためのものです。
2.0 以降のハーネスはすべてその記録を持つので、2.x のマイナーリリースは既定では何も凍結しません。記録だけでは
アップグレードを扱えないときに限り、直前のリリースを凍結します (`scripts/freeze_baseline.py` の `VERSION`。1.25.0 の
ファイルは残します)。

- 記録の形式かハッシュが変わり、既存の記録を読めなくなるとき
- リリースが書いたファイルについて、既存の記録が誤っているか欠けていると分かっているとき

形式バージョン 1 の中では、キーの追加と、ファイルの項目を `sha256` キーを持つオブジェクトとして書くことができます。
2.0 の読み取り側はどちらも受け入れて保ちます。それ以外の変更には、古いスキルがすべて拒む、より大きい
`RECORD_VERSION` が必要です。

## 更新マニフェスト

2.0.0 から Harness View は自分自身を更新します。リリースの中で信頼するファイルはただ一つ、minisign で署名された `manifest.json` です(`tools/harness-view/docs/adr/0004-update-trust-model.md`)。GitHub のアセットのダイジェスト、`SHA256SUMS`、リリースノートは一切参照しません。`release.yml` の二つのジョブがこれを作るので、リリース鍵に手が届くのはタグの push の一つのステップだけです。

- **`manifest`** はすべての実行で動き、ジョブのどこにもシークレットはありません。`hv-release`(`tools/harness-view/crates/hv-release`、配布はしない)をビルドし、最後に公開された `manifest.json` があればダウンロードして、新しいものを書き出します。

  ```bash
  hv-release manifest --version X.Y.Z --dir files --withdrawn WITHDRAWN --previous prev/manifest.json -o manifest.json
  ```

  続いて、ジョブの中で作った使い捨ての鍵(`hv-release keygen`)でコピーに署名し、`--key` と `--dir` で検証します。ドライランでも経路全体を通しつつ、リリース鍵で署名されたものは何も生まれません。署名には期限がないため、ドライランで本物の署名を受けたマニフェストは、のちに差し替えたアセットと組み合わせられる恐れがあります。
- **`sign`** はタグの push のときだけ、GitHub Environment `release-signing` の中で動きます。ビルドは一切せず、`manifest` ジョブがビルドした `hv-release` を実行し、二つのシークレットを署名の一ステップにだけ渡し、`hv-core` に組み込まれた公開鍵で結果を検証します。

`publish` は `sign` を待つので、ダウンロードが欠けている、更新機能が拒否するアーカイブを含む、取り下げた版を一覧から落としている、署名されていない、またはアプリに組み込まれた鍵で検証できないマニフェストのリリースは公開されません。

### 以後のリリースで変えてよいもの

2.0.0 のコピーは手元のコードで自分を更新し、そのコードはもう誰にも変えられません。以後のリリースは、マニフェストに新しい種類のダウンロードを、アプリのアーカイブの最上位フォルダーに普通のファイル(文書やデータ)を加えられます。2.0 のコピーは前者を無視し、後者は展開せずに飛ばすので、プログラムはそのファイルなしでも動く必要があります。アーカイブへのプログラムやライブラリの追加、フォルダーの追加、実行ファイルの改名、アーカイブ形式の変更、マニフェストの `schema` の変更はできません。すべての 2.0 のコピーが拒否するため、その前に `check_release_assets.py` がリリースを失敗させます。`scripts/client_2_0.py` とその表は凍結されています。リリースを通すために書き換えないでください。規則と、どうしても変える場合の手順は `tools/harness-view/docs/adr/0004-update-trust-model.md` の "Forward compatibility" にあります。

### アーカイブとインストーラー

ターゲットごとのアーカイブは、ポータブル版のダウンロードであり、自己更新がインストールに使うものでもあります。目印の `harness-view.portable` が入っていますが、更新機能はそれを飛ばすので、更新によってデータの置き場所が変わることはありません (ADR 0010 の 11)。

プログラムとインストーラーには、Windows 向けのコード署名も Apple の公証もありません。それぞれのシステムが何を表示するかは、ツールの README で利用者に説明しています。インストーラーは、`windows-2025` ランナーイメージに入っている Inno Setup でコンパイルします。ワークフローが何かをインストールすることはありません。新しいイメージから Inno Setup がなくなるか、バージョン 7 に変わった場合は、違うインストーラーができるのではなく、メッセージを出してビルドが失敗します。

全体を試すには、`release` ワークフローを版を指定して手動で開始します。ビルド、パッケージ、インストールとアンインストール、リリースフォルダーの組み立てまで行い、署名は使い捨ての鍵だけで行います。

### 署名鍵

リリース鍵は Ed25519 の minisign 鍵です。公開鍵はアプリに組み込まれ、秘密鍵は `release-signing` 環境の二つのシークレットに置きます。作成は一度だけ、信頼できるマシンで行います。

```bash
cd tools/harness-view
MINISIGN_PASSWORD='<長いパスフレーズ>' cargo run -p hv-release -- keygen --out ~/harness-view-release.key
```

1. 表示された公開鍵の行を `tools/harness-view/crates/hv-core/src/update/keys.txt` に書いてコミットします。鍵のないビルドはすべての更新を拒否し、`sign` ジョブも失敗します。
2. `release-signing` という名前の環境を作ります(Settings、Environments、New environment)。
   - **Deployment branches and tags**: 選択したタグだけ、規則は `v*`。ブランチからはデプロイできないので、ブランチから始めたワークフローがそのシークレットに届くことはありません。
   - **Required reviewers**: メンテナーを一人以上。タグを push するたびに、鍵が使われる前に人が署名を承認するまで待ちます。
3. `release-signing` に **環境の** シークレットを二つ追加します(どのジョブからも読めるリポジトリのシークレットではありません)。`MINISIGN_SECRET_KEY` には `~/harness-view-release.key` の内容全体を、`MINISIGN_PASSWORD` にはパスフレーズを入れます。以前の設定でリポジトリのシークレットに置いていたなら、そちらは削除します。
4. 同じ方法で二本目の鍵を作り、その公開鍵を `keys.txt` の二行目に加え、鍵ファイルは二つとも、一本目とは別の場所にオフラインで保管します。**一本目の鍵があるうちに、この状態でリリースしておく必要があります。** コピーが信頼するのは自分のビルドに組み込まれた鍵だけなので、一本目を失ってから作った二本目は誰にも届きません。失った鍵しか知らないコピーは、手作業で更新するしかありません。

一本目を替えるとき(紛失、漏えい、または単なる更新):

1. `release-signing` の二つのシークレットを、二本目の鍵とそのパスフレーズに替えます。両方の鍵を組み込んだコピーはすべて、その署名を検証できます。古い鍵で署名する必要はありません。
2. 三本目の鍵を作り、`keys.txt` を二本目、三本目の順の二行にします。次のリリースが両方を載せるので、出口が再び確保されます。そのリリースを飛ばしたコピーも、二本目の鍵で署名している間は後のリリースを検証できます。
3. 一本目が漏えいした場合は、リリースノートに明記します。更新していないコピーは、まだその鍵を信頼しています。

`minisign` ツールで作った鍵も、Ed25519 であれば使えます。アプリは Ed25519 の署名しか読まない `minisign-verify` で検証するためです。

手作業で確認するには `minisign -Vm manifest.json -P <公開鍵>` を実行し、アーカイブの SHA-256 を `manifest.json` の該当行と比べます。

## リリースの取り下げ

もうインストールさせてはいけないリリースも削除はしません。すでにその版を使っているコピーに知らせる必要があるからです。

1. GitHub でプレリリースに変更し、最新版から外します。
2. その版を `tools/harness-view/WITHDRAWN` に追加し、修正版を公開します。以後のマニフェストはすべてこの一覧を持つので、取り下げた版を使っているコピーは、途中のリリースをスキップしていても更新を促されます。一覧は増えるだけです。最後に公開したマニフェストが取り下げた版を落としたリリースは、`hv-release manifest --previous` が拒否します。
3. 取り下げたリリースのアプリのアーカイブと署名済みマニフェストを削除し、リリースのページとノートは残します。

   ```bash
   for a in $(gh release view vX.Y.Z --json assets -q '.assets[].name' | grep -E '^(harness-view-|manifest\.json)'); do
     gh release delete-asset vX.Y.Z "$a" --yes
   done
   ```

   署名には期限がないため、それらが公開されている間は、まだ新しいマニフェストを見ていないコピーに、誰でもその古いマニフェストとアーカイブを差し出せます。新しいものを一度でも見たコピーは自分で拒否します。検証した最新の版と、取り下げられたすべての版を覚えているからです。
4. 影響を受けた `CHANGELOG.md` の **Removed** に理由とともに記録します。

1.x のリリース(更新機能なし)は、そのまま削除できます。

```bash
gh release delete vX.Y.Z --yes --cleanup-tag
```

Web サイトはリリースから何も取得しないので、サイトのために残すリリースはありません。
