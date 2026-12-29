use crate::{
    Alignment, Borders, CharProps, Document, DropCap, LineSpacing, ListRef, ParaProps, Paragraph, Run, Shading, StyleId, StyleKind,
    TabAlign, TabStop, Underline, UnderlineStyle, VerticalPosition,
};
use rt_core::{Color, Language, Length};

/// Character formatting with every inherited value filled in.
#[derive(Clone, PartialEq, Debug)]
pub struct CharFormat {
    pub font: String,
    pub font_asian: Option<String>,
    pub font_complex: Option<String>,
    pub size: Length,
    pub bold: bool,
    pub italic: bool,
    pub underline: Underline,
    pub strike: bool,
    pub double_strike: bool,
    pub color: Option<Color>,
    pub highlight: Option<Color>,
    pub position: VerticalPosition,
    pub small_caps: bool,
    pub all_caps: bool,
    pub hidden: bool,
    pub outline: bool,
    pub shadow: bool,
    pub spacing: Length,
    pub scale: f64,
    pub kerning: bool,
    pub language: Language,
}

/// Paragraph formatting with every inherited value filled in.
#[derive(Clone, PartialEq, Debug)]
pub struct ParaFormat {
    pub alignment: Alignment,
    pub indent_start: Length,
    pub indent_end: Length,
    pub indent_first: Length,
    pub space_before: Length,
    pub space_after: Length,
    pub contextual_spacing: bool,
    pub line_spacing: LineSpacing,
    /// Sorted, without cleared stops.
    pub tabs: Vec<TabStop>,
    pub keep_with_next: bool,
    pub keep_together: bool,
    pub page_break_before: bool,
    pub orphans: u8,
    pub widows: u8,
    pub hyphenate: bool,
    pub right_to_left: bool,
    pub borders: Borders,
    pub shading: Shading,
    pub outline_level: u8,
    pub drop_cap: Option<DropCap>,
}

impl Document {
    /// List of the paragraph, set directly or by its style. A direct [`ListRef`] of level 0 with id 0 removes it.
    pub fn list_of(&self, p: &Paragraph) -> Option<ListRef> {
        p.list.or_else(|| self.styles.chain(&p.style).iter().find_map(|s| s.list)).filter(|l| l.list.0 != 0)
    }

    pub fn para_format(&self, p: &Paragraph) -> ParaFormat {
        let mut all = self.styles.default_para.clone();
        let mut tabs = all.tabs.take().unwrap_or_default();
        let mut add = |all: &mut ParaProps, over: &ParaProps| {
            all.apply(over);
            for tab in over.tabs.iter().flatten() {
                tabs.retain(|t| t.position != tab.position);
                if tab.align != TabAlign::Clear {
                    tabs.push(*tab)
                }
            }
        };
        for style in self.styles.chain(&p.style).iter().rev() {
            add(&mut all, &style.para)
        }
        if let Some(level) = self.list_of(p).and_then(|l| self.lists.get(&l.list)?.levels.get(usize::from(l.level))) {
            add(&mut all, &level.para)
        }
        add(&mut all, &p.props);
        tabs.sort_by_key(|t| t.position);
        ParaFormat {
            alignment: all.alignment.unwrap_or(Alignment::Start),
            indent_start: all.indent_start.unwrap_or_default(),
            indent_end: all.indent_end.unwrap_or_default(),
            indent_first: all.indent_first.unwrap_or_default(),
            space_before: all.space_before.unwrap_or_default(),
            space_after: all.space_after.unwrap_or_default(),
            contextual_spacing: all.contextual_spacing.unwrap_or(false),
            line_spacing: all.line_spacing.unwrap_or(LineSpacing::Proportional(1.0)),
            tabs,
            keep_with_next: all.keep_with_next.unwrap_or(false),
            keep_together: all.keep_together.unwrap_or(false),
            page_break_before: all.page_break_before.unwrap_or(false),
            orphans: all.orphans.unwrap_or(0),
            widows: all.widows.unwrap_or(0),
            hyphenate: all.hyphenate.unwrap_or(self.settings.hyphenate),
            right_to_left: all.right_to_left.unwrap_or(false),
            borders: all.borders.unwrap_or_default(),
            shading: all.shading.unwrap_or_default(),
            outline_level: all.outline_level.unwrap_or(0),
            drop_cap: all.drop_cap,
        }
    }

    /// Format of a run of `p`. Order: defaults, paragraph style, character style, direct formatting.
    pub fn char_format(&self, p: &Paragraph, run: &Run) -> CharFormat {
        self.fill(&p.style, run.style.as_ref(), &run.props)
    }

    /// Format of the paragraph mark, used for an empty paragraph.
    pub fn mark_format(&self, p: &Paragraph) -> CharFormat {
        self.fill(&p.style, None, &p.mark)
    }

    fn fill(&self, para: &StyleId, char: Option<&StyleId>, direct: &CharProps) -> CharFormat {
        let mut all = self.styles.default_char.clone();
        for style in self.styles.chain(para).iter().rev() {
            all.apply(&style.char)
        }
        if let Some(id) = char {
            for style in self.styles.chain(id).iter().rev().filter(|s| s.kind == StyleKind::Character) {
                all.apply(&style.char)
            }
        }
        all.apply(direct);
        CharFormat {
            font: all.font.unwrap_or_else(|| "Carlito".into()),
            font_asian: all.font_asian,
            font_complex: all.font_complex,
            size: all.size.unwrap_or(Length::pt(11.0)),
            bold: all.bold.unwrap_or(false),
            italic: all.italic.unwrap_or(false),
            underline: all.underline.unwrap_or(Underline { style: UnderlineStyle::None, color: None, words_only: false }),
            strike: all.strike.unwrap_or(false),
            double_strike: all.double_strike.unwrap_or(false),
            color: all.color.flatten(),
            highlight: all.highlight.flatten(),
            position: all.position.unwrap_or(VerticalPosition::Baseline),
            small_caps: all.small_caps.unwrap_or(false),
            all_caps: all.all_caps.unwrap_or(false),
            hidden: all.hidden.unwrap_or(false),
            outline: all.outline.unwrap_or(false),
            shadow: all.shadow.unwrap_or(false),
            spacing: all.spacing.unwrap_or_default(),
            scale: all.scale.unwrap_or(1.0),
            kerning: all.kerning.unwrap_or(true),
            language: all.language.unwrap_or_else(|| self.settings.language.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Block, TabLeader};
    use std::sync::Arc;

    #[test]
    fn a_heading_inherits_and_overrides() {
        let doc = Document::new();
        let p = Paragraph {
            props: ParaProps { alignment: Some(Alignment::Center), ..ParaProps::default() },
            ..Paragraph::styled("Titre", "Heading1")
        };
        let (para, char) = (doc.para_format(&p), doc.char_format(&p, &p.runs[0]));
        assert_eq!((para.alignment, para.outline_level, para.keep_with_next, para.widows), (Alignment::Center, 1, true, 2));
        assert_eq!((char.size, char.bold, char.font.as_str()), (Length::pt(20.0), true, "Carlito"));
    }

    #[test]
    fn a_style_loop_stops() {
        let mut doc = Document::new();
        let sheet = Arc::make_mut(&mut doc.styles);
        if let Some(s) = sheet.styles.get_mut(&StyleId::normal()) {
            s.based_on = Some(StyleId::heading(1))
        }
        assert_eq!(doc.styles.chain(&StyleId::heading(1)).len(), 2);
    }

    #[test]
    fn a_cleared_tab_disappears() {
        let tab = |cm, align| TabStop { position: Length::cm(cm), align, leader: TabLeader::None };
        let mut doc = Document::new();
        if let Some(s) = Arc::make_mut(&mut doc.styles).styles.get_mut(&StyleId::normal()) {
            s.para.tabs = Some(vec![tab(4.0, TabAlign::End), tab(2.0, TabAlign::Start)])
        }
        let p =
            Paragraph { props: ParaProps { tabs: Some(vec![tab(4.0, TabAlign::Clear)]), ..ParaProps::default() }, ..Paragraph::default() };
        assert_eq!(doc.para_format(&p).tabs, vec![tab(2.0, TabAlign::Start)]);
        assert!(matches!(&*doc.sections[0].blocks[0], Block::Paragraph(_)));
    }
}
