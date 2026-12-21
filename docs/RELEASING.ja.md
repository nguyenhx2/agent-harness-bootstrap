# リリース

[English](RELEASING.md) · **日本語**

2 つのスキル `harness-bootstrap` と `spec-builder`、そしてツール `harness-view` は、一つのバージョン (`vX.Y.Z`) で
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
        G["ゲート再実行"] --> Z["zip を作る"]
        Z --> N["本文を生成"]
        N --> R(["公開"])
        R --> X["バイナリ添付"]
    end
    LOCAL -->|"タグを push"| CI
    style LOCAL fill:transparent,stroke:#888
    style CI fill:transparent,stroke:#888

    classDef det fill:#2D6A4F,stroke:#081C15,stroke-width:1px,color:#D8F3DC
    classDef mod fill:#5A189A,stroke:#240046,stroke-width:1px,color:#E0AAFF
    classDef gate fill:#9D0208,stroke:#370617,stroke-width:1px,color:#FFBA08
    classDef art fill:#495057,stroke:#212529,stroke-width:1px,color:#F8F9FA
    class B,C mod
    class P,Z,N,X det
    class V,G gate
    class R art
```

## バージョンが書かれている場所

以下のすべてが `X.Y.Z` でなければなりません。一つでも古いと、自分の版を偽って名乗るものが出荷されるか、
利用者に届きません。

| ファイル | なぜ重要か | 検査するもの |
|---|---|---|
| `harness-bootstrap/SKILL.md`、`spec-builder/SKILL.md` (`version:`) | インストールしたスキルが自分の版を名乗る | `validate_release.py`、`package.py --check` |
| `tools/harness-view/Cargo.toml` | バイナリに埋め込まれる (`--version`、Windows の VERSIONINFO、ページのフッター) | `validate_release.py`、`binaries` ジョブ |
| `tools/harness-view/Cargo.lock` | `binaries` ジョブは `--locked` でビルドするので、古いロックはタグの push 後に全プラットフォームで失敗する。`cargo update -p harness-view` を実行する | `validate_release.py` |
| `.claude-plugin/marketplace.json` | `/plugin update` が読む唯一のフィールド。上げないとプラグインの利用者にリリースが届かない | `validate_release.py X.Y.Z` |
| `plugins/` (生成物) | Cursor、Codex、Agent Plugins 向けのスキルのコピー | `build_plugins.py --check` |
| `docs/assets/CAPTURED.json` | UI のスクリーンショットはピクセルに版を焼き込む | `validate_release.py X.Y.Z` |

## 手順

1. **バージョンを上げます。** 上の表のファイルすべてです。ただし `plugins/` は生成物なので除きます。
2. **CHANGELOG のエントリを書きます。**
   - 各スキルの `CHANGELOG.md` と `tools/harness-view/CHANGELOG.md` の先頭に `## [X.Y.Z] - YYYY-MM-DD` を追加
     します ([Keep a Changelog](https://keepachangelog.com/en/1.1.0/) 形式、新しいものが先)。機能上の変更がない
     スキルにも、その旨の一行を書きます。
   - リポジトリ直下の `CHANGELOG.md` には `## vX.Y.Z` の説明を追加します。
   - リリースページを読む人に向けて、何が変わり、なぜその人にとって重要かを Added、Changed、Fixed、Removed に
     分けて書きます。Fixed には修正内容ではなく、どう壊れていたかを書きます。em ダッシュは使わず、数値はすべて
     スクリプトに辿れるものにします。
3. **プラグインのツリーを再生成します**: `py -3.13 scripts/build_plugins.py`
4. **ゲートを実行します。** すべて通る必要があります。

   ```bash
   py -3.13 scripts/validate_release.py X.Y.Z
   py -3.13 scripts/build_plugins.py --check
   py -3.13 scripts/package.py --version X.Y.Z --check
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
   `validate_release.py X.Y.Z` を再実行し、zip を作り、`release_notes.py X.Y.Z` で本文を生成して (各 CHANGELOG の
   節がそれぞれのブロックになる) 公開します。続いて `binaries` ジョブが `harness-view` の実行ファイルをビルドして
   添付します。
   さらに `manifest` ジョブが `manifest.json` を書き出し、署名し、検証します([更新マニフェスト](#更新マニフェスト)を参照)。
7. **公開されたものを確認します**: `gh release view vX.Y.Z --json assets -q '.assets[].name'`。アセットのない
   リリースは、ただのタグです。

## 何がこれを強制しているか

| ルール | 強制するもの |
| --- | --- |
| 各スキルとツールに、正しい形式の `## [X.Y.Z] - YYYY-MM-DD` が新しい順にある | `validate_release.py X.Y.Z` (リリースのゲート) |
| スキルの最新の CHANGELOG の版が `SKILL.md` と一致し、2 つのスキルが一致する | `validate_release.py`。push ごとにも実行 (`eval.yml` の `guardrails` ジョブ) |
| 直下の `CHANGELOG.md` に `## vX.Y.Z` があり、タグが `SKILL.md` と一致する | `package.py --version X.Y.Z --check` |
| プラグインのマニフェストが `LICENSE.md` のライセンスを示す | `validate_release.py` |
| 生成された `plugins/` がスキルと一致する | `build_plugins.py --check` (`eval.yml`) |
| リリース本文が CHANGELOG から作られる | `release.yml` から呼ばれる `release_notes.py`。エントリがなければ非ゼロで終了 |
| すべてのアーカイブに、タグと一致する `VERSION` ファイルがある | `release.yml` の "Assert VERSION is inside every archive" |
| ビルドしたバイナリがリリースの版を名乗る | `binaries` ジョブが `harness-view --version` と exe のメタデータを確認 |
| 再実行しても既存のリリースで失敗しない | `gh release edit` と `gh release upload --clobber` |
| アプリケーションのアイコンがそろっている | `make_icons.py --check` (`eval.yml`) |
| 本文に em ダッシュがない | 慣習。レビューで確認 |
| `manifest.json` がすべてのターゲットのアーカイブと両スキルの zip を、サイズと SHA-256 付きで列挙する | `manifest` ジョブの `hv-release manifest`。ターゲットが欠けていれば拒否 |
| マニフェストが署名され、配布するアプリがそれを検証できる | `hv-release sign` のあと、`hv-core` に組み込まれた鍵で `hv-release verify` |

## 更新マニフェスト

2.0.0 から `harness-view` は自分自身を更新します。リリースの中で信頼するファイルはただ一つ、minisign で署名された `manifest.json` です(`tools/harness-view/docs/adr/0004-update-trust-model.md`)。GitHub のアセットのダイジェスト、`.sha256` ファイル、リリースノートは一切参照しません。`release.yml` の `manifest` ジョブは `hv-release`(`tools/harness-view/crates/hv-release`、配布はしない)をビルドし、次を実行します。

```bash
hv-release manifest --version X.Y.Z --dir files --withdrawn WITHDRAWN -o manifest.json
hv-release sign manifest.json          # MINISIGN_SECRET_KEY と MINISIGN_PASSWORD を読む
hv-release verify manifest.json --version X.Y.Z --dir files
```

`publish` はこのジョブを待つので、ターゲットが欠けている、署名されていない、またはアプリに組み込まれた鍵で検証できないマニフェストのリリースは公開されません。

### 署名鍵

リリース鍵は Ed25519 の minisign 鍵です。公開鍵はアプリに組み込まれ、秘密鍵はリポジトリの二つのシークレットに置きます。作成は一度だけ、信頼できるマシンで行います。

```bash
cd tools/harness-view
MINISIGN_PASSWORD='<長いパスフレーズ>' cargo run -p hv-release -- keygen --out ~/harness-view-release.key
```

1. 表示された公開鍵の行を `tools/harness-view/crates/hv-core/src/update/keys.txt` に書いてコミットします。このファイルに鍵がない間は、すべての更新が拒否され、`manifest` ジョブは失敗します。
2. リポジトリのシークレットを二つ追加します(Settings、Secrets and variables、Actions)。`MINISIGN_SECRET_KEY` には `~/harness-view-release.key` の内容全体を、`MINISIGN_PASSWORD` にはパスフレーズを入れます。
3. 同じ方法で二本目の鍵を作り、その公開鍵を `keys.txt` の二行目に加え、鍵ファイルは二つともオフラインで保管します。一本目を失ったときの出口です。古い鍵で署名し、両方の公開鍵を載せたリリースを一度出せば、すべてのコピーが新しい鍵に移れます。

`minisign` ツールで作った鍵も、Ed25519 であれば使えます。アプリは Ed25519 の署名しか読まない `minisign-verify` で検証するためです。

手作業で確認するには `minisign -Vm manifest.json -P <公開鍵>` を実行し、アーカイブの SHA-256 を `manifest.json` の該当行と比べます。

## リリースの取り下げ

もうインストールさせてはいけないリリースも削除はしません。すでにその版を使っているコピーに知らせる必要があるからです。

1. GitHub でプレリリースに変更し、最新版から外します。
2. その版を `tools/harness-view/WITHDRAWN` に追加し、修正版を公開します。以後のマニフェストはすべてこの一覧を持つので、取り下げた版を使っているコピーは、途中のリリースをスキップしていても更新を促されます。
3. 影響を受けた `CHANGELOG.md` の **Removed** に理由とともに記録します。

1.x のリリース(更新機能なし)は、そのまま削除できます。

```bash
gh release delete vX.Y.Z --yes --cleanup-tag
```
