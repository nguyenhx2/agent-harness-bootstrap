//! What a tool does, in Japanese. Alone in its program: the language belongs to the whole process.

use hv_core::view::editors::tool_tip;

#[test]
fn every_shipped_tool_says_what_it_does_in_japanese() {
    hv_core::i18n::set_language("ja");
    let seed = hv_core::agentedit::seed_value().unwrap();
    let mut n = 0;
    for (vendor, v) in seed["vendors"].as_object().unwrap() {
        for t in v["tools"].as_array().into_iter().flatten() {
            let (name, desc) = (t["name"].as_str().unwrap(), t["desc"].as_str().unwrap());
            let ja = tool_tip(name, Some(desc)).replace('\u{2060}', "");
            assert!(ja != desc && ja.ends_with('\u{3002}'), "{vendor} {name}: no Japanese sentence: {ja}");
            n += 1;
        }
    }
    assert!(n >= 90, "only {n} tools were looked at");
    assert_eq!(tool_tip("mcp__github__create_issue", None).replace('\u{2060}', ""), "MCP サーバー github のツール。");
}
