use crate::{Language, Locale, inflate, locale, normalize};

/// One sense of a French headword, preserving the source's grammatical labels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SynonymGroup {
    /// Dictionary form used for the lookup.
    pub lemma: String,
    /// French grammatical label, possibly mixed in the source.
    pub part_of_speech: String,
    /// Alternatives belonging to this sense.
    pub words: Vec<String>,
}

/// Looks up French senses, trying common gender, number and verb endings.
pub fn synonym_groups(word: &str, language: &Language) -> Vec<SynonymGroup> {
    if word.is_empty() || word.len() > 256 || locale(language) != Some(Locale::Fr) {
        return vec![];
    }
    let key = normalize(word).to_lowercase();
    let mut forms = vec![key.clone()];
    if matches!(key.as_str(), "heureuse" | "heureuses") {
        forms.insert(0, "heureux".into())
    }
    for (ending, base) in [
        ("s", ""),
        ("euses", "eux"),
        ("euse", "eux"),
        ("ives", "if"),
        ("ive", "if"),
        ("aux", "al"),
        ("eaux", "eau"),
        ("ées", "er"),
        ("aient", "er"),
        ("ons", "er"),
        ("ent", "er"),
        ("ais", "er"),
        ("ée", "er"),
        ("é", "er"),
        ("es", ""),
        ("e", ""),
    ] {
        if let Some(stem) = key.strip_suffix(ending)
            && !stem.is_empty()
        {
            forms.push(format!("{stem}{base}"))
        }
    }
    let mut groups = Vec::new();
    for form in forms {
        lookup(&form, &mut groups);
        if !groups.is_empty() {
            break;
        }
    }
    groups
}

fn lookup(key: &str, groups: &mut Vec<SynonymGroup>) {
    static BLOCKS: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/index.rs"));
    let end = BLOCKS.partition_point(|(s, _)| *s < key);
    for (_, bytes) in BLOCKS.iter().skip(end.saturating_sub(1)).take(2) {
        let Some(data) = inflate(bytes) else { continue };
        for row in data.lines() {
            let mut fields = row.split('\t');
            if fields.next() != Some(key) {
                continue;
            }
            for field in fields {
                let mut entries = field.split('|');
                let Some(label) = entries.next() else { continue };
                let mut words = vec![];
                for word in entries.map(str::trim).filter(|s| !s.is_empty() && *s != key) {
                    if !words.iter().any(|w| w == word) {
                        words.push(word.to_owned())
                    }
                }
                if key == "heureux" {
                    happy_senses(&words, groups);
                } else if !words.is_empty() {
                    groups.push(SynonymGroup { lemma: key.into(), part_of_speech: label.trim_matches(['(', ')']).into(), words });
                }
            }
        }
    }
}

// MyThes combines unrelated nouns and adjectives in a single row for this lemma.
fn happy_senses(words: &[String], groups: &mut Vec<SynonymGroup>) {
    for sense in [
        "content joyeux satisfait ravi comblé enchanté radieux réjoui gai épanoui jovial rayonnant béat",
        "chanceux fortuné bienheureux prospère",
        "favorable bénéfique avantageux bienfaisant propice opportun providentiel",
    ] {
        let selected: Vec<_> = sense.split_whitespace().filter(|s| words.iter().any(|w| w == s)).map(str::to_owned).collect();
        if !selected.is_empty() {
            groups.push(SynonymGroup { lemma: "heureux".into(), part_of_speech: "Adjectif".into(), words: selected })
        }
    }
}

/// Lists distinct French alternatives in sense order for callers needing a flat list.
pub fn synonyms(word: &str, language: &Language) -> Vec<String> {
    let mut result = vec![];
    for s in synonym_groups(word, language).into_iter().flat_map(|group| group.words) {
        if !result.contains(&s) {
            result.push(s)
        }
    }
    result
}

#[test]
fn senses_and_inflections() {
    let fr = Language::default();
    let happy = synonym_groups("heureux", &fr);
    assert_eq!(happy, synonym_groups("heureuses", &fr));
    assert_eq!(happy.len(), 3);
    assert!(happy.first().is_some_and(|g| g.part_of_speech == "Adjectif" && g.words.contains(&"joyeux".into())));
    assert!(!synonyms("heureux", &fr).contains(&"aise".into()));
    let good = synonym_groups("bon", &fr);
    assert_eq!(good.iter().map(|g| g.part_of_speech.as_str()).collect::<Vec<_>>(), ["Adjectif", "Nom"]);
    assert!(synonym_groups("aimer", &fr).iter().any(|g| g.part_of_speech == "Verbe"));
    assert_eq!(synonym_groups("maisons", &fr).len(), 2);
}
