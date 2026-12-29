use super::*;

fn query(family: &str, bold: bool, italic: bool) -> FaceQuery<'_> {
    FaceQuery { family, bold, italic }
}

fn family(store: &FontStore, name: &str) -> String {
    store.select(query(name, false, false)).map(|f| f.family).unwrap_or_default()
}

#[test]
fn twins_replace_microsoft_fonts() {
    let store = FontStore::bundled();
    for (asked, got) in [
        ("Calibri", "Carlito"),
        ("CAMBRIA", "Caladea"),
        ("Arial", "Liberation Sans"),
        ("Helvetica", "Liberation Sans"),
        ("Times New Roman", "Liberation Serif"),
        ("Courier New", "Liberation Mono"),
        ("'Times New Roman', serif", "Liberation Serif"),
        ("Nowhere Serif", "Liberation Serif"),
        ("Nowhere Mono", "Liberation Mono"),
        ("", "Liberation Sans"),
    ] {
        assert_eq!(family(&store, asked), got, "{asked}");
    }
}

#[test]
fn bold_and_italic_are_real_faces_or_faked() {
    let store = FontStore::bundled();
    let plain = store.select(query("Carlito", false, false)).unwrap_or_else(|| unreachable!());
    let both = store.select(query("Carlito", true, true)).unwrap_or_else(|| unreachable!());
    assert_ne!(plain.id, both.id);
    assert!(!both.fake_bold && !both.fake_italic);
    let dejavu = store.select(query("DejaVu Sans", true, true)).unwrap_or_else(|| unreachable!());
    assert!(dejavu.fake_bold && dejavu.fake_italic);
}

#[test]
fn a_missing_character_finds_another_face() {
    let store = FontStore::bundled();
    let carlito = store.select(query("Carlito", false, false)).unwrap_or_else(|| unreachable!());
    // U+2714 HEAVY CHECK MARK is in DejaVu Sans only.
    assert!(!store.covers(carlito.id, '\u{2714}'));
    let other = store.fallback('\u{2714}', query("Carlito", false, false)).unwrap_or_else(|| unreachable!());
    assert_eq!(other.family, "DejaVu Sans");
    assert!(store.fallback('\u{10FFFD}', query("Carlito", false, false)).is_none());
}

#[test]
fn files_and_metrics_are_served() {
    let store = FontStore::bundled();
    let face = store.select(query("Liberation Serif", false, false)).unwrap_or_else(|| unreachable!());
    let metrics = store.metrics(face.id).unwrap_or_default();
    assert_eq!((metrics.units_per_em, metrics.ascent, metrics.descent, metrics.line_gap), (2048.0, 1825.0, 443.0, 87.0));
    // Carlito: the Windows values already hold the gap of `hhea`, so no leading is added.
    let carlito = store.select(query("Carlito", false, false)).and_then(|f| store.metrics(f.id)).unwrap_or_default();
    assert_eq!((carlito.ascent, carlito.descent, carlito.line_gap), (1950.0, 550.0, 0.0));
    assert_eq!(store.glyph_top(face.id, 'H'), Some(1341.0));
    assert!(store.font(face.id).is_some_and(|(bytes, index)| bytes.len() > 300_000 && index == 0));
    assert!(store.font(FontId(9999)).is_none());
    assert_eq!(store.families().len(), 6);
}

#[test]
fn every_face_at_hand_is_listed() {
    let mut store = FontStore::bundled();
    let bundled = store.files().len();
    assert_eq!(bundled, 21);
    store.add(include_bytes!("../../../assets/fonts/Caladea-Bold.ttf").to_vec());
    assert_eq!(store.files().len(), bundled + 1);
    // System faces are listed once read, never read for the list.
    assert_eq!(FontStore::with_system().files().len(), bundled);
}

#[test]
fn a_font_can_be_added_and_garbage_is_ignored() {
    let mut store = FontStore::default();
    store.add(b"not a font at all".to_vec());
    store.add(Vec::new());
    assert!(store.families().is_empty());
    assert!(store.select(query("Arial", false, false)).is_none());
    store.add(include_bytes!("../../../assets/fonts/Caladea-Bold.ttf").to_vec());
    assert!(store.select(query("Caladea", true, false)).is_some_and(|f| !f.fake_bold));
    let mut cut = include_bytes!("../../../assets/fonts/Caladea-Bold.ttf").to_vec();
    cut.truncate(200);
    store.add(cut);
}

#[test]
fn system_fonts_never_replace_bundled_families() {
    let (all, ours) = (FontStore::with_system(), FontStore::bundled());
    assert!(all.families().len() >= ours.families().len());
    let pick = |s: &FontStore| s.select(query("Carlito", false, false)).and_then(|f| s.font(f.id)).map(|f| f.0.len());
    assert_eq!(pick(&all), pick(&ours));
}
