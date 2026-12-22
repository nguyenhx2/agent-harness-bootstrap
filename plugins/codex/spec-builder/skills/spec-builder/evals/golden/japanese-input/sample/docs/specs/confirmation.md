---
title: "確認シート"
description: "仕様を1ページで確認するためのシート。spec-check.py が仕様から生成します。"
tags: [specs, confirmation]
---

<!-- spec-check: generated, lang=ja. Regenerate with `python .claude/scripts/spec-check.py --write`; never edit a spec cell here. -->

# 確認シート

各要件と受け入れ基準を読み、Decision 欄に **yes**、**no**、**change** のいずれかを記入してください (はい / いいえ / 変更 も可)。yes 以外にはコメントを添えてください。下の未解決の質問に回答し、前提を確認してください。記入できるのは Decision、Comment、Answer、Confirmed の各列だけです。それ以外のセルは仕様から再生成されます。

## 要件

| ID | 要件 | 優先度 | 受け入れ基準 | 未解決事項 | Decision | Comment |
|---|---|---|---|---|---|---|
| [FR-01](05-functional-requirements.md#fr-01) | 申請者は領収書を添付して経費を申請できる | Must | AC-01.1 Given 申請者と領収書1枚, when 申請を送信する, then 申請が保存され一覧に表示される。<br>AC-01.2 Given 申請者と領収書なし, when 申請を送信する, then 領収書が未添付であることが表示され保存されない。 | - |  |  |
| [FR-02](05-functional-requirements.md#fr-02) | 承認者は理由を入力して却下できる | Must | AC-02.1 Given 承認待ちの申請, when 承認者が理由を入力して却下する, then 状態が却下になる。<br>AC-02.2 Given 承認待ちの申請, when 承認者が理由なしで却下する, then 却下は拒否される。 | OI-01 |  |  |

## 未解決の質問

| ID | 質問 | 影響する要件 | 担当 | 期限 | Answer |
|---|---|---|---|---|---|
| OI-01 | 承認の上限金額はいくらか。 | [FR-02](05-functional-requirements.md#fr-02) | PO | 開発開始前 |  |

## 確認が必要な前提

| ID | 前提 | 誤りだった場合の影響 | 担当 | Confirmed | Comment |
|---|---|---|---|---|---|
| AS-01 | 領収書は画像ファイルで添付する | PDF 対応が必要になる | PO |  |  |
