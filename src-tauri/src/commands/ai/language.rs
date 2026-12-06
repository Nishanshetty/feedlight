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
        // No `of`/`to`/`in`/`is`/`was`: those are also ordinary Dutch and
        // German words, so they scored English on Germanic neighbour texts.
        markers: &[
            "the", "and", "with", "that", "are", "from", "this", "their", "would", "which", "have",
        ],
        script: None,
    },
    Language {
        code: "de",
        name: "German",
        native: "Deutsch",
        // No `die`/`als`: Dutch writes both the same way, so Dutch texts used
        // to score German. `hat` stands in: Spanish and Italian write `ha`,
        // Dutch `heeft`, so it belongs to German alone here.
        markers: &[
            "und", "der", "das", "nicht", "mit", "für", "auf", "ist", "von", "wird", "auch",
            "eine", "sich", "wenn", "über", "mehr", "wurde", "zwischen", "sind", "nach", "hat",
        ],
        script: None,
    },
    Language {
        code: "fr",
        name: "French",
        native: "Français",
        // No `le`/`que`: Italian writes its plural article `le`, and `que` is
        // the most frequent word in Portuguese and Spanish, so both used to
        // score French on neighbour texts (a `que`-heavy pt digest: fr 5, pt 2).
        // No `des` either: it is the German genitive, everyday in news text.
        markers: &[
            "les", "et", "dans", "pour", "qui", "avec", "une", "est", "sur", "plus", "comme",
            "cette", "leur", "ces",
        ],
        script: None,
    },
    Language {
        code: "es",
        name: "Spanish",
        native: "Español",
        // No `por`/`para`/`con`/`como`/`entre`/`una`/`del`: Portuguese, Italian
        // and French use the same words (`del` is Italian di+il too), so they
        // scored Spanish on neighbour texts.
        markers: &[
            "el", "los", "más", "pero", "está", "también", "sino", "así", "están", "muy",
        ],
        script: None,
    },
    Language {
        code: "it",
        name: "Italian",
        native: "Italiano",
        // No `il`: French writes `il` too ("he"), so Italian texts used to
        // score French.
        markers: &[
            "che", "di", "per", "non", "sono", "questo", "anche", "quale", "come", "molto",
            "nella", "però", "già", "degli", "della", "gli", "dopo", "delle",
        ],
        script: None,
    },
    Language {
        code: "pt",
        name: "Portuguese",
        native: "Português",
        // No `como`/`entre`: Spanish and French use the same words. No `sua`:
        // Italian writes it too ("la sua riforma") and it used to score an
        // Italian digest as Portuguese. No `mais`: French writes it too.
        markers: &[
            "não", "é", "uma", "seu", "esse", "quando", "também", "muito", "você", "são", "estão",
            "isso", "essa", "então", "porque",
        ],
        script: None,
    },
    Language {
        code: "nl",
        name: "Dutch",
        native: "Nederlands",
        markers: &[
            "het", "een", "van", "op", "met", "voor", "dat", "niet", "aan", "wordt", "ook", "zich",
            "tussen", "elke", "zijn", "heeft", "geen",
        ],
        script: None,
    },
    Language {
        code: "sv",
        name: "Swedish",
        native: "Svenska",
        // No `det`/`som`/`mellan`/`kan`: Danish writes them the same way.
        markers: &[
            "och", "att", "är", "av", "till", "inte", "varje", "sina", "också", "ska",
        ],
        script: None,
    },
    Language {
        code: "da",
        name: "Danish",
        native: "Dansk",
        // No `der`/`mellan`/`kan`/`at`: German writes `der`, Swedish writes the
        // other two the same way, and `at` is an everyday English word.
        markers: &[
            "og", "ikke", "også", "når", "hver", "skal", "gennem", "ved", "af", "bliver",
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
/// The winner needs this many more hits than the runner-up. Rejecting only
/// exact ties let a lead of one over a close neighbour pass, which is how a
/// Portuguese text used to come back as Spanish.
const MIN_MARGIN: usize = 2;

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

/// Which language this text is in, or `None` when it is too short, too mixed or
/// too close a call to say. A tie *and* a narrow lead over the runner-up are
/// answered as unknown on purpose: a digest window of several languages is the
/// normal case here, not an edge case, and a wrong confident answer is worse
/// than silence.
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

    let mut ranked: Vec<(&'static str, usize)> = marker_hits(text).into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let (code, best) = ranked.first().copied()?;
    let runner_up = ranked.get(1).map(|(_, count)| *count).unwrap_or(0);
    if best < MIN_MARKER_HITS || best - runner_up < MIN_MARGIN {
        return None;
    }
    find(code)
}

/// Per-language marker hits over `text`: the evidence `language_of` weighs.
/// Shared with the tests so they guard the real counting, not a copy of it.
fn marker_hits(text: &str) -> std::collections::HashMap<&'static str, usize> {
    let mut hits: std::collections::HashMap<&'static str, usize> = std::collections::HashMap::new();
    for word in words(text) {
        for language in LANGUAGES.iter().filter(|l| !l.markers.is_empty()) {
            if language.markers.contains(&word.as_str()) {
                *hits.entry(language.code).or_default() += 1;
            }
        }
    }
    hits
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
    fn an_italian_digest_built_on_sua_is_not_called_portuguese() {
        // The review's example: `sua` is everyday Italian ("la sua riforma")
        // and used to score Portuguese four times on this text. pt's é (acute)
        // is a different character than it's è (grave), so without `sua` no
        // language has evidence — "no language decided" is the safe answer.
        let text = "- Il premier ha difeso la sua riforma, ma la sua maggioranza è divisa.\n\
                    - La Juventus perde la sua imbattibilità.\n\
                    - Il sindaco presenta la sua giunta.";
        assert_eq!(language_of(text).map(|l| l.code), None);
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

    #[test]
    fn no_marker_word_belongs_to_two_languages() {
        // The bug this guards: `por`/`para`/`como`/`entre` scored Spanish on
        // Portuguese texts, `in`/`is`/`of`/`was` scored English on Dutch. A word
        // two offered languages spell the same cannot tell them apart.
        //
        // This only catches words in two marker lists. A marker that is an
        // everyday word in a language without a list of its own (`que` in
        // pt/es, `il` in fr, `die`/`als` in nl, `at` in en) is caught by the
        // per-digest hit guard in
        // `every_offered_language_is_recognized_from_a_realistic_digest`.
        let mut seen: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
        for language in LANGUAGES {
            for word in language.markers {
                if let Some(other) = seen.insert(word, language.code) {
                    panic!(
                        "'{word}' is a marker for both {other} and {}",
                        language.code
                    );
                }
            }
        }
    }

    /// The review's samples: `que` is the most frequent word in Portuguese and
    /// Spanish, and it used to be a French marker, so a `que`-heavy digest of
    /// either scored French (fr 5, pt 2) — and a correct answer in either
    /// language was reported as a mismatch.
    const QUE_HEAVY_PT: &str =
        "- O governo disse que vai cortar gastos e que os juros não sobem.\n\
        - A Petrobras anunciou que o preço da gasolina cai na semana que vem.\n\
        - O STF decidiu que a lei é inconstitucional.";
    const QUE_HEAVY_ES: &str =
        "- El gobierno anunció que recortará el gasto y que los tipos no subirán.\n\
        - Repsol afirmó que el precio de la gasolina bajará esta semana.\n\
        - El Tribunal Supremo decidió que la ley es inconstitucional.";

    /// One realistic digest per offered language — plus the review's two
    /// `que`-heavy pt/es samples — in the shape the app really sends and shows:
    /// a few bullet lines of news prose. Every language must be recognised from
    /// its own digest, or the Auto path asks for the wrong language and the
    /// explicit path reports a mismatch that never happened.
    #[test]
    fn every_offered_language_is_recognized_from_a_realistic_digest() {
        let digests: &[(&str, &str)] = &[
            (
                "en",
                "- The council approved the budget on Tuesday, and the measure will cut fares from spring.\n- Rents in the capital kept rising, with the mayor blaming a shortage of homes.\n- The national railway announced fewer night trains after the strike.",
            ),
            (
                "de",
                "- Der Bundesregierung einigte sich auf ein gemeinsames Budget, und die Opposition kritisiert es.\n- Die Mieten in München steigen weiter, die Stadt spricht von einer Wohnungskrise.\n- Die Bahn meldet weniger Nachtzüge nach dem Streik.",
            ),
            (
                "fr",
                "- Le gouvernement a adopté son budget mardi, et la mesure doit baisser les tarifs.\n- Les loyers continuent de monter à Paris, la mairie parle d'une crise du logement.\n- La SNCF annonce moins de trains de nuit après la grève.",
            ),
            (
                "es",
                "- El gobierno aprobó su presupuesto el martes, y la medida debe bajar las tarifas.\n- Los alquileres siguen subiendo en Madrid, el ayuntamiento habla de una crisis de vivienda.\n- Renfe anuncia menos trenes nocturnos tras la huelga.",
            ),
            (
                "pt",
                "- O governo aprovou o seu orçamento na terça-feira e disse que as tarifas não vão subir.\n- As rendas continuam a subir no Porto, e a câmara fala numa crise de habitação.\n- A CP anuncia menos comboios noturnos, porque a greve também afectou a rede.",
            ),
            (
                "it",
                "- Il governo ha approvato il bilancio martedì e la misura deve ridurre le tariffe.\n- Gli affitti continuano a salire a Roma, il comune parla di una crisi abitativa.\n- Trenitalia annuncia meno treni notturni dopo lo sciopero.",
            ),
            (
                "nl",
                "- De regering stemde in met de begroting op dinsdag; de maatregel wordt een daling van de tarieven.\n- De huizenprijzen stijgen verder in Amsterdam, de gemeente zegt dat er geen woningmarkt is.\n- De NS meldt ook minder nachttreinen na de staking.",
            ),
            (
                "sv",
                "- Regeringen antog budgetten på tisdagen, och åtgärden ska sänka taxorna för att hyrorna är för höga.\n- Hyrorna fortsätter stiga i Stockholm, och staden säger att det inte är nog med bostäder.\n- SJ meddelar också färre nattåg efter strejken.",
            ),
            (
                "da",
                "- Regeringen vedtog budgetten tirsdag, og tiltaget skal sænke taxauerne.\n- Lejen fortsætter med at stige i København, og kommunen siger, at der ikke er nok boliger.\n- DSB meddeler også færre nattoge efter strejken.",
            ),
            (
                "pl",
                "- Rząd przyjął budżet w wtorek i ogłosił, że taryfy mają się obniżyć.\n- Czynsze w Warszawie dalej rosną, miasto mówi, że to kryzys mieszkaniowy.\n- PKP ogłasza mniej pociągów nocnych po strajku.",
            ),
            (
                "tr",
                "- Hükümet bütçeyi Salı günü onayladı ve önlem ücretleri için daha düşük olacak.\n- Kiralar İstanbul'da her ay artıyor, belediye konut krizinden söz ediyor.\n- TCDD grevin ardından daha az gece treni duyurdu.",
            ),
            (
                "ru",
                "- Правительство утвердило бюджет во вторник, и мера, которая должна снизить тарифы, вызвала споры.\n- Аренда в Москве продолжает дорожать, и это, по словам города, кризис.\n- РЖД объявляет, что ночных поездов станет меньше после забастовки.",
            ),
            (
                "zh",
                "- 政府于周二批准预算，该措施将降低票价。\n- 首都租金继续上涨，市政府称存在住房危机。\n- 铁路公司在罢工后宣布减少夜班列车。",
            ),
            (
                "ja",
                "- 政府は火曜日に予算を承認し、この措置は運賃を下げる見込みだ。\n- 首都の賃料は上昇を続け、市は住宅危機を指摘した。\n- 鉄道会社はストライキ後に夜行列車を減らすと発表した。",
            ),
            (
                "ko",
                "- 정부는 화요일에 예산을 승인했고 이 조치는 요금을 낮출 전망이다.\n- 수도 임대료는 계속 오르고 있으며 시장은 주택 위기를 지적했다.\n- 철도 회사는 파업 후 심야 열차를 줄인다고 밝혔다.",
            ),
            (
                "el",
                "- Η κυβέρνηση ενέκρινε τον προϋπολογισμό την Τρίτη και το μέτρο θα μειώσει τα τιμολόγια.\n- Τα ενοίκια συνεχίζουν να αυξάνονται στην Αθήνα, ο δήμος μιλά για κρίση στέγασης.\n- Ο ΟΣΕ ανακοίνωσε λιγότερα νυχτερινά τρένα μετά την απεργία.",
            ),
            // The two the review ran: `que`-heavy, the shape that used to
            // score French on Portuguese and Spanish news.
            ("pt", QUE_HEAVY_PT),
            ("es", QUE_HEAVY_ES),
        ];
        for &(code, digest) in digests {
            // The guard the review asked for: a marker that is an everyday word
            // in another offered language scores that language on every digest
            // and drags the result toward a wrong answer or "no language
            // decided". One stray hit is normal — a product name, a loanword —
            // but more than one means the lists overlap.
            for (other, count) in marker_hits(digest) {
                if other != code {
                    assert!(
                        count <= 1,
                        "a {code} digest gives {other} {count} marker hits"
                    );
                }
            }
            assert_eq!(
                language_of(digest).map(|l| l.code),
                Some(code),
                "a realistic {code} digest was not read as {code}"
            );
        }
    }

    /// A correct answer in a language the old marker lists misread must not be
    /// reported as a mismatch: that is what triggered the silent second model
    /// call and the false note.
    #[test]
    fn a_correct_answer_in_the_previously_misread_languages_is_not_a_mismatch() {
        for (code, digest) in [
            ("pt", digests_pt()),
            ("pt", QUE_HEAVY_PT),
            ("es", QUE_HEAVY_ES),
            ("it", digests_it()),
            ("nl", digests_nl()),
            ("da", digests_da()),
        ] {
            assert!(
                answer_matches(find(code).unwrap(), digest),
                "a correct {code} answer was reported as a mismatch"
            );
        }
    }

    fn digests_pt() -> &'static str {
        "- O governo aprovou o seu orçamento e disse que as tarifas não vão subir."
    }
    fn digests_it() -> &'static str {
        "- Il governo ha approvato il bilancio e la misura deve ridurre le tariffe."
    }
    fn digests_nl() -> &'static str {
        "- De regering stemde in met de begroting en de maatregel wordt goedkoper."
    }
    fn digests_da() -> &'static str {
        "- Regeringen vedtog budgetten, og tiltaget skal sænke taxauerne."
    }
}
