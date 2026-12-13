//! Incremental parsing of a module: its source is cut into top-level items by a small scanner,
//! and each item is parsed by `syn` only when its text is new.
//!
//! The scanner only has to find where items end: a `;` or a closing `}` back at nesting depth
//! zero, outside strings, characters and comments. When anything does not fit (an item that
//! does not parse alone, unbalanced delimiters, an inner attribute) the caller parses the whole
//! file instead, so the cache never changes what is accepted or which error is reported.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

use crate::diag::HotDiagnostic;
use crate::scope::ScopeBuilder;

/// One top-level item of a source text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Chunk {
    /// Byte range of the item, from its first token (attributes and doc comments included).
    pub(crate) start: usize,
    pub(crate) end: usize,
    /// Lines before the item's first line.
    pub(crate) line_offset: u32,
    /// Column (in chars) of the item's first token on its line.
    pub(crate) col: u32,
}

/// The top-level items of `src`, or `None` when the scanner cannot cut it (the caller then
/// parses the whole file).
pub(crate) fn split_items(src: &str) -> Option<Vec<Chunk>> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut line = 0u32;
    let mut line_start = 0usize;
    let mut depth = 0i32;
    // The current item's first token, once seen.
    let mut item: Option<(usize, u32, u32)> = None;
    while i < b.len() {
        let c = b[i];
        match c {
            b'\n' => {
                line += 1;
                line_start = i + 1;
                i += 1;
                continue;
            }
            b' ' | b'\t' | b'\r' => {
                i += 1;
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                // A doc comment belongs to the next item; a plain one is skipped.
                let doc =
                    matches!(b.get(i + 2), Some(b'/') | Some(b'!')) && b.get(i + 3) != Some(&b'/');
                if doc {
                    if b.get(i + 2) == Some(&b'!') && depth == 0 && item.is_none() {
                        return None;
                    }
                    mark(&mut item, i, line, src, line_start);
                }
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                let doc = matches!(b.get(i + 2), Some(b'*') | Some(b'!'))
                    && !matches!(b.get(i + 3), Some(b'*') | Some(b'/'));
                if doc {
                    if b.get(i + 2) == Some(&b'!') && depth == 0 && item.is_none() {
                        return None;
                    }
                    mark(&mut item, i, line, src, line_start);
                }
                let mut nest = 0;
                while i < b.len() {
                    if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
                        nest += 1;
                        i += 2;
                    } else if b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
                        nest -= 1;
                        i += 2;
                        if nest == 0 {
                            break;
                        }
                    } else {
                        if b[i] == b'\n' {
                            line += 1;
                            line_start = i + 1;
                        }
                        i += 1;
                    }
                }
                if nest != 0 {
                    return None;
                }
                continue;
            }
            _ => {}
        }
        if depth == 0 && item.is_none() && c == b'#' && b.get(i + 1) == Some(&b'!') {
            // An inner attribute or a shebang: only the whole-file parser places it.
            return None;
        }
        mark(&mut item, i, line, src, line_start);
        match c {
            b'"' => i = skip_str(b, i + 1, &mut line, &mut line_start)?,
            b'r' | b'b' | b'c' if raw_or_prefixed(b, i).is_some() => {
                let (hashes, at) = raw_or_prefixed(b, i)?;
                i = match hashes {
                    Some(h) => skip_raw(b, at, h, &mut line, &mut line_start)?,
                    None if b[at] == b'"' => skip_str(b, at + 1, &mut line, &mut line_start)?,
                    None => skip_char(b, at)?,
                };
            }
            b'\'' => i = skip_char(b, i).unwrap_or(i + 1),
            b'(' | b'[' | b'{' => {
                depth += 1;
                i += 1;
            }
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth < 0 {
                    return None;
                }
                i += 1;
                if depth == 0 && c == b'}' {
                    close(&mut out, &mut item, i);
                }
            }
            b';' if depth == 0 => {
                i += 1;
                close(&mut out, &mut item, i);
            }
            _ => {
                // Skip the rest of an identifier or number at once (keeps `r`, `b` and `c`
                // inside names from reading as string prefixes).
                if c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80 {
                    while i < b.len()
                        && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] >= 0x80)
                    {
                        i += 1;
                    }
                } else {
                    i += 1;
                }
            }
        }
    }
    (depth == 0 && item.is_none()).then_some(out)
}

fn mark(item: &mut Option<(usize, u32, u32)>, at: usize, line: u32, src: &str, line_start: usize) {
    if item.is_none() {
        let col = src[line_start..at].chars().count() as u32;
        *item = Some((at, line, col));
    }
}

fn close(out: &mut Vec<Chunk>, item: &mut Option<(usize, u32, u32)>, end: usize) {
    if let Some((start, line_offset, col)) = item.take() {
        out.push(Chunk {
            start,
            end,
            line_offset,
            col,
        });
    }
}

/// For `r"…"`, `r#"…"#`, `br"…"`, `b"…"`, `b'…'`, `c"…"`, `cr#"…"#`: the number of `#`s (`None`
/// for a non-raw literal) and the index of the opening quote (or of the first `#`).
fn raw_or_prefixed(b: &[u8], i: usize) -> Option<(Option<usize>, usize)> {
    let mut j = i;
    if matches!(b[j], b'b' | b'c') {
        j += 1;
    }
    if b.get(j) == Some(&b'r') {
        let mut k = j + 1;
        while b.get(k) == Some(&b'#') {
            k += 1;
        }
        return (b.get(k) == Some(&b'"')).then_some((Some(k - j - 1), k));
    }
    (j > i && matches!(b.get(j), Some(b'"') | Some(b'\''))).then_some((None, j))
}

/// Past the closing quote of a string whose body starts at `i`.
fn skip_str(b: &[u8], mut i: usize, line: &mut u32, line_start: &mut usize) -> Option<usize> {
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'"' => return Some(i + 1),
            b'\n' => {
                *line += 1;
                i += 1;
                *line_start = i;
            }
            _ => i += 1,
        }
    }
    None
}

/// Past the end of a raw string whose opening quote is at `q`, closed by `"` and `hashes` `#`s.
fn skip_raw(
    b: &[u8],
    q: usize,
    hashes: usize,
    line: &mut u32,
    line_start: &mut usize,
) -> Option<usize> {
    let mut i = q + 1;
    while i < b.len() {
        if b[i] == b'"'
            && b[i + 1..]
                .iter()
                .take(hashes)
                .filter(|c| **c == b'#')
                .count()
                == hashes
        {
            return Some(i + 1 + hashes);
        }
        if b[i] == b'\n' {
            *line += 1;
            *line_start = i + 1;
        }
        i += 1;
    }
    None
}

/// Past a character literal at `i` (`'a'`, `'\n'`, `'\u{..}'`), or `None` for a lifetime.
fn skip_char(b: &[u8], i: usize) -> Option<usize> {
    if b.get(i + 1) == Some(&b'\\') {
        let mut j = i + 2;
        while j < b.len() && b[j] != b'\'' && b[j] != b'\n' {
            j += 1;
        }
        return (b.get(j) == Some(&b'\'')).then_some(j + 1);
    }
    // One char (possibly several bytes) then a quote.
    let mut j = i + 2;
    while j < b.len() && (b[j] & 0xC0) == 0x80 {
        j += 1;
    }
    (b.get(j) == Some(&b'\'') && b.get(i + 1) != Some(&b'\'')).then_some(j + 1)
}

/// How an item is lowered: for an embedded engine's module, or for a watched file (whose
/// helpers are collected only when the file has a `#[hot_ui]` function).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum LowerMode {
    Module,
    File { collect_helpers: bool },
}

/// One parsed item, and what lowering it gave the last time, at which line and in which mode.
pub(crate) struct ParsedItem {
    pub(crate) item: syn::Item,
    #[allow(clippy::type_complexity)]
    lowered: RefCell<Option<((u32, LowerMode), ScopeBuilder, Vec<HotDiagnostic>)>>,
}

impl ParsedItem {
    /// The item lowered with `shift` lines before it, and the errors of its `#[hot_ui]`
    /// functions; reused while the item stays on its line.
    pub(crate) fn lowered(
        &self,
        path: &Path,
        shift: u32,
        mode: LowerMode,
    ) -> (ScopeBuilder, Vec<HotDiagnostic>) {
        let mut slot = self.lowered.borrow_mut();
        match &*slot {
            Some((key, b, e)) if *key == (shift, mode) => (b.clone(), e.clone()),
            _ => {
                let (b, e) = crate::lower::lower_item(path, shift, &self.item, mode);
                *slot = Some(((shift, mode), b.clone(), e.clone()));
                (b, e)
            }
        }
    }
}

/// Parsed items of one module, by text (padded to its column), kept between upserts.
#[derive(Default)]
pub(crate) struct ItemCache {
    items: HashMap<Box<str>, Rc<ParsedItem>>,
}

impl ItemCache {
    /// The items of `src` with their line offsets, parsing only text not seen in the previous
    /// version; `None` when the file has to be parsed whole. The cache then holds exactly the
    /// items of `src`.
    pub(crate) fn parse(&mut self, src: &str) -> Option<Vec<(u32, Rc<ParsedItem>)>> {
        let chunks = split_items(src)?;
        let mut next: HashMap<Box<str>, Rc<ParsedItem>> = HashMap::with_capacity(chunks.len());
        let mut out = Vec::with_capacity(chunks.len());
        for ch in chunks {
            let mut text = String::with_capacity(ch.col as usize + ch.end - ch.start);
            text.extend(std::iter::repeat_n(' ', ch.col as usize));
            text.push_str(&src[ch.start..ch.end]);
            let text: Box<str> = text.into();
            let item = match self.items.remove(&text) {
                Some(item) => item,
                None => match next.get(&text) {
                    Some(item) => item.clone(),
                    None => Rc::new(ParsedItem {
                        item: syn::parse_str::<syn::Item>(&text).ok()?,
                        lowered: RefCell::new(None),
                    }),
                },
            };
            out.push((ch.line_offset, item.clone()));
            next.insert(text, item);
        }
        self.items = next;
        Some(out)
    }

    /// Forgets every item (after the whole file was parsed instead).
    pub(crate) fn clear(&mut self) {
        self.items.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(src: &str) -> Vec<&str> {
        split_items(src)
            .expect("splits")
            .into_iter()
            .map(|c| &src[c.start..c.end])
            .collect()
    }

    #[test]
    fn items_end_at_top_level_semicolons_and_braces() {
        let src = "use a::b;\n/// doc\n#[derive(Clone)]\nstruct S { x: [u8; 3] }\n\
                   const X: &str = \"}\";\nfn f() -> char { let _ = '}'; let _: &'static str = r#\"{\"#; '{' }\n\
                   // trailing\n";
        assert_eq!(
            texts(src),
            [
                "use a::b;",
                "/// doc\n#[derive(Clone)]\nstruct S { x: [u8; 3] }",
                "const X: &str = \"}\";",
                "fn f() -> char { let _ = '}'; let _: &'static str = r#\"{\"#; '{' }",
            ]
        );
    }

    #[test]
    fn positions_count_lines_and_columns_before_the_item() {
        let src = "fn a() {}\n\n  /* c\n */ fn b() {} fn c() {}";
        let chunks = split_items(src).unwrap();
        let pos: Vec<_> = chunks.iter().map(|c| (c.line_offset, c.col)).collect();
        assert_eq!(pos, [(0, 0), (3, 4), (3, 14)]);
    }

    #[test]
    fn unbalanced_or_inner_attributes_fall_back_to_the_whole_file() {
        assert!(split_items("fn a() {").is_none());
        assert!(split_items("fn a() }").is_none());
        assert!(split_items("#![allow(dead_code)]\nfn a() {}").is_none());
        assert!(split_items("fn a() { let s = \"open; }").is_none());
    }

    #[test]
    fn the_cache_reuses_unchanged_items_and_drops_removed_ones() {
        let mut cache = ItemCache::default();
        let one = cache.parse("fn a() {}\nfn b() {}").unwrap();
        assert_eq!(one.len(), 2);
        assert_eq!(cache.items.len(), 2);
        let two = cache.parse("fn a() {}\n\nfn c() {}").unwrap();
        assert_eq!(two.iter().map(|(l, _)| *l).collect::<Vec<_>>(), [0, 2]);
        assert_eq!(cache.items.len(), 2);
        assert!(cache.parse("fn a() { +++ }").is_none());
    }
}
