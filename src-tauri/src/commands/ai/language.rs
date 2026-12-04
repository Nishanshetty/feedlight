//! The language the digest answers in: which ones the app can ask for, which
//! one a finished text is actually in, and how the ask is phrased.
//!
//! Deliberately *not* a model-capability table. Asking for a language is
//! something nearly every instruction-tuned model does, and the models that
//! ignore the ask fail per request rather than per language, which no static
//! list could predict. So the app never claims to know what a model can do: it
//! asks in a language it can also name and verify, then looks at the answer
//! (`language_of`) and lets the Digest report a refusal instead of switching
//! languages without a word.
//!
//! A language is offered only when both halves are there: markers to recognize
//! it in a few sentences, and a name to ask for. Small models follow "write in
//! German" far more often than "write in `de`", which is why a language the app
//! cannot name is not offered at all rather than guessed at.

use serde::Serialize;

/// Languages the digest can be asked for. Every one is a language the app can
/// also recognize afterwards, so an explicit choice is always checkable.
pub struct Language {
    pub code: &'static str,
    /// English name: what the prompt asks for.
    pub name: &'static str,
    /// The name in the language itself, in the prompt next to the English one.
    /// A model that shrugs at "German" still knows "Deutsch".
    pub native: &'static str,
    /// Words that belong to this language and to no other in the list, so a
    /// hit means something. Single letters and words two languages share are
    /// left out on purpose: they are exactly what makes a short snippet look
    /// like the wrong language.
    pub markers: &'static [&'static str],
    /// Set for languages decided by their script rather than by word lists.
    pub script: Option<Script>,
}

/// A writing system that identifies a language on its own.
pub enum Script {
    /// Han without kana: Chinese.
    Han,
    /// Hiragana or katakana present: Japanese.
    Kana,
    Hangul,
    Greek,
}

impl Script {
    fn covers(&self, c: char) -> bool {
        match self {
            Script::Han => matches!(c, '\u{4E00}'..='\u{9FFF}'),
            Script::Kana => matches!(c, '\u{3040}'..='\u{30FF}'),
            Script::Hangul => matches!(c, '\u{AC00}'..='\u{D7AF}'),
            Script::Greek => matches!(c, '\u{370}'..='\u{3FF}'),
        }
    }
}

const LANGUAGES: &[Language] = &[
    Language {
        code: "en",
        name: "English",
        native: "English",
        markers: &[
            "the", "and", "of", "to", "in", "is", "for", "with", "that", "was", "are", "from",
            "this", "their", "would", "which", "have",
        ],
        script: None,
    },
    Language {
        code: "de",
        name: "German",
        native: "Deutsch",
        markers: &[
            "und", "der", "die", "das", "nicht", "mit", "für", "auf", "ist", "von", "wird", "auch",
            "eine", "sich", "als", "wenn", "über", "mehr", "wurde", "zwischen",
        ],
        script: None,
    },
    Language {
        code: "fr",
        name: "French",
        native: "Français",
        markers: &[
            "le", "les", "des", "et", "dans", "pour", "qui", "avec", "une", "est", "sur", "que",
            "plus", "comme", "cette", "leur", "entre",
        ],
        script: None,
    },
    Language {
        code: "es",
        name: "Spanish",
        native: "Español",
        markers: &[
            "el", "los", "del", "por", "para", "con", "una", "como", "más", "pero", "está",
            "también", "sino", "entre",
        ],
        script: None,
    },
    Language {
        code: "it",
        name: "Italian",
        native: "Italiano",
        markers: &[
            "il", "che", "di", "per", "non", "sono", "questo", "anche", "quale", "come", "molto",
            "nella",
        ],
        script: None,
    },
    Language {
        code: "pt",
        name: "Portuguese",
        native: "Português",
        markers: &[
            "não", "é", "uma", "como", "mais", "seu", "sua", "esse", "quando", "também", "muito",
            "entre",
        ],
        script: None,
    },
    Language {
        code: "nl",
        name: "Dutch",
        native: "Nederlands",
        markers: &[
            "het", "een", "van", "op", "met", "voor", "dat", "niet", "aan", "wordt", "ook", "zich",
            "tussen", "elke",
        ],
        script: None,
    },
    Language {
        code: "sv",
        name: "Swedish",
        native: "Svenska",
        markers: &[
            "och", "att", "det", "som", "är", "av", "till", "inte", "mellan", "varje", "kan", "ska",
        ],
        script: None,
    },
    Language {
        code: "da",
        name: "Danish",
        native: "Dansk",
        markers: &[
            "og", "at", "der", "ikke", "også", "mellem", "når", "hver", "kan", "skal", "gennem",
        ],
        script: None,
    },
    Language {
        code: "pl",
        name: "Polish",
        native: "Polski",
        markers: &[
            "nie", "że", "jest", "dla", "jak", "się", "między", "każdy", "jako", "kiedy", "swoje",
            "bardzo",
        ],
        script: None,
    },
    Language {
        code: "tr",
        name: "Turkish",
        native: "Türkçe",
        markers: &[
            "için",
            "ile",
            "olarak",
            "daha",
            "çok",
            "nasıl",
            "arasında",
            "her",
            "gibi",
            "olduğunu",
        ],
        script: None,
    },
    Language {
        code: "ru",
        name: "Russian",
        native: "Русский",
        // Decided by words, not by Cyrillic: Ukrainian and Bulgarian are written
        // in the same script and would be answered in the wrong language.
        markers: &[
            "что",
            "для",
            "как",
            "это",
            "между",
            "когда",
            "своей",
            "очень",
            "который",
            "если",
        ],
        script: None,
    },
    Language {
        code: "zh",
        name: "Chinese",
        native: "中文",
        markers: &[],
        script: Some(Script::Han),
    },
    Language {
        code: "ja",
        name: "Japanese",
        native: "日本語",
        markers: &[],
        script: Some(Script::Kana),
    },
    Language {
        code: "ko",
        name: "Korean",
        native: "한국어",
        markers: &[],
        script: Some(Script::Hangul),
    },
    Language {
        code: "el",
        name: "Greek",
        native: "Ελληνικά",
        markers: &[],
        script: Some(Script::Greek),
    },
];

/// The Settings value that means "in the language the articles are in".
pub const AUTO: &str = "auto";

/// Below this many letters a snippet is a headline, not evidence.
const MIN_LETTERS: usize = 4;
/// A script must carry this share of the letters to decide on its own.
const MIN_SCRIPT_PERCENT: usize = 20;
/// A word match needs this many hits before it names a language.
const MIN_MARKER_HITS: usize = 2;

/// One entry of the picker in Settings: a code and the name the prompt uses.
#[derive(Serialize)]
pub struct LanguageInfo {
    pub code: &'static str,
    pub name: &'static str,
}

/// What the Settings picker offers, alphabetical by English name.
pub fn offered() -> Vec<LanguageInfo> {
    let mut list: Vec<LanguageInfo> = LANGUAGES
        .iter()
        .map(|l| LanguageInfo {
            code: l.code,
            name: l.name,
        })
        .collect();
    list.sort_by(|a, b| a.name.cmp(b.name));
    list
}

/// `de-AT` and `DE` both mean `de`. Settings store what the browser reports,
/// which is a region tag more often than a bare code.
pub fn base_code(tag: &str) -> String {
    tag.trim()
        .to_lowercase()
        .split(['-', '_'])
        .next()
        .unwrap_or("")
        .to_string()
}

pub fn find(tag: &str) -> Option<&'static Language> {
    let base = base_code(tag);
    LANGUAGES.iter().find(|l| l.code == base)
}

/// The language to ask for, from what the reader chose and what the articles
/// are in. `None` means ask for nothing: the model then follows the articles,
/// which is better than naming a language the app cannot verify.
///
/// A chosen code that is not in `LANGUAGES` behaves like `auto` rather than
/// sending a code the model has to interpret on its own.
pub fn resolve(
    chosen: Option<&str>,
    articles: &[&str],
    app_language: Option<&str>,
) -> Option<&'static Language> {
    if let Some(code) = chosen.filter(|c| *c != AUTO) {
        if let Some(language) = find(code) {
            return Some(language);
        }
    }

    let mut counts: std::collections::HashMap<&'static str, usize> =
        std::collections::HashMap::new();
    for text in articles {
        if let Some(code) = language_of(text).map(|l| l.code) {
            *counts.entry(code).or_default() += 1;
        }
    }
    if !counts.is_empty() {
        // Most articles first, then the code, so the outcome never depends on
        // hash order.
        let mut ranked: Vec<(&'static str, usize)> = counts.into_iter().collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let top = ranked[0].1;
        let tied = &ranked[..ranked.iter().take_while(|(_, count)| *count == top).count()];
        // Half the window English and half German is ordinary here, and then
        // the reader's own language is a better tie-break than either half.
        let own = app_language.map(base_code);
        let mut chosen = ranked[0].0;
        for (code, _) in tied.iter() {
            if own.as_deref() == Some(*code) {
                chosen = *code;
                break;
            }
        }
        return find(chosen);
    }

    // Nothing recognizable in the articles: the reader's own language, if the
    // app knows it.
    app_language.and_then(find)
}

/// Which language this text is in, or `None` when it is too short or too mixed
/// to say. A tie is answered as unknown on purpose: a digest window of several
/// languages is the normal case here, not an edge case.
pub fn language_of(text: &str) -> Option<&'static Language> {
    let letters: Vec<char> = text.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.len() < MIN_LETTERS {
        return None;
    }

    // Kana anywhere in the text means Japanese, which is decided before Han
    // because Japanese is written mostly in Han as well.
    let kana = letters.iter().filter(|c| Script::Kana.covers(**c)).count();
    for language in LANGUAGES {
        let Some(script) = language.script.as_ref() else {
            continue;
        };
        if matches!(script, Script::Han) && kana > 0 {
            continue;
        }
        let hits = letters.iter().filter(|c| script.covers(**c)).count();
        if hits * 100 >= letters.len() * MIN_SCRIPT_PERCENT {
            return Some(language);
        }
    }

    let mut hits: std::collections::HashMap<&'static str, usize> = std::collections::HashMap::new();
    for word in words(text) {
        for language in LANGUAGES.iter().filter(|l| !l.markers.is_empty()) {
            if language.markers.contains(&word.as_str()) {
                *hits.entry(language.code).or_default() += 1;
            }
        }
    }

    let mut ranked: Vec<(&'static str, usize)> = hits.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let (code, best) = ranked.first().copied()?;
    let runner_up = ranked.get(1).map(|(_, count)| *count).unwrap_or(0);
    if best < MIN_MARKER_HITS || best == runner_up {
        return None;
    }
    find(code)
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// The line that asks for the language. Placed where `digest_prompt` decides:
/// with the other rules at first ask, after the articles on the retry, because
/// a small model weighs what it reads last most.
pub fn instruction(language: &Language) -> String {
    format!(
        "Write every highlight in {} ({}). Do not answer in another language.\n",
        language.name, language.native
    )
}

/// `true` when the answer is in the asked-for language, or when the app cannot
/// tell — then the reader is not warned about a mismatch nobody saw.
pub fn answer_matches(language: &Language, answer: &str) -> bool {
    match language_of(answer) {
        Some(answered) => answered.code == language.code,
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_offered_language_can_be_recognized_and_named() {
        for language in LANGUAGES {
            assert!(!language.name.is_empty(), "{} has no name", language.code);
            assert!(
                language.script.is_some() || !language.markers.is_empty(),
                "{} can neither be detected by script nor by word list",
                language.code
            );
        }
    }

    #[test]
    fn region_tags_resolve_to_their_language() {
        assert_eq!(find("de-AT").map(|l| l.code), Some("de"));
        assert_eq!(find("EN").map(|l| l.code), Some("en"));
        assert_eq!(find("  pt_BR  ").map(|l| l.code), Some("pt"));
        assert_eq!(find("klingonisch").map(|l| l.code), None);
    }

    #[test]
    fn a_german_snippet_is_recognized_as_german() {
        let text = "Die Bundesregierung hat am Dienstag einen neuen Beschluss gefasst, \
                    und die Opposition kritisiert ihn als unzureichend.";
        assert_eq!(language_of(text).map(|l| l.code), Some("de"));
    }

    #[test]
    fn an_english_snippet_is_recognized_as_english() {
        let text = "The council approved the budget on Tuesday, and the measure is \
                    expected to cut fares from next spring.";
        assert_eq!(language_of(text).map(|l| l.code), Some("en"));
    }

    #[test]
    fn english_words_inside_a_german_article_do_not_win() {
        // The kind of snippet this app really gets: German text, English product
        // names and a loanword or two.
        let text = "Das neue iPhone 17 bringt ein Update für die Kamera, und mehrere \
                    Tester berichten von Verbesserungen in der Software.";
        assert_eq!(language_of(text).map(|l| l.code), Some("de"));
    }

    #[test]
    fn a_single_marker_hit_is_not_called_a_language() {
        // "und" could be a name, a headline, or part of a product.
        assert_eq!(language_of("Und tschüss").map(|l| l.code), None);
    }

    #[test]
    fn two_languages_with_equal_evidence_are_left_open() {
        let text = "Und das Ergebnis ist da. The rate and the price rose again.";
        assert_eq!(language_of(text).map(|l| l.code), None);
    }

    #[test]
    fn a_headline_is_too_short_to_decide() {
        assert_eq!(language_of("Hi").map(|l| l.code), None);
        assert_eq!(language_of("").map(|l| l.code), None);
    }

    #[test]
    fn japanese_wins_over_chinese_when_kana_is_present() {
        let text = "東京の会社は新しい計画を発表した、と地元メディアが報じた。";
        assert_eq!(language_of(text).map(|l| l.code), Some("ja"));
    }

    #[test]
    fn han_without_kana_is_chinese() {
        let text = "市政府宣布新的预算，并计划在明年增加公共交通投入。";
        assert_eq!(language_of(text).map(|l| l.code), Some("zh"));
    }

    #[test]
    fn cyrillic_words_decide_russian_but_the_script_alone_does_not() {
        let text = "Это новый закон, который будет действовать между регионами.";
        assert_eq!(language_of(text).map(|l| l.code), Some("ru"));
        // Cyrillic letters alone would also match Ukrainian or Bulgarian, so
        // the app stays quiet instead of naming the wrong language.
        assert_eq!(
            language_of("це новий закон між регіонами").map(|l| l.code),
            None
        );
    }

    #[test]
    fn a_short_bullet_list_is_read_as_its_own_language() {
        // The shape a finished digest really has: 4-6 short sentences.
        let german = "- Die Bundesregierung einigte sich auf ein gemeinsames Budget.\n\
                      - In München steigen die Mieten deutlich.";
        let english = "- The council approved a new budget after a long debate.\n\
                       - Rents in Munich kept rising through the spring.";
        assert_eq!(language_of(german).map(|l| l.code), Some("de"));
        assert_eq!(language_of(english).map(|l| l.code), Some("en"));
    }

    #[test]
    fn the_majority_of_the_articles_decides_in_auto_mode() {
        let articles = [
            "Die Regierung hat den Beschluss gefasst, und die Kritik fällt deutlich aus.",
            "Das Wetter bleibt kalt, und der Süden erwartet Schnee für das Wochenende.",
            "The council approved the budget on Tuesday and the measure cuts fares.",
        ];
        assert_eq!(
            resolve(Some(AUTO), &articles, Some("en")).map(|l| l.code),
            Some("de")
        );
    }

    #[test]
    fn an_explicit_choice_beats_the_articles() {
        let articles = [
            "Die Regierung hat den Beschluss gefasst, und die Kritik fällt deutlich aus.",
            "Das Wetter bleibt kalt, und der Süden erwartet Schnee für das Wochenende.",
        ];
        assert_eq!(
            resolve(Some("en"), &articles, Some("de")).map(|l| l.code),
            Some("en")
        );
    }

    #[test]
    fn an_unrecognized_choice_falls_back_to_the_articles_instead_of_guessing() {
        let articles = ["Die Regierung hat den Beschluss gefasst, und die Kritik fällt deutlich."];
        assert_eq!(
            resolve(Some("th"), &articles, Some("en")).map(|l| l.code),
            Some("de")
        );
    }

    #[test]
    fn auto_uses_the_reader_language_when_the_articles_say_nothing() {
        let articles = ["UNSAFE 404", "…"];
        assert_eq!(
            resolve(Some(AUTO), &articles, Some("nl")).map(|l| l.code),
            Some("nl")
        );
        // A reader language the app does not know is not asked for either.
        assert_eq!(
            resolve(Some(AUTO), &articles, Some("vi")).map(|l| l.code),
            None
        );
    }

    #[test]
    fn the_instruction_names_the_language_twice() {
        let ask = instruction(find("de").unwrap());
        assert!(ask.contains("German"));
        assert!(ask.contains("Deutsch"));
    }

    #[test]
    fn an_answer_the_app_cannot_read_is_not_reported_as_a_refusal() {
        assert!(answer_matches(
            find("de").unwrap(),
            "- Ein Punkt auf der Agenda."
        ));
        assert!(!answer_matches(
            find("de").unwrap(),
            "- The rate rose again and the price fell."
        ));
        assert!(answer_matches(find("de").unwrap(), "- "));
    }
}
