//! OpenDocument puts a paragraph border inside its margins and pushes the text in; the model keeps
//! the text at its indents and draws the border outside them. The indents change by that much.

use rt_core::Length;
use rt_document::{Border, BorderStyle, Borders, ParaProps, StyleId, StyleSheet};

/// Which way the indents are converted.
#[derive(Clone, Copy)]
pub enum To {
    Model,
    File,
}

/// What a paragraph gets from the style `id` and its ancestors.
pub fn inherited(sheet: &StyleSheet, id: Option<&StyleId>) -> ParaProps {
    let mut all = sheet.default_para.clone();
    for style in id.map(|id| sheet.chain(id)).unwrap_or_default().iter().rev() {
        all.apply(&style.para);
    }
    all
}

/// Room of the left and right borders.
fn insets(borders: Option<Borders>) -> (Length, Length) {
    let room = |b: Option<Border>| {
        let visible = b.filter(|b| b.style != BorderStyle::None && b.width > Length::ZERO);
        // Files are not to be trusted with sums.
        let limit = Length::inches(20.0);
        visible.map_or(Length::ZERO, |b| b.width.min(limit) + b.padding.min(limit))
    };
    borders.map_or_else(Default::default, |b| (room(b.start), room(b.end)))
}

/// Converts the indents of `props`, set on top of `parent`, which is as the model holds it.
pub fn convert(props: &mut ParaProps, parent: &ParaProps, to: To) {
    if props.borders.is_none() && props.indent_start.is_none() && props.indent_end.is_none() {
        return;
    }
    let (old, new) = (insets(parent.borders), insets(props.borders.or(parent.borders)));
    if old == Default::default() && new == Default::default() {
        return;
    }
    let side = |own: Option<Length>, inherited: Option<Length>, old: Length, new: Length| {
        let inherited = inherited.unwrap_or_default();
        Some(match to {
            To::Model => Length(own.map_or(inherited.0.saturating_sub(old.0), |v| v.0).saturating_add(new.0)),
            To::File => Length(own.unwrap_or(inherited).0.saturating_sub(new.0)),
        })
    };
    // `left` and `right` of the file are the start and end of the model.
    props.indent_start = side(props.indent_start, parent.indent_start, old.0, new.0);
    props.indent_end = side(props.indent_end, parent.indent_end, old.1, new.1);
}

/// Converts the indents of every paragraph style read from a file.
pub fn convert_styles(sheet: &mut StyleSheet) {
    // Each style from the raw values of its parents, before any of them changes.
    let changed: Vec<(StyleId, ParaProps)> = sheet
        .styles
        .iter()
        .filter_map(|(id, style)| {
            let raw = inherited(sheet, style.based_on.as_ref());
            let mut parent = raw.clone();
            let (left, right) = insets(raw.borders);
            parent.indent_start = Some(Length(raw.indent_start.unwrap_or_default().0.saturating_add(left.0)));
            parent.indent_end = Some(Length(raw.indent_end.unwrap_or_default().0.saturating_add(right.0)));
            let mut props = style.para.clone();
            convert(&mut props, &parent, To::Model);
            (props != style.para).then(|| (id.clone(), props))
        })
        .collect();
    for (id, props) in changed {
        if let Some(style) = sheet.styles.get_mut(&id) {
            style.para = props;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_border_moves_the_indents_and_back() {
        let line = Border { style: BorderStyle::Single, width: Length::pt(3.0), color: None, padding: Length::pt(2.0) };
        let borders = Borders { start: Some(line), end: Some(line), ..Borders::default() };
        let parent = ParaProps { indent_start: Some(Length::pt(10.0)), ..ParaProps::default() };
        let mut props = ParaProps { borders: Some(borders), ..ParaProps::default() };
        convert(&mut props, &parent, To::Model);
        assert_eq!((props.indent_start, props.indent_end), (Some(Length::pt(15.0)), Some(Length::pt(5.0))));
        convert(&mut props, &parent, To::File);
        assert_eq!((props.indent_start, props.indent_end), (Some(Length::pt(10.0)), Some(Length::ZERO)));
    }
}
