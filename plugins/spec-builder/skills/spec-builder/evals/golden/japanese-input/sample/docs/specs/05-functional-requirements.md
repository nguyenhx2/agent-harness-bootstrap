---
title: "Functional requirements"
---

# Functional requirements

## Summary

| ID | Requirement | Priority (MoSCoW) | Actor |
|----|-------------|-------------------|-------|
| [FR-01](#fr-01) | 申請者は領収書を添付して経費を申請できる | Must | 申請者 |
| [FR-02](#fr-02) | 承認者は理由を入力して却下できる | Must | 承認者 |

## FR-01 経費の申請 {#fr-01}

**Priority**: Must
**Status**: Draft
**Actor**: 申請者

### Acceptance criteria

- [ ] AC-01.1 Given 申請者と領収書1枚, when 申請を送信する, then 申請が保存され一覧に表示される。
- [ ] AC-01.2 Given 申請者と領収書なし, when 申請を送信する, then 領収書が未添付であることが表示され保存されない。

## FR-02 経費の却下 {#fr-02}

**Priority**: Must
**Status**: Draft
**Actor**: 承認者

### Acceptance criteria

- [ ] AC-02.1 Given 承認待ちの申請, when 承認者が理由を入力して却下する, then 状態が却下になる。
- [ ] AC-02.2 Given 承認待ちの申請, when 承認者が理由なしで却下する, then 却下は拒否される。
