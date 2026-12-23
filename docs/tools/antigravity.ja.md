# Antigravity でのハーネス

[English](antigravity.md) · **日本語**

Antigravity はスキルを実行しません。スキルが生成したハーネスを動かします。`AGENTS.md` は Antigravity が
そのまま読みます。ルール、エージェント、スキル、コマンドには、Antigravity の形式のファイルを `.agents/` に
作成し、ガードは `.agents/hooks.json` と生成されたアダプターで動きます。

Antigravity の公開ページに合わせて作り、ページのペイロードの例で試験しました。Antigravity 自体では
実行していないので、実際の操作を一つ試してください。

## セットアップ

まず Claude のハーネスをスキャフォールドし、リポジトリのルートで移植します:

```bash
python ~/.claude/skills/harness-bootstrap/scripts/port.py --target . --tool antigravity
```

`--plan` を付けると、何も書き込まずにすべてのファイルを先に確認できます。各マシンで必要なこと:

- **プロジェクトのすべてのフォルダを信頼する。** それまで Antigravity は `.agents/hooks.json` と
  `.agents/agents/` をブロックします。
- **`PATH` に Python 3** と、フックの種類に合ったインタプリタ: `.sh` なら bash (Git for Windows に
  付属)、`.ps1` なら `pwsh` か `powershell`。

## 配置されるもの

<p align="center">
  <img src="../assets/harness-ports.ja.svg" alt="ハーネスの七つの部品と五つの AI ツールの表です。Claude Code: 指示 動く、ファイル別ルール 動く、ガード 動く、拒否ルール 動く、エージェント 動く、スキル 動く、コマンド 動く。 Codex: 指示 動く、ファイル別ルール なし、ガード 一部、拒否ルール なし、エージェント 一部、スキル 一部、コマンド 一部。 Antigravity: 指示 動く、ファイル別ルール 動く、ガード 一部、拒否ルール なし、エージェント 一部、スキル 一部、コマンド 一部。 OpenCode: 指示 動く、ファイル別ルール なし、ガード なし、拒否ルール なし、エージェント 一部、スキル 動く、コマンド 一部。 Cursor: 指示 動く、ファイル別ルール 動く、ガード 一部、拒否ルール なし、エージェント 一部、スキル 動く、コマンド なし。" width="830">
</p>

| パス | 役割 |
|---|---|
| `AGENTS.md` | 生成済み。Antigravity がそのまま読む |
| `.agents/rules/*.md` | `.claude/rules/*.md` ごとに一つ。本文に、`trigger: glob` とルールのパス、または `trigger: always_on` を付ける |
| `.agents/agents/*.md` | `.claude/agents/*.md` ごとに一つ。名前、説明、そのファイルを読むという指示 |
| `.agents/skills/*/SKILL.md` | スキルとコマンドごとに一つ、元のファイルを指し示す。Antigravity はワークフローをスキルに置き換えた |
| `.agents/hooks.json` | アダプターを `run_command`、`read_file`、`write_file`、`edit_file` に登録 |
| `.agents/hooks/harness-adapter.py` | ペイロードを `.claude/hooks/` が期待する形に変換し、実行し、判定を返す |

書き込んだ内容は `.claude/harness.json` に記録されます。変更の後はポーターをもう一度実行します。自分の
ファイルを更新し、元がなくなったファイルを削除し、あなたが編集したファイルには触れません (`CONFLICT`)。
`--check` は、最新でないものがあれば終了コード 1 を返します。あなた自身の `.agents/hooks.json` も
`CONFLICT` になります。ポーターは二つを統合しません。

`.agents/skills/` は共有の場所です。Codex、Cursor、OpenCode、Copilot、Gemini CLI も読みます。
`--no-pointers` でこのフォルダを省けます。指定は記録されます。

## 強制されるもの、助言だけのもの

| Antigravity のツール | その前に動くガード |
|---|---|
| `run_command` | `guard-main-commit`、`check-commit-msg`、`protect-secrets`、`guard-destructive`、`protect-harness` |
| `read_file` | `protect-secrets` |
| `write_file`、`edit_file` | `protect-adr`、`protect-secrets`、`protect-harness` |

人の判断を求めるガードは、以前に許可されていても Antigravity に確認させます。それ以外は助言です: ルール、
エージェントの制限、移植されないフック (ボードのガード、`guard-agent-spawn` とその台帳、strict フック)。

## 正直な制限

- **フックが失敗しても Antigravity は続けます。** エラーで終わるフックや、JSON 以外を返すフックは
  呼び出しを止めません。そのためアダプターは、ガードを実行できない、異常終了した、45 秒を超えた場合に
  自分で「deny」と答え、登録されたコマンドは Python がない場合に「deny」と答えます。Antigravity が
  60 秒を超えたフックを終了した場合は、呼び出しが通ります。
- **Python 3 がないと何も動きません。** インストールするまで、すべてのシェルコマンド、ファイルの
  読み取りと編集が拒否されます。
- **エージェントのモデル、ツールの一覧、ターン数の上限は引き継がれません。** Antigravity ではツールの
  名前が異なり、ページには、知らない名前があるとエージェントが止まることがあると書かれています。
- **24,000 バイトを超えるルールは** Antigravity が切り捨てます。ポーターは警告します。

## 動作を確かめる

```bash
python ~/.claude/skills/harness-bootstrap/scripts/port.py --self-test
```

登録されたコマンドをファイルにあるとおりに、ページのペイロードで、ルート、サブフォルダ、別のフォルダから
起動します。ツール自体でも、`.env` を読もうとしたり `main` にコミットしようとしたりして、それぞれが
拒否されることを確かめてください。

## 関連

- [メイン README](../../README.ja.md)
- [AGENTS.md の契約](../../harness-bootstrap/assets/root/AGENTS.md)
