use rt_core::{Error, Result};
use rt_document::{Block, OBJECT};
use std::io::{Cursor, Read, Write};

const GRID: &[u8] = include_bytes!("grid.doc");

#[test]
fn legacy_and_password() -> Result<()> {
    for (offset, bytes) in [(2, [0x65, 0]), (10, [0, 1]), (10, [0, 128])] {
        let mut c = cfb::CompoundFile::open(Cursor::new(GRID.to_vec()))?;
        let mut stream = c.open_stream("WordDocument")?;
        let mut word = Vec::new();
        stream.read_to_end(&mut word)?;
        drop(stream);
        word[offset..offset + 2].copy_from_slice(&bytes);
        c.create_stream("WordDocument")?.write_all(&word)?;
        let file = c.into_inner().into_inner();
        if offset == 2 {
            assert!(matches!(rt_doc::read(&file), Err(Error::Unsupported(_))))
        } else {
            assert!(matches!(rt_doc::read(&file), Err(Error::PasswordRequired)))
        }
    }
    Ok(())
}

#[test]
fn writer_grid() -> Result<()> {
    let doc = rt_doc::read(GRID)?;
    assert_eq!(doc.plain_text(), "A\nB\nC\nD\nFin");
    let table = doc.sections[0].blocks[0].as_table().ok_or_else(|| Error::invalid("grid", "missing table"))?;
    assert_eq!(table.grid.len(), 2);
    assert_eq!(table.rows.len(), 2);
    assert_eq!(table.rows[0].cells[0].borders.top.and_then(|b| b.color), Some(rt_core::Color::rgb(255, 0, 0)));
    Ok(())
}

#[test]
fn damaged_inputs() {
    mutate(&[GRID.to_vec()]);
}

fn mutate(seeds: &[Vec<u8>]) {
    let mut state = 0x44bde102u32;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as usize
    };
    let mut rejected = 0;
    for i in 0..10_000 {
        let mut bytes = seeds[i % seeds.len()].clone();
        for _ in 0..=next() % 12 {
            let pos = next() % bytes.len();
            bytes[pos] ^= (next() as u8) | 1;
        }
        if i % 7 == 0 {
            bytes.truncate(next() % bytes.len())
        }
        if let Ok(doc) = rt_doc::read(&bytes) {
            for b in doc.sections.iter().flat_map(|s| &s.blocks) {
                if let Block::Paragraph(p) = &**b {
                    assert_eq!(p.inlines.len(), p.text.matches(OBJECT).count());
                    assert_eq!(p.text.len(), p.runs.iter().map(|r| r.len).sum::<usize>());
                }
            }
        } else {
            rejected += 1
        }
    }
    eprintln!("{rejected} rejected out of 10000");
    assert!(rejected > 0);
}

#[test]
#[ignore = "requires Writer fixtures"]
fn damaged_corpus() -> std::io::Result<()> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/doc-corpus");
    let mut files = std::fs::read_dir(path)?.map(|e| e.map(|entry| entry.path())).collect::<std::io::Result<Vec<_>>>()?;
    files.retain(|p| p.extension().is_some_and(|ext| ext == "doc"));
    files.sort();
    let seeds = files.into_iter().map(std::fs::read).collect::<std::io::Result<Vec<_>>>()?;
    assert_eq!(seeds.len(), 39);
    mutate(&seeds);
    Ok(())
}
