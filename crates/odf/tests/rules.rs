//! Rules taken from what LibreOffice shows, on small documents written by hand.

use rt_core::Length;
use rt_document::*;

fn read(styles: &str, body: &str) -> Document {
    let namespaces: String = ["office", "text", "table", "style"]
        .iter()
        .map(|p| format!(" xmlns:{p}=\"urn:oasis:names:tc:opendocument:xmlns:{p}:1.0\""))
        .collect();
    let xml = format!(
        "<office:document{namespaces} xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\">\
         <office:automatic-styles>{styles}<style:page-layout style:name=\"pm\"><style:page-layout-properties \
         fo:page-width=\"21cm\" fo:page-height=\"29.7cm\" fo:margin=\"2cm\"/></style:page-layout></office:automatic-styles>\
         <office:master-styles><style:master-page style:name=\"Standard\" style:page-layout-name=\"pm\"/></office:master-styles>\
         <office:body><office:text>{body}</office:text></office:body></office:document>"
    );
    rt_odf::read(xml.as_bytes()).unwrap_or_default()
}

fn table_of(properties: &str, columns: &str) -> Table {
    let styles = format!(
        "<style:style style:name=\"t\" style:family=\"table\"><style:table-properties {properties}/></style:style>\
         <style:style style:name=\"a\" style:family=\"table-column\"><style:table-column-properties style:rel-column-width=\"3000*\"/></style:style>\
         <style:style style:name=\"b\" style:family=\"table-column\"><style:table-column-properties style:rel-column-width=\"1000*\"/></style:style>\
         <style:style style:name=\"w\" style:family=\"table-column\"><style:table-column-properties style:column-width=\"3cm\"/></style:style>"
    );
    let cell = "<table:table-cell><text:p/></table:table-cell>";
    let body = format!("<table:table table:style-name=\"t\">{columns}<table:table-row>{cell}{cell}</table:table-row></table:table>");
    let doc = read(&styles, &body);
    let table = doc.sections[0].blocks.iter().find_map(|b| b.as_table().cloned());
    table.unwrap_or_else(|| Table::new(1, 1, Length::ZERO))
}

const SHARES: &str = "<table:table-column table:style-name=\"a\"/><table:table-column table:style-name=\"b\"/>";

#[test]
fn a_table_fills_the_room_unless_it_has_a_width_and_is_not_on_the_margins() {
    for properties in ["", "table:align=\"margins\" style:width=\"5cm\"", "table:align=\"center\"", "style:width=\"5cm\""] {
        let table = table_of(properties, SHARES);
        assert_eq!(table.props.width, TableWidth::Relative(1.0), "{properties}");
        assert_eq!(table.grid, [Length::cm(12.75), Length::cm(4.25)], "{properties}");
    }
    let table = table_of("table:align=\"left\" style:width=\"8cm\"", SHARES);
    assert_eq!((table.props.width, table.grid), (TableWidth::Fixed(Length::cm(8.0)), vec![Length::cm(6.0), Length::cm(2.0)]));
    let table = table_of("table:align=\"center\" style:rel-width=\"50%\"", SHARES);
    assert_eq!(table.props.width, TableWidth::Relative(0.5));
    let table = table_of("table:align=\"margins\" fo:margin-left=\"1cm\" fo:margin-right=\"2cm\"", SHARES);
    assert_eq!((table.props.width, table.props.indent), (TableWidth::Fixed(Length::cm(14.0)), Length::cm(1.0)));
}

#[test]
fn columns_without_shares_keep_their_proportions_or_split_the_room() {
    let table = table_of("", "<table:table-column table:style-name=\"w\" table:number-columns-repeated=\"2\"/>");
    assert_eq!(table.grid, [Length::cm(3.0), Length::cm(3.0)]);
    let table = table_of("", "<table:table-column table:number-columns-repeated=\"2\"/>");
    assert_eq!(table.grid, [Length::cm(8.5), Length::cm(8.5)]);
}

fn results(body: &str) -> Vec<String> {
    let doc = read("", body);
    let inlines = doc.sections[0].blocks.iter().filter_map(|b| b.as_paragraph()).flat_map(|p| &p.inlines);
    inlines.filter_map(|i| if let Inline::Field(f) = i { Some(f.result.clone()) } else { None }).collect()
}

#[test]
fn data_fields_show_what_libreoffice_shows() {
    let body = "<text:user-field-decls><text:user-field-decl text:name=\"u\" office:value-type=\"string\" office:string-value=\"declared\"/>\
        </text:user-field-decls><text:p><text:user-field-get text:name=\"u\">stale</text:user-field-get>\
        <text:user-field-get text:name=\"u\" text:display=\"none\">x</text:user-field-get>\
        <text:variable-set text:name=\"v\" office:value-type=\"string\">first</text:variable-set>\
        <text:variable-get text:name=\"v\">old</text:variable-get>\
        <text:variable-set text:name=\"v\" text:display=\"none\" office:string-value=\"second\"/>\
        <text:variable-get text:name=\"v\">old</text:variable-get>\
        <text:sender-lastname text:fixed=\"false\">gone</text:sender-lastname>\
        <text:sender-company text:fixed=\"true\">kept</text:sender-company>\
        <text:conditional-text text:condition=\"ooow:1==0\" text:string-value-if-true=\"y\" text:string-value-if-false=\"n\">stored</text:conditional-text></text:p>";
    let expected = ["declared", "", "first", "first", "", "second", "", "kept", "stored"];
    assert_eq!(results(body), expected);
    let doc = read("", body);
    let again = rt_odf::write_flat(&doc).map(|w| String::from_utf8_lossy(&w).into_owned()).unwrap_or_default();
    assert!(again.contains("<text:variable-decl ") && again.contains("<text:user-field-decl "), "{again}");
    let back = rt_odf::read(again.as_bytes()).unwrap_or_default();
    assert_eq!(back.plain_text(), doc.plain_text());
}

#[test]
fn a_font_the_file_does_not_declare_is_ignored() {
    let style = "<style:style style:name=\"f\" style:family=\"text\"><style:text-properties style:font-name=\"Carlito\"/></style:style>";
    let doc = read(style, "<text:p><text:span text:style-name=\"f\">x</text:span></text:p>");
    let paragraph = doc.sections[0].blocks[0].as_paragraph();
    let format = paragraph.map(|p| doc.char_format(p, &p.runs[0]));
    assert!(format.is_some_and(|f| f.font == "Liberation Serif" && f.size == Length::pt(12.0)));
}

#[test]
fn tables_share_borders_only_when_their_model_says_so() {
    assert_eq!(table_of("table:border-model=\"collapsing\"", SHARES).props.spacing, Length::ZERO);
    assert!(table_of("", SHARES).props.spacing > Length::ZERO);
}
