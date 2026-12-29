//! Room the model cannot hold, kept for the layout.

#![allow(clippy::unwrap_used)] // A test fails by panicking.

/// A flat document with a table that asks for room below and a header that keeps a gap to the text.
const FLAT: &str = r#"<office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
 xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
 xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0"
 office:mimetype="application/vnd.oasis.opendocument.text">
<office:automatic-styles>
<style:style style:name="T" style:family="table"><style:table-properties fo:margin-top="0in" fo:margin-bottom="1in"/></style:style>
<style:page-layout style:name="P"><style:page-layout-properties fo:margin-top="1in"/>
<style:header-style><style:header-footer-properties fo:min-height="0.5in" fo:margin-bottom="0.25in"/></style:header-style>
</style:page-layout>
</office:automatic-styles>
<office:master-styles><style:master-page style:name="Standard" style:page-layout-name="P">
<style:header><text:p>head</text:p></style:header></style:master-page></office:master-styles>
<office:body><office:text><table:table table:style-name="T"><table:table-column/><table:table-row><table:table-cell><text:p>a</text:p>
</table:table-cell></table:table-row></table:table><text:p>after</text:p></office:text></office:body></office:document>"#;

#[test]
fn table_margins_and_the_header_gap_are_kept() {
    let doc = rt_odf::read(FLAT.as_bytes()).unwrap();
    let value = |prefix: &str| doc.meta.custom.iter().find(|(k, _)| k.starts_with(prefix)).map(|(_, v)| v.as_str());
    assert_eq!(value("rt:table-space:"), Some("0 914400"));
    assert_eq!(value("rt:header-gap:"), Some("228600 0"));
}

#[test]
fn a_raster_copy_is_preferred_to_its_metafile() {
    let frame = r#"<draw:frame><draw:image xlink:href="Pictures/a.wmf"><office:binary-data>183GmgAA</office:binary-data></draw:image>
<draw:image xlink:href="Pictures/a.png"><office:binary-data>iVBORw0KGgo=</office:binary-data></draw:image></draw:frame>"#;
    let text = FLAT.replace("<text:p>after</text:p>", &format!("<text:p>{frame}</text:p>")).replace(
        "<office:document ",
        r#"<office:document xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:xlink="http://www.w3.org/1999/xlink" "#,
    );
    let doc = rt_odf::read(text.as_bytes()).unwrap();
    assert_eq!(doc.media.values().map(|m| m.mime.as_str()).collect::<Vec<_>>(), ["image/png"]);
}

#[test]
fn a_gradient_fills_with_its_mean_colour() {
    let styles = r##"<office:styles><draw:gradient draw:name="G" draw:start-color="#000000" draw:end-color="#80ff40"/></office:styles>
<office:automatic-styles><style:style style:name="F" style:family="graphic"><style:graphic-properties draw:fill="gradient" draw:fill-gradient-name="G"/></style:style>"##;
    let frame = r#"<text:p><draw:frame draw:style-name="F"><draw:text-box><text:p/></draw:text-box></draw:frame></text:p>"#;
    let text = FLAT
        .replace("<office:automatic-styles>", styles)
        .replace("<text:p>after</text:p>", frame)
        .replace("<office:document ", r#"<office:document xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" "#);
    let doc = rt_odf::read(text.as_bytes()).unwrap();
    assert!(format!("{:?}", doc.sections[0].blocks).contains("fill: Some(Color { r: 64, g: 127, b: 32, a: 255 })"));
}

#[test]
fn a_break_in_the_first_cell_moves_the_table() {
    let style = r#"<office:automatic-styles><style:style style:name="B" style:family="paragraph"><style:paragraph-properties fo:break-before="page"/></style:style>"#;
    let text = FLAT
        .replace("<office:automatic-styles>", style)
        .replace("<text:p>a</text:p>", r#"<text:p text:style-name="B">a</text:p>"#)
        .replace("<office:text>", "<office:text><text:p>before</text:p>");
    let doc = rt_odf::read(text.as_bytes()).unwrap();
    let first = doc.sections[0].blocks[0].as_paragraph().unwrap();
    assert_eq!(first.inlines, [rt_document::Inline::PageBreak]);
}

#[test]
fn a_share_of_a_font_size_refers_to_the_parent_style() {
    let styles = r#"<office:styles>
<style:style style:name="Child" style:family="paragraph" style:parent-style-name="Big"><style:text-properties fo:font-size="150%"/></style:style>
<style:style style:name="Big" style:family="paragraph"><style:text-properties fo:font-size="20pt"/></style:style>
</office:styles><office:automatic-styles>"#;
    let text = FLAT
        .replace("<office:automatic-styles>", styles)
        .replace("<text:p>after</text:p>", r#"<text:p text:style-name="Child">x</text:p>"#);
    let doc = rt_odf::read(text.as_bytes()).unwrap();
    let child = doc.styles.styles.values().find(|s| s.name == "Child").unwrap();
    assert_eq!(child.char.size, Some(rt_core::Length::pt(30.0)));
}

#[test]
fn a_page_border_takes_its_room_inside_the_margins() {
    let text = FLAT.replace(r#"fo:margin-top="1in""#, r#"fo:margin-top="1in" fo:border="2pt solid #000000" fo:padding="3pt""#);
    let doc = rt_odf::read(text.as_bytes()).unwrap();
    let page = &doc.sections[0].page;
    assert_eq!(page.header_distance, rt_core::Length::pt(77.0));
    // Writing and reading again adds the room only once.
    let again = rt_odf::read(&rt_odf::write_flat(&doc).unwrap()).unwrap();
    assert_eq!(again.sections[0].page.margins, page.margins);
}

#[test]
fn the_padding_of_a_side_without_a_line_comes_back() {
    let style = r##"<office:automatic-styles><style:style style:name="B" style:family="paragraph">
<style:paragraph-properties fo:padding="2pt" fo:border-top="none" fo:border-bottom="1pt solid #000000"/></style:style>"##;
    let text = FLAT.replace("<office:automatic-styles>", style).replace("<text:p>after", r#"<text:p text:style-name="B">after"#);
    let doc = rt_odf::read(text.as_bytes()).unwrap();
    let top = |doc: &rt_document::Document| doc.sections[0].blocks[1].as_paragraph().unwrap().props.borders.unwrap().top;
    assert_eq!(top(&doc).map(|b| b.padding), Some(rt_core::Length::pt(2.0)));
    let again = rt_odf::read(&rt_odf::write(&doc).unwrap()).unwrap();
    assert_eq!(top(&again), top(&doc));
}

#[test]
fn a_first_page_layout_of_its_own_is_written_as_a_master_of_its_own() {
    let masters = r#"<office:master-styles><style:master-page style:name="First" style:page-layout-name="Q" style:next-style-name="Standard">
<style:header><text:p>first</text:p></style:header></style:master-page>"#;
    let text = FLAT
        .replace("<office:master-styles>", masters)
        .replace(
            "</office:automatic-styles>",
            r#"<style:page-layout style:name="Q"><style:page-layout-properties fo:margin-top="3in" fo:margin-left="2in"/></style:page-layout>
<style:style style:name="S" style:family="paragraph" style:master-page-name="First"/></office:automatic-styles>"#,
        )
        .replace("<office:text>", r#"<office:text><text:p text:style-name="S">one</text:p>"#);
    let doc = rt_odf::read(text.as_bytes()).unwrap();
    let first = |doc: &rt_document::Document| doc.meta.custom.iter().find(|(k, _)| k.starts_with("rt:first-page")).map(|(_, v)| v.clone());
    assert!(first(&doc).is_some());
    let again = rt_odf::read(&rt_odf::write(&doc).unwrap()).unwrap();
    assert_eq!(first(&again), first(&doc));
    assert_eq!(again.sections[0].page.margins, doc.sections[0].page.margins);
}

#[test]
fn the_shift_of_a_picture_in_the_line_comes_back() {
    let styles = r#"<office:automatic-styles><style:style style:name="F" style:family="graphic"><style:graphic-properties style:vertical-pos="from-top"/></style:style>"#;
    let frame = r#"<text:p><draw:frame draw:style-name="F" text:anchor-type="as-char" svg:width="1in" svg:height="1in" svg:y="-0.5in"><draw:text-box><text:p/></draw:text-box></draw:frame></text:p>"#;
    let text = FLAT.replace("<office:automatic-styles>", styles).replace("<text:p>after</text:p>", frame).replace(
        "<office:document ",
        r#"<office:document xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" "#,
    );
    let doc = rt_odf::read(text.as_bytes()).unwrap();
    let written = String::from_utf8(rt_odf::write_flat(&doc).unwrap()).unwrap();
    assert!(written.contains(r#"svg:y="-1.27cm""#), "{written}");
}
