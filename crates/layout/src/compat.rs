//! Rules that differ with the program a document was written by.

use rt_document::{Block, Document, Inline, OBJECT, Paragraph};

/// True when the document follows the rules of Word rather than those of OpenDocument.
pub(crate) fn word(doc: &Document) -> bool {
    // Set by the importers of Microsoft formats until the model can say it.
    doc.meta.custom.contains_key(crate::COLLAPSE_SPACING)
}

/// True for a document read from a `.docx`.
pub(crate) fn docx(doc: &Document) -> bool {
    doc.meta.custom.contains_key(crate::FROM_DOCX)
}

/// Whether two neighbouring paragraphs keep the larger of their spaces instead of both.
pub(crate) fn collapses_spacing(doc: &Document) -> bool {
    word(doc) && !doc.meta.custom.contains_key(crate::ADD_SPACING)
}

/// Whether columns are evened out at the end of the text, as for the sections of OpenDocument.
pub(crate) fn balances_at_end(doc: &Document) -> bool {
    !word(doc) && doc.meta.custom.contains_key("rt:balance-columns")
}

/// Whether justified lines may narrow their spaces to keep one more word, as Word 2013 and later do.
pub(crate) fn shrinks_justified(doc: &Document) -> bool {
    doc.meta.custom.contains_key(crate::SHRINK_JUSTIFIED) || word(doc) && doc.settings.compatibility >= 15
}

/// Whether body paragraph `index` only carries the end of a section of Word, and so takes no room.
/// A section holding nothing else still has its line.
pub(crate) fn section_mark(doc: &Document, index: usize, p: &Paragraph) -> bool {
    let empty = p.text.chars().all(|c| c == OBJECT)
        && p.inlines.iter().all(|i| matches!(i, Inline::Unknown { fallback, .. } if fallback.is_empty()));
    let last_of_several = |(section, block): (usize, usize)| {
        section + 1 < doc.sections.len() && block > 0 && doc.sections.get(section).is_some_and(|s| block + 1 == s.blocks.len())
    };
    empty && docx(doc) && doc.list_of(p).is_none() && doc.locate(index).is_some_and(last_of_several)
}

/// Whether a table of a Word document asks for a new page through the first paragraph of its first cell.
pub(crate) fn breaks_before(doc: &Document, table: &Block) -> bool {
    let cell = table.as_table().and_then(|t| t.rows.first()?.cells.first());
    let first = cell.and_then(|c| c.blocks.first()?.as_paragraph());
    docx(doc) && first.is_some_and(|p| doc.para_format(p).page_break_before)
}
