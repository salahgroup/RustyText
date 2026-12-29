//! Lists the formatting a file holds that the model has no field for, so that nothing disappears unsaid.

use crate::values::on;
use crate::xml::Element;
use std::collections::BTreeSet;

/// For each container, the children that are read or that only matter to the editor which wrote them.
const HANDLED: &[(&str, &str)] = &[
    (
        "w:rPr",
        "rStyle rFonts b bCs i iCs caps smallCaps strike dstrike outline shadow vanish color spacing w kern position sz highlight u \
         shd vertAlign lang rPrChange ins del moveFrom moveTo noProof rtl cs",
    ),
    (
        "w:pPr",
        "pStyle keepNext keepLines pageBreakBefore framePr widowControl numPr pBdr shd tabs suppressAutoHyphens bidi spacing ind \
         contextualSpacing jc outlineLvl rPr sectPr pPrChange",
    ),
    (
        "w:tblPr",
        "tblStyle tblpPr bidiVisual tblW jc tblCellSpacing tblInd tblBorders shd tblLayout tblCellMar tblLook tblStyleRowBandSize \
         tblStyleColBandSize",
    ),
    ("w:trPr", "cantSplit trHeight tblHeader gridBefore gridAfter wBefore wAfter cnfStyle ins del"),
    ("w:tcPr", "cnfStyle tcW gridSpan hMerge vMerge tcBorders shd tcMar vAlign"),
    ("w:sectPr", "headerReference footerReference type pgSz pgMar pgBorders lnNumType pgNumType cols vAlign titlePg textDirection docGrid"),
    ("w:lvl", "start numFmt suff lvlText lvlJc pPr rPr pStyle"),
    (
        "w:settings",
        "displayBackgroundShape trackRevisions defaultTabStop autoHyphenation evenAndOddHeaders footnotePr endnotePr compat \
         themeFontLang zoom proofState rsids mathPr clrSchemeMapping shapeDefaults decimalSymbol listSeparator attachedTemplate \
         characterSpacingControl",
    ),
];

/// Attributes of kept elements that are read only in part.
fn partly(e: &Element) -> Option<&'static str> {
    match e.name.as_str() {
        "w:framePr" if e.attr("w:dropCap").is_none_or(|v| v == "none") => Some("text frame around a paragraph"),
        "w:br" if e.attr("w:clear").is_some_and(|v| v != "none") => Some("line break that clears floating objects"),
        "a:gradFill" => Some("gradient fill shown with its first colour"),
        "a:effectLst" if !e.children.is_empty() => Some("drawing effects"),
        "w:rFonts" if e.attr("w:asciiTheme").is_some() => Some("link between fonts and the theme"),
        "w:color" | "w:shd" if e.attr("w:themeColor").or_else(|| e.attr("w:themeFill")).is_some() => {
            Some("link between colours and the theme")
        }
        "w:tbl" | "w:tr" if e.child("w:sdt").is_some() => Some("content control around table rows or cells"),
        "w:tblStylePr" => Some("conditional table style, turned into cell formatting"),
        _ => None,
    }
}

/// An entry for a child nobody reads, unless it says nothing.
fn unread(container: &Element, child: &Element) -> Option<String> {
    match child.name.as_str() {
        // Switched off, which is what its absence means.
        "w:suppressLineNumbers" | "w:formProt" | "w:mirrorMargins" | "w:emboss" | "w:imprint" if !on(child.val()) => None,
        // The size for complex scripts is only lost when it differs.
        "w:szCs" if child.val() == container.child_val("w:sz") => None,
        // Variables of the macros of the writing application.
        "w:docVars" => None,
        "w:kinsoku" | "w:overflowPunct" | "w:autoSpaceDE" | "w:autoSpaceDN" => Some("East Asian typography settings".into()),
        name => Some(format!("{name} in {}", container.name)),
    }
}

pub(super) fn scan(e: &Element, out: &mut BTreeSet<String>) {
    if let Some(loss) = partly(e) {
        out.insert(loss.to_owned());
    }
    if let Some((_, handled)) = HANDLED.iter().find(|h| h.0 == e.name) {
        for child in e.elements() {
            let read = child.name.strip_prefix("w:").is_none_or(|local| handled.split_whitespace().any(|h| h == local));
            if !read {
                out.extend(unread(e, child));
            }
        }
    }
    e.elements().for_each(|c| scan(c, out));
}
