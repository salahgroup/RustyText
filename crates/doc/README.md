# rt-doc

`read(&[u8])` imports a Word 97–2003 compound file into a RustyText document.
It does not invoke Writer, execute embedded content, or fetch linked resources.
Encrypted files return `PasswordRequired`. Earlier Word formats return `Unsupported`.

## Reading order

- `binary.rs` opens compound streams and decodes the CLX. The numbers passed to
  `File::part` are zero-based Fc/Lcb pair indices in FibRgFcLcb97. Character
  positions count UTF-16 units. Each position retains its WordDocument byte offset
  so formatting can follow pieces stored out of order.
- `format.rs` indexes character and paragraph formatting pages by file offset.
  Paragraph properties come from the terminating mark. Direct formatting is
  applied over the styles and list definitions read in `styles.rs`.
- `stories.rs` maps subdocument positions to absolute character positions.
  `lib.rs` converts them to paragraph UTF-8 offsets while emitting runs and
  objects. `table.rs` reconstructs a common grid from the row boundaries.
- `media.rs` joins floating anchors to OfficeArt shape IDs and image store
  entries. Inline pictures use offsets in the Data stream.

## Reproducing the checks

From the workspace root, run the following commands. The first uses only Cargo.
The optional corpus generator takes the path to a LibreOffice installation's
`soffice` executable with the bundled Python interpreter in the same folder.
Use an idle test profile at `/tmp/lo`.

```sh
cargo test -p rt-doc
python3 crates/doc/tests/corpus.py /path/to/program/soffice
cargo test -p rt-doc -- --include-ignored --nocapture
```

Writer exports FODT fixtures and independently reads the original FODTs over
a local UNO pipe. The comparison checks the source text, paragraph and selected
character style names, list levels and table dimensions, plus feature-specific
assertions. It also reports raw plain-text equality before displaying automatic
note labels and excluding covered cells. All generated files go under `target/`.

The checked-in grid is a Writer export of the grid case. The two vector inputs
are Draw exports. The WMF comparison skips the source's 22-byte placeable header
because the embedded OfficeArt metafile starts at the standard WMF header.
