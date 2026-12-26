//! Markdown parser and CPUI renderer.
//!
//! Uses `pulldown-cmark` for CommonMark + GFM tables/task lists/strikethrough
//! parsing, then paints blocks with native CPUI widgets so selection, theme and
//! font handling stay consistent with the rest of the desktop client.

use std::borrow::Cow;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use cpui::{Color, FontWeight, Style, Ui};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use super::PreviewAction;
use crate::i18n::Lang;
use crate::theme::Palette;

const MAX_CACHE_ENTRIES: usize = 128;
const MAX_MARKDOWN_BYTES: usize = 128 * 1024;
const MAX_MARKDOWN_EVENTS: usize = 8192;
const MAX_NESTING_DEPTH: usize = 24;
const MAX_LIST_ITEMS_RENDER: usize = 500;
const MAX_TABLE_COLUMNS_RENDER: usize = 12;
const MAX_TABLE_ROWS_RENDER: usize = 200;

static EMPTY_DOC: MarkdownDoc = MarkdownDoc { blocks: Vec::new() };

fn truncate_source(source: &str, max_bytes: usize) -> &str {
    if source.len() <= max_bytes {
        return source;
    }
    let mut end = max_bytes;
    while end > 0 && !source.is_char_boundary(end) {
        end -= 1;
    }
    &source[..end]
}

#[derive(Default)]
pub struct MarkdownCache {
    entries: HashMap<u64, (String, MarkdownDoc)>,
}

impl MarkdownCache {
    fn document(&mut self, source: &str) -> &MarkdownDoc {
        let source = truncate_source(source, MAX_MARKDOWN_BYTES);
        let mut hasher = DefaultHasher::new();
        source.hash(&mut hasher);
        let key = hasher.finish();
        let needs_refresh = match self.entries.get(&key) {
            Some((cached, _)) => cached != source,
            None => true,
        };
        if needs_refresh {
            if self.entries.len() >= MAX_CACHE_ENTRIES && !self.entries.contains_key(&key) {
                self.entries.clear();
            }
            let doc = parse_document(source);
            self.entries.insert(key, (source.to_string(), doc));
        }
        self.entries
            .get(&key)
            .map(|(_, doc)| doc)
            .unwrap_or(&EMPTY_DOC)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inline {
    Text(String),
    Strong(Vec<Inline>),
    Emphasis(Vec<Inline>),
    Strikethrough(Vec<Inline>),
    Code(String),
    Link { label: Vec<Inline>, url: String },
    Image { alt: String, url: String },
    SoftBreak,
    HardBreak,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListItem {
    pub checked: Option<bool>,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Paragraph(Vec<Inline>),
    Heading {
        level: u8,
        content: Vec<Inline>,
    },
    CodeBlock {
        lang: String,
        code: String,
    },
    BlockQuote(Vec<Block>),
    List {
        ordered: bool,
        start: u64,
        items: Vec<ListItem>,
    },
    Table {
        headers: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
    },
    Rule,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkdownDoc {
    pub blocks: Vec<Block>,
}

pub fn parse_document(source: &str) -> MarkdownDoc {
    let source = truncate_source(source, MAX_MARKDOWN_BYTES);
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES;
    let events: Vec<Event<'_>> = Parser::new_ext(source, options)
        .take(MAX_MARKDOWN_EVENTS)
        .collect();
    let mut index = 0;
    let blocks = parse_blocks(&events, &mut index, 0);
    MarkdownDoc { blocks }
}

/// Consumes a balanced `Start .. End` subtree without recursion.
fn skip_nested(events: &[Event<'_>], index: &mut usize) {
    let mut depth = 0usize;
    while *index < events.len() {
        match &events[*index] {
            Event::Start(_) => {
                depth = depth.saturating_add(1);
                *index += 1;
            }
            Event::End(_) => {
                *index += 1;
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    break;
                }
            }
            _ => *index += 1,
        }
    }
}

fn parse_blocks(events: &[Event<'_>], index: &mut usize, depth: usize) -> Vec<Block> {
    let mut blocks = Vec::new();
    while *index < events.len() {
        match &events[*index] {
            Event::End(_) => break,
            Event::Start(tag) => match tag {
                Tag::Paragraph => {
                    *index += 1;
                    let content = parse_inlines(events, index, TagEnd::Paragraph, depth + 1);
                    if !content.is_empty() {
                        blocks.push(Block::Paragraph(content));
                    }
                }
                Tag::Heading { level, .. } => {
                    let heading = *level;
                    let level_num = heading_level(heading);
                    *index += 1;
                    let content = parse_inlines(events, index, TagEnd::Heading(heading), depth + 1);
                    blocks.push(Block::Heading {
                        level: level_num,
                        content,
                    });
                }
                Tag::CodeBlock(kind) => {
                    let lang = match kind {
                        CodeBlockKind::Fenced(info) => {
                            info.split_whitespace().next().unwrap_or("").to_string()
                        }
                        CodeBlockKind::Indented => String::new(),
                    };
                    *index += 1;
                    let mut code = String::new();
                    while *index < events.len() {
                        match &events[*index] {
                            Event::End(TagEnd::CodeBlock) => {
                                *index += 1;
                                break;
                            }
                            Event::Text(text) => {
                                code.push_str(text);
                                *index += 1;
                            }
                            _ => *index += 1,
                        }
                    }
                    blocks.push(Block::CodeBlock { lang, code });
                }
                Tag::BlockQuote(_) => {
                    if depth >= MAX_NESTING_DEPTH {
                        skip_nested(events, index);
                    } else {
                        *index += 1;
                        let inner = parse_blocks(events, index, depth + 1);
                        if *index < events.len() {
                            *index += 1;
                        }
                        blocks.push(Block::BlockQuote(inner));
                    }
                }
                Tag::List(start) => {
                    if depth >= MAX_NESTING_DEPTH {
                        skip_nested(events, index);
                        continue;
                    }
                    let ordered = start.is_some();
                    let start_number = start.unwrap_or(1);
                    *index += 1;
                    let mut items: Vec<ListItem> = Vec::new();
                    while *index < events.len() {
                        match &events[*index] {
                            Event::End(TagEnd::List(_)) => {
                                *index += 1;
                                break;
                            }
                            Event::Start(Tag::Item) => {
                                *index += 1;
                                let mut checked = None;
                                if let Some(Event::TaskListMarker(value)) = events.get(*index) {
                                    checked = Some(*value);
                                    *index += 1;
                                }
                                let item_blocks = parse_blocks(events, index, depth + 1);
                                if *index < events.len() {
                                    *index += 1;
                                }
                                if items.len() < MAX_LIST_ITEMS_RENDER {
                                    items.push(ListItem {
                                        checked,
                                        blocks: item_blocks,
                                    });
                                }
                            }
                            _ => *index += 1,
                        }
                    }
                    blocks.push(Block::List {
                        ordered,
                        start: start_number,
                        items,
                    });
                }
                Tag::Table(_) => {
                    if depth >= MAX_NESTING_DEPTH {
                        skip_nested(events, index);
                        continue;
                    }
                    *index += 1;
                    let mut headers: Vec<Vec<Inline>> = Vec::new();
                    let mut rows: Vec<Vec<Vec<Inline>>> = Vec::new();
                    let mut current_row: Vec<Vec<Inline>> = Vec::new();
                    let mut in_head = false;
                    while *index < events.len() {
                        match &events[*index] {
                            Event::End(TagEnd::Table) => {
                                *index += 1;
                                break;
                            }
                            Event::Start(Tag::TableHead) => {
                                in_head = true;
                                *index += 1;
                            }
                            Event::End(TagEnd::TableHead) => {
                                in_head = false;
                                if headers.is_empty() {
                                    headers = std::mem::take(&mut current_row);
                                }
                                current_row.clear();
                                *index += 1;
                            }
                            Event::Start(Tag::TableRow) => {
                                current_row.clear();
                                *index += 1;
                            }
                            Event::End(TagEnd::TableRow) => {
                                if in_head {
                                    headers = std::mem::take(&mut current_row);
                                } else if rows.len() < MAX_TABLE_ROWS_RENDER {
                                    rows.push(std::mem::take(&mut current_row));
                                } else {
                                    current_row.clear();
                                }
                                *index += 1;
                            }
                            Event::Start(Tag::TableCell) => {
                                *index += 1;
                                let cell =
                                    parse_inlines(events, index, TagEnd::TableCell, depth + 1);
                                if current_row.len() < MAX_TABLE_COLUMNS_RENDER {
                                    current_row.push(cell);
                                }
                            }
                            _ => *index += 1,
                        }
                    }
                    if headers.len() > MAX_TABLE_COLUMNS_RENDER {
                        headers.truncate(MAX_TABLE_COLUMNS_RENDER);
                    }
                    blocks.push(Block::Table { headers, rows });
                }
                Tag::HtmlBlock => {
                    *index += 1;
                    let mut html = String::new();
                    while *index < events.len() {
                        match &events[*index] {
                            Event::End(TagEnd::HtmlBlock) => {
                                *index += 1;
                                break;
                            }
                            Event::Html(text) => {
                                html.push_str(text);
                                *index += 1;
                            }
                            _ => *index += 1,
                        }
                    }
                    let trimmed = html.trim();
                    if !trimmed.is_empty() {
                        blocks.push(Block::Paragraph(vec![Inline::Text(trimmed.to_string())]));
                    }
                }
                _ => {
                    *index += 1;
                }
            },
            Event::Rule => {
                blocks.push(Block::Rule);
                *index += 1;
            }
            Event::Html(text) => {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    blocks.push(Block::Paragraph(vec![Inline::Text(trimmed.to_string())]));
                }
                *index += 1;
            }
            _ => {
                // Tight list items and extension events put inline content directly
                // at block level without a Paragraph wrapper.
                let content = parse_inlines_until(events, index, None, depth + 1);
                if !content.is_empty() {
                    blocks.push(Block::Paragraph(content));
                } else {
                    *index += 1;
                }
            }
        }
    }
    blocks
}

fn heading_level(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

#[cfg(test)]
fn level_marker(level: u8) -> HeadingLevel {
    match level {
        1 => HeadingLevel::H1,
        2 => HeadingLevel::H2,
        3 => HeadingLevel::H3,
        4 => HeadingLevel::H4,
        5 => HeadingLevel::H5,
        _ => HeadingLevel::H6,
    }
}

fn parse_inlines(
    events: &[Event<'_>],
    index: &mut usize,
    stop: TagEnd,
    depth: usize,
) -> Vec<Inline> {
    parse_inlines_until(events, index, Some(stop), depth)
}

fn is_inline_tag(tag: &Tag<'_>) -> bool {
    matches!(
        tag,
        Tag::Strong | Tag::Emphasis | Tag::Strikethrough | Tag::Link { .. } | Tag::Image { .. }
    )
}

fn parse_inlines_until(
    events: &[Event<'_>],
    index: &mut usize,
    stop: Option<TagEnd>,
    depth: usize,
) -> Vec<Inline> {
    let mut out = Vec::new();
    while *index < events.len() {
        match &events[*index] {
            Event::End(end) => {
                if let Some(stop) = stop {
                    if *end == stop {
                        *index += 1;
                        break;
                    }
                    *index += 1;
                } else {
                    break;
                }
            }
            Event::Start(tag) => {
                if stop.is_none() && !is_inline_tag(tag) {
                    break;
                }
                if depth >= MAX_NESTING_DEPTH {
                    if stop.is_none() {
                        skip_nested(events, index);
                    } else {
                        *index += 1;
                    }
                    continue;
                }
                match tag {
                    Tag::Strong => {
                        *index += 1;
                        out.push(Inline::Strong(parse_inlines(
                            events,
                            index,
                            TagEnd::Strong,
                            depth + 1,
                        )));
                    }
                    Tag::Emphasis => {
                        *index += 1;
                        out.push(Inline::Emphasis(parse_inlines(
                            events,
                            index,
                            TagEnd::Emphasis,
                            depth + 1,
                        )));
                    }
                    Tag::Strikethrough => {
                        *index += 1;
                        out.push(Inline::Strikethrough(parse_inlines(
                            events,
                            index,
                            TagEnd::Strikethrough,
                            depth + 1,
                        )));
                    }
                    Tag::Link { dest_url, .. } => {
                        let url = dest_url.to_string();
                        *index += 1;
                        let label = parse_inlines(events, index, TagEnd::Link, depth + 1);
                        out.push(Inline::Link { label, url });
                    }
                    Tag::Image { dest_url, .. } => {
                        let url = dest_url.to_string();
                        *index += 1;
                        let alt = parse_inlines(events, index, TagEnd::Image, depth + 1);
                        let alt = collect_plain_text(&alt);
                        out.push(Inline::Image { alt, url });
                    }
                    _ => {
                        *index += 1;
                    }
                }
            }
            Event::Text(text) => {
                out.push(Inline::Text(text.to_string()));
                *index += 1;
            }
            Event::Code(code) => {
                out.push(Inline::Code(code.to_string()));
                *index += 1;
            }
            Event::SoftBreak => {
                out.push(Inline::SoftBreak);
                *index += 1;
            }
            Event::HardBreak => {
                out.push(Inline::HardBreak);
                *index += 1;
            }
            Event::InlineHtml(html) => {
                out.push(Inline::Text(html.to_string()));
                *index += 1;
            }
            Event::TaskListMarker(checked) => {
                out.push(Inline::Text(if *checked { "☑ " } else { "☐ " }.to_string()));
                *index += 1;
            }
            _ => {
                *index += 1;
            }
        }
    }
    out
}

fn collect_plain_text(inlines: &[Inline]) -> String {
    let mut out = String::new();
    collect_plain_text_into(inlines, &mut out);
    out
}

fn collect_plain_text_into(inlines: &[Inline], out: &mut String) {
    for inline in inlines {
        match inline {
            Inline::Text(text) | Inline::Code(text) => out.push_str(text),
            Inline::Strong(inner) | Inline::Emphasis(inner) | Inline::Strikethrough(inner) => {
                collect_plain_text_into(inner, out)
            }
            Inline::Link { label, .. } => collect_plain_text_into(label, out),
            Inline::Image { alt, .. } => out.push_str(alt),
            Inline::SoftBreak | Inline::HardBreak => out.push(' '),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct InlineStyle<'a> {
    bold: bool,
    italic: bool,
    strike: bool,
    link: Option<&'a str>,
}

/// A flattened run borrowing its source text, so repainting markdown does not
/// allocate a new `String` for every word/span of every visible message.
#[derive(Debug)]
struct FlatRun<'a> {
    text: Cow<'a, str>,
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
    link: Option<&'a str>,
}

fn flatten_inline<'a>(inline: &'a Inline, style: &InlineStyle<'a>, out: &mut Vec<FlatRun<'a>>) {
    match inline {
        Inline::Text(text) => out.push(FlatRun {
            text: Cow::Borrowed(text.as_str()),
            bold: style.bold,
            italic: style.italic,
            strike: style.strike,
            code: false,
            link: style.link,
        }),
        Inline::Code(code) => out.push(FlatRun {
            text: Cow::Borrowed(code.as_str()),
            bold: false,
            italic: false,
            strike: false,
            code: true,
            link: style.link,
        }),
        Inline::Strong(inner) => {
            let mut next = *style;
            next.bold = true;
            for item in inner {
                flatten_inline(item, &next, out);
            }
        }
        Inline::Emphasis(inner) => {
            let mut next = *style;
            next.italic = true;
            for item in inner {
                flatten_inline(item, &next, out);
            }
        }
        Inline::Strikethrough(inner) => {
            let mut next = *style;
            next.strike = true;
            for item in inner {
                flatten_inline(item, &next, out);
            }
        }
        Inline::Link { label, url } => {
            let mut next = *style;
            next.link = Some(url.as_str());
            for item in label {
                flatten_inline(item, &next, out);
            }
        }
        Inline::Image { alt, url } => {
            out.push(FlatRun {
                text: Cow::Owned(format!("[{}] {}", alt, url)),
                bold: style.bold,
                italic: style.italic,
                strike: style.strike,
                code: false,
                link: Some(url.as_str()),
            });
        }
        Inline::SoftBreak | Inline::HardBreak => out.push(FlatRun {
            text: Cow::Borrowed(" "),
            bold: false,
            italic: false,
            strike: false,
            code: false,
            link: None,
        }),
    }
}

pub fn render_markdown(
    ui: &mut Ui<'_>,
    cache: &mut MarkdownCache,
    markdown: &str,
    p: &Palette,
    lang: Lang,
    actions: &mut Vec<PreviewAction>,
) {
    let doc = cache.document(markdown);
    render_blocks(ui, &doc.blocks, p, lang, actions, 0.0, 0);
}

fn tr(lang: Lang, zh: &'static str, en: &'static str) -> &'static str {
    if lang == Lang::Zh {
        zh
    } else {
        en
    }
}

fn render_blocks(
    ui: &mut Ui<'_>,
    blocks: &[Block],
    p: &Palette,
    lang: Lang,
    actions: &mut Vec<PreviewAction>,
    indent: f32,
    depth: usize,
) {
    if depth > MAX_NESTING_DEPTH {
        return;
    }
    for block in blocks {
        match block {
            Block::Paragraph(content) => {
                render_inline(ui, content, p, 12.5, p.ink, false, actions, indent);
            }
            Block::Heading { level, content } => {
                let size = match level {
                    1 => 16.0,
                    2 => 14.5,
                    3 => 13.5,
                    _ => 12.5,
                };
                render_inline(ui, content, p, size, p.ink, true, actions, indent);
            }
            Block::CodeBlock {
                lang: code_lang,
                code,
            } => {
                ui.container(
                    Style::column()
                        .w_fill()
                        .p(8.0)
                        .gap(4.0)
                        .bg(p.surface2)
                        .border(1.0, p.line)
                        .rounded(8.0),
                )
                .children(|ui| {
                    ui.row()
                        .w_fill()
                        .items_center()
                        .justify_between()
                        .children(|ui| {
                            let label = if code_lang.trim().is_empty() {
                                tr(lang, "代码", "CODE")
                            } else {
                                code_lang.trim()
                            };
                            ui.text(label)
                                .text_size(9.5)
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.muted);
                            if ui
                                .button(tr(lang, "复制", "Copy"))
                                .outline()
                                .small()
                                .clicked()
                            {
                                actions.push(PreviewAction::CopyText(code.clone()));
                            }
                        });
                    ui.text(code)
                        .text_size(11.0)
                        .mono()
                        .text_color(p.ink2)
                        .w_fill()
                        .selectable();
                });
            }
            Block::BlockQuote(inner) => {
                ui.container(
                    Style::row()
                        .w_fill()
                        .gap(0.0)
                        .bg(p.quote_bg)
                        .rounded(6.0)
                        .overflow_hidden(),
                )
                .children(|ui| {
                    ui.container(Style::row().w(3.0).h_fill().bg(p.accent));
                    ui.container(Style::column().w_fill().px(8.0).py(4.0))
                        .children(|ui| {
                            render_blocks(ui, inner, p, lang, actions, indent, depth + 1);
                        });
                });
            }
            Block::List {
                ordered,
                start,
                items,
            } => {
                for (idx, item) in items.iter().take(MAX_LIST_ITEMS_RENDER).enumerate() {
                    ui.row().w_fill().items_start().gap(6.0).children(|ui| {
                        if let Some(checked) = item.checked {
                            ui.text(if checked { "☑" } else { "☐" })
                                .text_size(13.0)
                                .text_color(if checked { p.accent_strong } else { p.muted });
                        } else if *ordered {
                            ui.text(format!("{}.", start + idx as u64))
                                .text_size(11.5)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.muted)
                                .tabular_nums(true);
                        } else {
                            ui.text("•")
                                .text_size(13.0)
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.accent_strong);
                        }
                        ui.column().w_fill().children(|ui| {
                            render_blocks(
                                ui,
                                &item.blocks,
                                p,
                                lang,
                                actions,
                                indent + 8.0,
                                depth + 1,
                            );
                        });
                    });
                }
            }
            Block::Table { headers, rows } => {
                let columns = headers
                    .len()
                    .max(rows.iter().map(Vec::len).max().unwrap_or(0))
                    .clamp(1, MAX_TABLE_COLUMNS_RENDER);
                let cell_w = (460.0 / columns as f32).clamp(72.0, 170.0);
                let mut cell_text = String::new();
                ui.container(Style::column().w_fill().border(1.0, p.line).rounded(8.0))
                    .children(|ui| {
                        if !headers.is_empty() {
                            ui.container(
                                Style::row()
                                    .w_fill()
                                    .px(8.0)
                                    .py(5.0)
                                    .gap(8.0)
                                    .bg(p.surface2),
                            )
                            .children(|ui| {
                                for cell in headers.iter().take(columns) {
                                    cell_text.clear();
                                    collect_plain_text_into(cell, &mut cell_text);
                                    ui.container(Style::column().w(cell_w)).children(|ui| {
                                        ui.text(&cell_text)
                                            .text_size(11.5)
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.ink)
                                            .w_fill();
                                    });
                                }
                            });
                        }
                        for row in rows.iter().take(MAX_TABLE_ROWS_RENDER) {
                            ui.container(Style::row().w_fill().px(8.0).py(4.0).gap(8.0))
                                .children(|ui| {
                                    for cell in row.iter().take(columns) {
                                        cell_text.clear();
                                        collect_plain_text_into(cell, &mut cell_text);
                                        ui.container(Style::column().w(cell_w)).children(|ui| {
                                            ui.text(&cell_text)
                                                .text_size(11.5)
                                                .text_color(p.ink2)
                                                .w_fill();
                                        });
                                    }
                                });
                        }
                    });
            }
            Block::Rule => {
                ui.container(Style::row().w_fill().h(1.0).bg(p.line));
            }
        }
    }
}

fn render_inline(
    ui: &mut Ui<'_>,
    content: &[Inline],
    p: &Palette,
    size: f32,
    color: Color,
    bold_all: bool,
    actions: &mut Vec<PreviewAction>,
    indent: f32,
) {
    if content.is_empty() {
        return;
    }
    let mut runs = Vec::new();
    let style = InlineStyle {
        bold: bold_all,
        ..Default::default()
    };
    for inline in content {
        flatten_inline(inline, &style, &mut runs);
    }
    if runs.is_empty() {
        return;
    }
    let clicked = ui
        .rich_text::<usize>(|t| {
            for (index, run) in runs.iter().enumerate() {
                let mut text_run = match (run.link, run.code) {
                    (Some(_), _) => t.link(run.text.as_ref(), index),
                    (None, true) => t.code(run.text.as_ref()),
                    (None, false) => t.text(run.text.as_ref()),
                };
                if run.bold {
                    text_run = text_run.font_bold();
                }
                if run.italic {
                    text_run = text_run.italic();
                }
                if run.strike {
                    text_run = text_run.line_through();
                }
                let _ = text_run;
            }
        })
        .text_size(size)
        .text_color(color)
        .w_fill()
        .selectable()
        .clicked_key();
    let _ = p;
    let _ = indent;
    if let Some(index) = clicked {
        if let Some(url) = runs.get(index).and_then(|run| run.link) {
            if url.starts_with("https://") || url.starts_with("http://") {
                actions.push(PreviewAction::OpenUrl(url.to_string()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(inlines: &[Inline]) -> String {
        collect_plain_text(inlines)
    }

    #[test]
    fn parses_basic_blocks_and_inline_styles() {
        let doc = parse_document(
            "# Heading\n\nHello **bold** *italic* `code` ~~gone~~ [site](https://example.com)\n\n- one\n- two",
        );
        assert!(matches!(doc.blocks[0], Block::Heading { level: 1, .. }));
        let Block::Paragraph(inline) = &doc.blocks[1] else {
            panic!("paragraph expected");
        };
        assert_eq!(text_of(inline), "Hello bold italic code gone site");
        assert!(inline.iter().any(|i| matches!(i, Inline::Strong(_))));
        assert!(inline.iter().any(|i| matches!(i, Inline::Code(_))));
        assert!(inline.iter().any(|i| matches!(i, Inline::Strikethrough(_))));
        assert!(inline
            .iter()
            .any(|i| matches!(i, Inline::Link { url, .. } if url == "https://example.com")));
        assert!(matches!(doc.blocks[2], Block::List { ordered: false, .. }));
    }

    #[test]
    fn parses_task_list_and_nested_list() {
        let doc = parse_document("- [x] done\n- [ ] todo\n  - nested");
        let Block::List { items, .. } = &doc.blocks[0] else {
            panic!("list expected");
        };
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].checked, Some(true));
        assert_eq!(items[1].checked, Some(false));
        let Block::Paragraph(_) = &items[1].blocks[0] else {
            panic!("item text");
        };
        assert!(items[1]
            .blocks
            .iter()
            .any(|b| matches!(b, Block::List { .. })));
    }

    #[test]
    fn parses_tables() {
        let doc = parse_document("| Name | Value |\n| --- | --- |\n| a | 1 |\n| b | 2 |");
        let Block::Table { headers, rows } = &doc.blocks[0] else {
            panic!("table expected");
        };
        assert_eq!(headers.len(), 2);
        assert_eq!(rows.len(), 2);
        assert_eq!(text_of(&headers[0]), "Name");
        assert_eq!(text_of(&rows[1][1]), "2");
    }

    #[test]
    fn parses_table_after_task_list() {
        let doc = parse_document(
            "### 标题\n> 引用\n\n- 列表 ✅\n- [x] 完成\n\n| 功能 | 状态 |\n| --- | --- |\n| Emoji 😀 | ✅ |\n| 中/日/한 | ✅ |",
        );
        assert!(doc
            .blocks
            .iter()
            .any(|b| matches!(b, Block::Table { rows, .. } if rows.len() == 2)));
    }

    #[test]
    fn parses_code_block_language_and_image() {
        let doc =
            parse_document("```rust\nfn main() {}\n```\n\n![alt text](https://example.com/a.png)");
        assert!(matches!(
            &doc.blocks[0],
            Block::CodeBlock { lang, code } if lang == "rust" && code.contains("fn main")
        ));
        let Block::Paragraph(inline) = &doc.blocks[1] else {
            panic!("image paragraph");
        };
        assert!(
            matches!(&inline[0], Inline::Image { alt, url } if alt == "alt text" && url == "https://example.com/a.png")
        );
    }

    #[test]
    fn handles_unclosed_fence_and_empty_markdown() {
        let doc = parse_document("```\nline 1\nline 2");
        assert!(matches!(&doc.blocks[0], Block::CodeBlock { code, .. } if code.contains("line 1")));
        assert!(parse_document("").blocks.is_empty());
    }

    #[test]
    fn deeply_nested_and_oversized_markdown_is_bounded_without_overflow() {
        let deep_quotes = format!("{}payload", "> ".repeat(300));
        let doc = parse_document(&deep_quotes);
        assert!(!doc.blocks.is_empty());
        let deep_inline = format!("{}text{}", "**".repeat(300), "*".repeat(300));
        let _ = parse_document(&deep_inline);
        let table = format!(
            "|{}|\n|{}|\n{}",
            (0..100)
                .map(|i| format!("h{i}"))
                .collect::<Vec<_>>()
                .join("|"),
            (0..100).map(|_| "---").collect::<Vec<_>>().join("|"),
            (0..300)
                .map(|r| format!(
                    "|{}|",
                    (0..100)
                        .map(|c| format!("{r}-{c}"))
                        .collect::<Vec<_>>()
                        .join("|")
                ))
                .collect::<Vec<_>>()
                .join("\n")
        );
        let table_doc = parse_document(&table);
        let Block::Table { headers, rows } = &table_doc.blocks[0] else {
            panic!("table expected");
        };
        assert!(headers.len() <= MAX_TABLE_COLUMNS_RENDER);
        assert!(rows.len() <= MAX_TABLE_ROWS_RENDER);
        let oversized = "x".repeat(MAX_MARKDOWN_BYTES + 1024);
        let _ = parse_document(&oversized);
    }

    #[test]
    fn cache_distinguishes_sources_and_bounds_entries() {
        let mut cache = MarkdownCache::default();
        let first = cache.document("first").blocks.len();
        let second = cache.document("second").blocks.len();
        assert!(first > 0);
        assert!(second > 0);
        for i in 0..(MAX_CACHE_ENTRIES + 8) {
            let _ = cache.document(&format!("entry {i}"));
        }
        assert!(cache.entries.len() <= MAX_CACHE_ENTRIES);
    }

    #[test]
    fn heading_levels_round_trip() {
        for level in 1..=6 {
            assert_eq!(heading_level(level_marker(level)), level);
        }
    }
}
