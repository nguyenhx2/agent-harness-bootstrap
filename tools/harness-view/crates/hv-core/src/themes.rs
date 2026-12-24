//! The themes of previewed files (ADR 0017): for every class of `crate::code`, its colour.
//!
//! The colours are those the authors published, read from their files at the commits below for the
//! scopes the classes stand for. All are under the MIT licence; `THIRD-PARTY.md` has the notices.
//!
//! | Themes | Source | Commit |
//! |---|---|---|
//! | Light+, Dark+, Monokai, Solarized Light and Dark | microsoft/vscode, `extensions/theme-*` | f93fdeb454a0f0fafe5f310408cec48dd3b6f58a |
//! | GitHub Light and Dark | primer/github-vscode-theme | 1e960fb071d57598692ffa72dad62edceb18b229 |
//! | Dracula | dracula/visual-studio-code | b50e62e320906d5f57a8bf05fd6ddf23b890d6dd |
//! | Nord | nordtheme/visual-studio-code | 8ead09822c02d0d49d0f764104505e5a34d3689f |
//! | One Dark | Binaryify/OneDark-Pro | c2f18e25bd971c25dbbdb15df153d5fefd62b5cf |
//!
//! A theme that names no selection colour gets the one of the editor it was made for.

use crate::code::Class;

/// Colours are `0xAARRGGBB`.
#[derive(Debug, PartialEq)]
pub struct Theme {
    /// Kept in the config.
    pub id: &'static str,
    /// Its own name, the same in every language.
    pub name: &'static str,
    pub dark: bool,
    pub ground: u32,
    pub selection: u32,
    /// By `Class`; the first is the colour of plain text.
    pub colors: [u32; Class::ALL.len()],
    /// Classes drawn bold or italic, besides the headings, bold and italic of Markdown.
    pub bold: &'static [Class],
    pub italic: &'static [Class],
}

/// What a text needs against its ground to be read by most people (WCAG AA).
pub const READABLE: f64 = 4.5;

pub const LIGHT: &str = "light-plus";
pub const DARK: &str = "dark-plus";

pub static THEMES: [Theme; 10] = [
    Theme {
        id: "light-plus",
        name: "Light+",
        dark: false,
        ground: 0xffffffff,
        selection: 0xffadd6ff,
        colors: [
            0xff000000, 0xff008000, 0xffa31515, 0xffee0000, 0xff098658, 0xff0000ff, 0xffaf00db, 0xff0000ff,
            0xff795e26, 0xff267f99, 0xff001080, 0xff0451a5, 0xff800000, 0xff800000, 0xffe50000, 0xff000000,
            0xff800000, 0xff000080, 0xff800080, 0xff800000, 0xff000000, 0xff0451a5,
        ],
        bold: &[],
        italic: &[],
    },
    Theme {
        id: "github-light",
        name: "GitHub Light",
        dark: false,
        ground: 0xffffffff,
        selection: 0x250366d6,
        colors: [
            0xff24292e, 0xff6a737d, 0xff032f62, 0xff005cc5, 0xff005cc5, 0xff005cc5, 0xffd73a49, 0xffd73a49,
            0xff6f42c1, 0xff6f42c1, 0xff24292e, 0xff005cc5, 0xff22863a, 0xff22863a, 0xff6f42c1, 0xffd73a49,
            0xff005cc5, 0xff24292e, 0xff24292e, 0xff005cc5, 0xff22863a, 0xffe36209,
        ],
        bold: &[],
        italic: &[],
    },
    Theme {
        id: "solarized-light",
        name: "Solarized Light",
        dark: false,
        ground: 0xfffdf6e3,
        selection: 0xffeee8d5,
        colors: [
            0xff657b83, 0xff93a1a1, 0xff2aa198, 0xffcb4b16, 0xffd33682, 0xffb58900, 0xff859900, 0xff586e75,
            0xff268bd2, 0xffcb4b16, 0xff268bd2, 0xff859900, 0xff268bd2, 0xff268bd2, 0xff93a1a1, 0xff859900,
            0xff268bd2, 0xffd33682, 0xffd33682, 0xff2aa198, 0xff859900, 0xff657b83,
        ],
        bold: &[Class::Storage],
        italic: &[Class::Comment],
    },
    Theme {
        id: "dark-plus",
        name: "Dark+",
        dark: true,
        ground: 0xff1e1e1e,
        selection: 0xff264f78,
        colors: [
            0xffd4d4d4, 0xff6a9955, 0xffce9178, 0xffd7ba7d, 0xffb5cea8, 0xff569cd6, 0xffc586c0, 0xff569cd6,
            0xffdcdcaa, 0xff4ec9b0, 0xff9cdcfe, 0xff9cdcfe, 0xff569cd6, 0xff569cd6, 0xff9cdcfe, 0xffd4d4d4,
            0xff569cd6, 0xff569cd6, 0xffc586c0, 0xffce9178, 0xffd4d4d4, 0xff6796e6,
        ],
        bold: &[],
        italic: &[],
    },
    Theme {
        id: "github-dark",
        name: "GitHub Dark",
        dark: true,
        ground: 0xff24292e,
        selection: 0x443392ff,
        colors: [
            0xffe1e4e8, 0xff6a737d, 0xff9ecbff, 0xff79b8ff, 0xff79b8ff, 0xff79b8ff, 0xfff97583, 0xfff97583,
            0xffb392f0, 0xffb392f0, 0xffe1e4e8, 0xff79b8ff, 0xff85e89d, 0xff85e89d, 0xffb392f0, 0xfff97583,
            0xff79b8ff, 0xffe1e4e8, 0xffe1e4e8, 0xff79b8ff, 0xff85e89d, 0xffffab70,
        ],
        bold: &[],
        italic: &[],
    },
    Theme {
        id: "solarized-dark",
        name: "Solarized Dark",
        dark: true,
        ground: 0xff002b36,
        selection: 0xff274642,
        colors: [
            0xff839496, 0xff586e75, 0xff2aa198, 0xffcb4b16, 0xffd33682, 0xffb58900, 0xff859900, 0xff93a1a1,
            0xff268bd2, 0xffcb4b16, 0xff268bd2, 0xff859900, 0xff268bd2, 0xff268bd2, 0xff93a1a1, 0xff859900,
            0xff268bd2, 0xffd33682, 0xffd33682, 0xff2aa198, 0xff859900, 0xff839496,
        ],
        bold: &[Class::Storage],
        italic: &[Class::Comment],
    },
    Theme {
        id: "monokai",
        name: "Monokai",
        dark: true,
        ground: 0xff272822,
        selection: 0x80878b91,
        colors: [
            0xfff8f8f2, 0xff88846f, 0xffe6db74, 0xffae81ff, 0xffae81ff, 0xffae81ff, 0xfff92672, 0xff66d9ef,
            0xffa6e22e, 0xffa6e22e, 0xfff8f8f2, 0xff66d9ef, 0xfff92672, 0xfff92672, 0xffa6e22e, 0xfff92672,
            0xffa6e22e, 0xff66d9ef, 0xff66d9ef, 0xfffd971f, 0xfff92672, 0xffa6e22e,
        ],
        bold: &[],
        italic: &[Class::Storage, Class::Quote],
    },
    Theme {
        id: "dracula",
        name: "Dracula",
        dark: true,
        ground: 0xff282a36,
        selection: 0xff44475a,
        colors: [
            0xfff8f8f2, 0xff6272a4, 0xfff1fa8c, 0xffff79c6, 0xffbd93f9, 0xffbd93f9, 0xffff79c6, 0xffff79c6,
            0xff50fa7b, 0xff8be9fd, 0xfff8f8f2, 0xff8be9fd, 0xff8be9fd, 0xffff79c6, 0xff50fa7b, 0xffff79c6,
            0xffbd93f9, 0xffffb86c, 0xfff1fa8c, 0xff50fa7b, 0xfff1fa8c, 0xfff8f8f2,
        ],
        bold: &[],
        italic: &[Class::Attribute, Class::Quote],
    },
    Theme {
        id: "nord",
        name: "Nord",
        dark: true,
        ground: 0xff2e3440,
        selection: 0xcc434c5e,
        colors: [
            0xffd8dee9, 0xff616e88, 0xffa3be8c, 0xffebcb8b, 0xffb48ead, 0xff81a1c1, 0xff81a1c1, 0xff81a1c1,
            0xff88c0d0, 0xffd8dee9, 0xffd8dee9, 0xff8fbcbb, 0xff8fbcbb, 0xff81a1c1, 0xff8fbcbb, 0xff81a1c1,
            0xff88c0d0, 0xffd8dee9, 0xffd8dee9, 0xff8fbcbb, 0xff616e88, 0xffeceff4,
        ],
        bold: &[],
        italic: &[],
    },
    Theme {
        id: "one-dark",
        name: "One Dark",
        dark: true,
        ground: 0xff282c34,
        selection: 0x60677696,
        colors: [
            0xffabb2bf, 0xff7f848e, 0xff98c379, 0xff56b6c2, 0xffd19a66, 0xffd19a66, 0xffc678dd, 0xffc678dd,
            0xff61afef, 0xffe5c07b, 0xffe06c75, 0xffe06c75, 0xffe06c75, 0xffe06c75, 0xffd19a66, 0xffabb2bf,
            0xffe06c75, 0xffd19a66, 0xffc678dd, 0xff98c379, 0xffabb2bf, 0xffe5c07b,
        ],
        bold: &[],
        italic: &[Class::Comment],
    },
];

/// The theme called `id`; the default of that look when there is none.
pub fn named(id: &str, dark: bool) -> &'static Theme {
    let find = |id: &str| THEMES.iter().find(|t| t.id == id);
    find(id).or_else(|| find(if dark { DARK } else { LIGHT })).unwrap_or(&THEMES[0])
}

/// The themes for a look: those made for it first.
pub fn listed(dark: bool) -> Vec<&'static Theme> {
    let (mut fit, rest): (Vec<_>, Vec<_>) = THEMES.iter().partition(|t| t.dark == dark);
    fit.extend(rest);
    fit
}

impl Theme {
    pub fn color(&self, class: Class) -> u32 {
        self.colors[class as usize]
    }

    pub fn text(&self) -> u32 {
        self.colors[0]
    }

    pub fn is_bold(&self, class: Class) -> bool {
        matches!(class, Class::Heading | Class::Bold) || self.bold.contains(&class)
    }

    pub fn is_italic(&self, class: Class) -> bool {
        class == Class::Italic || self.italic.contains(&class)
    }

    /// Every colour of it can be read on its ground.
    pub fn readable(&self) -> bool {
        self.colors.iter().all(|c| contrast(*c, self.ground) >= READABLE)
    }

    /// Line numbers: quieter than the text, and always readable.
    pub fn number(&self) -> u32 {
        (4..=10).map(|n| mix(self.text(), self.ground, f64::from(n) / 10.0)).find(|c| contrast(*c, self.ground) >= READABLE).unwrap_or(self.text())
    }

    /// The frame around a text: a little of its colour on the ground.
    pub fn border(&self) -> u32 {
        mix(self.text(), self.ground, 0.16)
    }
}

fn channels(c: u32) -> [f64; 3] {
    [16, 8, 0].map(|s| f64::from((c >> s) & 0xff))
}

/// `part` of `a` over `b`.
fn mix(a: u32, b: u32, part: f64) -> u32 {
    let (a, b) = (channels(a), channels(b));
    (0..3).fold(0xff, |out, i| (out << 8) | (a[i] * part + b[i] * (1.0 - part)).round() as u32)
}

/// The contrast of two colours, 1 to 21 (WCAG 2).
pub fn contrast(a: u32, b: u32) -> f64 {
    let light = |c: u32| {
        let [r, g, b] = channels(c).map(|v| {
            let v = v / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_can_be_read_in_every_class_and_line_numbers_in_every_theme() {
        assert!((contrast(0xff000000, 0xffffffff) - 21.0).abs() < 0.01);
        for id in [LIGHT, DARK] {
            let t = named(id, false);
            assert_eq!(t.dark, id == DARK);
            for c in Class::ALL {
                let have = contrast(t.color(c), t.ground);
                assert!(have >= READABLE, "{} {c:?} has {have:.2}", t.name);
            }
        }
        for t in &THEMES {
            assert!(contrast(t.number(), t.ground) >= READABLE.min(contrast(t.text(), t.ground)), "{}", t.name);
        }
    }

    #[test]
    fn a_choice_is_found_by_its_name_and_an_unknown_one_is_the_default() {
        let mut ids: Vec<_> = THEMES.iter().map(|t| t.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), THEMES.len());
        assert_eq!(named("nord", false).name, "Nord");
        assert_eq!((named("gone", true).id, named("", false).id), (DARK, LIGHT));
        for dark in [true, false] {
            let l = listed(dark);
            assert!(l.len() == THEMES.len() && l[0].dark == dark && l[l.len() - 1].dark != dark);
        }
        assert_eq!(Class::ALL.iter().enumerate().find(|(i, c)| **c as usize != *i), None, "the colours stand in the order of the classes");
    }
}
