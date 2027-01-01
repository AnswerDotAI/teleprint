//! Replace keyed blocks on the main screen while earlier rows enter the terminal's own scrollback.
mod ansi;
pub mod kitty;
mod layout;
#[cfg(all(unix, feature = "tty"))] pub mod tty;
pub use ansi::runs;
pub use layout::{plain, wrap};

use layout::{Row, layout};
use std::{borrow::Cow, collections::HashMap, fmt::Write, mem};

#[derive(Default)]
enum History { #[default] New, Past, Live(usize) }

/// The keyed block or wrapped tail row at a point in the rendered transcript.
pub enum Hit<'a> { Block(&'a str), Tail(usize) }

/// A keyed transcript block. Set `source` separately from `text` when `text` is width-projected.
#[derive(Clone, Copy)]
pub struct Entry<'a> { pub key: &'a str, pub source: &'a str, pub text: &'a str }

impl<'a> From<&Entry<'a>> for Entry<'a> { fn from(e: &Entry<'a>) -> Self { *e } }
impl<'a> From<(&'a str, &'a str)> for Entry<'a> { fn from((key, text): (&'a str, &'a str)) -> Self { Self { key, source: text, text } } }
impl<'a> From<&(&'a str, &'a str)> for Entry<'a> { fn from(&(key, text): &(&'a str, &'a str)) -> Self { Self { key, source: text, text } } }
impl<'a> From<(&'a str, &'a str, &'a str)> for Entry<'a> { fn from((key, source, text): (&'a str, &'a str, &'a str)) -> Self { Self { key, source, text } } }
impl<'a> From<&(&'a str, &'a str, &'a str)> for Entry<'a> { fn from(&(key, source, text): &(&'a str, &'a str, &'a str)) -> Self { Self { key, source, text } } }

#[derive(Default)]
struct Block { text: String, source: String, sealed: usize, rows: Vec<Row>, history: History }

impl Block {
    fn seal(&mut self) {
        self.sealed = self.source.len();
        self.rows.clear();
        self.history = History::Live(0);
    }

    fn set(&mut self, source: &str, text: &str, width: usize) {
        let source = if source.contains('\x1b') { Cow::Owned(plain(source)) } else { Cow::Borrowed(source) };
        if self.text == text && self.source == source { return; }
        if !source.starts_with(&self.source[..self.sealed]) { self.sealed = source.len(); }
        let display = if self.sealed == 0 { text } else { let added = &source[self.sealed..]; added.strip_prefix('\n').unwrap_or(added) };
        let rows = layout::body(display, width);
        if let History::Live(ink) = &mut self.history && *ink > 0 {
            // Keep an unchanged inked prefix. Otherwise keep the old visible suffix height, without replaying that prefix.
            let same = self.rows.iter().zip(&rows).take_while(|(a, b)| a == b).count();
            if *ink > same { *ink = rows.len().saturating_sub(self.rows.len() - *ink).max(same); }
        }
        self.text = text.into();
        self.source = source.into_owned();
        self.rows = rows;
    }
}

fn tail_layout(text: &str, width: usize, cursor: Option<usize>) -> (Vec<Row>, Option<(usize, usize)>) {
    let mut rows = if text.is_empty() && cursor.is_none() { vec![] } else { layout(text, width) };
    let caret = cursor.map(|end| {
        let end = text.floor_char_boundary(end.min(text.len()));
        let before = layout(&text[..end], width);
        let x = before.last().unwrap().cells;
        let y = before.len() - 1 + x / width;
        if y == rows.len() { rows.push(Row::default()); }
        (y, x % width)
    });
    (rows, caret)
}

/// Rows needed for a tail, including the cursor when it wraps past the last column.
pub fn tail_height(text: &str, cols: u16, cursor: Option<usize>) -> usize { tail_layout(text, usize::from(cols.max(1)), cursor).0.len() }

/// A transcript starts at column zero of the caller's current line. Write each returned frame in order.
pub struct Transcript {
    width: usize, height: usize, blocks: Vec<(String, Block)>, tail: String, cursor: Option<usize>, screen: Vec<Row>, live: usize, tail_top: usize,
    parked: (usize, usize)
}

impl Transcript {
    pub fn new(cols: u16, rows: u16) -> Self {
        Self { width: cols.max(1).into(), height: rows.max(1).into(), blocks: vec![], tail: String::new(), cursor: None, screen: vec![], live: 0, tail_top: 0,
            parked: (0, 0) }
    }

    /// Append or replace a block without changing its place.
    pub fn put(&mut self, key: &str, text: &str) -> String {
        let i = self.blocks.iter().position(|(k, _)| k == key).unwrap_or_else(|| {
            self.blocks.push((key.into(), Block::default()));
            self.blocks.len() - 1
        });
        self.blocks[i].1.set(text, text, self.width);
        self.frame()
    }

    /// Project the supplied block order. The live tail never enters scrollback. Its cursor is a UTF-8 byte offset.
    pub fn sync<'a>(&mut self, blocks: impl IntoIterator<Item = impl Into<Entry<'a>>>, tail: &str, cursor: Option<usize>) -> String {
        self.sync_at(self.width as u16, self.height as u16, blocks, tail, cursor)
    }

    /// Apply a resize and the application's new-width block layout in one frame.
    pub fn sync_at<'a>(&mut self, cols: u16, rows: u16, blocks: impl IntoIterator<Item = impl Into<Entry<'a>>>, tail: &str, cursor: Option<usize>) -> String {
        self.set_size(cols, rows);
        let mut old: HashMap<_, _> = mem::take(&mut self.blocks).into_iter().collect();
        self.blocks = blocks.into_iter().map(Into::into).map(|e: Entry<'a>| {
            let mut block = old.remove(e.key).unwrap_or_default();
            block.set(e.source, e.text, self.width);
            (e.key.to_owned(), block)
        }).collect();
        self.tail = tail.into();
        self.cursor = cursor;
        self.frame()
    }

    /// Reflow the live screen at the terminal's new size, without replaying the old transcript.
    pub fn resize(&mut self, cols: u16, rows: u16) -> String { self.set_size(cols, rows); self.frame() }

    fn set_size(&mut self, cols: u16, rows: u16) {
        let (w, h) = (usize::from(cols.max(1)), usize::from(rows.max(1)));
        if (w, h) == (self.width, self.height) { return; }
        // The terminal has already reflowed any wide rows above the parked cursor, whose column is now unknown.
        let (y, x) = self.parked;
        let physical_rows = |rows: &[Row]| rows.iter().map(|r| r.cells.div_ceil(w).max(1)).sum::<usize>();
        let above = physical_rows(&self.screen[..y.min(self.screen.len())]);
        self.parked = ((above + x / w).min(h - 1), usize::MAX);
        let mut extent = physical_rows(&self.screen).min(h);
        let mut live = extent.saturating_sub(physical_rows(&self.screen[self.live..]));
        if w == self.width { self.mark_history(0, self.blocks.iter().map(|(_, b)| b.rows.len()).sum::<usize>().saturating_sub(live)); } else {
            // A width-dependent block can put an archived word and a visible word on one new row.
            // Leave its remaining physical rows on the terminal. Redraw from the next whole block.
            for (n, (_, b)) in self.blocks.iter_mut().rev().enumerate() {
                if live == 0 {
                    if n == 0 { b.seal(); }
                    else { b.history = History::Past; }
                    continue;
                }
                let old = physical_rows(&b.rows);
                if old <= live && b.sealed == 0 {
                    live -= old;
                    b.rows = layout::body(&b.text, w);
                    b.history = History::Live(0);
                } else {
                    let keep = live.min(old);
                    live -= keep;
                    extent -= keep;
                    self.parked.0 = self.parked.0.saturating_sub(keep);
                    b.seal();
                }
            }
        }
        self.width = w;
        self.height = h;
        self.screen = vec![Row::UNKNOWN; extent];
    }

    /// Erase the live tail, leave the transcript on the terminal and move to a fresh line.
    pub fn finish(&mut self) -> String {
        self.tail.clear();
        self.cursor = None;
        let mut out = self.frame();
        if !self.screen.is_empty() { out.push_str("\r\n"); }
        self.reset();
        out
    }

    /// Forget the current screen and blocks. The next frame starts at the caller's cursor.
    pub fn reset(&mut self) { *self = Self::new(self.width as u16, self.height as u16); }

    /// Hit-test a row relative to the terminal cursor after the last frame.
    pub fn hit(&self, dy: isize) -> Option<Hit<'_>> {
        let row = self.parked.0.checked_add_signed(dy)?;
        if row >= self.screen.len() { return None; }
        if row >= self.live { return Some(Hit::Tail(self.tail_top + row - self.live)); }
        let mut from_end = self.live - row;
        for (key, block) in self.blocks.iter().rev() {
            if from_end <= block.rows.len() { return Some(Hit::Block(key)); }
            from_end -= block.rows.len();
        }
        None
    }

    // Track the immutable prefix by block, not by its old absolute row number.
    fn mark_history(&mut self, start: usize, mut left: usize) {
        let n = self.blocks.len();
        for (i, (_, b)) in self.blocks.iter_mut().enumerate() {
            if i < start { b.history = if i + 1 < n { History::Past } else { History::Live(b.rows.len()) }; continue; }
            let rows = left.min(b.rows.len());
            // A draft can cover the entire last block while its next streamed row still belongs in history.
            b.history = if left > 0 && rows == b.rows.len() && i + 1 < n { History::Past } else { History::Live(rows) };
            left -= rows;
        }
    }

    fn history_end(&self) -> (usize, usize) {
        let mut end = (0, 0);
        for (i, (_, b)) in self.blocks.iter().enumerate() {
            match b.history { History::Past => end = (i + 1, 0), History::Live(0) => break, History::Live(rows) => return (i, rows), History::New => () }
        }
        end
    }

    fn frame(&mut self) -> String {
        let (tail, caret) = tail_layout(&self.tail, self.width, self.cursor);
        self.tail_top = tail.len().saturating_sub(self.height).min(caret.map_or(usize::MAX, |(y, _)| y));
        let tail = &tail[self.tail_top..(self.tail_top + self.height).min(tail.len())];
        let (block, row) = self.history_end();
        let mut next = Vec::new();
        if let Some((_, first)) = self.blocks.get(block) {
            next.extend_from_slice(&first.rows[row..]);
            for (_, b) in &self.blocks[block + 1..] { next.extend_from_slice(&b.rows); }
        }
        // Rows that no longer fit above the tail. Printing them scrolls them into history.
        let overflow = next.len().saturating_sub(self.height - tail.len());
        self.live = next.len() - overflow;
        next.extend_from_slice(tail);
        let parked = caret.map_or((next.len().saturating_sub(overflow + 1), 0), |(y, x)| (self.live + y - self.tail_top, x));
        let out = self.paint(&next, overflow, parked);
        self.parked = parked;
        self.mark_history(block, row + overflow);
        self.screen = next.split_off(overflow);
        out
    }

    /// Repaint from the first row of `next` that differs from the screen. Printing the overflow before the window scrolls it in once.
    fn paint(&self, next: &[Row], overflow: usize, parked: (usize, usize)) -> String {
        let mut out = String::new();
        let mut y = self.parked.0;
        let same = self.screen.iter().zip(next).take_while(|(a, b)| a == b).count();
        let extent = self.screen.len().max(next.len());
        if same < extent {
            let first = same.min(next.len().saturating_sub(1));
            // A line feed from the last row makes the row below it.
            let start = first.min(self.screen.len().saturating_sub(1));
            move_row(&mut out, y, start);
            // tmux archives the whole screen on ED at its origin. EL replaces rows without adding history.
            for i in first..extent {
                out.push_str(if i == start { "\r" } else if i < next.len() { "\r\n" } else { "\x1b[B\r" });
                out.push_str("\x1b[K");
                if let Some(row) = next.get(i) { out.push_str(&row.text); }
            }
            y = extent.saturating_sub(overflow + 1);
        }
        if same < extent || self.parked != parked {
            move_row(&mut out, y, parked.0);
            out.push('\r');
            if parked.1 > 0 { write!(out, "\x1b[{}C", parked.1).unwrap(); }
        }
        out
    }
}

fn move_row(out: &mut String, from: usize, to: usize) {
    if to < from { write!(out, "\x1b[{}A", from - to).unwrap(); }
    if to > from { write!(out, "\x1b[{}B", to - from).unwrap(); }
}
