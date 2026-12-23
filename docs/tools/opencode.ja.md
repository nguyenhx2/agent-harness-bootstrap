# OpenCode でのハーネス

[English](opencode.md) · **日本語**

**OpenCode では、呼び出しを止めるものは何もありません。** ハーネスのガードは動きません。OpenCode には
フックファイルがなくプラグインだけで、ポーターはプラグインを作成しないためです。引き継がれるのは、指示
ファイル、制限の一部を持つエージェント、スキル、コマンドです。助言で足りる場面で使い、ガードが必要な
作業は Claude Code、Codex、Cursor、Antigravity で行ってください。

OpenCode の公開ページに合わせて作りました。OpenCode 自体では実行していません。

## セットアップ

まず Claude のハーネスをスキャフォールドし、リポジトリのルートで移植します:

```bash
python ~/.claude/skills/harness-bootstrap/scripts/port.py --target . --tool opencode
```

Python 3 が必要なのはポーターだけです。`--plan` を付けると、何も書き込まずにすべてのファイルを先に確認
できます。

## 配置されるもの

| パス | 役割 |
|---|---|
| `AGENTS.md` | 生成済み。OpenCode がそのまま読む |
| `.opencode/agents/*.md` | `.claude/agents/*.md` ごとに一つ。説明、`mode: subagent`、制限を表す権限、そのファイルを読むという指示 |
| `.opencode/commands/*.md` | `.claude/commands/*.md` ごとに一つ。元のファイルを指し示し、`$ARGUMENTS` を渡す |

`.claude/skills/` は OpenCode がそのまま読むので、スキルのファイルは作りません。`opencode.json` は
あなたのファイルなので触れません。

書き込んだ内容は `.claude/harness.json` に記録されます。変更の後はポーターをもう一度実行します。自分の
ファイルを更新し、元がなくなったファイルを削除し、あなたが編集したファイルには触れません (`CONFLICT`)。
`--check` は、最新でないものがあれば終了コード 1 を返します。

## 強制されるもの、助言だけのもの

| 統制 | OpenCode での効果 |
|---|---|
| エージェントのツール | 編集、シェル、他のエージェント、Web の取得、Web 検索のツールを持たないエージェントは、その操作を OpenCode に拒否される |
| エージェントのターン数の上限 | `maxTurns` は `steps` になる |
| すべてのガード | 動かない。シークレット、`main` へのコミット、破壊的なコマンド、承認済み ADR は守られない |
| ルール | 助言。OpenCode にパス単位のルールはなく、`AGENTS.md` がファイルを示す |

## 正直な制限

- **セッション自体にはハーネスの制限がありません。** 権限が付くのは移植されたエージェントで、あなたが
  話しかけるエージェントではありません。`opencode.json` の `permissions` に自分のルールを足せます。
- **エージェントのモデルとツールのパターンは引き継がれません。** `Bash(git *)` はシェルとして数えます。
- **使えない名前があります。** OpenCode には `build` や `plan` など自身のエージェントがあります。同じ名前の
  エージェントは作成されず、ポーターがそれを表示します。
- **Claude Code のコマンドの中のシェルコマンドは自動では実行されません。** モデルに実行するよう指示します。

## 関連

- [メイン README](../../README.ja.md)
- [AGENTS.md の契約](../../harness-bootstrap/assets/root/AGENTS.md)
