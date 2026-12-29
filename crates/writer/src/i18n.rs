//! Interface language. Both texts are written side by side where they are used, French first.

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Lang {
    #[default]
    Fr,
    En,
}

impl Lang {
    pub fn pick<'a>(self, fr: &'a str, en: &'a str) -> &'a str {
        match self {
            Self::Fr => fr,
            Self::En => en,
        }
    }

    pub fn code(self) -> &'static str {
        self.pick("fr", "en")
    }

    pub fn from_code(code: &str) -> Self {
        if code == "en" { Self::En } else { Self::Fr }
    }

    /// Name shown for a built-in paragraph style; other styles keep their own name.
    pub fn style_name(self, id: &str, name: &str) -> String {
        if self == Self::En {
            return name.to_owned();
        }
        if let Some(level) = id.strip_prefix("Heading").filter(|l| l.len() == 1) {
            return format!("Titre {level}");
        }
        let french = match id {
            "Normal" => "Texte",
            "Title" => "Titre principal",
            "Subtitle" => "Sous-titre",
            "Quote" => "Citation",
            "ListParagraph" => "Paragraphe de liste",
            "Caption" => "Légende",
            "Header" => "En-tête",
            "Footer" => "Pied de page",
            "FootnoteText" => "Note de bas de page",
            "Code" => "Code",
            _ => name,
        };
        french.to_owned()
    }

    /// Name of a document language tag.
    pub fn language_name(self, tag: &str) -> String {
        match tag {
            "fr-FR" => self.pick("Français (France)", "French (France)"),
            "fr-CA" => self.pick("Français (Canada)", "French (Canada)"),
            "en-GB" => self.pick("Anglais (Royaume-Uni)", "English (UK)"),
            "en-US" => self.pick("Anglais (États-Unis)", "English (US)"),
            other => other,
        }
        .to_owned()
    }
}

pub const DOCUMENT_LANGUAGES: [&str; 4] = ["fr-FR", "fr-CA", "en-GB", "en-US"];
