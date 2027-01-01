//! Keyboard layouts shown in the status pill when two or more layouts are installed.

/// One keyboard layout installed in Windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// Raw Windows `HKL` handle value.
    pub hkl: isize,
    /// BCP-47 language tag (e.g. `"en-US"`, `"fr-FR"`, `"fr-CA"`, `"ar-SA"`).
    pub tag: String,
    /// Human-readable language name (e.g. `"French (Canada)"`).
    pub name: String,
    /// Keyboard layout variant name (e.g. `"Canadian French"`, `"US"`).
    pub layout_name: String,
}

/// Two- or three-letter uppercase ASCII code for the status pill (e.g. `"EN"`, `"FR"`, `"AR"`).
/// Always returns plain ASCII so RTL languages like Arabic never flip the bar layout.
pub fn short_code(tag: &str) -> String {
    let primary = tag.trim().split(['-', '_']).next().unwrap_or("");
    let code: String = primary.chars().filter(|c| c.is_ascii_alphabetic()).take(3).collect::<String>().to_ascii_uppercase();
    if code.is_empty() {
        "??".to_string()
    } else {
        code
    }
}

/// Label for one layout in the switcher list.
/// Two layouts sharing the same language display name (e.g. two French or two English layouts)
/// are disambiguated using their keyboard layout name.
pub fn list_label(layout: &Layout, all: &[Layout]) -> String {
    let base = if layout.name.trim().is_empty() { short_code(&layout.tag) } else { layout.name.trim().to_string() };
    let duplicate_name = all.iter().filter(|other| other.name.trim().eq_ignore_ascii_case(&base)).count() > 1;
    let variant = layout.layout_name.trim();
    if duplicate_name && !variant.is_empty() && !base.to_lowercase().contains(&variant.to_lowercase()) {
        format!("{base} ({variant})")
    } else {
        base
    }
}

/// The indicator is shown only when two or more layouts are installed.
pub fn visible(layouts: &[Layout]) -> bool {
    layouts.len() >= 2
}

/// Pick the active layout from `layouts` given the current `HKL` (exact match first, then low-word LANGID).
pub fn active(layouts: &[Layout], current: Option<isize>) -> Option<&Layout> {
    if !visible(layouts) {
        return None;
    }
    if let Some(hkl) = current {
        if let Some(exact) = layouts.iter().find(|l| l.hkl == hkl) {
            return Some(exact);
        }
        let lang_id = hkl & 0xFFFF;
        if lang_id != 0 {
            if let Some(by_lang) = layouts.iter().find(|l| (l.hkl & 0xFFFF) == lang_id) {
                return Some(by_lang);
            }
        }
    }
    layouts.first()
}

/// Synthetic layout list for test runs (`SMOOVE_KBD_TEST=1`) on PCs with only one layout installed.
pub fn sample_layouts() -> Vec<Layout> {
    vec![
        Layout { hkl: 0x0409_0409, tag: "en-US".into(), name: "English (United States)".into(), layout_name: "US".into() },
        Layout { hkl: 0x040C_040C, tag: "fr-FR".into(), name: "French (France)".into(), layout_name: "French".into() },
        Layout { hkl: 0x0C0C_0C0C, tag: "fr-CA".into(), name: "French (Canada)".into(), layout_name: "Canadian French".into() },
        Layout { hkl: 0x0401_0401, tag: "ar-SA".into(), name: "Arabic (Saudi Arabia)".into(), layout_name: "Arabic (101)".into() },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_codes_are_ascii_uppercase() {
        assert_eq!(short_code("en-US"), "EN");
        assert_eq!(short_code("fr-FR"), "FR");
        assert_eq!(short_code("fr-CA"), "FR");
        assert_eq!(short_code("ar-SA"), "AR");
        assert_eq!(short_code("ar-MA"), "AR");
        assert_eq!(short_code("zh-Hans-CN"), "ZH");
        assert_eq!(short_code(""), "??");
        assert_eq!(short_code("   "), "??");
    }

    #[test]
    fn disambiguates_layouts_of_same_language() {
        let all = vec![
            Layout { hkl: 1, tag: "fr-FR".into(), name: "French (France)".into(), layout_name: "AZERTY".into() },
            Layout { hkl: 2, tag: "fr-CA".into(), name: "French (Canada)".into(), layout_name: "Canadian French".into() },
            Layout { hkl: 3, tag: "en-US".into(), name: "English (United States)".into(), layout_name: "US".into() },
            Layout { hkl: 4, tag: "en-US".into(), name: "English (United States)".into(), layout_name: "Dvorak".into() },
        ];
        assert_eq!(list_label(&all[0], &all), "French (France)");
        assert_eq!(list_label(&all[1], &all), "French (Canada)");
        assert_eq!(list_label(&all[2], &all), "English (United States) (US)");
        assert_eq!(list_label(&all[3], &all), "English (United States) (Dvorak)");
    }

    #[test]
    fn hidden_with_one_layout_and_active_matches_hkl_or_langid() {
        let one = vec![sample_layouts()[0].clone()];
        assert!(!visible(&[]));
        assert!(!visible(&one));
        assert!(active(&one, Some(0x0409_0409)).is_none());

        let many = sample_layouts();
        assert!(visible(&many));
        assert_eq!(active(&many, Some(0x0C0C_0C0C)).unwrap().tag, "fr-CA");
        // Different high word, same LANGID low word -> still matches fr-FR.
        assert_eq!(active(&many, Some(0x1009_040C)).unwrap().tag, "fr-FR");
        // Arabic stays LTR ASCII code "AR".
        let ar = active(&many, Some(0x0401_0401)).unwrap();
        assert_eq!(short_code(&ar.tag), "AR");
    }
}
