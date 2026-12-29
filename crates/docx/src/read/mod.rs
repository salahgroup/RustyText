//! From a package to a [`Document`].

mod body;
mod builder;
mod drawing;
mod field;
mod inline;
mod losses;
mod notes;
mod numbering;
mod props;
mod run;
mod section;
mod settings;
mod styles;
mod table;
mod tablestyle;
mod vml;

use crate::drawingml::Theme;
use crate::keep::{self, Parts};
use crate::opc::{Package, Relationships};
use crate::xml::{self, Budget, Element};
use numbering::Numbering;
use rt_core::{Error, Result};
use rt_document::{CommentId, Document, Media, MediaId, NoteId, Revision, Section};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use styles::Styles;

/// The reading state of one flow of text: a part, a note or a text box.
#[derive(Default)]
struct Story {
    plans: field::Plans,
    fields: Vec<field::Frame>,
    ranges: Vec<inline::OpenRange>,
    revisions: Vec<Revision>,
}

struct Reader<'a> {
    package: &'a Package,
    theme: Theme,
    styles: Styles,
    numbering: Numbering,
    /// Pictures of the drawings.
    media: BTreeMap<MediaId, Arc<Media>>,
    /// What is only carried along.
    parts: Parts,
    /// Relationships of the part being read.
    rels: Relationships,
    /// Namespace declarations the parser does not know, for kept fragments.
    namespaces: Vec<(String, String)>,
    story: Story,
    /// Keyed by "is an endnote" and the identifier of the file.
    notes: HashMap<(bool, i64), NoteId>,
    comments: HashMap<i64, CommentId>,
    /// Version of Word whose rules the file follows.
    compatibility: u16,
    /// Signs of notes chosen by hand, found at their references.
    note_signs: Vec<(NoteId, String)>,
    /// Comments that have a range in some part.
    ranged: BTreeSet<CommentId>,
    /// Section properties met in the last body paragraph.
    section_end: Option<Element>,
    /// Nesting of tables and text boxes.
    depth: usize,
    paragraphs: usize,
    budget: Budget,
    /// What the file holds and the model cannot.
    losses: BTreeSet<String>,
}

/// The branch of `mc:AlternateContent` this library understands.
fn alternate(e: &Element) -> Option<&Element> {
    const UNDERSTOOD: &[&str] = &["wps", "wpg", "wp14", "w14", "w15", "a14", "v"];
    let choice = e
        .elements()
        .find(|c| c.name == "mc:Choice" && c.attr("Requires").is_some_and(|r| r.split_whitespace().all(|p| UNDERSTOOD.contains(&p))));
    choice.or_else(|| e.child("mc:Fallback"))
}

impl Reader<'_> {
    /// A part of the package as XML, if it exists.
    fn part(&mut self, name: &str) -> Result<Option<Element>> {
        let Some(bytes) = self.package.parts.get(name) else { return Ok(None) };
        let root = xml::parse_with(bytes, name, &mut self.budget)?;
        losses::scan(&root, &mut self.losses);
        for (key, value) in root.attrs.iter().filter(|(k, _)| k.starts_with("xmlns:")) {
            if !self.namespaces.iter().any(|(k, _)| k == key) && self.namespaces.len() < 64 {
                self.namespaces.push((key.clone(), value.clone()));
            }
        }
        Ok(Some(root))
    }

    /// The part a relationship of the current part points to.
    fn related(&mut self, kind: &str) -> Result<Option<(String, Element)>> {
        let Some(name) = self.rels.all().iter().find(|r| r.short_kind() == kind && !r.external).map(|r| r.target.clone()) else {
            return Ok(None);
        };
        Ok(self.part(&name)?.map(|e| (name, e)))
    }

    /// Runs `read` with the relationships and fields of another part, then comes back.
    fn inside<T>(&mut self, part: Option<&str>, root: &Element, read: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let rels = match part {
            Some(name) => Some(std::mem::replace(&mut self.rels, self.package.relationships(name)?.into_iter().collect())),
            None => None,
        };
        let story = std::mem::replace(&mut self.story, Story { plans: field::plan(root), ..Story::default() });
        let out = read(self);
        self.story = story;
        if let Some(rels) = rels {
            self.rels = rels;
        }
        out
    }
}

fn main_part(package: &Package) -> Result<String> {
    let root = package.relationships("")?;
    let main = root.iter().find(|r| r.short_kind() == "officeDocument").map(|r| r.target.clone());
    let main = main.filter(|m| package.parts.contains_key(m)).ok_or_else(|| Error::invalid("_rels/.rels", "no main document"))?;
    let kind = package.content_type(&main);
    if kind.contains("spreadsheetml") || kind.contains("presentationml") {
        return Err(Error::Unsupported("not a Word document".into()));
    }
    Ok(main)
}

fn supporting_parts(r: &mut Reader) -> Result<()> {
    if let Some((_, theme)) = r.related("theme")? {
        r.theme = Theme::parse(&theme);
    }
    let styles = r.related("styles")?;
    r.styles = styles::read(styles.as_ref().map(|s| &s.1), &r.theme);
    if let Some((_, numbering)) = r.related("numbering")? {
        r.numbering = Numbering::read(&numbering, &r.styles, &r.theme);
    }
    for (id, list) in r.numbering.style_lists(&r.styles) {
        if let Some(style) = r.styles.sheet.styles.get_mut(&id) {
            style.list = Some(list);
        }
    }
    Ok(())
}

fn properties(r: &mut Reader, document: &mut Document) -> Result<()> {
    // Word's tab width when the settings do not give one.
    document.settings.default_tab = rt_core::Length::twips(720);
    document.settings.compatibility = settings::UNSTATED_COMPATIBILITY;
    let found = r.related("settings")?;
    keep::keep_compat(found.as_ref().map(|f| &f.1), &mut r.parts);
    if let Some((_, root)) = found {
        let added = root.path(&["w:compat", "w:doNotUseHTMLParagraphAutoSpacing"]);
        if added.is_some_and(|e| crate::values::on(e.val())) {
            document.meta.custom.insert("rt:add-spacing".into(), "true".into());
        }
        settings::settings(&root, &mut document.settings);
    }
    let language = r.styles.sheet.default_char.language.clone();
    if let Some(language) = language {
        document.settings.language = language;
    }
    for rel in r.package.relationships("")? {
        if matches!(rel.short_kind(), "core-properties" | "extended-properties" | "custom-properties" | "metadata")
            && let Some(root) = r.part(&rel.target)?
        {
            settings::metadata(&root, &mut document.meta);
        }
    }
    // The model cannot say which rules of spacing and notes apply; layout looks for this.
    document.meta.custom.insert("rt:collapse-spacing".into(), "true".into());
    document.meta.custom.insert("rt:docx".into(), "true".into());
    Ok(())
}

/// Reads a decrypted package; also returns what could not be represented.
pub(crate) fn read_package(bytes: &[u8]) -> Result<(Document, Vec<String>)> {
    let package = Package::open(bytes)?;
    let main = main_part(&package)?;
    let mut r = Reader {
        package: &package,
        theme: Theme::default(),
        styles: Styles::default(),
        numbering: Numbering::default(),
        media: BTreeMap::new(),
        parts: Parts::new(),
        rels: package.relationships(&main)?.into_iter().collect(),
        namespaces: Vec::new(),
        story: Story::default(),
        notes: HashMap::new(),
        comments: HashMap::new(),
        compatibility: settings::UNSTATED_COMPATIBILITY,
        note_signs: Vec::new(),
        ranged: BTreeSet::new(),
        section_end: None,
        depth: 0,
        paragraphs: 0,
        budget: Budget::default(),
        losses: BTreeSet::new(),
    };
    let root = r.part(&main)?.ok_or_else(|| Error::invalid(&main, "missing"))?;
    let body = root.child("w:body").ok_or_else(|| Error::invalid(&main, "no body"))?;
    let mut document = Document::new();
    supporting_parts(&mut r)?;
    properties(&mut r, &mut document)?;
    r.compatibility = document.settings.compatibility;
    keep::keep_main(&package, &main, r.rels.all(), &mut r.parts)?;
    notes::read(&mut r, &mut document)?;
    let background = root.child("w:background").and_then(|b| b.attr("w:color")).and_then(crate::values::hex);
    if let Some(element) = root.child("w:background") {
        keep::keep_background(element, &package, &r.rels, &mut r.parts)?;
    }
    let mut sections: Vec<Section> = r.inside(None, &root, |r| r.sections(body))?;
    sections.iter_mut().for_each(|s| s.page.background = background);
    document.sections = sections;
    document.styles = Arc::new(std::mem::take(&mut r.styles.sheet));
    document.lists = Arc::new(std::mem::take(&mut r.numbering.lists));
    document.media = std::mem::take(&mut r.media);
    document.parts = std::mem::take(&mut r.parts);
    notes::apply_signs(&mut document, std::mem::take(&mut r.note_signs));
    Ok((document, r.losses.into_iter().collect()))
}
