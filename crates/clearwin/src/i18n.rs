//! Runtime translation for the live interface.
//!
//! English source strings stay in the Slint files and in the bridge. The
//! catalog in `translations/ru.txt` maps them to Russian. Entries that contain
//! `{}` are templates: the same catalog is used to translate strings that Rust
//! already formatted by reverse-matching the literals around each placeholder.
//!
//! The audit journal and generated reports are deliberately not translated:
//! they are records of what happened, kept in the language they were written.

use std::sync::OnceLock;

use slint::SharedString;

const CATALOG: &str = include_str!("translations/ru.txt");

struct Catalog {
    exact: Vec<(String, &'static str)>,
    templates: Vec<(String, &'static str)>,
}

fn catalog() -> &'static Catalog {
    static CATALOG_DATA: OnceLock<Catalog> = OnceLock::new();
    CATALOG_DATA.get_or_init(|| {
        let mut exact = Vec::new();
        let mut templates = Vec::new();
        for line in CATALOG.lines() {
            let line = line.trim_end_matches('\r');
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((english, russian)) = line.split_once("|||") else {
                continue;
            };
            let english = english.trim();
            let russian = russian.trim();
            if english.is_empty() {
                continue;
            }
            let key = normalize(english);
            if key.contains("{}") {
                templates.push((key, russian));
            } else {
                exact.push((key, russian));
            }
        }
        Catalog { exact, templates }
    })
}

/// Translate a complete string. Unknown strings and English mode return the
/// original text, so the interface never shows a missing-translation marker.
pub fn translate(lang: &str, text: &str) -> SharedString {
    if lang != "ru" {
        return text.into();
    }
    let key = normalize(text);
    let catalog = catalog();
    if let Some((_, russian)) = catalog.exact.iter().find(|(english, _)| *english == key) {
        return (*russian).into();
    }
    // Several templates can match one string (a generic "{} · {}" and a longer
    // sentence, for example). Prefer the one with the most literal anchor text
    // so the specific translation wins regardless of catalog order.
    let mut best: Option<(usize, &'static str, Vec<&str>)> = None;
    for (pattern, russian) in &catalog.templates {
        if let Some(captures) = match_template(pattern, &key) {
            let placeholders = pattern.matches("{}").count();
            let literal_len = pattern.len().saturating_sub(placeholders * 2);
            if best
                .as_ref()
                .is_none_or(|(best_len, _, _)| literal_len > *best_len)
            {
                best = Some((literal_len, russian, captures));
            }
        }
    }
    if let Some((_, russian, captures)) = best {
        let values: Vec<String> = captures
            .iter()
            .map(|value| translate_fragment(lang, value))
            .collect();
        let refs: Vec<&str> = values.iter().map(String::as_str).collect();
        return fill(russian, &refs).into();
    }
    text.into()
}

/// Translate a value captured by a template. Values are usually counts, paths,
/// or names that must stay as they are. A captured fragment that is itself a
/// known label (a skip reason, a status word, or a category title) is
/// translated, including comma-separated lists and "3 read-only" pairs.
fn translate_fragment(lang: &str, text: &str) -> String {
    if lang != "ru" {
        return text.to_string();
    }
    // Captured paths and file names are data, not interface prose. Translating
    // a comma or the word "and" inside them would corrupt what is on disk.
    if text.contains('\\') || text.contains('/') || text.contains(':') {
        return text.to_string();
    }
    let key = normalize(text);
    let catalog = catalog();
    if let Some((_, russian)) = catalog.exact.iter().find(|(english, _)| *english == key) {
        return (*russian).to_string();
    }
    if text.contains(", ") {
        let parts: Vec<String> = text
            .split(", ")
            .map(|part| translate_fragment(lang, part))
            .collect();
        return parts.join(", ");
    }
    if text.contains(" and ") {
        let parts: Vec<String> = text
            .split(" and ")
            .map(|part| translate_fragment(lang, part))
            .collect();
        if parts.len() > 1 {
            return parts.join(" и ");
        }
    }
    if let Some((count, label)) = key.split_once(' ')
        && !count.is_empty()
        && count.chars().all(|ch| ch.is_ascii_digit() || ch == ',')
    {
        if let Some((_, russian)) = catalog
            .exact
            .iter()
            .find(|(english, _)| *english == normalize(label))
        {
            return format!("{count} {russian}");
        }
        // Counts such as "2 profiles" or "12 files" match a numeric
        // template even though the noun is not an exact catalog key.
        for (pattern, russian) in &catalog.templates {
            if pattern.matches("{}").count() != 1 {
                continue;
            }
            if let Some(captures) = match_template(pattern, &key)
                && let Some(value) = captures.first()
                && !value.is_empty()
                && value.chars().all(|ch| ch.is_ascii_digit() || ch == ',')
            {
                return fill(russian, &[*value]);
            }
        }
    }
    text.to_string()
}

/// Replace each `{}` in `template` with the next value, in order.
fn fill(template: &str, values: &[&str]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    let mut index = 0;
    while let Some(position) = rest.find("{}") {
        out.push_str(&rest[..position]);
        if let Some(value) = values.get(index) {
            out.push_str(value);
        } else {
            out.push_str("{}");
        }
        rest = &rest[position + 2..];
        index += 1;
    }
    out.push_str(rest);
    out
}

/// Match an already-formatted string against a `{}` template, returning the
/// captured values. The literals around the placeholders anchor the match.
fn match_template<'a>(pattern: &str, text: &'a str) -> Option<Vec<&'a str>> {
    let parts: Vec<&str> = pattern.split("{}").collect();
    let captures = parts.len().checked_sub(1)?;
    if captures == 0 {
        return (pattern == text).then(Vec::new);
    }
    let first = parts[0];
    let last = parts[captures];
    if text.len() < first.len() + last.len() {
        return None;
    }
    if !text.starts_with(first) || !text.ends_with(last) {
        return None;
    }
    let mut rest = &text[first.len()..text.len() - last.len()];
    let mut values = Vec::with_capacity(captures);
    for part in parts.iter().take(captures).skip(1) {
        let position = rest.find(part)?;
        values.push(&rest[..position]);
        rest = &rest[position + part.len()..];
    }
    values.push(rest);
    Some(values)
}

/// Normalize punctuation that Windows and the UI may render differently.
/// It keeps matching stable across curly quotes, typographic dashes, and
/// repeated whitespace without changing the meaning of a string.
fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last_space = false;
    for ch in text.chars() {
        let mapped = match ch {
            '\u{2018}' | '\u{2019}' | '\u{2032}' => '\'',
            '\u{201C}' | '\u{201D}' | '\u{2033}' => '"',
            '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2013}' | '\u{2014}' | '\u{2212}' => '-',
            '\u{00A0}' | '\u{202F}' => ' ',
            other => other,
        };
        if mapped == ' ' {
            if last_space {
                continue;
            }
            last_space = true;
        } else {
            last_space = false;
        }
        out.push(mapped);
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_mode_returns_the_source() {
        assert_eq!(translate("en", "Settings"), "Settings");
        assert_eq!(
            translate("ru", "This string is not in the catalog"),
            "This string is not in the catalog"
        );
    }

    #[test]
    fn known_strings_are_translated() {
        let translated = translate("ru", "Settings");
        assert_ne!(translated, "Settings");
        assert!(!translated.is_empty());
    }

    #[test]
    fn templates_reverse_match_formatted_values() {
        let translated = translate("ru", "Showing 8 of 1,260 files in this preview:");
        assert_ne!(translated, "Showing 8 of 1,260 files in this preview:");
        assert!(translated.contains('8'));
        assert!(translated.contains("1,260"));
    }

    #[test]
    fn direct_templates_fill_values_in_order() {
        let translated = translate(
            "ru",
            "This permanently removes 1,260 files (617 MB). Files are not moved to the Recycle Bin.",
        );
        assert_ne!(
            translated,
            "This permanently removes 1,260 files (617 MB). Files are not moved to the Recycle Bin."
        );
        assert!(translated.contains("1,260"));
        assert!(translated.contains("617 MB"));
    }

    #[test]
    fn fill_leaves_extra_placeholders_when_values_are_missing() {
        assert_eq!(fill("a {} b {} c", &["1"]), "a 1 b {} c");
    }

    #[test]
    fn match_template_rejects_a_different_shape() {
        assert!(match_template("Files: {} of {}", "Files: 3 of 4").is_some());
        assert!(match_template("Files: {} of {}", "Files: 3").is_none());
        assert!(match_template("Files: {} of {}", "Other: 3 of 4").is_none());
    }

    #[test]
    fn punctuation_is_normalized() {
        assert_eq!(normalize("A \u{2014} B"), "A - B");
        assert_eq!(normalize("one  two"), "one two");
        assert_eq!(normalize("\u{201C}quoted\u{201D}"), "\"quoted\"");
    }

    #[test]
    fn captured_reasons_are_translated_inside_a_template() {
        let translated = translate(
            "ru",
            "Cleanup skipped 3 items: 1 read-only, 2 in use by another app.",
        );
        assert!(translated.contains("Очистка"));
        assert!(translated.contains("только для чтения"));
        assert!(translated.contains("используется другим приложением"));
        assert!(!translated.contains("read-only"));
    }

    #[test]
    fn captured_joined_names_translate_the_conjunction() {
        let translated = translate("ru", "Chrome and Firefox is running. Nothing was removed.");
        assert!(translated.contains("Chrome и Firefox"));
        assert!(!translated.contains(" and "));
    }

    #[test]
    fn captured_paths_are_never_rewritten() {
        let path = r"C:\Rock and Roll, Inc\Temp";
        assert_eq!(translate_fragment("ru", path), path);
    }

    #[test]
    fn specific_templates_beat_generic_ones() {
        let translated = translate(
            "ru",
            "3 of 4 categories selected · the preview measures current files live",
        );
        assert!(translated.contains("Выбрано 3 из 4 категорий"));
        assert!(translated.contains("предпросмотр измеряет текущие файлы вживую"));
    }

    #[test]
    fn captured_counts_use_numeric_templates() {
        assert_eq!(translate_fragment("ru", "2 profiles"), "2 профилей");
        assert_eq!(translate_fragment("ru", "12 files"), "12 файлов");
        assert_eq!(translate_fragment("ru", "1 browser"), "1 браузер");
    }
}
