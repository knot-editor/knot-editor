//! Row shaping and the geometry shared by caret, selection, hit testing,
//! and painting.

use super::paint::BlockPaint;
use super::*;
use crate::app::convert::ThemePaint as _;

/// Pixels a wrapped row leaves free at the right edge, for the caret and the
/// scrollbar.
pub(super) const WRAP_MARGIN: f32 = 8.;

/// The text size and line height one view lays out with, from the `font.*`
/// settings in its scope and the application zoom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct EditorMetrics {
    pub(crate) font_size: f32,
    /// The font's ascent plus descent times `font.lineHeight`, in whole
    /// physical pixels so rows never land between device pixels.
    pub(crate) line_height: f32,
}

impl EditorMetrics {
    /// The size relative to the default text, for chrome drawn beside it.
    pub(super) fn scale(self) -> f32 {
        self.font_size / crate::app::typography::TEXT_SIZE
    }
}

impl EditorView {
    /// The height of a row in window pixels.
    pub(crate) fn line_height(&self) -> f32 {
        self.metrics.line_height
    }

    #[cfg(test)]
    pub(crate) fn metrics(&self) -> EditorMetrics {
        self.metrics
    }

    /// Resolve the metrics for the current settings, zoom, and the scale
    /// factor of the last window painted in. Scrolling is in rows, so the
    /// same line stays at the top when the line height changes.
    pub(super) fn update_metrics(&mut self, cx: &mut Context<Self>) {
        let editor = self.editor.read(cx);
        let scope = editor.settings_scope(self.model.read(cx), cx);
        let font_settings = settings::font_settings(&scope, cx);
        let font = crate::app::typography::font(&font_settings);
        let font_size = if self.rendering.framed {
            crate::app::design_system::chrome::FRAMED_TEXT_SIZE
        } else {
            settings::font_size(&scope, cx)
        } * crate::app::zoom::factor(cx);
        let text = cx.text_system().clone();
        crate::app::typography::report_missing_family("editor", &font_settings, &text, cx);
        let text = &text;
        let font_id = text.resolve_font(&font);
        let size = px(font_size);
        let metrics = EditorMetrics {
            font_size,
            line_height: f32::from(crate::app::typography::line_height(
                text.ascent(font_id, size),
                text.descent(font_id, size),
                font_settings.line_height,
                self.scale_factor,
            )),
        };
        if metrics != self.metrics || font != self.font {
            self.metrics = metrics;
            self.font = font;
            self.max_line_width = 0.;
        }
    }

    /// Wrap the editor's lines to the text area's `width` when
    /// `editor.softWrap` is on.
    pub(super) fn update_wrap(&mut self, width: Pixels, window: &Window, cx: &mut App) {
        let editor = self.editor.read(cx);
        let scope = editor.settings_scope(self.model.read(cx), cx);
        let font_size = self.metrics.font_size;
        let text = window.text_system();
        self.cell_width = text
            .advance(text.resolve_font(&self.font), px(font_size), '0')
            .map_or(font_size * 0.6, |advance| f32::from(advance.width));
        let soft_wrap = editor
            .state
            .soft_wrap(settings::editor_soft_wrap(&scope, cx));
        let wrap = soft_wrap.then(|| WrapWidth {
            columns: ((f32::from(width) - WRAP_MARGIN) / self.cell_width).max(1.) as usize,
            tab_size: settings::editor_tab_size(&scope, cx),
        });
        self.editor
            .update(cx, |editor, cx| editor.set_wrap(wrap, cx));
    }

    /// How far right of the text area's edge `row`'s text starts.
    pub(super) fn row_indent(&self, row: &Row) -> Pixels {
        px(row.indent as f32 * self.cell_width)
    }

    /// `row`'s text and what it shows, with the inline virtual text on the
    /// row among its bytes.
    pub(super) fn shown_row(&self, editor: &Editor, row: &Row, cx: &App) -> ShownRow {
        let text = row_text(self.model.read(cx), row);
        let mut runs: std::collections::VecDeque<TextRun> = self
            .row_runs(editor, row.line, row.range.clone(), &text, cx)
            .into();
        let mut shown = ShownRow {
            shown: String::with_capacity(text.len()),
            runs: Vec::with_capacity(runs.len()),
            inlays: Vec::new(),
            text,
        };
        let mut at = 0;
        // Moves the row's bytes up to `end` into the shown text.
        let mut take = |shown: &mut ShownRow, end: usize| {
            shown.shown.push_str(&shown.text[at..end]);
            let mut len = end - at;
            while len > 0
                && let Some(mut run) = runs.pop_front()
            {
                if run.len > len {
                    let mut rest = run.clone();
                    rest.len = run.len - len;
                    runs.push_front(rest);
                    run.len = len;
                }
                len -= run.len;
                shown.runs.push(run);
            }
            at = end;
        };
        for (index, virtual_text) in editor.virtual_texts(row.line).iter().enumerate() {
            let after = match virtual_text.placement {
                VirtualTextPlacement::Before => false,
                VirtualTextPlacement::After => true,
                VirtualTextPlacement::EndOfLine | VirtualTextPlacement::RightAligned => continue,
            };
            if !shows_on_row(virtual_text.column, after, &row.range, row.last) {
                continue;
            }
            let column = virtual_text.column - row.range.start;
            take(&mut shown, column);
            let start = shown.shown.len();
            shown.shown.push_str(&virtual_text.text);
            shown.runs.extend(self.virtual_text_runs(virtual_text, cx));
            shown.inlays.push(ShownInlay {
                column,
                range: start..shown.shown.len(),
                index,
            });
        }
        let end = shown.text.len();
        take(&mut shown, end);
        shown
    }

    /// Shape what `row` shows, as [`Self::shown_row`] gives it.
    pub(super) fn shape_row(
        &self,
        editor: &Editor,
        shown: &ShownRow,
        window: &Window,
        cx: &App,
    ) -> ShapedLine {
        shape_editor_line(
            window,
            shown.shown.clone().into(),
            px(self.metrics.font_size),
            &shown.runs,
            editor.tab_size(self.model.read(cx), cx),
        )
    }

    /// Where `row`'s text starts in the text area, after horizontal scroll,
    /// for shown text `text` shaped `shaped_w` wide.
    pub(super) fn row_x(&self, editor: &Editor, row: &Row, text: &str, shaped_w: Pixels) -> Pixels {
        self.row_indent(row)
            + self.line_x_offset(editor, text, shaped_w, self.text_bounds().size.width)
    }

    /// The x of byte `col` of `row`'s line within the text area, after
    /// horizontal scroll.
    pub(super) fn x_in_row(
        &self,
        editor: &Editor,
        row: &Row,
        col: usize,
        window: &Window,
        cx: &App,
    ) -> Pixels {
        let shown = self.shown_row(editor, row, cx);
        let shaped = self.shape_row(editor, &shown, window, cx);
        let col = col.clamp(row.range.start, row.range.end) - row.range.start;
        GlyphXs::new(
            &shaped,
            &shown.shown,
            editor.tab_size(self.model.read(cx), cx),
        )
        .x(shown.index(col, false))
            + self.row_x(editor, row, &shown.shown, shaped.width)
    }

    /// The virtual texts drawn after `line`, in order, with their runs: a
    /// piece without a color paints in `editor.virtualText`.
    pub(super) fn virtual_text_paint(
        &self,
        editor: &Editor,
        line: usize,
        cx: &App,
    ) -> Vec<VirtualTextPaint> {
        editor
            .virtual_texts(line)
            .iter()
            .map(|virtual_text| VirtualTextPaint {
                placement: virtual_text.placement,
                runs: self.virtual_text_runs(virtual_text, cx),
                text: virtual_text.text.clone().into(),
            })
            .collect()
    }

    /// The runs of `virtual_text`: a piece without a color paints in
    /// `editor.virtualText`.
    fn virtual_text_runs(&self, virtual_text: &RenderedVirtualText, cx: &App) -> Vec<TextRun> {
        let theme = theme(cx);
        let base = [HighlightSpan {
            range: 0..virtual_text.text.len(),
            style: HighlightStyle {
                color: Some(theme.paint_color(color::EDITOR_VIRTUAL_TEXT)),
                ..HighlightStyle::default()
            },
        }];
        let pieces: Vec<_> = virtual_text
            .styles
            .iter()
            .map(|piece| HighlightSpan {
                range: piece.range.clone(),
                style: theme.paint_text_style(&piece.style),
            })
            .collect();
        runs_for(&virtual_text.text, &[&base, &pieces], theme, &self.font)
    }

    /// Text runs for the bytes `cols` of `line`, which hold `text`, from the
    /// view's highlight layers: syntax, then decorations.
    pub(super) fn row_runs(
        &self,
        editor: &Editor,
        line: usize,
        cols: Range<usize>,
        text: &str,
        cx: &App,
    ) -> Vec<TextRun> {
        let theme = theme(cx);
        let syntax = self.syntax_layer(editor, self.model.read(cx), line, cols.clone(), theme);
        let decorations: Vec<Vec<HighlightSpan>> = decoration_layers(editor, line, theme)
            .into_iter()
            .map(|layer| {
                layer
                    .into_iter()
                    .filter(|span| span.range.start < cols.end && span.range.end > cols.start)
                    .map(|span| HighlightSpan {
                        range: span.range.start.saturating_sub(cols.start)
                            ..span.range.end - cols.start,
                        style: span.style,
                    })
                    .collect()
            })
            .collect();
        let mut layers = vec![syntax.as_slice()];
        layers.extend(decorations.iter().map(Vec::as_slice));
        runs_for(text, &layers, theme, &self.font)
    }

    /// Text runs for `line`, whose content is `text`.
    #[cfg(test)]
    pub(super) fn line_runs(
        &self,
        editor: &Editor,
        line: usize,
        text: &str,
        cx: &App,
    ) -> Vec<TextRun> {
        self.row_runs(editor, line, 0..text.len(), text, cx)
    }

    /// The text, runs, and band of block row `index`.
    pub(super) fn block_paint(
        &self,
        index: usize,
        row: &BlockRow,
        theme: &Theme,
        whitespace: RenderWhitespace,
    ) -> BlockPaint {
        let line = row.block_line;
        let text = line.text[row.range.clone()].to_owned();
        let spans: Vec<HighlightSpan> = line
            .highlights
            .iter()
            .filter(|(range, _)| range.start < row.range.end && range.end > row.range.start)
            .map(|(range, highlight)| HighlightSpan {
                range: range.start.max(row.range.start) - row.range.start
                    ..range.end.min(row.range.end) - row.range.start,
                style: theme.highlight_style(*highlight),
            })
            .collect();
        let marks = line
            .marks
            .iter()
            .filter(|(range, _)| range.start < row.range.end && range.end > row.range.start)
            .map(|(range, key)| {
                (
                    range.start.max(row.range.start) - row.range.start
                        ..range.end.min(row.range.end) - row.range.start,
                    theme.paint_color(key),
                )
            })
            .collect();
        let whitespace = whitespace_marks(
            &text,
            &row.range,
            trailing_whitespace_start(&line.text),
            None,
            whitespace,
        )
        .into_iter()
        .map(|mut mark| {
            mark.range = mark.range.start - row.range.start..mark.range.end - row.range.start;
            mark
        })
        .collect();
        BlockPaint {
            index,
            marks,
            whitespace,
            runs: runs_for(&text, &[spans.as_slice()], theme, &self.font),
            text,
            indent: row.indent,
            band: line.key.as_deref().map(|key| theme.paint_color(key)),
        }
    }

    /// Shape `line`, whose content is `text`, with its highlight runs.
    #[cfg(test)]
    pub(super) fn shape_line(
        &self,
        line: usize,
        text: &str,
        window: &Window,
        cx: &App,
    ) -> ShapedLine {
        let editor = self.editor.read(cx);
        let runs = self.line_runs(editor, line, text, cx);
        shape_editor_line(
            window,
            text.to_owned().into(),
            px(self.metrics.font_size),
            &runs,
            editor.tab_size(self.model.read(cx), cx),
        )
    }

    /// Query the syntax highlights of `lines` at once, so painting and the
    /// geometry of those lines share one query per syntax generation. A new
    /// query also covers `SYNTAX_OVERSCAN` lines on each side, so small
    /// scrolls reuse it.
    pub(super) fn cache_syntax(&self, model: &BufferModel, lines: Range<usize>) {
        let Some(generation) = model.syntax_generation() else {
            return;
        };
        let lines = lines.start..lines.end.min(model.line_count());
        if lines.is_empty() {
            return;
        }
        let byte_range = |lines: Range<usize>| {
            model.line_range(lines.start).start..model.line_range(lines.end - 1).end
        };
        let mut cache = self.syntax_cache.borrow_mut();
        if cache
            .as_ref()
            .is_some_and(|cache| cache.covers(generation, &byte_range(lines.clone())))
        {
            return;
        }
        let range = byte_range(
            lines.start.saturating_sub(SYNTAX_OVERSCAN)
                ..(lines.end + SYNTAX_OVERSCAN).min(model.line_count()),
        );
        *cache = Some(SyntaxCache {
            generation,
            spans: model.syntax_highlights(range.clone()),
            range,
        });
    }

    /// The syntax highlights on the bytes `cols` of `line`, relative to
    /// their start.
    fn syntax_layer(
        &self,
        editor: &Editor,
        model: &BufferModel,
        line: usize,
        cols: Range<usize>,
        theme: &Theme,
    ) -> Vec<HighlightSpan> {
        let Some(generation) = model.syntax_generation() else {
            return Vec::new();
        };
        let start = model.line_range(line).start;
        let range = start + cols.start..start + cols.end;
        if range.is_empty() {
            return Vec::new();
        }
        // Geometry runs between commits and paints; filling the visible
        // lines lets the next paint reuse its query.
        let visible = editor.visible_lines();
        self.cache_syntax(
            model,
            if visible.contains(&line) {
                visible
            } else {
                line..line + 1
            },
        );
        let cache = self.syntax_cache.borrow();
        let Some(cache) = cache
            .as_ref()
            .filter(|cache| cache.covers(generation, &range))
        else {
            return Vec::new();
        };
        let first = cache
            .spans
            .partition_point(|(span, _)| span.end <= range.start);
        cache.spans[first..]
            .iter()
            .take_while(|(span, _)| span.start < range.end)
            .map(|(span, highlight)| HighlightSpan {
                range: span.start.saturating_sub(range.start)..span.end - range.start,
                style: theme.highlight_style(*highlight),
            })
            .collect()
    }

    /// The caret's x within the text area, before horizontal scroll.
    pub(super) fn caret_x(&self, editor: &Editor, window: &Window, cx: &App) -> Pixels {
        let row = editor.shown_row(self.model.read(cx), editor.caret_row());
        self.x_in_row(editor, &row, editor.caret().1, window, cx) + px(editor.scroll_x())
    }

    /// The caret position on row `index` nearest `x`, measured within the
    /// text area before horizontal scroll. A row that does not end its line
    /// leaves its end to the next row. Inline text's either edge is its
    /// column.
    pub(super) fn column_for_x(
        &self,
        editor: &Editor,
        index: usize,
        x: Pixels,
        window: &Window,
        cx: &App,
    ) -> (usize, usize) {
        let model = self.model.read(cx);
        let row = editor.shown_row(model, index);
        if row.range.is_empty() {
            return (row.line, row.range.start);
        }
        let shown = self.shown_row(editor, &row, cx);
        let shaped = self.shape_row(editor, &shown, window, cx);
        let xs = GlyphXs::new(&shaped, &shown.shown, editor.tab_size(model, cx));
        let offset = self.row_x(editor, &row, &shown.shown, shaped.width) + px(editor.scroll_x());
        let distance = |col| {
            [false, true]
                .map(|past| f32::from((xs.x(shown.index(col, past)) + offset - x).abs()))
                .into_iter()
                .fold(f32::INFINITY, f32::min)
        };
        let col = shown
            .text
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .chain(row.last.then_some(shown.text.len()))
            .min_by(|a, b| distance(*a).total_cmp(&distance(*b)))
            .unwrap_or(0);
        (row.line, row.range.start + col)
    }

    /// Per-line horizontal offset for RTL lines: right-align the line within
    /// the pane so a pure-Arabic line starts at the right edge instead of the
    /// left. Returns 0 for LTR lines, `(pane_w - shaped_w).max(0)` for RTL.
    /// The caret, selection, IME preedit, decoration, and hit-test all add
    /// this offset to their x computations so they stay consistent with the
    /// right-aligned text.
    pub(super) fn line_x_offset(
        &self,
        editor: &Editor,
        text: &str,
        shaped_w: Pixels,
        pane_w: Pixels,
    ) -> Pixels {
        (if is_rtl_line(text) {
            (pane_w - shaped_w).max(px(0.))
        } else {
            px(0.)
        }) - px(editor.scroll_x())
    }
}

/// The underline decorations on `line`, one layer per color key and style
/// in the order the model paints them, so a later layer's underline wins
/// where they overlap. Backgrounds paint as quads.
fn decoration_layers(editor: &Editor, line: usize, theme: &Theme) -> Vec<Vec<HighlightSpan>> {
    let underlines = || {
        editor.decorations().iter().filter(move |decoration| {
            decoration.line == line
                && !matches!(
                    decoration.style,
                    DecorationStyle::Background | DecorationStyle::Line
                )
        })
    };
    let mut layers: Vec<(&str, DecorationStyle, FontFace)> = Vec::new();
    for decoration in underlines() {
        let layer = (decoration.key.as_str(), decoration.style, decoration.font);
        layers.retain(|existing| *existing != layer);
        layers.push(layer);
    }
    layers
        .into_iter()
        .map(|(key, style, font)| {
            let mut ranges: Vec<Range<usize>> = underlines()
                .filter(|decoration| {
                    decoration.key == key && decoration.style == style && decoration.font == font
                })
                .map(|decoration| decoration.start..decoration.end)
                .collect();
            ranges.sort_unstable_by_key(|range| range.start);
            let mut merged: Vec<Range<usize>> = Vec::new();
            for range in ranges {
                match merged.last_mut() {
                    Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
                    _ => merged.push(range),
                }
            }
            let style = theme.decoration_style(key, style, font);
            merged
                .into_iter()
                .map(|range| HighlightSpan { range, style })
                .collect()
        })
        .collect()
}

/// The text `row` shows.
pub(super) fn row_text(model: &BufferModel, row: &Row) -> String {
    model.read(
        to_flat_byte(model, row.line, row.range.start)
            ..to_flat_byte(model, row.line, row.range.end),
    )
}

/// Tab stops every `tab_size` columns are a rendering projection; source byte
/// offsets stay intact.
pub(super) fn expand_tabs(text: &str, tab_size: usize) -> String {
    let mut out = String::new();
    let mut column = 0;
    for grapheme in text.graphemes(true) {
        if grapheme == "\t" {
            let count = tab_size - column % tab_size;
            out.extend(std::iter::repeat_n(' ', count));
            column += count;
        } else {
            out.push_str(grapheme);
            column += 1;
        }
    }
    out
}

/// [`expand_tabs`], with each byte index of `text`, and its end, mapped to
/// its index in the result.
fn expand_tabs_mapped(text: &str, tab_size: usize) -> (String, Vec<usize>) {
    let mut out = String::new();
    let mut map = Vec::with_capacity(text.len() + 1);
    let mut column = 0;
    for grapheme in text.graphemes(true) {
        if grapheme == "\t" {
            map.push(out.len());
            let count = tab_size - column % tab_size;
            out.extend(std::iter::repeat_n(' ', count));
            column += count;
        } else {
            map.extend(out.len()..out.len() + grapheme.len());
            out.push_str(grapheme);
            column += 1;
        }
    }
    map.push(out.len());
    (out, map)
}

pub(super) fn shape_editor_line(
    window: &Window,
    text: SharedString,
    font_size: Pixels,
    runs: &[TextRun],
    tab_size: usize,
) -> ShapedLine {
    if !text.contains('\t') {
        return window.text_system().shape_line(text, font_size, runs, None);
    }
    let mut offset = 0;
    let projected_runs = runs
        .iter()
        .map(|run| {
            let end = offset + run.len;
            let mut projected = run.clone();
            projected.len = expand_tabs(&text[..end], tab_size).len()
                - expand_tabs(&text[..offset], tab_size).len();
            offset = end;
            projected
        })
        .collect::<Vec<_>>();
    window.text_system().shape_line(
        expand_tabs(&text, tab_size).into(),
        font_size,
        &projected_runs,
        None,
    )
}

/// A row's text and what it shows: its bytes with the inline virtual text
/// on the row among them, in display order.
pub(super) struct ShownRow {
    /// The row's bytes.
    pub(super) text: String,
    pub(super) shown: String,
    /// The runs of `shown`.
    pub(super) runs: Vec<TextRun>,
    pub(super) inlays: Vec<ShownInlay>,
}

/// One inline virtual text of a [`ShownRow`].
pub(super) struct ShownInlay {
    /// The byte of the row's text it sits at.
    column: usize,
    /// Its bytes in the shown text.
    pub(super) range: Range<usize>,
    /// Its index among its line's virtual texts.
    pub(super) index: usize,
}

impl ShownRow {
    /// The index in the shown text of byte `col` of the row's text: before
    /// the inline text there, where the caret shows, or `past` it, where
    /// the text at `col` starts.
    pub(super) fn index(&self, col: usize, past: bool) -> usize {
        col + self
            .inlays
            .iter()
            .take_while(|inlay| inlay.column < col || past && inlay.column == col)
            .map(|inlay| inlay.range.len())
            .sum::<usize>()
    }
}

/// One virtual text of a row, styled for one paint.
pub(super) struct VirtualTextPaint {
    pub(super) placement: VirtualTextPlacement,
    pub(super) text: SharedString,
    pub(super) runs: Vec<TextRun>,
}

/// A resolved style over a line-relative byte range.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct HighlightSpan {
    pub(super) range: Range<usize>,
    pub(super) style: HighlightStyle,
}

/// Compose `line`'s text runs from ordered highlight layers.
///
/// Each layer's spans are sorted and non-overlapping, on char boundaries, and
/// may extend past the line, which clips them. Layers apply in order, so a
/// later layer's color and font override an earlier one's and its underline
/// joins them. Bytes no span covers use the theme's foreground.
pub(super) fn runs_for(
    line: &str,
    layers: &[&[HighlightSpan]],
    theme: &Theme,
    base: &Font,
) -> Vec<TextRun> {
    if line.is_empty() {
        return Vec::new();
    }
    let mut boundaries = vec![0, line.len()];
    for span in layers.iter().flat_map(|layer| layer.iter()) {
        boundaries.extend([
            span.range.start.min(line.len()),
            span.range.end.min(line.len()),
        ]);
    }
    boundaries.sort_unstable();
    boundaries.dedup();

    let mut cursors = vec![0; layers.len()];
    let mut runs: Vec<(usize, HighlightStyle)> = Vec::new();
    for segment in boundaries.windows(2) {
        let (start, end) = (segment[0], segment[1]);
        let mut style = HighlightStyle::default();
        for (layer, cursor) in layers.iter().zip(&mut cursors) {
            while layer
                .get(*cursor)
                .is_some_and(|span| span.range.end <= start)
            {
                *cursor += 1;
            }
            if let Some(span) = layer.get(*cursor)
                && span.range.start <= start
            {
                style = style.highlight(span.style);
            }
        }
        match runs.last_mut() {
            Some((len, last)) if *last == style => *len += end - start,
            _ => runs.push((end - start, style)),
        }
    }
    runs.into_iter()
        .map(|(len, style)| {
            let mut font = base.clone();
            font.weight = style.font_weight.unwrap_or(font.weight);
            font.style = style.font_style.unwrap_or(font.style);
            TextRun {
                len,
                font,
                color: style
                    .color
                    .unwrap_or(theme.paint_color(color::EDITOR_FOREGROUND)),
                background_color: None,
                underline: style.underline,
                strikethrough: style.strikethrough,
            }
        })
        .collect()
}

/// Heuristic: is this line's base direction right-to-left? Scans for the
/// first strong directional character (a letter) and checks whether it
/// falls in an RTL Unicode block (Arabic or Hebrew). Lines starting with
/// LTR content (code, comments, markdown) return false even if they
/// contain embedded RTL runs — the base direction stays LTR.
pub(super) fn is_rtl_line(s: &str) -> bool {
    for ch in s.chars() {
        if !ch.is_alphabetic() {
            continue;
        }
        return char_is_strong_rtl(ch);
    }
    false
}

/// Is this character a strong RTL character (Arabic/Hebrew block)?
pub(super) fn char_is_strong_rtl(ch: char) -> bool {
    let c = ch as u32;
    (0x0590..=0x05FF).contains(&c)   // Hebrew
        || (0x0600..=0x06FF).contains(&c)      // Arabic
        || (0x0700..=0x074F).contains(&c)      // Syriac
        || (0x0750..=0x077F).contains(&c)      // Arabic Supplement
        || (0x08A0..=0x08FF).contains(&c)      // Arabic Extended-A
        || (0xFB1D..=0xFB4F).contains(&c)      // Hebrew presentation forms
        || (0xFB50..=0xFDFF).contains(&c)      // Arabic presentation forms-A
        || (0xFE70..=0xFEFF).contains(&c) // Arabic presentation forms-B
}

/// Direction-aware x positions of one shaped row, sorted once so each
/// lookup is a binary search. gpui's `ShapedLine::x_for_index` walks glyphs
/// in visual order assuming increasing logical indices — correct for pure
/// LTR, broken for RTL where Core Text reorders glyphs so visual order has
/// DECREASING logical indices.
///
/// A lookup detects the direction of the character AT `index` (the char
/// after the boundary) rather than relying on per-run heuristics, because
/// gpui merges CTRuns by font — a single `ShapedRun` can contain both RTL
/// and LTR glyphs (e.g. an Arabic line with embedded English, where the
/// surrounding spaces share the same font as the English text).
///
/// For an LTR character at `index`: the caret is at the LEFT edge of that
/// character's glyph (the first glyph with `index >= target`).
/// For an RTL character at `index`: the caret is at the LEFT edge of the
/// glyph with the LARGEST index < `index` (the char before the boundary
/// in logical order, which sits to the RIGHT in visual order).
///
/// Special cases: `index == 0` is `width` for RTL-base lines (right edge) or
/// `px(0.)` for LTR; `index >= len` is the mirror.
pub(super) struct GlyphXs<'a> {
    shaped: &'a ShapedLine,
    /// The text as shaped: the row's text with tabs expanded.
    text: std::borrow::Cow<'a, str>,
    /// Each byte index of the row's text in `text`, when tabs expanded it.
    expanded: Option<Vec<usize>>,
    /// Each glyph's index and x, sorted by index and stable in visual order.
    glyphs: Vec<(usize, Pixels)>,
    rtl_base: bool,
}

impl<'a> GlyphXs<'a> {
    pub(super) fn new(shaped: &'a ShapedLine, text: &'a str, tab_size: usize) -> Self {
        let (text, expanded): (std::borrow::Cow<'a, str>, _) = if text.contains('\t') {
            let (expanded_text, map) = expand_tabs_mapped(text, tab_size);
            (expanded_text.into(), Some(map))
        } else {
            (text.into(), None)
        };
        let mut glyphs: Vec<(usize, Pixels)> = shaped
            .runs
            .iter()
            .flat_map(|run| run.glyphs.iter())
            .map(|glyph| (glyph.index, glyph.position.x))
            .collect();
        glyphs.sort_by_key(|(index, _)| *index);
        let rtl_base = is_rtl_line(&text);
        Self {
            shaped,
            text,
            expanded,
            glyphs,
            rtl_base,
        }
    }

    /// The x of byte `index` of the row's text.
    pub(super) fn x(&self, index: usize) -> Pixels {
        let s = self.shaped;
        let index = self
            .expanded
            .as_ref()
            .map_or(index, |map| map[index.min(map.len() - 1)]);
        if index == 0 {
            return if self.rtl_base { s.width } else { px(0.) };
        }
        if index >= s.len {
            return if self.rtl_base { px(0.) } else { s.width };
        }
        let rtl = self.text[index..]
            .chars()
            .next()
            .map(char_is_strong_rtl)
            .unwrap_or(self.rtl_base);
        let first_at = |index: usize| self.glyphs.partition_point(|(at, _)| *at < index);
        if !rtl {
            // A grapheme boundary can fall after a single glyph representing
            // an entire emoji/ZWJ cluster. In that case there is no glyph
            // *at* the boundary: use the next glyph's left edge, or the
            // line's right edge at end-of-line. Falling back to the preceding
            // glyph's position would paint the caret on the emoji's left
            // edge.
            return self
                .glyphs
                .get(first_at(index))
                .map_or(s.width, |(_, x)| *x);
        }
        match first_at(index).checked_sub(1) {
            Some(before) => self.glyphs[first_at(self.glyphs[before].0)].1,
            None if self.rtl_base => px(0.),
            None => s.width,
        }
    }
}

/// The x of byte `index` of `line_str`, shaped as `s`; see [`GlyphXs`].
pub(super) fn x_for_index_dir(
    s: &ShapedLine,
    index: usize,
    line_str: &str,
    tab_size: usize,
) -> Pixels {
    GlyphXs::new(s, line_str, tab_size).x(index)
}
