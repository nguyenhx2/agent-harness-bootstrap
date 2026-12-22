//! The companies behind the models, as people know them: the name and the icon of a vendor id
//! from the models and tools reference. The id stays what is written to files.

/// A vendor as it is shown: `icon` is the key of its drawing in the window
/// (ui/common/provider.slint), "other" for one we have no icon of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    pub icon: &'static str,
    pub name: String,
}

/// `label` is the reference's own name for the vendor, used when the vendor is not a known one.
pub fn provider(vendor: &str, label: Option<&str>) -> Provider {
    let known = |icon, name: &str| Provider { icon, name: name.to_string() };
    match vendor {
        "claude-code" => known("claude", "Claude"),
        "openai-codex" => known("openai", "OpenAI"),
        "gemini-cli" => known("gemini", "Gemini"),
        "zai-glm" => known("glm", "GLM"),
        _ => Provider { icon: "other", name: label.map(str::trim).filter(|l| !l.is_empty()).unwrap_or(vendor).to_string() },
    }
}

#[cfg(test)]
mod tests {
    use super::provider;

    #[test]
    fn every_shipped_vendor_has_a_name_and_an_icon_and_another_keeps_its_own() {
        let seed = crate::agentedit::seed_value().unwrap();
        for id in seed["vendors"].as_object().unwrap().keys() {
            let p = provider(id, None);
            assert!(p.icon != "other" && p.name != *id, "{id} is shown as its id");
        }
        assert_eq!(provider("acme", Some("Acme AI")).name, "Acme AI");
        assert_eq!((provider("acme", Some(" ")).name.as_str(), provider("acme", None).icon), ("acme", "other"));
    }
}
