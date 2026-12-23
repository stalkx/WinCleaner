//! Runtime translation for the live interface.
//!
//! Static English keys live in the React frontend and in the Tauri adapter's
//! display strings; the catalogs in `translations/ru.txt` and
//! `translations/uk.txt` map them to Russian and Ukrainian. Entries that
//! contain `{}` are templates. Rust-formatted strings are translated by
//! reverse-matching the literals around each placeholder.
//!
//! The audit journal and generated reports are deliberately not translated:
//! they are records of what happened, kept in the language they were written.

use std::collections::BTreeMap;
use std::sync::OnceLock;

const RU_CATALOG: &str = include_str!("../translations/ru.txt");
const UK_CATALOG: &str = include_str!("../translations/uk.txt");

struct Catalog {
    exact: Vec<(String, String)>,
    templates: Vec<(String, String)>,
}

fn catalog(lang: &str) -> Option<&'static Catalog> {
    static RU: OnceLock<Catalog> = OnceLock::new();
    static UK: OnceLock<Catalog> = OnceLock::new();
    match lang {
        "ru" => Some(RU.get_or_init(|| parse_catalog(RU_CATALOG))),
        "uk" => Some(UK.get_or_init(|| parse_catalog(UK_CATALOG))),
        _ => None,
    }
}

fn parse_catalog(source: &str) -> Catalog {
    let mut exact = Vec::new();
    let mut templates = Vec::new();
    for line in source.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((english, translated)) = line.split_once("|||") else {
            continue;
        };
        let english = positional_placeholders(english.trim());
        let translated = positional_placeholders(translated.trim());
        if english.is_empty() {
            continue;
        }
        let key = normalize(&english);
        if key.contains("{}") {
            templates.push((key, translated));
        } else {
            exact.push((key, translated));
        }
    }
    Catalog { exact, templates }
}

/// Catalog entries may use named placeholders (`{name}`, `{error}`) for
/// readability. The reverse matcher works positionally, so every named
/// placeholder is normalized to `{}` before matching or filling.
fn positional_placeholders(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('}') {
            let name = &after[..end];
            if !name.is_empty()
                && name
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
            {
                out.push_str("{}");
                rest = &after[end + 1..];
                continue;
            }
        }
        out.push('{');
        rest = after;
    }
    out.push_str(rest);
    out
}

/// True when the whole string is a filesystem path rather than interface prose.
fn looks_like_path(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.starts_with("\\\\") || trimmed.starts_with("//") {
        return true;
    }
    let bytes = trimmed.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
}

/// Translate a complete string. Unknown strings and English mode return the
/// original text, so the interface never shows a missing-translation marker.
pub fn translate(lang: &str, text: &str) -> String {
    let Some(data) = catalog(lang) else {
        return text.to_string();
    };
    let key = normalize(text);
    if let Some((_, translated)) = data.exact.iter().find(|(english, _)| *english == key) {
        return fix_plurals(lang, translated);
    }
    // A filesystem path is data, not interface text. Skip template matching so
    // a path that happens to end in a known word is returned unchanged.
    if looks_like_path(text) {
        return text.to_string();
    }
    // Several templates can match one string (a generic "{} · {}" and a longer
    // sentence, for example). Prefer the one with the most literal anchor text
    // so the specific translation wins regardless of catalog order.
    let mut best: Option<(usize, &str, Vec<&str>)> = None;
    for (pattern, translated) in &data.templates {
        if let Some(captures) = match_template(pattern, &key) {
            let placeholders = pattern.matches("{}").count();
            let literal_len = pattern.len().saturating_sub(placeholders * 2);
            if best
                .as_ref()
                .is_none_or(|(best_len, _, _)| literal_len > *best_len)
            {
                best = Some((literal_len, translated, captures));
            }
        }
    }
    if let Some((_, translated, captures)) = best {
        let values: Vec<String> = captures
            .iter()
            .map(|value| translate_fragment(lang, value))
            .collect();
        let refs: Vec<&str> = values.iter().map(String::as_str).collect();
        return fix_plurals(lang, &fill(translated, &refs));
    }
    text.to_string()
}

/// All exact interface labels for one language as an `English -> translated`
/// map for frontends that translate static labels themselves. Formatted
/// strings still go through [`translate`] on the Rust side.
pub fn exact_dictionary(lang: &str) -> BTreeMap<String, String> {
    let Some(data) = catalog(lang) else {
        return BTreeMap::new();
    };
    data.exact
        .iter()
        .map(|(english, translated)| (english.clone(), fix_plurals(lang, translated)))
        .collect()
}

/// Every supported non-English frontend dictionary, keyed by locale code.
pub fn dictionaries() -> BTreeMap<String, BTreeMap<String, String>> {
    ["ru", "uk"]
        .into_iter()
        .map(|lang| (lang.to_string(), exact_dictionary(lang)))
        .collect()
}

/// One noun that appears after a count in the Russian or Ukrainian catalog.
///
/// The catalog stores the genitive plural (the form used from five upward).
/// Counts from one to four need a different ending, and a count inside a
/// prepositional phrase ("в 2 браузерах", "у 2 браузерах") needs the locative
/// form. The translation templates cannot express that on their own, so the
/// finished sentence is adjusted here.
struct PluralNoun {
    one: &'static str,
    few: &'static str,
    many: &'static str,
    gen_one: &'static str,
    prep_one: &'static str,
    prep_many: &'static str,
}

const fn russian(
    one: &'static str,
    few: &'static str,
    many: &'static str,
    prep_one: &'static str,
    prep_many: &'static str,
) -> PluralNoun {
    PluralNoun {
        one,
        few,
        many,
        gen_one: many,
        prep_one,
        prep_many,
    }
}

impl PluralNoun {
    fn form(&self, lang: &str, count: u64, previous: Option<&str>) -> &'static str {
        let last_two = count % 100;
        let last = count % 10;
        let is_one = last == 1 && last_two != 11;
        let is_few = (2..=4).contains(&last) && !(12..=14).contains(&last_two);
        if lang == "uk" {
            // Ukrainian genitive contexts keep the genitive plural stored in
            // the catalog, except for one item which takes the singular:
            // "3 з 4 категорій", "з 1 категорії".
            if matches!(
                previous,
                Some("з" | "із" | "від" | "до" | "близько" | "більше" | "менше" | "понад")
            ) {
                return if is_one { self.gen_one } else { self.many };
            }
            // Ukrainian locative contexts: "у 2 браузерах", "на 3 дисках".
            if matches!(previous, Some("в" | "у" | "на")) {
                return if is_one {
                    self.prep_one
                } else {
                    self.prep_many
                };
            }
        } else {
            // Russian genitive contexts keep the plural stored in the catalog:
            // "3 из 4 категорий", "до 5 файлов".
            if matches!(
                previous,
                Some("из" | "от" | "до" | "около" | "более" | "менее" | "свыше")
            ) {
                return self.many;
            }
            // Russian prepositional contexts need the locative form:
            // "в 2 браузерах", "на 3 дисках".
            if matches!(previous, Some("в" | "во" | "на")) {
                return if is_one {
                    self.prep_one
                } else {
                    self.prep_many
                };
            }
        }
        if is_one {
            self.one
        } else if is_few {
            self.few
        } else {
            self.many
        }
    }
}

fn plural_noun(lang: &str, base: &str) -> Option<PluralNoun> {
    if lang == "uk" {
        ukrainian_plural_noun(base)
    } else {
        russian_plural_noun(base)
    }
}

fn russian_plural_noun(base: &str) -> Option<PluralNoun> {
    let noun = match base {
        "профилей" => russian("профиль", "профиля", "профилей", "профиле", "профилях"),
        "браузеров" => {
            russian("браузер", "браузера", "браузеров", "браузере", "браузерах")
        }
        "файлов" => russian("файл", "файла", "файлов", "файле", "файлах"),
        "папок" => russian("папка", "папки", "папок", "папке", "папках"),
        "записей" => russian("запись", "записи", "записей", "записи", "записях"),
        "элементов" => {
            russian("элемент", "элемента", "элементов", "элементе", "элементах")
        }
        "категорий" => russian(
            "категория",
            "категории",
            "категорий",
            "категории",
            "категориях",
        ),
        "приложений" => russian(
            "приложение",
            "приложения",
            "приложений",
            "приложении",
            "приложениях",
        ),
        "операций" => russian("операция", "операции", "операций", "операции", "операциях"),
        "сканирований" => russian(
            "сканирование",
            "сканирования",
            "сканирований",
            "сканировании",
            "сканированиях",
        ),
        "отчётов" => russian("отчёт", "отчёта", "отчётов", "отчёте", "отчётах"),
        "минут" => russian("минута", "минуты", "минут", "минуте", "минутах"),
        "секунд" => russian("секунда", "секунды", "секунд", "секунде", "секундах"),
        "байт" => russian("байт", "байта", "байт", "байте", "байтах"),
        _ => return None,
    };
    Some(noun)
}

fn ukrainian_plural_noun(base: &str) -> Option<PluralNoun> {
    let noun = match base {
        "файлів" => PluralNoun {
            one: "файл",
            few: "файли",
            many: "файлів",
            gen_one: "файлу",
            prep_one: "файлі",
            prep_many: "файлах",
        },
        "папок" => PluralNoun {
            one: "папка",
            few: "папки",
            many: "папок",
            gen_one: "папки",
            prep_one: "папці",
            prep_many: "папках",
        },
        "профілів" => PluralNoun {
            one: "профіль",
            few: "профілі",
            many: "профілів",
            gen_one: "профілю",
            prep_one: "профілі",
            prep_many: "профілях",
        },
        "браузерів" => PluralNoun {
            one: "браузер",
            few: "браузери",
            many: "браузерів",
            gen_one: "браузера",
            prep_one: "браузері",
            prep_many: "браузерах",
        },
        "категорій" => PluralNoun {
            one: "категорія",
            few: "категорії",
            many: "категорій",
            gen_one: "категорії",
            prep_one: "категорії",
            prep_many: "категоріях",
        },
        "записів" => PluralNoun {
            one: "запис",
            few: "записи",
            many: "записів",
            gen_one: "запису",
            prep_one: "записі",
            prep_many: "записах",
        },
        "кандидатів" => PluralNoun {
            one: "кандидат",
            few: "кандидати",
            many: "кандидатів",
            gen_one: "кандидата",
            prep_one: "кандидаті",
            prep_many: "кандидатах",
        },
        "елементів" => PluralNoun {
            one: "елемент",
            few: "елементи",
            many: "елементів",
            gen_one: "елемента",
            prep_one: "елементі",
            prep_many: "елементах",
        },
        "додатків" => PluralNoun {
            one: "додаток",
            few: "додатки",
            many: "додатків",
            gen_one: "додатка",
            prep_one: "додатку",
            prep_many: "додатках",
        },
        _ => return None,
    };
    Some(noun)
}

/// Adjust the noun after a count so the sentence reads naturally. Only known
/// interface nouns are touched, and only when they directly follow a number,
/// so paths, file names, and user data are never rewritten.
fn fix_plurals(lang: &str, text: &str) -> String {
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
        let Some(noun) = plural_noun(lang, base) else {
            continue;
        };
        let count = parse_count(&words[index]);
        let previous = previous_word(&words, index);
        let form = noun.form(lang, count, previous.as_deref());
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

/// Product names that the interface itself joins into "A and B" lists.
const JOINABLE_NAMES: &[&str] = &[
    "Chrome",
    "Firefox",
    "Edge",
    "Google Chrome",
    "Microsoft Edge",
    "Mozilla Firefox",
    "Discord",
    "Slack",
    "Visual Studio Code",
    "Steam",
    "Epic Games Launcher",
    "Telegram Desktop",
];

/// Translate a value captured by a template. Values are usually counts, paths,
/// or names that must stay as they are. A captured fragment that is itself a
/// known label (a skip reason, a status word, or a category title) is
/// translated, including comma-separated lists and "3 read-only" pairs.
fn translate_fragment(lang: &str, text: &str) -> String {
    let Some(data) = catalog(lang) else {
        return text.to_string();
    };
    // Captured paths and file names are data, not interface prose. Translating
    // a comma or the word "and" inside them would corrupt what is on disk.
    if text.contains('\\') || text.contains('/') || text.contains(':') {
        return text.to_string();
    }
    let key = normalize(text);
    if let Some((_, translated)) = data.exact.iter().find(|(english, _)| *english == key) {
        return translated.clone();
    }
    if text.contains(", ") {
        let parts: Vec<String> = text
            .split(", ")
            .map(|part| translate_fragment(lang, part))
            .collect();
        return parts.join(", ");
    }
    if text.contains(" and ") {
        // Only join a list when every part is a known product name. Otherwise
        // a captured name such as "Command and Conquer" would be corrupted.
        let parts: Vec<&str> = text.split(" and ").collect();
        if parts.len() > 1
            && parts
                .iter()
                .all(|part| JOINABLE_NAMES.contains(&part.trim()))
        {
            let translated: Vec<String> = parts
                .iter()
                .map(|part| translate_fragment(lang, part))
                .collect();
            return translated.join(if lang == "uk" { " та " } else { " и " });
        }
    }
    if let Some((count, label)) = key.split_once(' ')
        && !count.is_empty()
        && count.chars().all(|ch| ch.is_ascii_digit() || ch == ',')
    {
        if let Some((_, translated)) = data
            .exact
            .iter()
            .find(|(english, _)| *english == normalize(label))
        {
            return format!("{count} {translated}");
        }
        // Counts such as "2 profiles" or "12 files" match a numeric
        // template even though the noun is not an exact catalog key.
        for (pattern, translated) in &data.templates {
            if pattern.matches("{}").count() != 1 {
                continue;
            }
            if let Some(captures) = match_template(pattern, &key)
                && let Some(value) = captures.first()
                && !value.is_empty()
                && value.chars().all(|ch| ch.is_ascii_digit() || ch == ',')
            {
                return fill(translated, &[*value]);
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

    #[test]
    fn named_placeholders_match_and_fill_positionally() {
        let removed = translate(
            "ru",
            "Discord was uninstalled. ClearWin verified the removal.",
        );
        assert!(removed.contains("Discord"));
        assert!(!removed.contains("was uninstalled"));
        let failed = translate(
            "ru",
            "Could not start msiexec.exe: access denied. Nothing was removed by ClearWin.",
        );
        assert!(failed.contains("msiexec.exe"));
        assert!(!failed.contains("Could not start"));
        assert!(!failed.contains("Nothing was removed"));
        let status = translate(
            "ru",
            "The uninstaller exited with status 1602. Windows may still list the application.",
        );
        assert!(status.contains("1602"));
        assert!(!status.contains("exited with status"));
    }

    #[test]
    fn templates_with_paths_still_translate() {
        let opened = translate("ru", r"Opened C:\Users\Admin\AppData\Local");
        assert!(opened.contains(r"C:\Users\Admin\AppData\Local"));
        assert!(!opened.starts_with("Opened"));
        let missing = translate(
            "ru",
            r"Folder is unavailable: C:\Users\Admin\AppData\Local\Temp",
        );
        assert!(missing.contains(r"C:\Users\Admin\AppData\Local\Temp"));
        assert!(!missing.starts_with("Folder is unavailable"));
    }

    #[test]
    fn product_names_with_and_are_not_split() {
        assert_eq!(
            translate_fragment("ru", "Command and Conquer"),
            "Command and Conquer"
        );
        assert_eq!(
            translate_fragment("ru", "Chrome and Firefox"),
            "Chrome и Firefox"
        );
    }

    #[test]
    fn path_shaped_strings_are_never_rewritten() {
        assert_eq!(
            translate("ru", r"D:\Rock and Roll\Temp"),
            r"D:\Rock and Roll\Temp"
        );
    }

    #[test]
    fn ukrainian_strings_are_translated() {
        assert_eq!(translate("uk", "Settings"), "Налаштування");
        assert_eq!(translate("uk", "Detecting…"), "Виявлення...");
        assert_eq!(
            translate("uk", "This string is not in the catalog"),
            "This string is not in the catalog"
        );
    }

    #[test]
    fn gpu_shader_cache_categories_are_translated() {
        assert_eq!(
            translate("ru", "NVIDIA shader cache"),
            "Кэш шейдеров NVIDIA"
        );
        assert_eq!(translate("ru", "AMD shader cache"), "Кэш шейдеров AMD");
        assert_eq!(translate("ru", "Intel shader cache"), "Кэш шейдеров Intel");
        assert_eq!(
            translate("uk", "NVIDIA shader cache"),
            "Кеш шейдерів NVIDIA"
        );
        assert_eq!(translate("uk", "AMD shader cache"), "Кеш шейдерів AMD");
        assert_eq!(translate("uk", "Intel shader cache"), "Кеш шейдерів Intel");
    }

    #[test]
    fn ukrainian_plurals_follow_the_count() {
        assert_eq!(translate("uk", "21 files"), "21 файл");
        assert_eq!(translate("uk", "2 profiles"), "2 профілі");
        assert_eq!(translate("uk", "5 profiles"), "5 профілів");
        assert_eq!(translate("uk", "3 cache folders"), "3 папки кешу");
        assert_eq!(
            translate("uk", "4 startup entries found"),
            "Знайдено 4 записи автозавантаження"
        );
        assert_eq!(
            translate("uk", "5 startup entries found"),
            "Знайдено 5 записів автозавантаження"
        );
        assert_eq!(translate("uk", "0 files"), "0 файлів");
        assert_eq!(translate("uk", "12 files"), "12 файлів");
    }

    #[test]
    fn ukrainian_plurals_respect_prepositions() {
        assert_eq!(
            translate("uk", "1 of 1 categories selected"),
            "Вибрано 1 з 1 категорії"
        );
        assert_eq!(
            translate(
                "uk",
                "3 of 4 categories selected · the preview measures current files live"
            ),
            "Вибрано 3 з 4 категорій · попередній перегляд вимірює поточні файли наживо"
        );
        let summary = translate(
            "uk",
            "2 profiles with cache folders across 2 browsers. Cache only: cookies, history, passwords, bookmarks, and sign-in data are never selected.",
        );
        assert!(summary.contains("2 профілі з папками кешу в 2 браузерах"));
    }

    #[test]
    fn ukrainian_product_names_use_ukrainian_conjunction() {
        assert_eq!(
            translate_fragment("uk", "Command and Conquer"),
            "Command and Conquer"
        );
        assert_eq!(
            translate_fragment("uk", "Chrome and Firefox"),
            "Chrome та Firefox"
        );
    }

    #[test]
    fn dictionaries_ship_every_supported_locale_with_matching_keys() {
        let all = dictionaries();
        assert_eq!(
            all.keys().cloned().collect::<Vec<String>>(),
            vec!["ru".to_string(), "uk".to_string()]
        );
        let russian = &all["ru"];
        let ukrainian = &all["uk"];
        assert_eq!(russian.len(), ukrainian.len());
        assert!(ukrainian.keys().all(|key| russian.contains_key(key)));
        assert_eq!(
            ukrainian.get("Settings").map(String::as_str),
            Some("Налаштування")
        );
        assert!(exact_dictionary("en").is_empty());
    }
}
