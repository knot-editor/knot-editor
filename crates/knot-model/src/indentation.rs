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

/// One level of indentation and how leading whitespace spells it.
///
/// With tabs, leading whitespace is a tab per full tab stop and then spaces,
/// so one level can be spaces when it is narrower than a tab stop.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IndentUnit {
    pub tabs: bool,
    /// Columns per indentation level.
    pub indent: usize,
    /// Columns per tab stop.
    pub tab: usize,
}

impl IndentUnit {
    /// The columns `text` occupies from the start of a line, with tabs
    /// advancing to the next tab stop.
    pub fn width(&self, text: &str) -> usize {
        text.chars().fold(0, |width, character| {
            if character == '\t' {
                width + self.tab - width % self.tab
            } else {
                width + 1
            }
        })
    }

    /// What Tab does after `before`, the line's text before the caret: the
    /// bytes at the end of `before` it replaces and the text that reaches the
    /// next indentation stop. Within leading whitespace that indents with
    /// tabs, it respells the whole whitespace, so spaces join into tabs.
    pub fn insertion(&self, before: &str) -> (usize, String) {
        let column = self.width(before);
        let target = column + self.indent - column % self.indent;
        if self.tabs && leading_whitespace(before) == before {
            return (before.len(), self.whitespace(target));
        }
        (0, self.fill(column, target))
    }

    /// Leading whitespace spanning `columns`: as many tabs as fit and then
    /// spaces, or only spaces.
    pub fn whitespace(&self, columns: usize) -> String {
        self.fill(0, columns)
    }

    /// Whitespace from column `from` to column `to`: with tabs, a tab for
    /// each tab stop it passes and spaces for the rest.
    fn fill(&self, from: usize, to: usize) -> String {
        if !self.tabs {
            return " ".repeat(to - from);
        }
        let mut text = String::new();
        let mut column = from;
        while column + self.tab - column % self.tab <= to {
            text.push('\t');
            column += self.tab - column % self.tab;
        }
        text + &" ".repeat(to - column)
    }

    /// The edit that indents `line` by one level: the range of `line` it
    /// replaces and its text. Spaces go after the existing indentation and
    /// round it up to the next indentation stop; with tabs, the leading
    /// whitespace is respelled one level wider.
    pub fn indent(&self, line: &str) -> (Range<usize>, String) {
        let leading = leading_whitespace(line);
        if self.tabs {
            return (
                0..leading.len(),
                self.whitespace(self.width(leading) + self.indent),
            );
        }
        let (_, text) = self.insertion(leading);
        (leading.len()..leading.len(), text)
    }

    /// The edit that outdents `line` by one level, as for [`Self::indent`]:
    /// it deletes spaces back to the previous indentation stop. With spaces,
    /// a leading tab is deleted instead; with tabs, leading whitespace whose
    /// spaces don't reach that stop is respelled at it. `None` when `line` is
    /// not indented.
    pub fn outdent(&self, line: &str) -> Option<(Range<usize>, String)> {
        let leading = leading_whitespace(line);
        if leading.is_empty() {
            return None;
        }
        if !self.tabs && line.starts_with('\t') {
            return Some((0..1, String::new()));
        }
        let columns = self.width(leading);
        let spaces = leading.len() - leading.trim_end_matches(' ').len();
        let step = self.spaces_to_previous_stop(columns, columns);
        if spaces >= step || !self.tabs {
            let end = leading.len();
            return Some((end - step.min(spaces)..end, String::new()));
        }
        Some((0..leading.len(), self.whitespace(columns - step)))
    }

    /// How many bytes Backspace deletes after `before`, the line's text before
    /// the caret, when that text is only whitespace ending in spaces: the
    /// spaces back to the previous indentation stop.
    pub fn backspace(&self, before: &str) -> Option<usize> {
        let spaces = before.len() - before.trim_end_matches(' ').len();
        (spaces > 0 && leading_whitespace(before) == before)
            .then(|| self.spaces_to_previous_stop(self.width(before), spaces))
    }

    /// How many of the `spaces` that end a whitespace spanning `columns` lie
    /// past the previous indentation stop.
    fn spaces_to_previous_stop(&self, columns: usize, spaces: usize) -> usize {
        match columns % self.indent {
            0 => self.indent,
            partial => partial,
        }
        .min(spaces)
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

    fn unit(tabs: bool, indent: usize, tab: usize) -> IndentUnit {
        IndentUnit { tabs, indent, tab }
    }

    #[test]
    fn indents_outdents_and_deletes_by_stops() {
        let spaces = unit(false, 4, 4);
        let tabs = unit(true, 4, 4);

        assert_eq!(spaces.insertion(""), (0, "    ".into()));
        assert_eq!(spaces.insertion("ab"), (0, "  ".into()));
        assert_eq!(spaces.insertion("\tx"), (0, "   ".into()));
        assert_eq!(tabs.insertion("ab"), (0, "\t".into()));
        assert_eq!(tabs.insertion("  "), (2, "\t".into()));

        assert_eq!(spaces.indent("foo"), (0..0, "    ".into()));
        assert_eq!(spaces.indent("  foo"), (2..2, "  ".into()));
        assert_eq!(spaces.indent("\tfoo"), (1..1, "    ".into()));
        assert_eq!(tabs.indent("foo"), (0..0, "\t".into()));
        assert_eq!(tabs.indent("\t  foo"), (0..3, "\t\t  ".into()));
        assert_eq!(tabs.indent("    foo"), (0..4, "\t\t".into()));

        assert_eq!(spaces.outdent("\t\tfoo"), Some((0..1, String::new())));
        assert_eq!(spaces.outdent("        foo"), Some((4..8, String::new())));
        assert_eq!(spaces.outdent("      foo"), Some((4..6, String::new())));
        assert_eq!(spaces.outdent("  foo"), Some((0..2, String::new())));
        assert_eq!(spaces.outdent("foo"), None);
        assert_eq!(tabs.outdent("\t\tfoo"), Some((0..2, "\t".into())));
        assert_eq!(tabs.outdent("  foo"), Some((0..2, String::new())));
        assert_eq!(tabs.outdent("      foo"), Some((4..6, String::new())));
        assert_eq!(tabs.outdent("foo"), None);

        assert_eq!(spaces.backspace("        "), Some(4));
        assert_eq!(spaces.backspace("      "), Some(2));
        assert_eq!(spaces.backspace(" "), Some(1));
        assert_eq!(spaces.backspace("  a "), None);
        assert_eq!(spaces.backspace("\t"), None);
        assert_eq!(spaces.backspace(""), None);
    }

    #[test]
    fn mixes_tabs_and_spaces_when_a_level_is_narrower_than_a_tab() {
        let gnu = unit(true, 4, 8);

        assert_eq!(gnu.whitespace(4), "    ");
        assert_eq!(gnu.whitespace(8), "\t");
        assert_eq!(gnu.whitespace(12), "\t    ");

        assert_eq!(gnu.insertion(""), (0, "    ".into()));
        assert_eq!(gnu.insertion("    "), (4, "\t".into()));
        assert_eq!(gnu.insertion("\t"), (1, "\t    ".into()));
        assert_eq!(gnu.insertion("abc"), (0, " ".into()));
        assert_eq!(gnu.insertion("x = 1;"), (0, "\t".into()));

        assert_eq!(gnu.indent("foo"), (0..0, "    ".into()));
        assert_eq!(gnu.indent("    foo"), (0..4, "\t".into()));
        assert_eq!(gnu.indent("\tfoo"), (0..1, "\t    ".into()));

        assert_eq!(gnu.outdent("\t    foo"), Some((1..5, String::new())));
        assert_eq!(gnu.outdent("\tfoo"), Some((0..1, "    ".into())));
        assert_eq!(gnu.outdent("    foo"), Some((0..4, String::new())));

        assert_eq!(gnu.backspace("\t    "), Some(4));
        assert_eq!(gnu.backspace("\t      "), Some(2));
        assert_eq!(gnu.backspace("\t"), None);

        let spaces = unit(false, 2, 8);
        assert_eq!(spaces.insertion("\t"), (0, "  ".into()));
        assert_eq!(spaces.outdent("    foo"), Some((2..4, String::new())));
    }
}
