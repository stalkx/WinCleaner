//! Runtime translation for the live interface.
//!
//! Static English keys live in the React frontend and in the Tauri adapter's
//! display strings; the catalog in `translations/ru.txt` maps them to Russian.
//! Entries that contain `{}` are templates. Rust-formatted strings are
//! translated by reverse-matching the literals around each placeholder.
//!
//! The audit journal and generated reports are deliberately not translated:
//! they are records of what happened, kept in the language they were written.

use std::sync::OnceLock;

const CATALOG: &str = include_str!("../translations/ru.txt");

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
pub fn translate(lang: &str, text: &str) -> String {
    if lang != "ru" {
        return text.to_string();
    }
    let key = normalize(text);
    let catalog = catalog();
    if let Some((_, russian)) = catalog.exact.iter().find(|(english, _)| *english == key) {
        return fix_russian_plurals(russian);
    }
    // A filesystem path is data, not interface text. Skip template matching so
    // a path that happens to end in a known word is returned unchanged.
    if text.contains('\\') {
        return text.to_string();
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
        return fix_russian_plurals(&fill(russian, &refs));
    }
    text.to_string()
}

/// All exact interface labels as an `English -> Russian` map for frontends that
/// translate static labels themselves. Formatted strings still go through
/// [`translate`] on the Rust side.
pub fn exact_dictionary() -> std::collections::BTreeMap<String, String> {
    catalog()
        .exact
        .iter()
        .map(|(english, russian)| (english.clone(), fix_russian_plurals(russian)))
        .collect()
}

/// One noun that appears after a count in the Russian catalog.
///
/// The catalog stores the genitive plural (the form used from five upward).
/// Counts from one to four need a different ending, and a count inside a
/// prepositional phrase ("в 2 браузерах") needs the prepositional form. The
/// translation templates cannot express that on their own, so the finished
/// Russian sentence is adjusted here.
struct PluralNoun {
    one: &'static str,
    few: &'static str,
    many: &'static str,
    prep_one: &'static str,
    prep_many: &'static str,
}

impl PluralNoun {
    fn form(&self, count: u64, previous: Option<&str>) -> &'static str {
        // Genitive contexts keep the plural stored in the catalog:
        // "3 из 4 категорий", "до 5 файлов".
        if matches!(
            previous,
            Some("из" | "от" | "до" | "около" | "более" | "менее" | "свыше")
        ) {
            return self.many;
        }
        // Prepositional contexts need the locative form:
        // "в 2 браузерах", "на 3 дисках".
        if matches!(previous, Some("в" | "во" | "на")) {
            return if count % 10 == 1 && count % 100 != 11 {
                self.prep_one
            } else {
                self.prep_many
            };
        }
        let last_two = count % 100;
        let last = count % 10;
        if last == 1 && last_two != 11 {
            self.one
        } else if (2..=4).contains(&last) && !(12..=14).contains(&last_two) {
            self.few
        } else {
            self.many
        }
    }
}

fn plural_noun(base: &str) -> Option<PluralNoun> {
    let noun = match base {
        "профилей" => PluralNoun {
            one: "профиль",
            few: "профиля",
            many: "профилей",
            prep_one: "профиле",
            prep_many: "профилях",
        },
        "браузеров" => PluralNoun {
            one: "браузер",
            few: "браузера",
            many: "браузеров",
            prep_one: "браузере",
            prep_many: "браузерах",
        },
        "файлов" => PluralNoun {
            one: "файл",
            few: "файла",
            many: "файлов",
            prep_one: "файле",
            prep_many: "файлах",
        },
        "папок" => PluralNoun {
            one: "папка",
            few: "папки",
            many: "папок",
            prep_one: "папке",
            prep_many: "папках",
        },
        "записей" => PluralNoun {
            one: "запись",
            few: "записи",
            many: "записей",
            prep_one: "записи",
            prep_many: "записях",
        },
        "элементов" => PluralNoun {
            one: "элемент",
            few: "элемента",
            many: "элементов",
            prep_one: "элементе",
            prep_many: "элементах",
        },
        "категорий" => PluralNoun {
            one: "категория",
            few: "категории",
            many: "категорий",
            prep_one: "категории",
            prep_many: "категориях",
        },
        "приложений" => PluralNoun {
            one: "приложение",
            few: "приложения",
            many: "приложений",
            prep_one: "приложении",
            prep_many: "приложениях",
        },
        "операций" => PluralNoun {
            one: "операция",
            few: "операции",
            many: "операций",
            prep_one: "операции",
            prep_many: "операциях",
        },
        "сканирований" => PluralNoun {
            one: "сканирование",
            few: "сканирования",
            many: "сканирований",
            prep_one: "сканировании",
            prep_many: "сканированиях",
        },
        "отчётов" => PluralNoun {
            one: "отчёт",
            few: "отчёта",
            many: "отчётов",
            prep_one: "отчёте",
            prep_many: "отчётах",
        },
        "минут" => PluralNoun {
            one: "минута",
            few: "минуты",
            many: "минут",
            prep_one: "минуте",
            prep_many: "минутах",
        },
        "секунд" => PluralNoun {
            one: "секунда",
            few: "секунды",
            many: "секунд",
            prep_one: "секунде",
            prep_many: "секундах",
        },
        "байт" => PluralNoun {
            one: "байт",
            few: "байта",
            many: "байт",
            prep_one: "байте",
            prep_many: "байтах",
        },
        _ => return None,
    };
    Some(noun)
}

/// Adjust the noun after a count so the Russian reads naturally. Only known
/// interface nouns are touched, and only when they directly follow a number,
/// so paths, file names, and user data are never rewritten.
fn fix_russian_plurals(text: &str) -> String {
    let mut words: Vec<String> = text.split(' ').map(str::to_string).collect();
    let mut changed = false;
    for index in 0..words.len() {
        if !is_count(&words[index]) {
            continue;
        }
        let Some(next) = words.get(index + 1) else {
            continue;
        };
        let (base, suffix) = split_trailing_punctuation(next);
        let Some(noun) = plural_noun(base) else {
            continue;
        };
        let count = parse_count(&words[index]);
        let previous = previous_word(&words, index);
        let form = noun.form(count, previous.as_deref());
        if form != base {
            words[index + 1] = format!("{form}{suffix}");
            changed = true;
        }
    }
    if changed {
        words.join(" ")
    } else {
        text.to_string()
    }
}

fn is_count(word: &str) -> bool {
    word.chars().any(|ch| ch.is_ascii_digit())
        && word
            .chars()
            .all(|ch| ch.is_ascii_digit() || ch == ',' || ch == '.')
}

fn parse_count(word: &str) -> u64 {
    word.chars()
        .filter(char::is_ascii_digit)
        .take(18)
        .fold(0_u64, |value, ch| value * 10 + u64::from(ch as u8 - b'0'))
}

fn split_trailing_punctuation(word: &str) -> (&str, &str) {
    match word.find(|ch: char| !ch.is_alphabetic()) {
        Some(index) => (&word[..index], &word[index..]),
        None => (word, ""),
    }
}

fn previous_word(words: &[String], index: usize) -> Option<String> {
    for word in words[..index].iter().rev() {
        let trimmed = word.trim_matches(|ch: char| !ch.is_alphabetic());
        if !trimmed.is_empty() {
            return Some(trimmed.to_lowercase());
        }
    }
    None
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
        // The source uses both "..." and the single ellipsis glyph. They read
        // the same to a person, so they must match the same catalog entry.
        if ch == '\u{2026}' {
            out.push_str("...");
            last_space = false;
            continue;
        }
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
        assert_eq!(translate("ru", "2 profiles"), "2 профиля");
        assert_eq!(translate("ru", "12 files"), "12 файлов");
        assert_eq!(translate("ru", "1 browser"), "1 браузер");
    }

    #[test]
    fn russian_plurals_follow_the_count() {
        assert_eq!(
            translate("ru", "4 startup entries found"),
            "Найдено 4 записи автозагрузки"
        );
        assert_eq!(
            translate("ru", "5 startup entries found"),
            "Найдено 5 записей автозагрузки"
        );
        assert_eq!(translate("ru", "3 cache folders"), "3 папки кэша");
        assert_eq!(translate("ru", "21 files"), "21 файл");
        assert_eq!(translate("ru", "0 files"), "0 файлов");
    }

    #[test]
    fn russian_plurals_respect_prepositions() {
        // "из" and "до" keep the genitive plural form.
        assert_eq!(
            translate("ru", "3 of 4 detected applications selected - cache only"),
            "Выбрано 3 из 4 обнаруженных приложений - только кэш"
        );
        // "в" takes the prepositional plural form.
        let summary = translate(
            "ru",
            "2 profiles with cache folders across 2 browsers. Cache only: cookies, history, passwords, bookmarks, and sign-in data are never selected.",
        );
        assert!(summary.contains("2 профиля"));
        assert!(summary.contains("в 2 браузерах"));
    }

    #[test]
    fn user_data_is_not_rewritten_by_plural_fixes() {
        let path = r"C:\2 profiles\5 files";
        assert_eq!(translate("ru", path), path);
    }

    #[test]
    fn uninstall_confirmation_translates_its_values() {
        let translated = translate(
            "ru",
            "Uninstall Google Chrome? ClearWin will start the official application uninstaller mechanism. The application may close. ClearWin will verify whether Windows still lists it afterwards.",
        );
        assert!(translated.contains("Удалить Google Chrome"));
        assert!(translated.contains("установщик приложения"));
        assert!(!translated.contains("Windows still lists"));
    }

    #[test]
    fn ellipsis_matches_three_dots() {
        assert_eq!(translate("ru", "Detecting…"), "Обнаружение...");
        assert_eq!(translate("ru", "Refreshing…"), "Обновление...");
    }
}
