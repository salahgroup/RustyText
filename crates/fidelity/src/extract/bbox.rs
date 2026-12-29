use super::Word;
use quick_xml::Reader;
use quick_xml::XmlVersion;
use quick_xml::events::{BytesStart, Event};

/// Reads the output of `pdftotext -bbox-layout`: one list of words per page.
pub fn parse_bbox(html: &str) -> Result<Vec<Vec<Word>>, String> {
    let mut reader = Reader::from_str(html);
    reader.config_mut().check_end_names = false;
    let mut pages: Vec<Vec<Word>> = Vec::new();
    let mut word: Option<Word> = None;
    let mut line = 0;
    loop {
        match reader.read_event().map_err(|e| format!("bad pdftotext output: {e}"))? {
            Event::Start(tag) => match tag.name().as_ref() {
                "page" => {
                    pages.push(Vec::new());
                    line = 0;
                }
                "line" => line += 1,
                "word" => word = Some(start_word(&tag, line)?),
                _ => {}
            },
            // A page without text is written as an empty element.
            Event::Empty(tag) if tag.name().as_ref() == "page" => pages.push(Vec::new()),
            Event::Text(text) => {
                if let Some(word) = &mut word {
                    word.text.push_str(&text.xml_content(XmlVersion::Implicit1_0));
                }
            }
            Event::GeneralRef(entity) => {
                if let Some(word) = &mut word {
                    let c = match entity.resolve_char_ref().map_err(|e| e.to_string())? {
                        Some(c) => Some(c),
                        None => predefined(&entity),
                    };
                    word.text.extend(c);
                }
            }
            Event::End(tag) if tag.name().as_ref() == "word" => {
                if let (Some(word), Some(page)) = (word.take(), pages.last_mut()) {
                    page.push(word);
                }
            }
            Event::Eof => return Ok(pages),
            _ => {}
        }
    }
}

fn predefined(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => None,
    }
}

fn start_word(tag: &BytesStart<'_>, line: usize) -> Result<Word, String> {
    let number = |name: &str| -> Result<f64, String> {
        let attribute = tag.try_get_attribute(name).map_err(|e| e.to_string())?;
        attribute.and_then(|a| a.value.parse::<f64>().ok()).filter(|v| v.is_finite()).ok_or_else(|| format!("word without a valid {name}"))
    };
    Ok(Word { text: String::new(), x_min: number("xMin")?, y_min: number("yMin")?, x_max: number("xMax")?, y_max: number("yMax")?, line })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_lines_and_entities_are_read() {
        let html = r#"<!DOCTYPE html><html><body><doc>
          <page width="595" height="842"><flow><block><line>
            <word xMin="1" yMin="2" xMax="3" yMax="4">a&amp;b</word><word xMin="5" yMin="2" xMax="6" yMax="4">é&#60;</word>
          </line><line><word xMin="1" yMin="9" xMax="3" yMax="11">x</word></line></block></flow></page>
          <page width="595" height="842"/></doc></body></html>"#;
        let pages = parse_bbox(html).unwrap_or_default();
        assert_eq!(pages.iter().map(Vec::len).collect::<Vec<_>>(), [3, 0]);
        let seen: Vec<(&str, usize)> = pages[0].iter().map(|w| (w.text.as_str(), w.line)).collect();
        assert_eq!(seen, [("a&b", 1), ("é<", 1), ("x", 2)]);
        assert_eq!((pages[0][1].x_min, pages[0][2].y_max), (5.0, 11.0));
        assert!(parse_bbox("<page><word xMin=\"nan\">a</word></page>").is_err());
    }
}
