//! whatlang answers in ISO 639-3; the app stores IANA language tags. This is
//! the frozen mapping between the two, applied at write time so the column is
//! IANA-compatible end to end (`deu`→`de`, `pes`→`fa`, …).
//!
//! Frozen on purpose: whatlang's language set only grows with crate versions,
//! and a new code must be reviewed here (and its IANA tag checked) rather than
//! guessed. The test below walks `whatlang::Lang::all()` and fails on any code
//! the table does not cover, so a crate bump cannot slip one through.

/// ISO 639-3 (whatlang) → IANA base code, sorted by the whatlang code. Codes
/// whose IANA tag is the same 3-letter form map to themselves.
const ISO3_TO_IANA: &[(&str, &str)] = &[
    ("afr", "af"),
    ("aka", "ak"),
    ("amh", "am"),
    ("ara", "ar"),
    ("arg", "an"),
    ("ast", "ast"),
    ("aze", "az"),
    ("baq", "eu"),
    ("bel", "be"),
    ("ben", "bn"),
    ("bis", "bi"),
    ("bod", "bo"),
    ("bre", "br"),
    ("bul", "bg"),
    ("cat", "ca"),
    ("ceb", "ceb"),
    ("ces", "cs"),
    ("cha", "ch"),
    ("cmn", "zh"),
    ("cor", "kw"),
    ("cos", "co"),
    ("cre", "cr"),
    ("cym", "cy"),
    ("dan", "da"),
    ("deu", "de"),
    ("div", "dv"),
    ("ell", "el"),
    ("eng", "en"),
    ("epo", "eo"),
    ("est", "et"),
    ("ewe", "ee"),
    ("fao", "fo"),
    ("fij", "fj"),
    ("fil", "fil"),
    ("fin", "fi"),
    ("fra", "fr"),
    ("ful", "ff"),
    ("gle", "ga"),
    ("glg", "gl"),
    ("grn", "gn"),
    ("guj", "gu"),
    ("hat", "ht"),
    ("hau", "ha"),
    ("heb", "he"),
    ("hin", "hi"),
    ("hrv", "hr"),
    ("hun", "hu"),
    ("hye", "hy"),
    ("ido", "io"),
    ("ind", "id"),
    ("isl", "is"),
    ("ita", "it"),
    ("jav", "jv"),
    ("jpn", "ja"),
    ("kal", "kl"),
    ("kan", "kn"),
    ("kat", "ka"),
    ("kaz", "kk"),
    ("khm", "km"),
    ("kir", "ky"),
    ("kor", "ko"),
    ("kur", "ku"),
    ("lao", "lo"),
    ("lat", "la"),
    ("lav", "lv"),
    ("lit", "lt"),
    ("ltz", "lb"),
    ("mal", "ml"),
    ("mar", "mr"),
    ("mkd", "mk"),
    ("msa", "ms"),
    ("mya", "my"),
    ("nau", "na"),
    ("nep", "ne"),
    ("nld", "nl"),
    ("nno", "nn"),
    ("nob", "nb"),
    ("nor", "no"),
    ("nya", "ny"),
    ("ori", "or"),
    ("pan", "pa"),
    ("pes", "fa"),
    ("pol", "pl"),
    ("por", "pt"),
    ("pus", "ps"),
    ("que", "qu"),
    ("roh", "rm"),
    ("ron", "ro"),
    ("rus", "ru"),
    ("sin", "si"),
    ("slk", "sk"),
    ("slv", "sl"),
    ("smo", "sm"),
    ("sna", "sn"),
    ("snd", "sd"),
    ("som", "so"),
    ("spa", "es"),
    ("sqi", "sq"),
    ("srp", "sr"),
    ("sun", "su"),
    ("swa", "sw"),
    ("swe", "sv"),
    ("tam", "ta"),
    ("tel", "te"),
    ("tgk", "tg"),
    ("tgl", "tl"),
    ("tha", "th"),
    ("tir", "ti"),
    ("ton", "to"),
    ("tsn", "tn"),
    ("tso", "ts"),
    ("tuk", "tk"),
    ("tur", "tr"),
    ("uig", "ug"),
    ("ukr", "uk"),
    ("urd", "ur"),
    ("uzb", "uz"),
    ("ven", "ve"),
    ("vie", "vi"),
    ("vol", "vo"),
    ("wln", "wa"),
    ("wol", "wo"),
    ("xho", "xh"),
    ("yid", "yi"),
    ("yor", "yo"),
    ("zho", "zh"),
    ("zul", "zu"),
];

/// The IANA base code for a whatlang (ISO 639-3) code, or `None` when the
/// language has no IANA equivalent the app would store.
pub fn iana_base(iso3: &str) -> Option<&'static str> {
    ISO3_TO_IANA
        .iter()
        .find(|(code, _)| *code == iso3)
        .map(|(_, iana)| *iana)
}

/// A tag a feed or item declares (`<language>en-US</language>`, `xml:lang="EN"`)
/// reduced to what the column stores: the primary subtag, lowercased, kept only
/// when it is a bare 2- or 3-letter code. Anything else (`English`, `e1`, `q`)
/// is not a code the app can stand behind and becomes `None` — like an absent
/// tag, detection gets its turn.
pub fn normalize_declared_tag(tag: &str) -> Option<String> {
    let primary = tag.trim().to_lowercase();
    let primary = primary.split(['-', '_']).next().unwrap_or("");
    if (primary.len() == 2 || primary.len() == 3)
        && primary.chars().all(|c| c.is_ascii_alphabetic())
    {
        return Some(primary.to_string());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_whatlang_language_is_covered_by_the_table() {
        let missing: Vec<&str> = whatlang::Lang::all()
            .iter()
            .map(|l| l.code())
            .filter(|code| !ISO3_TO_IANA.iter().any(|(c, _)| c == code))
            .collect();
        assert!(
            missing.is_empty(),
            "whatlang codes missing from the IANA table: {missing:?}"
        );
    }

    #[test]
    fn the_table_has_no_duplicate_or_malformed_entries() {
        let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for (iso3, iana) in ISO3_TO_IANA {
            assert!(
                seen.insert(iso3),
                "duplicate whatlang code in the table: {iso3}"
            );
            assert!(
                iana.len() == 2 || iana.len() == 3,
                "{iana} is not a 2- or 3-letter IANA tag"
            );
            assert!(
                iana.chars().all(|c| c.is_ascii_lowercase()),
                "{iana} is not lowercase"
            );
        }
    }

    #[test]
    fn known_mappings_hold() {
        // The ones the discussion pinned down, plus the everyday cases.
        assert_eq!(iana_base("deu"), Some("de"));
        assert_eq!(iana_base("eng"), Some("en"));
        assert_eq!(iana_base("fra"), Some("fr"));
        assert_eq!(iana_base("spa"), Some("es"));
        assert_eq!(iana_base("por"), Some("pt"));
        assert_eq!(iana_base("ita"), Some("it"));
        assert_eq!(iana_base("pes"), Some("fa"));
        assert_eq!(iana_base("cmn"), Some("zh"));
        assert_eq!(iana_base("zho"), Some("zh"));
        assert_eq!(iana_base("ukr"), Some("uk"));
        assert_eq!(iana_base("rus"), Some("ru"));
        assert_eq!(iana_base("ell"), Some("el"));
        assert_eq!(iana_base("nld"), Some("nl"));
        assert_eq!(iana_base("swe"), Some("sv"));
        assert_eq!(iana_base("dan"), Some("da"));
        assert_eq!(iana_base("tur"), Some("tr"));
        assert_eq!(iana_base("tha"), Some("th"));
        assert_eq!(iana_base("vie"), Some("vi"));
        assert_eq!(iana_base("heb"), Some("he"));
        assert_eq!(iana_base("kor"), Some("ko"));
        assert_eq!(iana_base("jpn"), Some("ja"));
        assert_eq!(iana_base("pol"), Some("pl"));
        // A language with no IANA equivalent stays unknown rather than guessed.
        assert_eq!(iana_base("xxx"), None);
        assert_eq!(iana_base(""), None);
    }

    #[test]
    fn declared_tags_are_reduced_to_a_bare_lowercased_code() {
        assert_eq!(normalize_declared_tag("en-US").as_deref(), Some("en"));
        assert_eq!(normalize_declared_tag("EN").as_deref(), Some("en"));
        assert_eq!(normalize_declared_tag("en_us").as_deref(), Some("en"));
        assert_eq!(normalize_declared_tag("  de-AT ").as_deref(), Some("de"));
        assert_eq!(normalize_declared_tag("eng").as_deref(), Some("eng"));
        // Not a code the column may hold: the name itself, digits, single letters.
        assert_eq!(normalize_declared_tag("English"), None);
        assert_eq!(normalize_declared_tag("e1"), None);
        assert_eq!(normalize_declared_tag("q"), None);
        assert_eq!(normalize_declared_tag(""), None);
    }
}
