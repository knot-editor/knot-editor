//! Indentation: whether a document indents with tabs or spaces, and the edits
//! that indent, outdent, and delete by one indentation unit. Lines are text
//! without terminators and columns are bytes, so this needs no buffer or view.

use std::ops::Range;

/// How a document's text indents its lines.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IndentStyle {
    Tabs,
    Spaces,
}

/// How many lines from the start of a document detection reads.
pub const DETECTION_LINES: usize = 10_000;

/// What the leading lines of a text show about its indentation.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DetectedIndentation {
    pub style: Option<IndentStyle>,
    /// Columns per indentation level, when the spaces make one clear.
    pub width: Option<usize>,
}

/// The style and width `lines` indent with, from one pass.
///
/// The style is the one that indents at least twice as many lines as the
/// other. A line counts toward it when its leading whitespace starts with a
/// tab, or with two or more spaces; one space is alignment rather than
/// indentation. Blank lines and block-comment continuations such as ` * text`
/// count toward nothing.
///
/// The width is the most frequent difference of 1 to 8 leading spaces between
/// consecutive counted lines, preferring 2, 4, 6, 8, 3, 5, 7 on ties, and 2
/// when 4 wins but 2 occurs at least half as often.
pub fn detect<'a>(lines: impl IntoIterator<Item = &'a str>) -> DetectedIndentation {
    let (mut tabs, mut spaces) = (0usize, 0usize);
    let mut deltas = [0usize; 9];
    let mut previous = 0usize;
    for line in lines {
        let content = line.trim_start_matches([' ', '\t']);
        if content.is_empty() || content.starts_with('*') {
            continue;
        }
        if line.starts_with('\t') {
            tabs += 1;
            previous = 0;
            continue;
        }
        if line.starts_with("  ") {
            spaces += 1;
        }
        let current = line.len() - line.trim_start_matches(' ').len();
        let delta = current.abs_diff(previous);
        if (1..=8).contains(&delta) && !line[current..].starts_with('\t') {
            deltas[delta] += 1;
        }
        previous = current;
    }
    let style = if tabs > 0 && tabs >= spaces * 2 {
        Some(IndentStyle::Tabs)
    } else if spaces > 0 && spaces >= tabs * 2 {
        Some(IndentStyle::Spaces)
    } else {
        None
    };
    let mut width = None;
    let mut best = 0;
    for candidate in [2, 4, 6, 8, 3, 5, 7] {
        if deltas[candidate] > best {
            best = deltas[candidate];
            width = Some(candidate);
        }
    }
    if width == Some(4) && deltas[2] * 2 >= deltas[4] {
        width = Some(2);
    }
    DetectedIndentation { style, width }
}

/// The leading spaces and tabs of `line`.
pub fn leading_whitespace(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

/// One level of indentation: a tab, or `size` columns of spaces.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IndentUnit {
    pub tabs: bool,
    /// Columns per tab stop.
    pub size: usize,
}

impl IndentUnit {
    /// The columns `text` occupies from the start of a line, with tabs
    /// advancing to the next tab stop.
    pub fn width(&self, text: &str) -> usize {
        text.chars().fold(0, |width, character| {
            if character == '\t' {
                width + self.size - width % self.size
            } else {
                width + 1
            }
        })
    }

    /// What Tab inserts after `before`, the line's text before the caret: a
    /// tab, or spaces to the next tab stop.
    pub fn insertion(&self, before: &str) -> String {
        if self.tabs {
            "\t".into()
        } else {
            " ".repeat(self.size - self.width(before) % self.size)
        }
    }

    /// Leading whitespace spanning `columns`: as many tabs as fit and then
    /// spaces, or only spaces.
    pub fn whitespace(&self, columns: usize) -> String {
        if self.tabs {
            "\t".repeat(columns / self.size) + &" ".repeat(columns % self.size)
        } else {
            " ".repeat(columns)
        }
    }

    /// The column and text that indent `line` by one level. Spaces go after
    /// the existing indentation and round it up to the next tab stop.
    pub fn indent(&self, line: &str) -> (usize, String) {
        if self.tabs {
            return (0, "\t".into());
        }
        let leading = leading_whitespace(line);
        (leading.len(), self.insertion(leading))
    }

    /// The range that outdents `line` by one level: a leading tab, or leading
    /// spaces back to the previous tab stop. Empty when `line` is not
    /// indented. Either character outdents in either style.
    pub fn outdent(&self, line: &str) -> Range<usize> {
        if line.starts_with('\t') {
            return 0..1;
        }
        0..self.spaces_to_previous_stop(line.len() - line.trim_start_matches(' ').len())
    }

    /// How many bytes Backspace deletes after `before`, the line's text before
    /// the caret, when that text is only spaces: back to the previous tab stop.
    pub fn backspace(&self, before: &str) -> Option<usize> {
        (!before.is_empty() && before.bytes().all(|byte| byte == b' '))
            .then(|| self.spaces_to_previous_stop(before.len()))
    }

    fn spaces_to_previous_stop(&self, spaces: usize) -> usize {
        match spaces % self.size {
            0 => spaces.min(self.size),
            partial => partial,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(text: &str) -> Option<IndentStyle> {
        detect(text.lines()).style
    }

    fn width(text: &str) -> Option<usize> {
        detect(text.lines()).width
    }

    #[test]
    fn detects_the_width_from_line_to_line_differences() {
        assert_eq!(width("a:\n  b:\n    c: 1\n  d: 2\ne: 3"), Some(2));
        assert_eq!(width("a\n   b\n      c\n   d\ne"), Some(3));
        assert_eq!(width("a\n    b\n        c\n    d\ne"), Some(4));
        assert_eq!(width("a\n        b\n        c\nd\n        e"), Some(8));
        // Four wins, but two is at least half as frequent.
        let mixed = "a\n    b\n    c\n    d\n  e\n  f\ng";
        assert_eq!(width(mixed), Some(2));
        // Only dedents show the width.
        assert_eq!(width("    a\nb"), Some(4));
        // Alignment and comment lines add nothing.
        assert_eq!(width("call(a,\n b,\n c);"), None);
        assert_eq!(width("/**\n * One.\n */\nfn a() {\n  b();\n}"), Some(2));
        assert_eq!(width("a\n\tb\n\t\tc\n\td"), None);
        assert_eq!(width("a\nb\n\nc"), None);
        assert_eq!(width(""), None);
    }

    #[test]
    fn detects_the_dominant_style_and_ignores_alignment_and_comments() {
        let tabs = "fn main() {\n\tlet a = 1;\n\tif a {\n\t\tb();\n\t}\n}";
        assert_eq!(style(tabs), Some(IndentStyle::Tabs));
        let spaces = "fn main() {\n    let a = 1;\n    if a {\n        b();\n    }\n}";
        assert_eq!(style(spaces), Some(IndentStyle::Spaces));

        let mixed = "a\n\tb\n\tc\n    d\n    e";
        assert_eq!(style(mixed), None);
        let mostly_tabs = "a\n\tb\n\tc\n\td\n    e";
        assert_eq!(style(mostly_tabs), Some(IndentStyle::Tabs));

        assert_eq!(style("a\nb\n\n   \n\t\nc"), None);
        assert_eq!(style(""), None);

        let doc_comments = "/**\n * One.\n * Two.\n */\nfn a() {\n\tb();\n}";
        assert_eq!(style(doc_comments), Some(IndentStyle::Tabs));
        let aligned = "call(a,\n b,\n c);\n\td();";
        assert_eq!(style(aligned), Some(IndentStyle::Tabs));
    }

    #[test]
    fn indents_outdents_and_deletes_by_tab_stops() {
        let spaces = IndentUnit {
            tabs: false,
            size: 4,
        };
        let tabs = IndentUnit {
            tabs: true,
            size: 4,
        };

        assert_eq!(spaces.insertion(""), "    ");
        assert_eq!(spaces.insertion("ab"), "  ");
        assert_eq!(spaces.insertion("\tx"), "   ");
        assert_eq!(tabs.insertion("ab"), "\t");

        assert_eq!(spaces.indent("foo"), (0, "    ".into()));
        assert_eq!(spaces.indent("  foo"), (2, "  ".into()));
        assert_eq!(spaces.indent("\tfoo"), (1, "    ".into()));
        assert_eq!(tabs.indent("    foo"), (0, "\t".into()));

        for unit in [spaces, tabs] {
            assert_eq!(unit.outdent("\t\tfoo"), 0..1);
            assert_eq!(unit.outdent("        foo"), 0..4);
            assert_eq!(unit.outdent("      foo"), 0..2);
            assert_eq!(unit.outdent("  foo"), 0..2);
            assert_eq!(unit.outdent("foo"), 0..0);
        }

        assert_eq!(spaces.backspace("        "), Some(4));
        assert_eq!(spaces.backspace("      "), Some(2));
        assert_eq!(spaces.backspace(" "), Some(1));
        assert_eq!(spaces.backspace("  a "), None);
        assert_eq!(spaces.backspace("\t"), None);
        assert_eq!(spaces.backspace(""), None);
    }
}
