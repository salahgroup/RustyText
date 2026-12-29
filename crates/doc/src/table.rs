use crate::{binary::*, format::*};
use rt_core::{Length, NodeId, Result};
use rt_document::*;
use std::sync::Arc;

pub type Blocks = Vec<Arc<Block>>;

#[derive(Default)]
pub struct Builder {
    rows: Vec<Row>,
    row: Row,
    cell: Blocks,
    props: TableProps,
    edges: Vec<Vec<i32>>,
}
impl Builder {
    pub fn push(&mut self, para: Paragraph, end: bool) {
        self.cell.push(Arc::new(Block::Paragraph(para)));
        if end {
            self.end_cell()
        }
    }
    fn end_cell(&mut self) {
        self.row.cells.push(Cell { blocks: std::mem::take(&mut self.cell), ..Cell::default() })
    }
    fn definition(&mut self, b: &[u8]) -> Result<Vec<i32>> {
        let n = b.byte(0) as usize;
        let ends = b.part(1, 2 * (n + 1))?;
        let mut edges = vec![i32::from(ends.word(0) as i16)];
        let mut cells = Vec::<Cell>::new();
        for (i, mut cell) in self.row.cells.drain(..).enumerate() {
            let tc = b.part(3 + 2 * n + 20 * i, 20).unwrap_or_default();
            let flags = tc.word(0);
            let end = i32::from(ends.word(2 * i + 2) as i16);
            if flags & 2 != 0
                && let Some(prev) = cells.last_mut()
            {
                if cell.blocks.iter().any(|b| b.as_paragraph().is_some_and(|p| !p.text.is_empty())) {
                    prev.blocks.extend(cell.blocks)
                }
                if let Some(last) = edges.last_mut() {
                    *last = end
                }
                continue;
            }
            cell.merge = match flags >> 5 & 3 {
                3 => CellMerge::Start,
                1 => CellMerge::Continue,
                _ => CellMerge::None,
            };
            cell.vertical = match flags >> 7 & 3 {
                1 => CellVertical::Center,
                2 => CellVertical::Bottom,
                _ => CellVertical::Top,
            };
            for i in 0..4 {
                side(&mut cell.borders, i, border(tc.part(4 + i as usize * 4, 4).unwrap_or_default()))
            }
            edges.push(end);
            cells.push(cell)
        }
        self.row.cells = cells;
        Ok(edges)
    }
    pub fn end_row(&mut self, props: &[u8]) -> Result<()> {
        if !self.cell.is_empty() {
            self.end_cell()
        }
        if self.row.cells.is_empty() {
            return Ok(());
        }
        let mut edges = vec![];
        for (op, b) in sprms(props) {
            match op {
                0xd608 => edges = self.definition(b)?,
                0x5400 | 0x548a => self.props.alignment = Some(alignment(b.byte(0))),
                0x9601 => self.props.indent = tw(b),
                0x3615 => self.props.autofit = b.byte(0) != 0,
                0x560b => self.props.right_to_left = b.byte(0) != 0,
                0x3403 | 0x3466 => self.row.cant_split = b.byte(0) != 0,
                0x3404 => self.row.header = b.byte(0) != 0,
                0x9407 => {
                    self.row.height = Some(tw(b).abs());
                    self.row.exact = tw(b) < Length::ZERO
                }
                0xd605 | 0xd613 => {
                    for (i, v) in b.chunks_exact(if op == 0xd605 { 4 } else { 8 }).take(6).enumerate() {
                        side(&mut self.props.borders, i as u16, border(v))
                    }
                }
                0xd609 | 0xd612 | 0xd670 => {
                    for (cell, v) in self.row.cells.iter_mut().zip(b.chunks_exact(if op == 0xd609 { 2 } else { 10 })) {
                        cell.shading = Some(shading(v))
                    }
                }
                0xd620 | 0xd62f => {
                    let value = border(b.get(3..).unwrap_or_default());
                    for c in self.row.cells.iter_mut().take(b.byte(1) as usize).skip(b.byte(0) as usize) {
                        for i in 0..4 {
                            if b.byte(2) & (1 << i) != 0 {
                                side(&mut c.borders, i, value)
                            }
                        }
                    }
                }
                _ => (),
            }
        }
        if edges.len() != self.row.cells.len() + 1 || edges.windows(2).any(|p| p.first() >= p.last()) {
            edges = (0..=self.row.cells.len()).map(|i| i as i32 * 1440).collect()
        }
        self.edges.push(edges);
        self.rows.push(std::mem::take(&mut self.row));
        Ok(())
    }
    pub fn flush(&mut self, blocks: &mut Blocks) -> Result<()> {
        self.end_row(&[])?;
        if self.rows.is_empty() {
            return Ok(());
        }
        let mut x = self.edges.iter().flatten().copied().collect::<Vec<_>>();
        x.sort_unstable();
        x.dedup();
        if x.len() > 1025 {
            return Err(limit());
        }
        let grid = x.windows(2).map(|p| Length::twips(i64::from(p[1] - p[0]))).collect::<Vec<_>>();
        for (row, edges) in self.rows.iter_mut().zip(self.edges.drain(..)) {
            for (cell, ends) in row.cells.iter_mut().zip(edges.windows(2)) {
                cell.span = (x.partition_point(|v| *v < ends[1]) - x.partition_point(|v| *v < ends[0])) as u16;
            }
        }
        self.props.width = TableWidth::Fixed(grid.iter().copied().sum());
        let table = Table {
            id: NodeId::new(),
            style: None,
            props: std::mem::take(&mut self.props),
            grid,
            rows: std::mem::take(&mut self.rows),
            position: None,
        };
        blocks.push(Arc::new(Block::Table(table)));
        Ok(())
    }
}
