//! Date and time styles (`number:date-style`) to picture strings such as `dd/MM/yyyy`, and back.

use crate::common::xml::Element;

/// Longest picture built from a file.
const MAX_PICTURE: usize = 200;

pub fn picture(style: &Element, language: &str) -> String {
    // LibreOffice writes some locale formats as bare parts to be put in order by the reader.
    let bare = style.attr("number:automatic-order") == Some("true")
        && style.child("number:text").is_none()
        && style.elements().any(|e| e.attr("number:textual") == Some("true"));
    if bare {
        return "d MMMM yyyy".into();
    }
    // Such a style follows the order of the locale: only the United States put the month first.
    let day_first = style.attr("number:automatic-order") == Some("true")
        && style.attr("number:language").is_none()
        && !matches!(language, "" | "en-US");
    let am_pm = style.child("number:am-pm").is_some();
    let mut out = String::new();
    let mut parts: Vec<&Element> = style.elements().collect();
    let position = |name: &str| parts.iter().position(|e| e.name == name && e.attr("number:textual").is_none());
    if let (true, Some(month), Some(day)) = (day_first, position("number:month"), position("number:day"))
        && month < day
    {
        parts.swap(month, day)
    }
    for e in parts {
        if out.len() > MAX_PICTURE {
            break;
        }
        let long = e.attr("number:style") == Some("long");
        let textual = e.attr("number:textual") == Some("true");
        let pick = |short: &'static str, full: &'static str| if long { full } else { short };
        let token = match e.name.as_str() {
            "number:day" => pick("d", "dd"),
            "number:month" if textual => pick("MMM", "MMMM"),
            "number:month" => pick("M", "MM"),
            "number:year" => pick("yy", "yyyy"),
            "number:day-of-week" => pick("ddd", "dddd"),
            "number:hours" if am_pm => pick("h", "hh"),
            "number:hours" => pick("H", "HH"),
            "number:minutes" => pick("m", "mm"),
            "number:seconds" => pick("s", "ss"),
            "number:am-pm" => "AM/PM",
            "number:text" => {
                // An empty one still keeps two parts apart.
                let mut text = e.text();
                if text.is_empty() {
                    text.push(' ')
                }
                if text.chars().any(|c| c.is_alphabetic() || c == '\'') {
                    out.push('\'');
                    out.push_str(&text.replace('\'', "''"));
                    out.push('\'');
                } else {
                    out.push_str(&text)
                }
                continue;
            }
            _ => continue,
        };
        out.push_str(token);
    }
    out
}

/// Children of a date style for a picture string.
pub fn elements(picture: &str) -> Vec<Element> {
    let mut out: Vec<Element> = Vec::new();
    let mut literal = String::new();
    let mut rest = picture;
    let flush = |literal: &mut String, out: &mut Vec<Element>| {
        if !literal.is_empty() {
            let mut e = Element::new("number:text");
            e.text_node(literal);
            out.push(e);
            literal.clear();
        }
    };
    while let Some(c) = rest.chars().next() {
        if c == '\'' {
            let mut chars = rest.char_indices().skip(1).peekable();
            let mut end = rest.len();
            while let Some((i, c)) = chars.next() {
                if c != '\'' {
                    literal.push(c)
                } else if chars.next_if(|(_, c)| *c == '\'').is_some() {
                    literal.push('\'')
                } else {
                    end = i + 1;
                    break;
                }
            }
            rest = rest.get(end..).unwrap_or_default();
            continue;
        }
        let run = rest.len() - rest.trim_start_matches(c).len();
        let long = run >= 2;
        let (name, long, textual) = match c {
            _ if rest.starts_with("AM/PM") => ("number:am-pm", false, false),
            'd' if run >= 3 => ("number:day-of-week", run >= 4, false),
            'd' => ("number:day", long, false),
            'M' if run >= 3 => ("number:month", run >= 4, true),
            'M' => ("number:month", long, false),
            'y' => ("number:year", run >= 4, false),
            'h' | 'H' => ("number:hours", long, false),
            'm' => ("number:minutes", long, false),
            's' => ("number:seconds", long, false),
            _ => {
                literal.push(c);
                rest = rest.get(c.len_utf8()..).unwrap_or_default();
                continue;
            }
        };
        flush(&mut literal, &mut out);
        let e = Element::new(name).opt("number:style", long.then_some("long")).opt("number:textual", textual.then_some("true"));
        out.push(e);
        rest = rest.get(if name == "number:am-pm" { 5 } else { run }..).unwrap_or_default();
    }
    flush(&mut literal, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_round_trip() {
        for p in ["dd/MM/yyyy", "d MMMM yyyy", "dddd d MMM yy", "HH:mm:ss", "h:mm AM/PM", "d' de 'MMMM', l''an 'yyyy"] {
            let mut style = Element::new("number:date-style");
            elements(p).into_iter().for_each(|e| style.push(e));
            assert_eq!(picture(&style, "fr-FR"), p);
        }
    }
}
