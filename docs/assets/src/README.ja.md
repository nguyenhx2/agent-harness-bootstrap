# 図のソース

[English](README.md) · **日本語**

ここにある各 `.drawio` ファイルは、`docs/assets/` にある同名の SVG のソースです。編集するのはソースであり、
SVG ではありません。

図の再生成はリポジトリのルートから行います。2 番目の手順は省略できません。draw.io が書き出した生の SVG には
`scripts/check_svg.py` が拒否する DOCTYPE があり、GitHub のダークテーマでカードの色が反転するテーマ用
スタイルが入っていて、`<title>` と `<desc>` がないからです。

```sh
for name in harness-overview security-layers task-flow harness-ports generation-and-constraint memory-hierarchy crash-resume harness-architecture; do
  for f in "$name" "$name.ja"; do
    "C:/Program Files/draw.io/draw.io.exe" -x -f svg --svg-theme light -o raw.svg "docs/assets/src/$f.drawio"
    python scripts/drawio_clean.py "docs/assets/src/$f.drawio" raw.svg "docs/assets/$f.svg"
  done
done
python scripts/check_svg.py
```

他のプラットフォームでは、最初のパスをローカルの draw.io バイナリに置き換えてください (Linux なら `drawio`、
macOS なら `/Applications/draw.io.app/Contents/MacOS/draw.io`)。draw.io 30.0.4 と `drawio_clean.py` の出力には
タイムスタンプがなく、実行のたびにバイト単位で同一になります。

アクセシビリティ用のタイトルと説明は図の中には描かれていません。各ソースの `<diagram>` 要素にある
`figure-title` と `figure-desc` 属性に書かれており、`drawio_clean.py` がそれを SVG にコピーします。図を
描き直したら、これらも直してください。

## 見た目の決まり

- カードは明るい色で、幅は GitHub の README と同じ 830 px です。原寸で描くので、そこでは 13 px より小さい文字は
  ありません。
- 箱の色は、だれが動くかを示します。Mermaid の図と同じです。緑は人、青は AI モデル、紫はスクリプト、黄はガード、
  赤は設定、灰色はファイルです。破線は「ときどきだけ」を表します。
- アイコンは部品の種類を示します。アプリと同じアイコンを、アプリと同じ色で使います。箱の横に色の帯は付けません。
- どの図にも英語版と日本語版があります。

## アイコンとロゴ

アイコンは、ソースの中では画像の図形です。スタイルに `image=data:image/svg+xml,` と SVG ファイルの base64 が
入っています (`;` はスタイルの区切りなので、draw.io では `;base64` を書きません)。図にあるアイコンをコピーするか、
`tools/harness-view/crates/hv-app/ui/icons/` のアイコンを、`currentColor` を色に置き換えて挿入してください。
`drawio_clean.py` が形をそのまま埋め込むので、SVG は何も読み込みません。

アイコンは [Heroicons](https://heroicons.com) v2.2.0 (Copyright (c) Tailwind Labs, Inc.、MIT ライセンス) です。
AI ツールのロゴは [gilbarbara/logos](https://github.com/gilbarbara/logos) (CC0-1.0) の図柄で、ツールを示すためだけに
使います。Claude Code は Anthropic, PBC、Codex は OpenAI、Antigravity は Google LLC、OpenCode は Anomaly、Cursor は
Anysphere, Inc. の商標です。どの権利者も、このプロジェクトを推奨、後援していません。ライセンスの全文は
[`THIRD-PARTY.md`](../../../tools/harness-view/THIRD-PARTY.md) にあります。
