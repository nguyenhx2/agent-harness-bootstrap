# Codex でのハーネス

[English](codex.md) · **日本語**

Codex はスキルを実行しません。スキルが生成したハーネスを動かします。フックのペイロードが
Claude Code と**同一**なので、ポーターは既存のフックをアダプターなしで `.codex/hooks.json` に直接
登録します。エージェント、スキル、コマンドは、`.claude/` のファイルを指し示す短いファイルになります。

Codex はルートと入れ子の `AGENTS.md` をそのまま読むので、ルールの変換は行いません。ただし、それで
得られるものは正確に言うべきです。スキャフォールドされた `AGENTS.md` は `.claude/rules/` を
**指し示す**だけで、中身は含みません。Codex にはパス限定のルールがなく (スコープはディレクトリの
配置だけ)、ルール本文はパスに一致したときに自動で付くコンテキストではなく、モデルが開くかもしれない
ファイルです。

## セットアップ

まず Claude のハーネスをスキャフォールドし (リポジトリに `.claude/rules/` と `.claude/hooks/` が
必要)、リポジトリのルートで移植します:

```bash
python ~/.claude/skills/harness-bootstrap/scripts/port.py --target . --tool codex
```

Python 3 が必要です。フックの実行時には `PATH` に git も必要です。`--tool all` で Cursor と Codex を
一度に設定します。`--plan` を付けると、何も書き込まずにすべてのファイルを先に確認できます。下の二つの
前提を満たさないと、ガードは動きません。

```mermaid
flowchart TD
    P["port.py --tool codex"]
    J[/".codex/hooks.json"/]
    T{"信頼済み?"}
    R{"レビュー済み?"}
    I["ディスク上で無効"]
    ON["ガードが動く"]

    P --> J --> T
    T -->|"いいえ"| I
    T -->|"はい"| R
    R -->|"いいえ"| I
    R -->|"はい"| ON

    classDef det fill:#F5F3FF,stroke:#7C3AED,stroke-width:1.5px,color:#172033
    classDef hum fill:#ECFDF5,stroke:#0F766E,stroke-width:1.5px,color:#172033
    classDef gate fill:#FEFCE8,stroke:#A16207,stroke-width:1.5px,color:#172033
    classDef art fill:#F1F5F9,stroke:#64748B,stroke-width:1.5px,color:#172033
    class P,ON det
    class T,R hum
    class I gate
    class J art
```

- **信頼。** プロジェクトローカルの `.codex/` 層は、プロジェクトが信頼済み
  (`[projects.<path>] trust_level = "trusted"`) のときだけ読み込まれます。
- **レビュー。** 管理されていないフックは、CLI の `/hooks` でハッシュ固定の明示的なレビューが
  必要です。

両方が済むまで、ガードはディスク上にあっても動きません。移植の失敗と判断する前に確かめてください。

## 配置されるもの

<p align="center">
  <img src="../assets/harness-ports.ja.svg" alt="ハーネスの七つの部品と五つの AI ツールの表です。Claude Code: 指示 動く、ファイル別ルール 動く、ガード 動く、拒否ルール 動く、エージェント 動く、スキル 動く、コマンド 動く。 Codex: 指示 動く、ファイル別ルール なし、ガード 一部、拒否ルール なし、エージェント 一部、スキル 一部、コマンド 一部。 Antigravity: 指示 動く、ファイル別ルール 動く、ガード 一部、拒否ルール なし、エージェント 一部、スキル 一部、コマンド 一部。 OpenCode: 指示 動く、ファイル別ルール なし、ガード なし、拒否ルール なし、エージェント 一部、スキル 動く、コマンド 一部。 Cursor: 指示 動く、ファイル別ルール 動く、ガード 一部、拒否ルール なし、エージェント 一部、スキル 動く、コマンド なし。" width="830">
</p>

| パス | 役割 |
|---|---|
| `AGENTS.md` | 生成済み。Codex がそのまま読み、ポーターは触れない |
| `.codex/hooks.json` | 既存の `.claude/hooks/*` を PreToolUse に登録: `Bash` は `guard-main-commit`、`check-commit-msg`、`protect-secrets`、`guard-destructive`、`protect-harness` を、`apply_patch` は `protect-adr`、`protect-secrets`、`protect-harness` を実行。ハーネスにないガードは登録しない |
| `.codex/agents/*.toml` | `.claude/agents/*.md` ごとに一つ。名前、説明、そのファイルを読むという指示 |
| `.agents/skills/*/SKILL.md` | スキルとコマンドごとに一つ、元のファイルを指し示す。Codex は自身のカスタムプロンプトを非推奨とし、スキルを案内している |

書き込んだ内容は `.claude/harness.json` に記録されます。変更の後はポーターをもう一度実行します。自分の
ファイルを更新し、元がなくなったファイルを削除し、あなたが編集したファイルには触れません (`CONFLICT`)。
`--check` は、最新でないものがあれば終了コード 1 を返します。

`.agents/skills/` は共有の場所です。Antigravity、Cursor、OpenCode、Copilot、Gemini CLI も読むので、
`.claude/skills/` も読むツールでは同じスキルが二度表示されることがあります。`--no-pointers` で
このフォルダを省けます。指定は記録されます。

フックは同じ `.sh` (または `.ps1`) のファイルで、何も書き換えません。Codex は素のコマンド文字列で
登録するので、ポーターは実行したマシン上でインタプリタ (`bash`、`pwsh`、`powershell`) を解決します。
`.sh` のフックには `commandWindows` も書き、git を通して起動します。git は自分の bash を使いますが、
Windows で単に `bash` と書くと、WSL の bash になるか、見つからないことが多いためです。
Codex はコマンドをセッションの現在のディレクトリで実行し、プロジェクトのフォルダを渡しません。そこで各コマンドは
まず git にリポジトリのルートまでの道筋を尋ねます (`git rev-parse --show-cdup`)。そのためハーネスは git
リポジトリのルートに置く必要があります。git の外では、プロジェクトのルートで Codex を起動してください。

## 強制されるもの、助言だけのもの

| 統制 | Codex のマッチャー | 効果 |
|---|---|---|
| `guard-main-commit` | `Bash` | 既定ブランチへの直接のコミットをブロック |
| `check-commit-msg` | `Bash` | Conventional Commits に従わない、または AI の帰属表示を含むコミットメッセージをブロック |
| `protect-secrets` | `Bash` + `apply_patch` | シークレットの読み取りと、本文に `.env` ファイルの名前があるパッチをブロック |
| `guard-destructive` | `Bash` | 破壊的なコマンドをブロック |
| `protect-harness` | `Bash` + `apply_patch` | ガードやその登録 (`.codex/hooks.json` を含む) に書き込むシェルコマンドとパッチをブロック |
| `protect-adr` | `apply_patch` | 承認済み ADR に触れるパッチをブロック |
| `AGENTS.md` | そのまま読まれる | 助言。強制できないルールは Codex が自主的に守る |
| エージェントの制限 | 引き継がれない | モデル、ツールの一覧、ターン数の上限。エージェントは自分のファイルを読み、守るよう指示される |
| その他のフック | 移植されない | ボードのガード、`guard-agent-spawn` とその台帳、strict フックは Claude Code 専用 |

Bash のガードが受け取るペイロードは、Claude Code と同じです。

## 正直な制限

- **パッチは文字列として読まれます。** Codex はファイルの編集を `apply_patch` で行い、パスはコマンドの
  中にあります。`protect-secrets` はそこから `.env` の名前を探すので、触れているだけのパッチも拒否し、
  `server.pem` のような鍵ファイルは見つけられません。
- **ADR とハーネスのガードは、パッチのファイル見出しを読みます** (`*** Add File:`、`*** Update File:`、
  `*** Delete File:`、`*** Move to:` のすべて)。この形式はフックのページには書かれておらず、公開されている
  Codex のパーサーから取りました。Codex が形式を変えると、この 2 つのガードはパスを見つけられません。
  Codex は「ask」に対応していないため、ガードの変更は確認ではなく拒否になります。
- **スポーンの境界はまだ移植できません。** Codex には `agent_type` マッチャー付きの
  `SubagentStart` と `SubagentStop` がありますが、エージェントの種類は markdown のエージェントではなく
  `[agents.<name>]` の TOML 表から来ます。ポーターがその表も出力しない限り、フックの編成チェックが
  照合する相手がありません。到達はできるが、まだ同等ではありません。

## 動作を確かめる

ペイロードは Claude Code と共通なので、フックを直接試せます:

```bash
echo '{"cwd":".","tool_name":"Bash","tool_input":{"command":"git commit -m x"}}' \
  | bash .claude/hooks/guard-main-commit.sh ; echo "exit=$?"    # main 上なら exit=2 を期待
```

Windows では `.ps1` のフックを使い、`$LASTEXITCODE` を確認します。ツール自体でも、`.env` を読もう
としたり `main` にコミットしようとしたりして、それぞれがブロックされることを確かめてください。

## 関連

- [メイン README](../../README.ja.md)
- [AGENTS.md の契約](../../harness-bootstrap/assets/root/AGENTS.md)
