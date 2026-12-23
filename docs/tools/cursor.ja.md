# Cursor でのハーネス

[English](cursor.md) · **日本語**

Cursor はスキルを実行しません。スキルが生成したハーネスを動かします。`AGENTS.md` と
`.cursor/rules/*.mdc` を読み、強制は `.cursor/hooks.json` と生成されたアダプターで行います。アダプターは
Cursor のフックのペイロードを `.claude/hooks/` が期待する形に変換し、終了コードを Cursor の応答に
戻します。

## セットアップ

まず Claude のハーネスをスキャフォールドし (リポジトリに `.claude/rules/` と `.claude/hooks/` が
必要)、リポジトリのルートで移植します:

```bash
python ~/.claude/skills/harness-bootstrap/scripts/port.py --target . --tool cursor
```

Python 3 と、フックの種類に合ったインタプリタが `PATH` に必要です: `.sh` なら `bash`、`.ps1` なら
`pwsh` か `powershell`。ポーターはスキルに同梱されています。

## 呼び出しはどう確かめられるか

```mermaid
flowchart TD
    E["Cursor のフックイベント"]
    A["cursor-adapter.py"]
    H["該当する .claude/hooks"]
    D["deny + フックのメッセージ"]
    OK["allow"]

    E -->|"ペイロード"| A
    A -->|"Claude 形式"| H
    H -->|"exit 2"| D
    H -->|"exit 0"| OK
    A -->|"インタプリタなし"| D

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033
    class E,A,OK det
    class H,D gate
```

| Cursor のイベント | アダプターが実行するフック |
|---|---|
| `beforeShellExecution` | `guard-main-commit`、`check-commit-msg`、`protect-secrets`、`guard-destructive`、`protect-harness` |
| `beforeReadFile` | `protect-secrets` |
| `afterFileEdit` | `protect-adr`、`protect-secrets` (観察のみ: Cursor は編集を取り消せない) |

Cursor はプロジェクトのフックをプロジェクトのルートから実行します。アダプターは自分のある場所からフックを
見つけるので、サブフォルダで作業するセッションも守られます。

実行できないガードは allow ではなく **deny** と答えます。答えを知らないからです。

## 配置されるもの

<p align="center">
  <img src="../assets/harness-ports.ja.svg" alt="ハーネスの七つの部品と五つの AI ツールの表です。Claude Code: 指示 動く、ファイル別ルール 動く、ガード 動く、拒否ルール 動く、エージェント 動く、スキル 動く、コマンド 動く。 Codex: 指示 動く、ファイル別ルール なし、ガード 一部、拒否ルール なし、エージェント 一部、スキル 一部、コマンド 一部。 Antigravity: 指示 動く、ファイル別ルール 動く、ガード 一部、拒否ルール なし、エージェント 一部、スキル 一部、コマンド 一部。 OpenCode: 指示 動く、ファイル別ルール なし、ガード なし、拒否ルール なし、エージェント 一部、スキル 動く、コマンド 一部。 Cursor: 指示 動く、ファイル別ルール 動く、ガード 一部、拒否ルール なし、エージェント 一部、スキル 動く、コマンド なし。" width="830">
</p>

| パス | 役割 |
|---|---|
| `.cursor/rules/*.mdc` | `.claude/rules/*.md` ごとに一つ。`paths:` なしは `alwaysApply: true`、`paths: [glob]` は `globs: glob` になる |
| `.cursor/hooks.json` | アダプターを `beforeShellExecution`、`beforeReadFile`、`afterFileEdit` に登録 |
| `.cursor/hooks/cursor-adapter.py` | ペイロードを `{cwd, tool_name, tool_input}` に正規化し、フックを実行し、`{"permission": "allow"\|"deny", ...}` を出す |
| `AGENTS.md` | 生成済み。Cursor がそのまま読む |

書き込んだ内容は `.claude/harness.json` に記録されます。変更の後はポーターをもう一度実行します。自分の
ファイルを更新し、元がなくなったファイルを削除し、あなたが編集したファイルには触れません (`CONFLICT`)。
`--plan` は何も書き込まずにすべてのファイルを先に示し、`--check` は最新でないものがあれば終了コード 1 を
返します。

## 強制されるもの、助言だけのもの

| 統制 | Cursor での効果 |
|---|---|
| `protect-secrets` | シェルでもファイル読み取りでも、シークレットの読み取りをブロック |
| `guard-main-commit` | 既定ブランチへの直接のコミットをブロック |
| `check-commit-msg` | Conventional Commits に従わない、または AI の帰属表示を含むコミットメッセージをブロック |
| `guard-destructive` | 破壊的なコマンドをブロック |
| `protect-harness` | ガードやその登録に書き込むシェルコマンドをブロック |
| `protect-adr` | 承認済み ADR の編集を事後に指摘 (制限を参照) |
| `.cursor/rules/*.mdc` | 助言のみ |
| その他のフック | 移植されない: ボードのガード、`guard-agent-spawn` とその台帳、strict フックは Claude Code 専用 |

## 正直な制限

- **ADR のガードは遅れて発火します。** `afterFileEdit` は観察のみなので、承認済み ADR の編集は
  ブロックされず、起きた後に指摘されます。Cursor は今や `preToolUse` を公開しており、そのペイロードは
  Claude Code に十分近いので、そこに配線すれば事前ブロックを取り戻せます。まだ行っていません。
- **二組のガードが動くことがあります。** Cursor の設定「Include Third-Party Plugins, Skills, and
  Other Configs」は既定でオンで、オンの間 Cursor は `.claude/settings.json` のフックも実行します。
  ページには、すべての取得元の一致するフックがすべて実行され、取得元に関係なく `deny` が優先されると
  書かれています。呼び出しは二度確認され、どちらかの組が拒否すれば止まります。その分の時間がかかりますが、設定がオンなら編集も行われる前に確認
  されます。この設定は各ユーザーのもので、リポジトリには含まれないため、ポーターは自分の組を残します。
  `protect-harness` はガードの編集に対して「ask」と答えることがありますが、Cursor のページは
  `preToolUse` でのこの答えを受け付けるものの、強制はしないとしています。
- **起動できないフックは呼び出しを通します。** `python3` が `PATH` にない場合など、フックのコマンドが
  失敗すると、Cursor はそのまま続けます。
- **スポーンの境界はまだ移植できません。** Cursor にはサブエージェントを許可または拒否できる
  `subagentStart` と `subagentStop` があります。足りないのはペイロードの一致です。フックの中心の
  チェック (`.claude/agents/<type>.md` が存在するか) は、Cursor がエージェント自身の名前を渡すことに依存し、
  それは未検証です。到達はできるが、まだ同等ではありません。
- **Cursor に相当するものがない統制が二つあります。** エージェントごとの `tools:` 許可リスト (Cursor には
  `readonly` しかない) と `maxTurns` です。どちらも配線では取り戻せません。

## 動作を確かめる

```bash
python ~/.claude/skills/harness-bootstrap/scripts/port.py --self-test    # 34/34 を期待
```

フックの種類ごとに、書き込みの契約、アダプターの配線、六つの振る舞いを確かめます: `cat .env` を
拒否、`main` へのコミットを拒否、`npm test` を許可、`.env` の読み取りを拒否、`src` の読み取りを
許可、承認済み ADR への編集イベントを拒否。CI でも同じテストが走ります。ツール自体でも、`.env` を
読もうとしたり `main` にコミットしようとしたりして、それぞれが拒否されることを確かめてください。

## 関連

- [メイン README](../../README.ja.md)
- [AGENTS.md の契約](../../harness-bootstrap/assets/root/AGENTS.md)
