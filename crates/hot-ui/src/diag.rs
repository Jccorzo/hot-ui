//! Source positions, diagnostics and the binary operators shared by the compiler, the VM and
//! the backends that implement operators on their own values.

use std::fmt;
use std::path::PathBuf;

/// A position in the source: 1-based line, 1-based column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    /// Line, from 1.
    pub line: u32,
    /// Column, from 1.
    pub col: u32,
}

/// A parse, lowering, or runtime evaluation error from an interpreted hot view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotDiagnostic {
    /// Source file where the error occurred.
    pub file: PathBuf,
    /// 1-based line number.
    pub line: u32,
    /// 1-based column number.
    pub col: u32,
    /// Human-readable error message.
    pub message: String,
    /// Optional suggestion (for example `"Did you mean '.gap_2()'?"`).
    pub hint: Option<String>,
}

impl HotDiagnostic {
    /// Short `basename:line:col` location for compact status badges.
    pub fn short_location(&self) -> String {
        let file = self
            .file
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_string)
            .unwrap_or_else(|| self.file.display().to_string());
        format!("{file}:{}:{}", self.line, self.col)
    }

    /// Single-line summary suitable for stderr logs and UI status badges.
    pub fn one_line(&self) -> String {
        match &self.hint {
            Some(hint) => format!("{}: {} ({hint})", self.short_location(), self.message),
            None => format!("{}: {}", self.short_location(), self.message),
        }
    }
}

impl fmt::Display for HotDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}:{}: {}",
            self.file.display(),
            self.line,
            self.col,
            self.message
        )?;
        if let Some(hint) = &self.hint {
            write!(f, " — {hint}")?;
        }
        Ok(())
    }
}

/// A binary operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    /// `+`
    Add,
    /// `-`
    Sub,
    /// `*`
    Mul,
    /// `/`
    Div,
    /// `%`
    Rem,
    /// `&&`
    And,
    /// `||`
    Or,
    /// `==`
    Eq,
    /// `!=`
    Ne,
    /// `<`
    Lt,
    /// `<=`
    Le,
    /// `>`
    Gt,
    /// `>=`
    Ge,
    /// `&`
    BitAnd,
    /// `|`
    BitOr,
    /// `^`
    BitXor,
    /// `<<`
    Shl,
    /// `>>`
    Shr,
}

/// Computes the Levenshtein edit distance between two ASCII/UTF-8 identifiers.
pub fn levenshtein(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let m = a_chars.len();
    let n = b_chars.len();
    if m == 0 {
        return n;
    }
    if n == 0 {
        return m;
    }
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut curr = vec![0usize; n + 1];
    for (i, &ac) in a_chars.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &bc) in b_chars.iter().enumerate() {
            let cost = usize::from(ac != bc);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[n]
}

/// Finds the closest candidate to `typo` within a small edit distance, for error hints.
pub fn closest_match<'a>(
    typo: &str,
    candidates: impl IntoIterator<Item = &'a str>,
) -> Option<&'a str> {
    let max_dist = match typo.len() {
        0..=2 => 1,
        3..=5 => 2,
        _ => 3,
    };
    let mut best: Option<(&'a str, usize)> = None;
    for cand in candidates {
        if cand == typo {
            continue;
        }
        let dist = levenshtein(typo, cand);
        if dist <= max_dist && best.is_none_or(|(_, d)| dist < d) {
            best = Some((cand, dist));
        }
    }
    best.map(|(s, _)| s)
}
