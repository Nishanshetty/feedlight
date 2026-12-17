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
//! Detection is `whatlang` (local, no network), the same detector the crawler
//! uses for new articles, gated at `is_reliable()` — a short or mixed snippet
//! stays unanswered rather than guessed at. The offered list is every language
//! whatlang knows that has an IANA code the app can name. A choice below the
//! gate is checked leniently: `answer_matches` only reports a mismatch when the
//! app *can* read the answer and it is in another language.

use serde::Serialize;

/// Languages the digest can be asked for: everything whatlang detects, keyed by
/// the IANA base code the column stores.
#[derive(Debug)]
pub struct Language {
    pub code: &'static str,
    /// English name: what the prompt asks for.
    pub name: &'static str,
    /// The name in the language itself, in the prompt next to the English one.
    /// A model that shrugs at "German" still knows "Deutsch".
    pub native: &'static str,
}

const LANGUAGES: &[Language] = &[
    Language {
        code: "af",
        name: "Afrikaans",
        native: "Afrikaans",
    },
    Language {
        code: "ak",
        name: "Akan",
        native: "Akan",
    },
    Language {
        code: "am",
        name: "Amharic",
        native: "አማርኛ",
    },
    Language {
        code: "ar",
        name: "Arabic",
        native: "العربية",
    },
    Language {
        code: "az",
        name: "Azerbaijani",
        native: "Azərbaycan",
    },
    Language {
        code: "be",
        name: "Belarusian",
        native: "Беларуская",
    },
    Language {
        code: "bn",
        name: "Bengali",
        native: "বাংলা",
    },
    Language {
        code: "bg",
        name: "Bulgarian",
        native: "Български",
    },
    Language {
        code: "ca",
        name: "Catalan",
        native: "Català",
    },
    Language {
        code: "cs",
        name: "Czech",
        native: "Čeština",
    },
    Language {
        code: "zh",
        name: "Chinese",
        native: "中文",
    },
    Language {
        code: "cy",
        name: "Welsh",
        native: "Cymraeg",
    },
    Language {
        code: "da",
        name: "Danish",
        native: "Dansk",
    },
    Language {
        code: "de",
        name: "German",
        native: "Deutsch",
    },
    Language {
        code: "el",
        name: "Greek",
        native: "Ελληνικά",
    },
    Language {
        code: "en",
        name: "English",
        native: "English",
    },
    Language {
        code: "eo",
        name: "Esperanto",
        native: "Esperanto",
    },
    Language {
        code: "et",
        name: "Estonian",
        native: "Eesti",
    },
    Language {
        code: "fi",
        name: "Finnish",
        native: "Suomi",
    },
    Language {
        code: "fr",
        name: "French",
        native: "Français",
    },
    Language {
        code: "gu",
        name: "Gujarati",
        native: "ગુજરાતી",
    },
    Language {
        code: "he",
        name: "Hebrew",
        native: "עברית",
    },
    Language {
        code: "hi",
        name: "Hindi",
        native: "हिन्दी",
    },
    Language {
        code: "hr",
        name: "Croatian",
        native: "Hrvatski",
    },
    Language {
        code: "hu",
        name: "Hungarian",
        native: "Magyar",
    },
    Language {
        code: "hy",
        name: "Armenian",
        native: "Հայերեն",
    },
    Language {
        code: "yi",
        name: "Yiddish",
        native: "ייִדיש",
    },
    Language {
        code: "id",
        name: "Indonesian",
        native: "Bahasa Indonesia",
    },
    Language {
        code: "it",
        name: "Italian",
        native: "Italiano",
    },
    Language {
        code: "jv",
        name: "Javanese",
        native: "Basa Jawa",
    },
    Language {
        code: "ja",
        name: "Japanese",
        native: "日本語",
    },
    Language {
        code: "ka",
        name: "Georgian",
        native: "ქართული",
    },
    Language {
        code: "kn",
        name: "Kannada",
        native: "ಕನ್ನಡ",
    },
    Language {
        code: "km",
        name: "Khmer",
        native: "ខ្មែរ",
    },
    Language {
        code: "ko",
        name: "Korean",
        native: "한국어",
    },
    Language {
        code: "la",
        name: "Latin",
        native: "Latina",
    },
    Language {
        code: "lv",
        name: "Latvian",
        native: "Latviešu",
    },
    Language {
        code: "lt",
        name: "Lithuanian",
        native: "Lietuvių",
    },
    Language {
        code: "ml",
        name: "Malayalam",
        native: "മലയാളം",
    },
    Language {
        code: "mr",
        name: "Marathi",
        native: "मराठी",
    },
    Language {
        code: "mk",
        name: "Macedonian",
        native: "Македонски",
    },
    Language {
        code: "my",
        name: "Burmese",
        native: "မြန်မာ",
    },
    Language {
        code: "ne",
        name: "Nepali",
        native: "नेपाली",
    },
    Language {
        code: "nl",
        name: "Dutch",
        native: "Nederlands",
    },
    Language {
        code: "nb",
        name: "Norwegian",
        native: "Norsk",
    },
    Language {
        code: "or",
        name: "Odia",
        native: "ଓଡ଼ିଆ",
    },
    Language {
        code: "pa",
        name: "Punjabi",
        native: "ਪੰਜਾਬੀ",
    },
    Language {
        code: "fa",
        name: "Persian",
        native: "فارسی",
    },
    Language {
        code: "pl",
        name: "Polish",
        native: "Polski",
    },
    Language {
        code: "pt",
        name: "Portuguese",
        native: "Português",
    },
    Language {
        code: "ro",
        name: "Romanian",
        native: "Română",
    },
    Language {
        code: "ru",
        name: "Russian",
        native: "Русский",
    },
    Language {
        code: "si",
        name: "Sinhala",
        native: "සිංහල",
    },
    Language {
        code: "sk",
        name: "Slovak",
        native: "Slovenčina",
    },
    Language {
        code: "sl",
        name: "Slovenian",
        native: "Slovenščina",
    },
    Language {
        code: "sn",
        name: "Shona",
        native: "ChiShona",
    },
    Language {
        code: "es",
        name: "Spanish",
        native: "Español",
    },
    Language {
        code: "sr",
        name: "Serbian",
        native: "Српски",
    },
    Language {
        code: "sv",
        name: "Swedish",
        native: "Svenska",
    },
    Language {
        code: "ta",
        name: "Tamil",
        native: "தமிழ்",
    },
    Language {
        code: "te",
        name: "Telugu",
        native: "తెలుగు",
    },
    Language {
        code: "th",
        name: "Thai",
        native: "ไทย",
    },
    Language {
        code: "tl",
        name: "Tagalog",
        native: "Tagalog",
    },
    Language {
        code: "tk",
        name: "Turkmen",
        native: "Türkmen",
    },
    Language {
        code: "tr",
        name: "Turkish",
        native: "Türkçe",
    },
    Language {
        code: "uk",
        name: "Ukrainian",
        native: "Українська",
    },
    Language {
        code: "ur",
        name: "Urdu",
        native: "اردو",
    },
    Language {
        code: "uz",
        name: "Uzbek",
        native: "O'zbekcha",
    },
    Language {
        code: "vi",
        name: "Vietnamese",
        native: "Tiếng Việt",
    },
    Language {
        code: "zu",
        name: "Zulu",
        native: "isiZulu",
    },
];

/// The Settings value that means "in the language the articles are in".
pub const AUTO: &str = "auto";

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
        if let Some(language) = language_of(text) {
            *counts.entry(language.code).or_default() += 1;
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
        // The majority language need not be one the app can name; asking for
        // an unnamed language is worse than not asking at all.
        if let Some(language) = find(chosen) {
            return Some(language);
        }
    }

    // Nothing recognizable in the articles: the reader's own language, if the
    // app knows it.
    app_language.and_then(find)
}

/// Which language this text is in, or `None` when whatlang is not reliable
/// enough to say (a short headline, a mixed snippet) or the language is not
/// one the app offers. A wrong confident answer is worse than silence, so the
/// gate is `is_reliable()` — confidence above 0.9 — with nothing else weighed.
pub fn language_of(text: &str) -> Option<&'static Language> {
    let detected = whatlang::detect(text).filter(|info| info.is_reliable())?;
    find(crate::languages::iana_base(detected.lang().code())?)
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

    /// The #66 regression corpus, re-run against whatlang: every offered
    /// language must be recognized from a realistic digest of its own,
    /// including the `que`-heavy pt/es samples the word lists used to score
    /// French.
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
            // Danish needs roughly four sentences to pass the gate; a digest
            // line or two is not enough (a known whatlang limit, accepted).
            (
                "da",
                "- Regeringen vedtog budgetten tirsdag, og tiltaget skal sænke taxauerne for colaer og busser.\n\
                 - Lejen fortsætter med at stige i København, og kommunen siger, at der ikke er nok boliger til borgerne.\n\
                 - DSB meddeler også færre nattoge efter strejken, som ramte jernbanen i flere dage.\n\
                 - Borgerne mener, at priserne er for høje, og at kommunen ikke gør nok for at bygge billige lejligheder.\n\
                 - Næste skridt er en afstemning i byrådet til foråret, hvor forslaget skal godkendes endeligt.",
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
            (
                "pt",
                "- O governo disse que vai cortar gastos e que os juros não sobem.\n\
                 - A Petrobras anunciou que o preço da gasolina cai na semana que vem.\n\
                 - O STF decidiu que a lei é inconstitucional.",
            ),
            (
                "es",
                "- El gobierno anunció que recortará el gasto y que los tipos no subirán.\n\
                 - Repsol afirmó que el precio de la gasolina bajará esta semana.\n\
                 - El Tribunal Supremo decidió que la ley es inconstitucional.",
            ),
        ];
        for &(code, digest) in digests {
            assert_eq!(
                language_of(digest).map(|l| l.code),
                Some(code),
                "a realistic {code} digest was not read as {code}"
            );
        }
    }

    #[test]
    fn a_correct_answer_in_the_previously_misread_languages_is_not_a_mismatch() {
        for (code, digest) in [
            ("pt", "- O governo aprovou o seu orçamento e disse que as tarifas não vão subir."),
            (
                "pt",
                "- O governo disse que vai cortar gastos e que os juros não sobem.\n\
                 - A Petrobras anunciou que o preço da gasolina cai na semana que vem.\n\
                 - O STF decidiu que a lei é inconstitucional.",
            ),
            (
                "es",
                "- El gobierno anunció que recortará el gasto y que los tipos no subirán.\n\
                 - Repsol afirmó que el precio de la gasolina bajará esta semana.\n\
                 - El Tribunal Supremo decidió que la ley es inconstitucional.",
            ),
            ("it", "- Il governo ha approvato il bilancio e la misura deve ridurre le tariffe."),
            ("nl", "- De regering stemde in met de begroting en de maatregel wordt goedkoper."),
            (
                "da",
                "- Regeringen vedtog budgetten, og tiltaget skal sænke taxauerne. \
                 - Lejen fortsætter med at stige i København, og kommunen siger, at der ikke er nok boliger. \
                 - DSB meddeler også færre nattoge efter strejken. \
                 - Borgerne mener, at priserne er for høje.",
            ),
        ] {
            assert!(
                answer_matches(find(code).unwrap(), digest),
                "a correct {code} answer was reported as a mismatch"
            );
        }
    }

    #[test]
    fn a_mismatched_answer_is_still_caught() {
        assert!(!answer_matches(
            find("de").unwrap(),
            "- The rate rose again and the price fell, and the market stayed calm about it."
        ));
        // A wrong answer the app cannot read is not reported as a refusal.
        assert!(answer_matches(find("de").unwrap(), "- "));
        assert!(answer_matches(find("de").unwrap(), "Hi"));
    }

    #[test]
    fn every_offered_language_can_be_recognized_and_named() {
        let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for language in LANGUAGES {
            assert!(!language.name.is_empty(), "{} has no name", language.code);
            assert!(
                !language.native.is_empty(),
                "{} has no native name",
                language.code
            );
            assert!(
                seen.insert(language.code),
                "duplicate code {}",
                language.code
            );
            // Every offered language is one whatlang detects, so auto mode and
            // detection can land on it and an answer stays checkable.
            assert!(
                whatlang::Lang::all()
                    .iter()
                    .any(|l| crate::languages::iana_base(l.code()) == Some(language.code)),
                "{} is offered but whatlang does not detect it",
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
    fn a_headline_is_too_short_to_decide() {
        assert!(language_of("Hi").is_none());
        assert!(language_of("").is_none());
        assert!(language_of("OK 404").is_none());
    }

    #[test]
    fn the_majority_of_the_articles_decides_in_auto_mode() {
        let articles = [
            "Die Regierung hat den Beschluss gefasst, und die Kritik fällt deutlich aus. Sie wird tomorrow vorgestellt.",
            "Das Wetter bleibt kalt, und der Süden erwartet Schnee für das Wochenende. Die Bergstraßen bleiben dicht.",
            "The council approved the budget on Tuesday and the measure cuts fares from next spring.",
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
            resolve(Some("xx"), &articles, Some("en")).map(|l| l.code),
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
            resolve(Some(AUTO), &articles, Some("klingonisch")).map(|l| l.code),
            None
        );
    }

    #[test]
    fn the_instruction_names_the_language_twice() {
        let ask = instruction(find("de").unwrap());
        assert!(ask.contains("German"));
        assert!(ask.contains("Deutsch"));
    }

    // ─── Ported from the #66 word-list regression suite ─────────────────────

    #[test]
    fn english_words_inside_a_german_article_do_not_win() {
        // The kind of snippet this app really gets: German text, English
        // product names and a loanword or two. whatlang reads it as German.
        let text = "Das neue iPhone 17 bringt ein Update für die Kamera, und mehrere \
                    Tester berichten von Verbesserungen in der Software.";
        assert_eq!(language_of(text).map(|l| l.code), Some("de"));
    }

    #[test]
    fn an_italian_digest_built_on_sua_is_not_called_portuguese() {
        // `sua` used to score Portuguese four times on this text. whatlang
        // reads the text as Italian.
        let text = "- Il premier ha difeso la sua riforma, ma la sua maggioranza è divisa.\n\
                    - La Juventus perde la sua imbattibilità.\n\
                    - Il sindaco presenta la sua giunta.";
        assert_eq!(language_of(text).map(|l| l.code), Some("it"));
    }

    #[test]
    fn two_languages_with_equal_evidence_are_left_open() {
        let text = "Und das Ergebnis ist da. The rate and the price rose again.";
        // whatlang leans English but not reliably; below the gate it stays
        // undecided instead of naming the wrong language.
        assert!(language_of(text).is_none());
    }

    #[test]
    fn japanese_wins_over_chinese_when_kana_is_present() {
        let text = "東京の会社は新しい計画を発表した、と地元メディアが報じた。";
        assert_eq!(language_of(text).map(|l| l.code), Some("ja"));
    }

    #[test]
    fn cyrillic_words_decide_russian_but_the_script_alone_does_not() {
        let text = "Это новый закон, который будет действовать между регионами.";
        assert_eq!(language_of(text).map(|l| l.code), Some("ru"));
        // The Ukrainian text is read confidently — as Ukrainian, not Russian.
        // Ukrainian is a language the app can name but the Digest does not
        // offer, so it stays out of the answer either way.
        assert!(language_of("це новий закон між регіонами").is_none_or(|l| l.code != "ru"));
    }

    #[test]
    fn a_short_bullet_list_is_read_as_its_own_language() {
        // The shape a finished digest really has: 2-4 short sentences.
        let german = "- Die Bundesregierung einigte sich auf ein gemeinsames Budget.\n\
                      - In München steigen die Mieten deutlich.";
        let english = "- The council approved a new budget after a long debate.\n\
                       - Rents in Munich kept rising through the spring.";
        assert_eq!(language_of(german).map(|l| l.code), Some("de"));
        assert_eq!(language_of(english).map(|l| l.code), Some("en"));
    }

    #[test]
    fn an_answer_the_app_cannot_read_is_not_reported_as_a_refusal() {
        // Below the gate the app stays quiet rather than calling a refusal.
        assert!(answer_matches(
            find("de").unwrap(),
            "- Ein Punkt auf der Agenda."
        ));
        assert!(answer_matches(find("de").unwrap(), "- "));
        // Above the gate, a Swedish answer to a Danish ask is a real mismatch.
        assert!(!answer_matches(
            find("da").unwrap(),
            "- Regeringen antog budgetten på tisdagen, och åtgärden ska sänka taxorna."
        ));
        // And a real Danish answer, read confidently, matches itself. The
        // 3-sentence digest line stays below the gate and is read leniently.
        assert!(answer_matches(
            find("da").unwrap(),
            "- Regeringen vedtog budgetten tirsdag, og tiltaget skal sænke taxauerne.\n\
             - Lejen fortsætter med at stige i København, og kommunen siger, at der ikke er nok boliger.\n\
             - DSB meddeler også færre nattoge efter strejken."
        ));
    }
}
