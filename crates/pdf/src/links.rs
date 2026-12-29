//! Clickable areas and the outline.

use crate::units;
use krilla::action::{Action, LinkAction};
use krilla::annotation::{Annotation, LinkAnnotation, Target};
use krilla::destination::{Destination, XyzDestination};
use krilla::geom::Point;
use krilla::outline::{Outline, OutlineNode};
use rt_scene::{Link, LinkTarget};

/// PDF/A limits strings to 32767 bytes; real addresses are far shorter.
const MAX_URL: usize = 8192;
const MAX_TITLE: usize = 1000;
/// Deeper bookmark levels are attached to this one.
const MAX_LEVEL: u8 = 10;

pub fn annotation(link: &Link, page_count: usize) -> Option<Annotation> {
    let target = match &link.target {
        LinkTarget::Url(url) => Target::Action(Action::Link(LinkAction::new(address(url)?))),
        // krilla panics on a page that does not exist.
        LinkTarget::Page { index, at } if *index < page_count => {
            Target::Destination(Destination::Xyz(XyzDestination::new(*index, units::point(*at))))
        }
        LinkTarget::Page { .. } => return None,
    };
    let area = units::rect(link.area)?;
    Some(Annotation::new_link(LinkAnnotation::new(area, target), None))
}

/// The address in ASCII, as PDF requires; `None` for one that would run code.
fn address(url: &str) -> Option<String> {
    let url = url.trim();
    let scheme: String = url.chars().filter(|c| !c.is_ascii_control() && *c != ' ').take(11).collect::<String>().to_ascii_lowercase();
    if url.is_empty() || url.len() > MAX_URL || ["javascript:", "vbscript:", "data:"].iter().any(|s| scheme.starts_with(s)) {
        return None;
    }
    let mut out = String::with_capacity(url.len());
    for byte in url.bytes() {
        if byte.is_ascii_graphic() {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    Some(out)
}

/// A tree from a flat list of levels; a level without parent hangs from the nearest one above.
pub fn outline(bookmarks: &[(u8, String, usize)], page_count: usize) -> Option<Outline> {
    let mut outline = Outline::new();
    let mut open: Vec<(u8, OutlineNode)> = Vec::new();
    let mut close = |open: &mut Vec<(u8, OutlineNode)>, level: u8| {
        while let Some((_, node)) = open.pop_if(|(l, _)| *l >= level) {
            match open.last_mut() {
                Some((_, parent)) => parent.push_child(node),
                None => outline.push_child(node),
            }
        }
    };
    let mut any = false;
    for (level, title, page) in bookmarks.iter().filter(|(_, _, page)| *page < page_count) {
        let level = (*level).min(MAX_LEVEL);
        close(&mut open, level);
        let title = title.chars().take(MAX_TITLE).collect();
        open.push((level, OutlineNode::new(title, XyzDestination::new(*page, Point::from_xy(0.0, 0.0))).with_open(level <= 1)));
        any = true;
    }
    close(&mut open, 0);
    any.then_some(outline)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_ascii_and_harmless() {
        assert_eq!(address(" https://é.fr/a b ").as_deref(), Some("https://%C3%A9.fr/a%20b"));
        assert_eq!(address("Java\tScript:alert(1)"), None);
        assert_eq!(address(""), None);
        assert_eq!(address(&"a".repeat(MAX_URL + 1)), None);
    }
}
