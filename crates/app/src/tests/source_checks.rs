//! GPUI tests: checks over the source: design tokens and UI text.

use super::*;

/// Design system check: outside `theme.rs` (arke-ui), no literal colors or ad hoc radii, shadows,
/// font sizes or Tailwind-style spacing shortcuts, in the app or the widgets. Everything goes
/// through `theme` tokens. Test code (`tests.rs`, `tests/`) is exempt.
#[test]
fn ui_code_uses_theme_tokens() {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let sources = rust_sources(&crates.join("app").join("src"))
        .into_iter()
        .filter(|(name, _)| name != "tests.rs" && !name.starts_with("tests/"))
        .map(|(name, path)| (format!("app/{name}"), path))
        .chain(
            rust_sources(&crates.join("ui").join("src"))
                .into_iter()
                .filter(|(name, _)| name != "theme.rs")
                .map(|(name, path)| (format!("ui/{name}"), path)),
        );
    let forbidden = [
        ("rgb(0x", "literal color: use a theme semantic color"),
        ("rgba(0x", "literal color: use a theme semantic color"),
        ("hsla(", "literal color: use a theme semantic color"),
        (".rounded_", "radius: use .rounded(theme::R_*)"),
        (".shadow_sm(", "shadow: use theme::elev_*"),
        (".shadow_md(", "shadow: use theme::elev_*"),
        (".shadow_lg(", "shadow: use theme::elev_*"),
        ("text_size(px(", "font size: use theme::FS_*"),
    ];
    let spacing = [
        "gap_", "px_", "py_", "pl_", "pr_", "pt_", "pb_", "mx_", "my_", "ml_", "mr_", "mt_", "mb_",
        "p_", "m_",
    ];
    let mut problems = Vec::new();
    for (name, path) in sources {
        let source = std::fs::read_to_string(&path).unwrap();
        for (no, line) in source.lines().enumerate() {
            for (pattern, why) in forbidden {
                if line.contains(pattern) {
                    problems.push(format!("{name}:{} {why}: {}", no + 1, line.trim()));
                }
            }
            // Shortcuts like `.gap_2()`: an underscore followed by a digit.
            for prefix in spacing {
                let needle = format!(".{prefix}");
                if let Some(at) = line.find(&needle)
                    && line[at + needle.len()..].starts_with(|c: char| c.is_ascii_digit())
                {
                    problems.push(format!(
                        "{name}:{} spacing: use theme::S_*: {}",
                        no + 1,
                        line.trim()
                    ));
                }
            }
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

/// i18n checks:
/// 1. No hard-coded UI text (string literals with CJK characters); it belongs in `locales/*.yml`.
///    Developer-facing text (comments, logs, assertions, panic messages) and tests are exempt.
/// 2. Every locale key used in code, tests in `tests/` included, exists in the yml for every
///    language.
#[test]
#[expect(clippy::too_many_lines, reason = "checks every locale key in one pass")]
fn ui_text_comes_from_locales() {
    use std::collections::{BTreeMap, BTreeSet};
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let is_cjk = |c: char| matches!(c, '\u{3000}'..='\u{9fff}' | '\u{ff00}'..='\u{ffef}');
    let dev_only = [
        "log::",
        "debug_assert",
        "assert!",
        "assert_eq!",
        "panic!",
        "expect(",
    ];
    let mut hardcoded = Vec::new();
    let mut used: BTreeSet<String> = BTreeSet::new();
    let mut defined: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for krate in ["app", "core", "formats", "platform", "ui"] {
        let dir = crates.join(krate);
        for (name, path) in rust_sources(&dir.join("src")) {
            if name == "tests.rs" {
                continue;
            }
            // Test code may spell out the text it expects; its keys must still exist.
            let test_code = name.starts_with("tests/");
            let source = std::fs::read_to_string(&path).unwrap();
            let lines: Vec<&str> = source.lines().collect();
            let mut in_dev_macro = false;
            // `tn!(` ended the previous line, so the key is this line's first literal.
            let mut counted_key_next = false;
            for (no, line) in lines.iter().enumerate() {
                let trimmed = line.trim_start();
                // A trailing `#[cfg(test)] mod tests` counts as test code.
                if trimmed.starts_with("#[cfg(")
                    && trimmed.contains("test")
                    && lines
                        .get(no + 1)
                        .is_some_and(|l| l.trim_start().starts_with("mod "))
                {
                    break;
                }
                if trimmed.starts_with("//") {
                    continue;
                }
                if dev_only.iter().any(|m| line.contains(m)) {
                    in_dev_macro = !line.trim_end().ends_with(';');
                    continue;
                }
                if in_dev_macro {
                    in_dev_macro = !line.trim_end().ends_with(';');
                    continue;
                }
                let code = line.split(" // ").next().unwrap_or(line);
                // String literals.
                let mut rest = code;
                while let Some(start) = rest.find('"') {
                    let after = &rest[start + 1..];
                    let Some(end) = after.find('"') else { break };
                    let literal = &after[..end];
                    if !test_code && literal.chars().any(is_cjk) {
                        hardcoded.push(format!("{krate}/{name}:{} {literal}", no + 1));
                    }
                    // A key prefix ("op.", to match keys by) is no key.
                    let key_like = literal.contains('.')
                        && !literal.ends_with('.')
                        && !literal.contains(['/', ' ', '{'])
                        && literal.chars().all(|c| {
                            c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.'
                        });
                    let before = rest[..start].trim_end();
                    // Counted messages (`tn!`) need both forms.
                    let counted = before.ends_with("tn!(")
                        || (counted_key_next && before.is_empty() && rest.len() == code.len());
                    let in_t = before.ends_with("t!(");
                    let dynamic = ["op.", "type.", "place.", "drive."]
                        .iter()
                        .any(|p| literal.starts_with(p));
                    if key_like && counted {
                        used.insert(format!("{literal}_one"));
                        used.insert(format!("{literal}_other"));
                    } else if key_like && (in_t || dynamic) {
                        used.insert(literal.to_owned());
                    }
                    rest = &after[end + 1..];
                }
                counted_key_next = code.trim_end().ends_with("tn!(");
            }
        }
        // arke-ui and arke-platform have no strings of their own: the app hands them the few
        // they show, and words the platform's errors itself.
        if dir.join("locales").is_dir() {
            read_locale_keys(&dir.join("locales"), &mut defined);
        }
    }
    assert!(
        hardcoded.is_empty(),
        "UI text hard-coded in source:\n{}",
        hardcoded.join("\n")
    );
    let languages: BTreeSet<String> = ["en", "zh-TW", "zh-CN", "ja", "de", "es", "pt-BR"]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    let missing: Vec<String> = used
        .iter()
        .filter(|k| {
            defined
                .get(*k)
                .is_none_or(|langs| !languages.is_subset(langs))
        })
        .cloned()
        .collect();
    assert!(
        missing.is_empty(),
        "keys missing from the locale files (or missing a language): {missing:?}"
    );
    let incomplete: Vec<&String> = defined
        .iter()
        .filter(|(_, langs)| !languages.is_subset(langs))
        .map(|(k, _)| k)
        .collect();
    assert!(
        incomplete.is_empty(),
        "keys missing a language: {incomplete:?}"
    );
}
