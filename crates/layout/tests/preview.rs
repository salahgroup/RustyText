//! Draws laid out pages to PNG files, to look at them: `cargo test --test preview -- --ignored`.

mod build;

use build::*;
use rt_core::{Color, Length, Point};
use rt_document::*;
use rt_fonts::FontStore;
use rt_layout::Engine;
use rt_scene::{FontSource, GlyphRun, Item, Page, PathStep};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};
use std::sync::Arc;
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

/// Pixels per point.
const SCALE: f32 = 1.5;

struct Pen<'a> {
    path: &'a mut PathBuilder,
    at: (f32, f32),
}

impl OutlinePen for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(self.at.0 + x, self.at.1 - y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(self.at.0 + x, self.at.1 - y);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.path.quad_to(self.at.0 + a, self.at.1 - b, self.at.0 + x, self.at.1 - y);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.path.cubic_to(self.at.0 + a, self.at.1 - b, self.at.0 + c, self.at.1 - d, self.at.0 + x, self.at.1 - y);
    }
    fn close(&mut self) {
        self.path.close();
    }
}

fn paint(color: Color) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(color.r, color.g, color.b, color.a);
    paint.anti_alias = true;
    paint
}

fn px(v: Length) -> f32 {
    v.to_pt() as f32 * SCALE
}

fn at(p: Point) -> (f32, f32) {
    (px(p.x), px(p.y))
}

fn glyphs(map: &mut Pixmap, run: &GlyphRun, fonts: &FontStore) {
    let Some((bytes, index)) = fonts.font(run.font) else { return };
    let Ok(font) = FontRef::from_index(&bytes, index) else { return };
    let outlines = font.outline_glyphs();
    let mut path = PathBuilder::new();
    for glyph in run.glyphs.iter() {
        let Some(outline) = outlines.get(GlyphId::new(u32::from(glyph.id))) else { continue };
        let mut pen = Pen { path: &mut path, at: at(run.origin.offset(Point::new(glyph.x, glyph.y))) };
        let settings = DrawSettings::unhinted(Size::new(px(run.size)), LocationRef::default());
        let _ = outline.draw(settings, &mut pen);
    }
    if let Some(path) = path.finish() {
        map.fill_path(&path, &paint(run.color), FillRule::Winding, Transform::identity(), None);
    }
}

fn items(map: &mut Pixmap, list: &[Item], fonts: &FontStore) {
    let stroke = |map: &mut Pixmap, path: PathBuilder, color, width: Length| {
        if let Some(path) = path.finish() {
            let style = Stroke { width: px(width).max(0.75), ..Stroke::default() };
            map.stroke_path(&path, &paint(color), &style, Transform::identity(), None);
        }
    };
    let fill = |map: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, color| {
        if let Some(rect) = tiny_skia::Rect::from_xywh(x, y, w.max(0.75), h.max(0.75)) {
            map.fill_rect(rect, &paint(color), Transform::identity(), None);
        }
    };
    for item in list {
        match item {
            Item::Glyphs(run) => glyphs(map, run, fonts),
            Item::Rect { area, fill: color } => {
                fill(map, px(area.origin.x), px(area.origin.y), px(area.size.width), px(area.size.height), *color);
            }
            Item::Image { area, .. } => {
                let grey = Color::rgb(170, 190, 210);
                fill(map, px(area.origin.x), px(area.origin.y), px(area.size.width), px(area.size.height), grey);
            }
            Item::Line { from, to, stroke: s } => {
                let mut path = PathBuilder::new();
                path.move_to(at(*from).0, at(*from).1);
                path.line_to(at(*to).0, at(*to).1);
                stroke(map, path, s.color, s.width);
            }
            Item::Path { path: steps, stroke: s, .. } => {
                let mut path = PathBuilder::new();
                for step in steps {
                    match *step {
                        PathStep::Move(p) => path.move_to(at(p).0, at(p).1),
                        PathStep::Line(p) => path.line_to(at(p).0, at(p).1),
                        PathStep::Curve(a, b, c) => path.cubic_to(at(a).0, at(a).1, at(b).0, at(b).1, at(c).0, at(c).1),
                        PathStep::Close => path.close(),
                    }
                }
                if let Some(s) = s {
                    stroke(map, path, s.color, s.width);
                }
            }
            Item::Group { items: inner, .. } => items(map, inner, fonts),
        }
    }
}

fn save(page: &Page, fonts: &FontStore, name: &str) {
    let size = (px(page.size.width) as u32, px(page.size.height) as u32);
    let Some(mut map) = Pixmap::new(size.0, size.1) else { return };
    map.fill(tiny_skia::Color::WHITE);
    items(&mut map, &page.items, fonts);
    let file = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.png"));
    map.save_png(&file).expect("write png");
    println!("{}", file.display());
}

fn styled(t: &str, change: impl Fn(&mut CharProps)) -> Paragraph {
    let mut p = text(t);
    p.runs.iter_mut().for_each(|r| change(&mut r.props));
    change(&mut p.mark);
    p
}

fn showcase() -> Document {
    let mut heading = text("Every kind of thing on one page");
    heading.style = StyleId::heading(1);
    let mut justified = styled(&words(70), |_| {});
    justified.props.alignment = Some(Alignment::Justify);
    justified.props.drop_cap = Some(DropCap { lines: 3, chars: 1, distance: pt(3.0) });
    let mut marked = text("Highlighted, double underlined, struck, x2 and H2O, Small Capitals, spaced out.");
    let base = marked.runs[0].clone();
    let run = |len, f: &dyn Fn(&mut CharProps)| {
        let mut r = Run { len, ..base.clone() };
        f(&mut r.props);
        r
    };
    let double = Underline { style: UnderlineStyle::Double, color: Some(Color::rgb(200, 0, 0)), words_only: false };
    marked.runs = vec![
        run(11, &|c| c.highlight = Some(Some(Color::rgb(255, 235, 60)))),
        run(19, &|c| c.underline = Some(double)),
        run(8, &|c| c.strike = Some(true)),
        run(3, &|_| {}),
        run(1, &|c| c.position = Some(VerticalPosition::Superscript)),
        run(6, &|_| {}),
        run(1, &|c| c.position = Some(VerticalPosition::Subscript)),
        run(3, &|_| {}),
        run(14, &|c| c.small_caps = Some(true)),
        run(marked.text.len() - 66, &|c| c.spacing = Some(pt(3.0))),
    ];
    let mut tabs = text("Chapter one\t12");
    tabs.props.tabs = Some(vec![TabStop { position: pt(440.0), align: TabAlign::End, leader: TabLeader::Dots }]);
    let mut hebrew = text("שלום עולם, this line mixes עברית and العربية with English 123.");
    hebrew.props.right_to_left = Some(true);
    let mut shaded = text("A shaded and bordered paragraph.\u{2028}With a forced line break inside it.");
    let border = Some(Border { style: BorderStyle::Single, width: pt(1.0), color: None, padding: pt(4.0) });
    shaded.props.borders = Some(Borders { top: border, bottom: border, start: border, end: border, ..Borders::default() });
    shaded.props.shading = Some(Shading { fill: Some(Color::rgb(230, 240, 250)), foreground: None, pattern: 0 });
    let item = |t: &str, list, level| {
        let mut p = text(t);
        p.list = Some(ListRef { list: ListId(list), level, restart: None });
        p
    };
    let mut table = Table::new(3, 3, pt(440.0));
    table.props.borders =
        Borders { top: border, bottom: border, start: border, end: border, inside_horizontal: border, inside_vertical: border };
    for (r, row) in table.rows.iter_mut().enumerate() {
        for (c, cell) in row.cells.iter_mut().enumerate() {
            cell.blocks = vec![block(text(&words(2 + r * 4 + c * 2)))];
            cell.vertical = [CellVertical::Top, CellVertical::Center, CellVertical::Bottom][c];
        }
    }
    let drawing = Drawing {
        id: rt_core::NodeId::new(),
        kind: DrawingKind::Image { media: MediaId("p".into()), crop: Crop::default(), opacity: 1.0 },
        size: rt_core::Size::new(pt(110.0), pt(70.0)),
        anchor: Anchor::Floating {
            horizontal: (HorizontalFrom::Column, HorizontalAlign::Right),
            vertical: (VerticalFrom::Paragraph, VerticalAlign::Offset(Length::ZERO)),
            wrap: Wrap::Square,
            distance: rt_core::Insets::all(pt(6.0)),
            behind_text: false,
            z: 0,
        },
        rotation: 0.0,
        flip_horizontal: false,
        flip_vertical: false,
        border: None,
        name: String::new(),
        description: String::new(),
    };
    let mut floating = text(&format!("{OBJECT}{} and a footnote{OBJECT}.", words(60)));
    floating.inlines = vec![Inline::Drawing(Box::new(drawing)), Inline::Note(NoteId(1))];
    let mut doc = document([
        heading,
        justified,
        marked,
        tabs,
        hebrew,
        shaded,
        item("first item", 1, 0),
        item("nested item", 1, 1),
        item("second item", 1, 0),
        item("a bullet", 2, 0),
        floating,
    ]);
    doc.sections[0].blocks.push(Arc::new(Block::Table(table)));
    doc.sections[0].blocks.push(block(text("After the table.")));
    let note = Note { kind: NoteKind::Footnote, custom: None, blocks: vec![block(styled("The text of the note.", |_| {}))] };
    doc.notes.insert(NoteId(1), Arc::new(note));
    doc.lists = Arc::new([(ListId(1), ListDef::numbers()), (ListId(2), ListDef::bullets())].into());
    doc.sections[0].page.header.default = Some(vec![block(text("Header of the page\tright side"))]);
    doc
}

#[test]
#[ignore = "writes pictures to look at"]
fn showcase_page() {
    let mut engine = Engine::new(FontStore::bundled());
    engine.options.show_marks = std::env::var_os("MARKS").is_some();
    let layout = engine.layout(&showcase());
    for (i, page) in layout.pages.iter().enumerate() {
        save(page, &engine.fonts, &format!("showcase{i}"));
    }
}
