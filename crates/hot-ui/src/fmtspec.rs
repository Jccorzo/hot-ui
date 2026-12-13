//! `format!` strings: parsed placeholders and how a value is printed into one.

/// A piece of a format string.
#[derive(Clone, Debug, PartialEq)]
pub enum FmtPiece {
    /// Literal text.
    Text(String),
    /// A `{...}` placeholder.
    Arg(FmtArg),
}

/// Which argument a placeholder prints.
#[derive(Clone, Debug, PartialEq)]
pub enum FmtRef {
    /// The next positional argument (`{}`).
    Next,
    /// A positional argument by index (`{0}`).
    Index(usize),
    /// A named argument or a captured variable (`{name}`).
    Name(String),
}

/// A `{...}` placeholder.
#[derive(Clone, Debug, PartialEq)]
pub struct FmtArg {
    /// The argument.
    pub arg: FmtRef,
    /// `{:?}` / `{:#?}`.
    pub debug: bool,
    /// `{:.2}`.
    pub precision: Option<usize>,
    /// `{:5}` / `{:>5}` / `{:<5}` / `{:^5}`.
    pub width: Option<usize>,
    /// The alignment character (`<`, `>`, `^`) when given.
    pub align: Option<char>,
    /// `{:05}`.
    pub zero_pad: bool,
}

/// Parses a Rust format string (`"{} has {count:>3} items {:?}"`) into pieces. Fails on an
/// unclosed `{` or a stray `}`.
pub fn parse_format_string(s: &str) -> Result<Vec<FmtPiece>, String> {
    let mut pieces = Vec::new();
    let mut text = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                text.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                text.push('}');
            }
            '{' => {
                let mut spec = String::new();
                let mut closed = false;
                for d in chars.by_ref() {
                    if d == '}' {
                        closed = true;
                        break;
                    }
                    spec.push(d);
                }
                if !closed {
                    return Err(format!("unclosed `{{` in format string {s:?}"));
                }
                if !text.is_empty() {
                    pieces.push(FmtPiece::Text(std::mem::take(&mut text)));
                }
                pieces.push(FmtPiece::Arg(parse_spec(&spec)?));
            }
            '}' => return Err(format!("unmatched `}}` in format string {s:?}")),
            other => text.push(other),
        }
    }
    if !text.is_empty() {
        pieces.push(FmtPiece::Text(text));
    }
    Ok(pieces)
}

fn parse_spec(spec: &str) -> Result<FmtArg, String> {
    let (name, format) = match spec.split_once(':') {
        Some((n, f)) => (n.trim(), f),
        None => (spec.trim(), ""),
    };
    let arg = if name.is_empty() {
        FmtRef::Next
    } else if let Ok(i) = name.parse::<usize>() {
        FmtRef::Index(i)
    } else {
        FmtRef::Name(name.to_string())
    };
    let mut out = FmtArg {
        arg,
        debug: false,
        precision: None,
        width: None,
        align: None,
        zero_pad: false,
    };
    let mut rest = format;
    if rest.ends_with('?') {
        out.debug = true;
        rest = &rest[..rest.len() - 1];
        rest = rest.trim_end_matches('#');
    }
    let mut chars: Vec<char> = rest.chars().collect();
    // [[fill]align]
    if chars.len() >= 2 && matches!(chars[1], '<' | '>' | '^') {
        out.align = Some(chars[1]);
        chars.drain(0..2);
    } else if !chars.is_empty() && matches!(chars[0], '<' | '>' | '^') {
        out.align = Some(chars[0]);
        chars.remove(0);
    }
    let mut rest: String = chars.into_iter().collect();
    if let Some(stripped) = rest.strip_prefix('#') {
        rest = stripped.to_string();
    }
    if rest.starts_with('0') && rest.len() > 1 {
        out.zero_pad = true;
        rest.remove(0);
    }
    let (width, precision) = match rest.split_once('.') {
        Some((w, p)) => (w.to_string(), Some(p.to_string())),
        None => (rest.clone(), None),
    };
    if !width.is_empty() {
        out.width = Some(
            width
                .parse()
                .map_err(|_| format!("unsupported format spec `{{:{format}}}`"))?,
        );
    }
    if let Some(p) = precision {
        out.precision = Some(
            p.parse()
                .map_err(|_| format!("unsupported format spec `{{:{format}}}`"))?,
        );
    }
    Ok(out)
}
