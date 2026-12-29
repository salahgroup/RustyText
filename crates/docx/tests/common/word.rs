//! A document with everything Word does differently from LibreOffice.

use super::{content_types, part, rels, zip};

const THEME: &str = r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Office"><a:themeElements><a:clrScheme name="Office"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="44546A"/></a:dk2><a:lt2><a:srgbClr val="E7E6E6"/></a:lt2><a:accent1><a:srgbClr val="4472C4"/></a:accent1><a:accent2><a:srgbClr val="ED7D31"/></a:accent2><a:accent3><a:srgbClr val="A5A5A5"/></a:accent3><a:accent4><a:srgbClr val="FFC000"/></a:accent4><a:accent5><a:srgbClr val="5B9BD5"/></a:accent5><a:accent6><a:srgbClr val="70AD47"/></a:accent6><a:hlink><a:srgbClr val="0563C1"/></a:hlink><a:folHlink><a:srgbClr val="954F72"/></a:folHlink></a:clrScheme><a:fontScheme name="Office"><a:majorFont><a:latin typeface="Calibri Light"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont><a:minorFont><a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont></a:fontScheme><a:fmtScheme name="Office"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst><a:lnStyleLst><a:ln w="6350"/><a:ln w="12700"/><a:ln w="19050"/></a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst><a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#;

const STYLES: &str = r#"<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:asciiTheme="minorHAnsi" w:hAnsiTheme="minorHAnsi" w:eastAsiaTheme="minorHAnsi" w:cstheme="minorBidi"/><w:sz w:val="22"/><w:szCs w:val="22"/><w:lang w:val="fr-FR" w:eastAsia="en-US" w:bidi="ar-SA"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="259" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>
<w:latentStyles w:count="1"/>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>
<w:style w:type="paragraph" w:styleId="Titre1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:uiPriority w:val="9"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="240" w:after="0"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:rFonts w:asciiTheme="majorHAnsi" w:hAnsiTheme="majorHAnsi"/><w:color w:val="2F5496" w:themeColor="accent1" w:themeShade="BF"/><w:sz w:val="32"/></w:rPr></w:style>
<w:style w:type="character" w:styleId="Lienhypertexte"><w:name w:val="Hyperlink"/><w:rPr><w:color w:val="0563C1" w:themeColor="hyperlink"/><w:u w:val="single"/></w:rPr></w:style>
<w:style w:type="table" w:default="1" w:styleId="TableauNormal"><w:name w:val="Normal Table"/><w:tblPr><w:tblInd w:w="0" w:type="dxa"/><w:tblCellMar><w:top w:w="0" w:type="dxa"/><w:left w:w="108" w:type="dxa"/><w:bottom w:w="0" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style>
<w:style w:type="table" w:styleId="Liste"><w:name w:val="List Table"/><w:basedOn w:val="TableauNormal"/><w:pPr><w:spacing w:after="0" w:line="240" w:lineRule="auto"/></w:pPr><w:tblPr><w:tblStyleRowBandSize w:val="1"/><w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="8EAADB"/><w:bottom w:val="single" w:sz="4" w:space="0" w:color="8EAADB"/><w:insideH w:val="single" w:sz="4" w:space="0" w:color="8EAADB"/></w:tblBorders></w:tblPr><w:tblStylePr w:type="firstRow"><w:rPr><w:b/><w:color w:val="FFFFFF" w:themeColor="background1"/></w:rPr><w:tcPr><w:shd w:val="clear" w:color="auto" w:fill="4472C4" w:themeFill="accent1"/></w:tcPr></w:tblStylePr><w:tblStylePr w:type="firstCol"><w:rPr><w:b/></w:rPr></w:tblStylePr><w:tblStylePr w:type="band1Horz"><w:tcPr><w:shd w:val="clear" w:color="auto" w:fill="D9E2F3" w:themeFill="accent1" w:themeFillTint="33"/></w:tcPr></w:tblStylePr></w:style>"#;

const NUMBERING: &str = r#"<w:abstractNum w:abstractNumId="0"><w:nsid w:val="1A2B3C4D"/><w:multiLevelType w:val="hybridMultilevel"/><w:lvl w:ilvl="0" w:tplc="040C000F"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl><w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%2)"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="1440" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum>
<w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="0"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="5"/></w:lvlOverride></w:num>"#;

fn item(num: u8, level: u8, text: &str) -> String {
    format!(
        r#"<w:p w:rsidR="00AB12CD"><w:pPr><w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="{num}"/></w:numPr></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#
    )
}

fn field(instr: &str, result: &str) -> String {
    let (head, tail) = instr.split_at(instr.len() / 2);
    format!(
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> {head}</w:instrText></w:r><w:r w:rsidRPr="00FF0001"><w:instrText xml:space="preserve">{tail} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{result}<w:r><w:fldChar w:fldCharType="end"/></w:r>"#
    )
}

fn text(t: &str) -> String {
    format!(r#"<w:r><w:t xml:space="preserve">{t}</w:t></w:r>"#)
}

fn textbox() -> &'static str {
    r#"<w:r><mc:AlternateContent><mc:Choice Requires="wps"><w:drawing><wp:anchor distT="0" distB="0" distL="114300" distR="114300" simplePos="0" relativeHeight="251659264" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="margin"><wp:align>right</wp:align></wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>45720</wp:posOffset></wp:positionV><wp:extent cx="1828800" cy="685800"/><wp:wrapSquare wrapText="bothSides"/><wp:docPr id="7" name="Zone de texte 7"/><wp:cNvGraphicFramePr/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:cNvSpPr txBox="1"/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="685800"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:schemeClr val="accent6"><a:lumMod val="40000"/><a:lumOff val="60000"/></a:schemeClr></a:solidFill><a:ln w="6350"><a:solidFill><a:prstClr val="black"/></a:solidFill></a:ln></wps:spPr><wps:txbx><w:txbxContent><w:p><w:r><w:t>Dans la zone de texte</w:t></w:r></w:p></w:txbxContent></wps:txbx><wps:bodyPr rot="0" lIns="91440" tIns="45720" rIns="91440" bIns="45720"><a:noAutofit/></wps:bodyPr></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></mc:Choice><mc:Fallback><w:pict><v:shape><v:textbox><w:txbxContent><w:p><w:r><w:t>Repli VML</w:t></w:r></w:p></w:txbxContent></v:textbox></v:shape></w:pict></mc:Fallback></mc:AlternateContent></w:r>"#
}

fn chart() -> &'static str {
    r#"<w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="2743200" cy="1600200"/><wp:docPr id="9" name="Graphique 9"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart r:id="rIdChart"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#
}

fn table() -> String {
    let cell = |w: u32, props: &str, t: &str| {
        format!(r#"<w:tc><w:tcPr><w:tcW w:w="{w}" w:type="dxa"/>{props}</w:tcPr><w:p><w:r><w:t>{t}</w:t></w:r></w:p></w:tc>"#)
    };
    let row = |props: &str, cells: String| format!(r#"<w:tr w14:paraId="1F2E3D4C">{props}{cells}</w:tr>"#);
    let w = 3000;
    format!(
        r#"<w:tbl><w:tblPr><w:tblStyle w:val="Liste"/><w:tblW w:w="0" w:type="auto"/><w:tblLook w:val="04A0" w:firstRow="1" w:lastRow="0" w:firstColumn="1" w:lastColumn="0" w:noHBand="0" w:noVBand="1"/></w:tblPr><w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/></w:tblGrid>{}{}{}{}</w:tbl>"#,
        row("<w:trPr><w:tblHeader/></w:trPr>", [cell(w, "", "Ville"), cell(w, "", "Hiver"), cell(w, "", "Été")].concat()),
        row("", [cell(w, r#"<w:vMerge w:val="restart"/>"#, "Lyon"), cell(w, "", "3"), cell(w, "", "27")].concat()),
        row("", [cell(w, "<w:vMerge/>", ""), cell(6000, r#"<w:gridSpan w:val="2"/>"#, "moyenne 15")].concat()),
        row(
            r#"<w:trPr><w:gridBefore w:val="1"/></w:trPr>"#,
            [cell(w, r#"<w:hMerge w:val="restart"/>"#, "fusion ancienne"), cell(w, "<w:hMerge/>", "")].concat()
        ),
    )
}

fn body() -> String {
    let toc_entry = |anchor: &str, title: &str| {
        format!(
            r#"<w:hyperlink w:anchor="{anchor}" w:history="1">{}<w:r><w:tab/></w:r>{}</w:hyperlink>"#,
            text(title),
            field(&format!("PAGEREF {anchor} \\h"), &text("1"))
        )
    };
    let toc = format!(
        r#"<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val="Table of Contents"/><w:docPartUnique/></w:docPartObj></w:sdtPr><w:sdtContent><w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \o "1-3" \h \z \u </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{}</w:p><w:p>{}</w:p><w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p></w:sdtContent></w:sdt>"#,
        toc_entry("_Toc1", "Introduction"),
        toc_entry("_Toc2", "Suite"),
    );
    let heading = |id: u8, name: &str, title: &str| {
        format!(
            r#"<w:p><w:pPr><w:pStyle w:val="Titre1"/></w:pPr><w:bookmarkStart w:id="{id}" w:name="{name}"/>{}<w:bookmarkEnd w:id="{id}"/></w:p>"#,
            text(title)
        )
    };
    let fields = format!(
        r#"<w:p>{}{}{}{}<w:fldSimple w:instr=" AUTHOR "><w:r><w:t>Claude Dupont</w:t></w:r></w:fldSimple>{}{}</w:p>"#,
        text("Page "),
        field("PAGE \\* roman", &text("i")),
        text(" du "),
        field("DATE \\@ \"d MMMM yyyy\"", &text("29 décembre 2026")),
        field("MERGEFIELD Nom", r#"<w:r><w:t>«</w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>Nom</w:t></w:r><w:r><w:t>»</w:t></w:r>"#),
        field("HYPERLINK \"https://example.org/\"", r#"<w:r><w:rPr><w:rStyle w:val="Lienhypertexte"/></w:rPr><w:t>un lien</w:t></w:r>"#),
    );
    let review = r#"<w:p><w:r><w:t xml:space="preserve">Suivi : </w:t></w:r><w:ins w:id="10" w:author="Bob" w:date="2026-03-01T10:00:00Z"><w:r><w:t>ajouté</w:t></w:r></w:ins><w:del w:id="11" w:author="Bob" w:date="2026-03-01T10:00:00Z"><w:r><w:delText xml:space="preserve"> supprimé</w:delText></w:r></w:del><w:r><w:rPr><w:b/><w:rPrChange w:id="12" w:author="Eve"><w:rPr><w:i/></w:rPr></w:rPrChange></w:rPr><w:t xml:space="preserve"> mis en forme</w:t></w:r></w:p>
<w:p><w:pPr><w:jc w:val="center"/><w:rPr><w:ins w:id="13" w:author="Bob"/></w:rPr><w:pPrChange w:id="14" w:author="Bob"><w:pPr><w:jc w:val="left"/></w:pPr></w:pPrChange></w:pPr><w:commentRangeStart w:id="0"/><w:r><w:t>Passage commenté qui commence ici</w:t></w:r></w:p>
<w:p><w:r><w:t>et finit là.</w:t></w:r><w:commentRangeEnd w:id="0"/><w:r><w:commentReference w:id="0"/></w:r><w:r><w:commentReference w:id="1"/></w:r></w:p>"#;
    let rich = r#"<w:p><w:sdt><w:sdtPr><w:alias w:val="Client"/><w:tag w:val="client"/><w14:checkbox/></w:sdtPr><w:sdtContent><w:r><w:t>Société Exemple</w:t></w:r></w:sdtContent></w:sdt><w:r><w:sym w:font="Wingdings" w:char="F0FC"/></w:r><w:r><w:footnoteReference w:id="1"/></w:r><w:r><w:footnoteReference w:customMarkFollows="1" w:id="2"/><w:t>*</w:t></w:r><m:oMath><m:r><m:t>x=1</m:t></m:r></m:oMath><w:smartTag w:uri="x" w:element="y"><w:r><w:t> balise</w:t></w:r></w:smartTag><w:r><w:rPr><w:position w:val="6"/><w:highlight w:val="yellow"/><w:w w:val="150"/><w:spacing w:val="20"/></w:rPr><w:t>relevé</w:t><w:noBreakHyphen/><w:softHyphen/><w:br/><w:br w:type="page"/></w:r></w:p>"#.to_string();
    let picture = r#"<w:p><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="914400" cy="685800"/><wp:docPr id="1" name="Image 1" descr="Un rectangle rouge"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="1" name="red.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rIdImg"/><a:srcRect l="10000" t="20000"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm rot="5400000"><a:off x="0" y="0"/><a:ext cx="914400" cy="685800"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r><w:r><w:pict><v:shape id="vml1" style="width:36pt;height:27pt"><v:imagedata r:id="rIdImg" o:title="red"/></v:shape></w:pict></w:r></w:p>"#;
    let section_one = r#"<w:p><w:pPr><w:sectPr><w:headerReference w:type="default" r:id="rIdH1"/><w:headerReference w:type="first" r:id="rIdH2"/><w:footerReference w:type="default" r:id="rIdF1"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1417" w:right="1417" w:bottom="1417" w:left="1417" w:header="708" w:footer="708" w:gutter="0"/><w:cols w:space="708"/><w:titlePg/><w:docGrid w:linePitch="360"/></w:sectPr></w:pPr></w:p>"#;
    let last = r#"<w:p><w:pPr><w:framePr w:dropCap="drop" w:lines="3" w:wrap="around" w:vAnchor="text" w:hAnchor="text"/></w:pPr><w:r><w:rPr><w:sz w:val="96"/></w:rPr><w:t>L</w:t></w:r></w:p><w:p><w:r><w:t>ettrine en début de section paysage.</w:t></w:r></w:p>"#;
    let section_two = r#"<w:sectPr><w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/><w:pgMar w:top="1134" w:right="1134" w:bottom="1134" w:left="1134" w:header="567" w:footer="567" w:gutter="0"/><w:pgNumType w:fmt="upperRoman" w:start="3"/><w:cols w:num="2" w:sep="1" w:space="567"/></w:sectPr>"#;
    [
        toc,
        heading(0, "_Toc1", "Introduction"),
        fields,
        format!("<w:p>{}{}</w:p>", textbox(), text("Texte autour de la zone.")),
        item(1, 0, "un"),
        item(1, 1, "un a"),
        item(1, 0, "deux"),
        item(2, 0, "cinq"),
        item(2, 0, "six"),
        table(),
        review.to_string(),
        rich,
        format!("<w:p>{}</w:p>", chart()),
        picture.to_string(),
        section_one.to_string(),
        heading(1, "_Toc2", "Suite"),
        last.to_string(),
        section_two.to_string(),
    ]
    .concat()
}

fn header(root: &str, t: &str) -> Vec<u8> {
    part(root, &format!("<w:p><w:r><w:t>{t}</w:t></w:r></w:p>"))
}

fn comment(id: u8, para: &str, author: &str, t: &str) -> String {
    format!(
        r#"<w:comment w:id="{id}" w:author="{author}" w:date="2026-04-0{}T08:00:00Z" w:initials="{}"><w:p w14:paraId="{para}"><w:r><w:annotationRef/></w:r><w:r><w:t>{t}</w:t></w:r></w:p></w:comment>"#,
        id + 1,
        &author[..1]
    )
}

/// The package; `macros` turns it into a `.docm`.
pub fn package(macros: bool) -> Vec<u8> {
    let main = if macros { "application/vnd.ms-word.document.macroEnabled.main+xml" } else { "document.main" };
    let mut types = content_types(main, &["styles", "numbering", "comments", "footnotes"]);
    let extra = r#"<Override PartName="/word/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/><Override PartName="/word/charts/chart1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/><Default Extension="bin" ContentType="application/vnd.ms-office.vbaProject"/></Types>"#;
    types.truncate(types.len() - "</Types>".len());
    types.extend_from_slice(extra.as_bytes());
    let mut document_rels = vec![
        ("rIdS", "styles", "styles.xml", false),
        ("rIdN", "numbering", "numbering.xml", false),
        ("rIdT", "theme", "theme/theme1.xml", false),
        ("rIdC", "comments", "comments.xml", false),
        ("rIdCx", "http://schemas.microsoft.com/office/2011/relationships/commentsExtended", "commentsExtended.xml", false),
        ("rIdFn", "footnotes", "footnotes.xml", false),
        ("rIdH1", "header", "header1.xml", false),
        ("rIdH2", "header", "header2.xml", false),
        ("rIdF1", "footer", "footer1.xml", false),
        ("rIdImg", "image", "media/red.png", false),
        ("rIdChart", "chart", "charts/chart1.xml", false),
    ];
    if macros {
        document_rels.push(("rIdV", "http://schemas.microsoft.com/office/2006/relationships/vbaProject", "vbaProject.bin", false));
    }
    let comments = [comment(0, "11111111", "Alice", "À vérifier."), comment(1, "22222222", "Bruno", "Fait.")].concat();
    let threads = r#"<w15:commentsEx xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml"><w15:commentEx w15:paraId="11111111" w15:done="0"/><w15:commentEx w15:paraId="22222222" w15:paraIdParent="11111111" w15:done="1"/></w15:commentsEx>"#;
    let notes = r#"<w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote><w:footnote w:type="continuationSeparator" w:id="0"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:footnote><w:footnote w:id="1"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t xml:space="preserve"> Première note.</w:t></w:r></w:p></w:footnote><w:footnote w:id="2"><w:p><w:r><w:t>* Note à signe.</w:t></w:r></w:p></w:footnote>"#;
    let chart_part = r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:layout/></c:plotArea></c:chart></c:chartSpace>"#;
    let mut parts = vec![
        ("[Content_Types].xml", types),
        ("_rels/.rels", rels(&[("rId1", "officeDocument", "word/document.xml", false)])),
        ("word/_rels/document.xml.rels", rels(&document_rels)),
        ("word/document.xml", part("w:document", &format!("<w:body>{}</w:body>", body()))),
        ("word/styles.xml", part("w:styles", STYLES)),
        ("word/numbering.xml", part("w:numbering", NUMBERING)),
        ("word/theme/theme1.xml", THEME.as_bytes().to_vec()),
        ("word/comments.xml", part("w:comments", &comments)),
        ("word/commentsExtended.xml", threads.as_bytes().to_vec()),
        ("word/footnotes.xml", part("w:footnotes", notes)),
        ("word/header1.xml", header("w:hdr", "En-tête courant")),
        ("word/header2.xml", header("w:hdr", "En-tête de première page")),
        ("word/footer1.xml", header("w:ftr", "Pied de page")),
        ("word/media/red.png", include_bytes!("../data/red.png").to_vec()),
        ("word/charts/chart1.xml", chart_part.as_bytes().to_vec()),
    ];
    if macros {
        parts.push(("word/vbaProject.bin", b"\xD0\xCF\x11\xE0 not really a macro".to_vec()));
    }
    zip(&parts)
}
