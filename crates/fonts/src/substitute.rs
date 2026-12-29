//! Which family stands in for one that is absent.

/// Broad shape of a family, guessed from its name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    Serif,
    Sans,
    Mono,
}

impl Class {
    pub fn of(family: &str) -> Self {
        let name = family.to_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
        if has(&["mono", "courier", "consol", "code", "typewriter"]) {
            Self::Mono
        } else if has(&["sans", "arial", "helvetica", "verdana", "calibri", "carlito", "segoe", "tahoma", "gothic"]) {
            Self::Sans
        } else if has(&["serif", "roman", "times", "georgia", "cambria", "garamond", "book", "minion", "palatino"]) {
            Self::Serif
        } else {
            Self::Sans
        }
    }

    pub(crate) fn default_family(self) -> &'static str {
        match self {
            Self::Serif => "Liberation Serif",
            Self::Sans => "Liberation Sans",
            Self::Mono => "Liberation Mono",
        }
    }
}

/// Families to try in order; the last one is bundled, so a face is always found.
pub(crate) fn candidates(family: &str) -> Vec<&str> {
    // A list such as "Calibri;Arial" or "'Times New Roman', serif" is tried name by name.
    let names: Vec<&str> = family.split([';', ',']).map(|n| n.trim().trim_matches(['\'', '"'])).filter(|n| !n.is_empty()).collect();
    let mut out = Vec::new();
    for name in &names {
        out.push(*name);
        let twin = match name.to_lowercase().as_str() {
            "calibri" => "Carlito",
            "cambria" => "Caladea",
            "arial" | "helvetica" => "Liberation Sans",
            "times new roman" | "times" => "Liberation Serif",
            "courier new" | "courier" => "Liberation Mono",
            _ => continue,
        };
        out.push(twin);
    }
    out.push(Class::of(names.first().copied().unwrap_or_default()).default_family());
    out
}
