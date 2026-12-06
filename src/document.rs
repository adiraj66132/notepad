use std::ops::Range;
use std::path::PathBuf;

use encoding_rs::Encoding;

/// The line ending style a file uses on disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eol {
    Crlf,
    Lf,
    Cr,
}

impl Eol {
    pub fn label(self) -> &'static str {
        match self {
            Self::Crlf => "CRLF",
            Self::Lf => "LF",
            Self::Cr => "CR",
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Crlf => "\r\n",
            Self::Lf => "\n",
            Self::Cr => "\r",
        }
    }

    /// Returns the dominant line ending in `text`.
    pub fn detect(text: &str) -> Self {
        let bytes = text.as_bytes();
        let (mut crlf, mut lf, mut cr) = (0usize, 0usize, 0usize);
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'\r' if bytes.get(i + 1) == Some(&b'\n') => {
                    crlf += 1;
                    i += 2;
                }
                b'\r' => {
                    cr += 1;
                    i += 1;
                }
                b'\n' => {
                    lf += 1;
                    i += 1;
                }
                _ => i += 1,
            }
        }

        if lf >= crlf && lf >= cr {
            Self::Lf
        } else if crlf >= cr {
            Self::Crlf
        } else {
            Self::Cr
        }
    }

    /// Normalizes any mix of CRLF / CR / LF into plain `\n`.
    pub fn normalize(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    out.push('\n');
                }
                _ => out.push(c),
            }
        }
        out
    }

    /// Converts plain `\n` line endings to this style.
    pub fn apply(self, text: &str) -> String {
        if self == Self::Lf && !text.contains('\r') {
            return text.to_owned();
        }
        let eol = self.as_str();
        let mut out = String::with_capacity(text.len() + text.len() / 16);
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    out.push_str(eol);
                }
                '\n' => out.push_str(eol),
                _ => out.push(c),
            }
        }
        out
    }
}

/// How a document is encoded on disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EncodingSpec {
    pub encoding: &'static Encoding,
    pub bom: bool,
}

impl EncodingSpec {
    pub fn utf8() -> Self {
        Self {
            encoding: encoding_rs::UTF_8,
            bom: false,
        }
    }

    pub fn label(self) -> String {
        let name = match self.encoding.name() {
            "UTF-8" => "UTF-8",
            "UTF-16LE" => "UTF-16 LE",
            "UTF-16BE" => "UTF-16 BE",
            "windows-1252" => "Windows-1252",
            other => other,
        };
        if self.bom && self.encoding == encoding_rs::UTF_8 {
            format!("{name} BOM")
        } else {
            name.to_owned()
        }
    }
}

/// An open text document. Text is always stored with `\n` line endings in memory;
/// the original encoding and line ending style are remembered for saving.
pub struct Document {
    pub path: Option<PathBuf>,
    pub text: String,
    saved_text: String,
    pub encoding: EncodingSpec,
    pub eol: Eol,
    line_starts: Vec<usize>,
    char_count: usize,
}

impl Document {
    pub fn new() -> Self {
        let mut doc = Self {
            path: None,
            text: String::new(),
            saved_text: String::new(),
            encoding: EncodingSpec::utf8(),
            eol: Eol::Crlf,
            line_starts: vec![0],
            char_count: 0,
        };
        doc.refresh_metrics();
        doc
    }

    pub fn set_loaded(&mut self, path: PathBuf, text: String, encoding: EncodingSpec, eol: Eol) {
        self.path = Some(path);
        self.text = text;
        self.saved_text = self.text.clone();
        self.encoding = encoding;
        self.eol = eol;
        self.refresh_metrics();
    }

    pub fn is_dirty(&self) -> bool {
        self.text != self.saved_text
    }

    pub fn mark_saved(&mut self) {
        self.saved_text = self.text.clone();
    }

    /// Pretend the current text was saved; used when the user discards changes.
    pub fn discard_changes(&mut self) {
        self.saved_text = self.text.clone();
    }

    pub fn file_name(&self) -> String {
        self.path
            .as_deref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled".to_owned())
    }

    /// Title fragment shown in the window title bar.
    pub fn title(&self) -> String {
        if self.is_dirty() {
            format!("*{}", self.file_name())
        } else {
            self.file_name()
        }
    }

    pub fn char_count(&self) -> usize {
        self.char_count
    }

    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    /// Rebuilds the cached character count and line index. Call after any text change.
    pub fn refresh_metrics(&mut self) {
        self.char_count = self.text.chars().count();
        self.line_starts.clear();
        self.line_starts.push(0);
        for (char_idx, c) in self.text.chars().enumerate() {
            if c == '\n' {
                self.line_starts.push(char_idx + 1);
            }
        }
    }

    /// 1-based line and column for a character index.
    pub fn line_col(&self, char_idx: usize) -> (usize, usize) {
        let idx = char_idx.min(self.char_count);
        let line = self.line_starts.partition_point(|&start| start <= idx);
        let line = line.max(1);
        (line, idx - self.line_starts[line - 1] + 1)
    }

    /// Character index where the given 1-based line starts.
    pub fn line_start_char(&self, line: usize) -> Option<usize> {
        if line == 0 {
            return None;
        }
        self.line_starts.get(line - 1).copied()
    }

    /// Character index of the newline that ends the given 1-based line
    /// (or the end of the document for the last line).
    pub fn line_end_char(&self, line: usize) -> Option<usize> {
        self.line_start_char(line)?;
        Some(
            self.line_starts
                .get(line)
                .map_or(self.char_count, |&next| next.saturating_sub(1)),
        )
    }

    /// Character range of the given 1-based line, excluding its newline.
    pub fn line_char_range(&self, line: usize) -> Option<Range<usize>> {
        Some(self.line_start_char(line)?..self.line_end_char(line)?)
    }

    /// First non-blank character on the given 1-based line.
    pub fn first_non_blank_char(&self, line: usize) -> Option<usize> {
        let range = self.line_char_range(line)?;
        let mut index = range.start;
        for c in self.char_slice(range).chars() {
            if c != ' ' && c != '\t' {
                return Some(index);
            }
            index += 1;
        }
        Some(index)
    }

    pub fn char_at(&self, char_index: usize) -> Option<char> {
        self.text.chars().nth(char_index)
    }

    /// Converts an LSP position (0-based line and UTF-16 column) into a
    /// character index, clamping positions that fall outside the document.
    pub fn position_to_char(&self, line: usize, character: usize) -> usize {
        let Some(start) = self.line_start_char(line + 1) else {
            return self.char_count;
        };
        let end = self.line_end_char(line + 1).unwrap_or(self.char_count);
        let mut units = 0usize;
        let mut index = start;
        for c in self.text.chars().skip(start).take(end - start) {
            let width = c.len_utf16();
            if character < units + width {
                return index;
            }
            units += width;
            index += 1;
        }
        index
    }

    /// Converts a character index into an LSP position (0-based line and
    /// UTF-16 column).
    pub fn char_to_position(&self, char_index: usize) -> (usize, usize) {
        let index = char_index.min(self.char_count);
        let (line, _) = self.line_col(index);
        let start = self.line_starts[line - 1];
        let units = self
            .text
            .chars()
            .skip(start)
            .take(index - start)
            .map(char::len_utf16)
            .sum();
        (line - 1, units)
    }

    pub fn char_slice(&self, range: Range<usize>) -> String {
        self.text
            .chars()
            .skip(range.start)
            .take(range.end.saturating_sub(range.start))
            .collect()
    }

    /// Replaces a sorted list of non-overlapping character ranges.
    pub fn replace_ranges(&mut self, ranges: &[Range<usize>], replacement: &str) -> usize {
        if ranges.is_empty() {
            return 0;
        }

        let mut out = String::with_capacity(self.text.len());
        let mut byte_pos = 0usize;
        let mut char_pos = 0usize;
        let mut last_byte = 0usize;

        for range in ranges {
            while char_pos < range.start {
                let Some(c) = self.text[byte_pos..].chars().next() else {
                    break;
                };
                byte_pos += c.len_utf8();
                char_pos += 1;
            }
            let start_byte = byte_pos;
            while char_pos < range.end {
                let Some(c) = self.text[byte_pos..].chars().next() else {
                    break;
                };
                byte_pos += c.len_utf8();
                char_pos += 1;
            }
            out.push_str(&self.text[last_byte..start_byte]);
            out.push_str(replacement);
            last_byte = byte_pos;
        }
        out.push_str(&self.text[last_byte..]);

        let replaced = ranges.len();
        self.text = out;
        self.refresh_metrics();
        replaced
    }
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_line_endings() {
        assert_eq!(Eol::detect("a\r\nb\r\nc"), Eol::Crlf);
        assert_eq!(Eol::detect("a\nb\nc"), Eol::Lf);
        assert_eq!(Eol::detect("a\rb\rc"), Eol::Cr);
        assert_eq!(Eol::detect(""), Eol::Lf);
    }

    #[test]
    fn normalizes_and_applies() {
        assert_eq!(Eol::normalize("a\r\nb\rc\nd"), "a\nb\nc\nd");
        assert_eq!(Eol::Crlf.apply("a\nb"), "a\r\nb");
        assert_eq!(Eol::Lf.apply("a\nb"), "a\nb");
        assert_eq!(Eol::Cr.apply("a\nb"), "a\rb");
        // Already converted text must not gain double CRs.
        assert_eq!(Eol::Crlf.apply("a\r\nb"), "a\r\nb");
    }

    #[test]
    fn line_index_is_one_based() {
        let mut doc = Document::new();
        doc.text = "one\ntwo\nthree".to_owned();
        doc.refresh_metrics();
        assert_eq!(doc.line_count(), 3);
        assert_eq!(doc.line_col(0), (1, 1));
        assert_eq!(doc.line_col(4), (2, 1));
        assert_eq!(doc.line_col(9), (3, 2));
        assert_eq!(doc.line_start_char(1), Some(0));
        assert_eq!(doc.line_start_char(2), Some(4));
        assert_eq!(doc.line_start_char(3), Some(8));
    }

    #[test]
    fn replaces_ranges() {
        let mut doc = Document::new();
        doc.text = "hello world hello".to_owned();
        doc.refresh_metrics();
        let count = doc.replace_ranges(&[0..5, 12..17], "bye");
        assert_eq!(count, 2);
        assert_eq!(doc.text, "bye world bye");
        assert_eq!(doc.char_count(), 13);
    }
}
