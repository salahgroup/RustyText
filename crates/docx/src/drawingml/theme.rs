use crate::values::hex;
use crate::xml::Element;
use rt_core::Color;
use std::collections::BTreeMap;

/// Fonts and colours of `theme1.xml`.
#[derive(Default, Debug, Clone)]
pub struct Theme {
    /// By slot name: `dk1`, `lt1`, `dk2`, `lt2`, `accent1` to `accent6`, `hlink`, `folHlink`.
    colors: BTreeMap<String, Color>,
    /// Latin, East Asian and complex faces of the headings.
    major: [String; 3],
    /// The same for body text.
    minor: [String; 3],
}

impl Theme {
    /// Reads the root of a theme part.
    pub fn parse(root: &Element) -> Self {
        let mut theme = Self::default();
        let Some(elements) = root.child("a:themeElements") else { return theme };
        for slot in elements.child("a:clrScheme").into_iter().flat_map(Element::elements) {
            let value = slot.elements().next().and_then(|c| c.attr("lastClr").or_else(|| c.attr("val")).and_then(hex));
            if let Some(color) = value {
                theme.colors.insert(slot.name.trim_start_matches("a:").to_owned(), color);
            }
        }
        let faces = |name: &str| {
            ["a:latin", "a:ea", "a:cs"].map(|script| {
                elements.path(&["a:fontScheme", name, script]).and_then(|e| e.attr("typeface")).unwrap_or_default().to_owned()
            })
        };
        theme.major = faces("a:majorFont");
        theme.minor = faces("a:minorFont");
        theme
    }

    /// Colour of a scheme or WordprocessingML theme colour name.
    pub fn color(&self, name: &str) -> Option<Color> {
        let slot = match name {
            "dark1" | "text1" | "tx1" => "dk1",
            "light1" | "background1" | "bg1" => "lt1",
            "dark2" | "text2" | "tx2" => "dk2",
            "light2" | "background2" | "bg2" => "lt2",
            "hyperlink" => "hlink",
            "followedHyperlink" => "folHlink",
            other => other,
        };
        self.colors.get(slot).copied()
    }

    /// Face named by a theme reference such as `minorHAnsi` or `+mj-lt`.
    pub fn font(&self, name: &str) -> Option<&str> {
        let faces = if name.starts_with("major") || name.starts_with("+mj") { &self.major } else { &self.minor };
        let script = if name.ends_with("EastAsia") || name.ends_with("-ea") {
            1
        } else if name.ends_with("Bidi") || name.ends_with("-cs") {
            2
        } else {
            0
        };
        faces.get(script).map(String::as_str).filter(|f| !f.is_empty())
    }
}
