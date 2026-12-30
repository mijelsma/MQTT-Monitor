use std::fmt::Write as _;
use std::ops::Range;

use bytes::Bytes;
use gpui_kit::{
    App, HighlightStyle, StyledText, UniformListScrollHandle, Window, base::SelectableText,
    component::scroll::Scrollbar, div, prelude::*, px, uniform_list,
};

use crate::inspector::PAYLOAD_FONT;
use crate::theme::Palette;

const ROW_HEIGHT: f32 = 22.0;

pub fn line_numbers(text: &str) -> String {
    let mut numbers = String::new();
    for (index, _) in text.lines().enumerate() {
        if index != 0 {
            numbers.push('\n');
        }
        write!(numbers, "{}", index + 1).expect("writes to String succeed");
    }
    numbers
}

#[derive(IntoElement)]
pub struct ByteView {
    pub topic: u32,
    pub bytes: Bytes,
    pub width: f32,
    pub theme: Palette,
}

fn hex_row(offset: usize, chunk: &[u8], columns: usize) -> String {
    let mut line = format!("{offset:08X}  ");
    for (i, byte) in chunk.iter().enumerate() {
        if i == 8 {
            line.push(' ');
        }
        write!(line, "{byte:02X} ").unwrap();
    }
    while line.len() < ascii_start(columns) {
        line.push(' ');
    }
    line.extend(chunk.iter().map(|&byte| match byte {
        32..=126 => char::from(byte),
        _ => '.',
    }));
    line
}

fn ascii_start(columns: usize) -> usize {
    11 + columns * 3 + usize::from(columns > 8)
}

impl gpui_kit::RenderOnce for ByteView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let ByteView {
            topic,
            bytes,
            width,
            theme,
        } = self;
        let columns = if width >= 620. { 16 } else { 8 };
        let rows = bytes.len().div_ceil(columns);
        let scroll = window.use_keyed_state(("byte-scroll", topic as usize), cx, |_, _| {
            UniformListScrollHandle::new()
        });
        let scroll = scroll.read(cx);
        let header = if columns == 16 {
            "OFFSET    00 01 02 03 04 05 06 07  08 09 0A 0B 0C 0D 0E 0F  ASCII"
        } else {
            "OFFSET    00 01 02 03 04 05 06 07  ASCII"
        };
        let list = uniform_list(("byte-rows", topic as usize), rows, move |range, _, _| {
            range
                .map(|index| {
                    let start = index * columns;
                    let chunk = &bytes[start..bytes.len().min(start + columns)];
                    let line = hex_row(start, chunk, columns);
                    let end = line.len();
                    let dim = |color: gpui_kit::Rgba| HighlightStyle {
                        color: Some(color.into()),
                        ..Default::default()
                    };
                    div()
                        .h(px(ROW_HEIGHT))
                        .hover(|row| row.bg(theme.selected))
                        .child(StyledText::new(line).with_highlights([
                            (0..8, dim(theme.muted)),
                            (ascii_start(columns)..end, dim(theme.secondary)),
                        ]))
                })
                .collect::<Vec<_>>()
        })
        .track_scroll(scroll);
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .font_family(PAYLOAD_FONT)
            .text_size(px(((width - 56.)
                / (ascii_start(columns) + columns) as f32
                / 0.61)
                .clamp(9., 12.)))
            .line_height(px(ROW_HEIGHT))
            .whitespace_nowrap()
            .pl_3()
            .py_2()
            .text_color(theme.primary)
            .child(div().flex_shrink_0().text_color(theme.muted).child(header))
            .child(
                div()
                    .relative()
                    .min_h_0()
                    .h(px(ROW_HEIGHT * rows.min(24) as f32))
                    .child(list.size_full())
                    .child(Scrollbar::vertical(scroll)),
            )
    }
}

pub fn json_text(text: &str, theme: Palette) -> SelectableText {
    SelectableText::new("pretty-json", text.to_owned()).highlights(
        json_tokens(text).into_iter().map(|(range, token)| {
            let color = match token {
                Token::Key => theme.accent,
                Token::String => theme.success,
                Token::Literal => theme.amber,
                Token::Punctuation => theme.muted,
            };
            (
                range,
                HighlightStyle {
                    color: Some(color.into()),
                    ..Default::default()
                },
            )
        }),
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Token {
    Key,
    String,
    Literal,
    Punctuation,
}

// Reflow validated JSON tokens instead of serializing a Value. This keeps key
// order, duplicate keys, numeric precision and string escapes intact.
// None minifies the entire document. A limit only applies to scalar arrays.
pub(crate) fn format_json(text: &str, inline_limit: Option<usize>) -> String {
    let mut formatted = String::with_capacity(text.len());
    let mut depth = 0;
    let mut previous = "";
    let tokens = json_tokens(text);
    let mut inline = false;
    for (index, (range, _)) in tokens.iter().enumerate() {
        let token = &text[range.clone()];
        if let Some(limit) = inline_limit {
            let open = matches!(previous, "{" | "[");
            let close = matches!(token, "}" | "]");
            if close {
                depth -= 1;
            }
            if previous == ":" || (inline && previous == ",") {
                formatted.push(' ');
            } else if !inline && (previous == "," || open != close) {
                // Empty arrays and objects stay on one line.
                formatted.push('\n');
                formatted.extend(std::iter::repeat_n(' ', depth * 2));
            }
            if matches!(token, "{" | "[") {
                depth += 1;
            }
            // An inline array cannot contain another container.
            if token == "[" {
                inline = inline_array(text, &tokens[index + 1..], limit);
            } else if token == "]" {
                inline = false;
            }
        }
        formatted.push_str(token);
        previous = token;
    }
    formatted
}

fn inline_array(text: &str, tail: &[(Range<usize>, Token)], limit: usize) -> bool {
    let mut items = 0;
    for (range, token) in tail {
        match token {
            Token::Literal | Token::String if items < limit => items += 1,
            Token::Punctuation if &text[range.clone()] == "," => continue,
            _ => return &text[range.clone()] == "]",
        }
    }
    false
}

// Only call with JSON validated by serde_json.
fn json_tokens(text: &str) -> Vec<(Range<usize>, Token)> {
    let bytes = text.as_bytes();
    let mut cursor = 0;
    let mut tokens = Vec::new();
    while cursor < bytes.len() {
        let start = cursor;
        let token = match bytes[cursor] {
            b'"' => {
                cursor += 1;
                while cursor < bytes.len() {
                    let byte = bytes[cursor];
                    cursor += 1;
                    match byte {
                        b'\\' => cursor += 1,
                        b'"' => break,
                        _ => (),
                    }
                }
                if bytes[cursor..]
                    .iter()
                    .find(|byte| !byte.is_ascii_whitespace())
                    == Some(&b':')
                {
                    Token::Key
                } else {
                    Token::String
                }
            }
            b'0'..=b'9' | b'-' | b't' | b'f' | b'n' => {
                cursor += 1;
                while cursor < bytes.len()
                    && !bytes[cursor].is_ascii_whitespace()
                    && !matches!(bytes[cursor], b',' | b'}' | b']')
                {
                    cursor += 1;
                }
                Token::Literal
            }
            b'{' | b'}' | b'[' | b']' | b':' | b',' => {
                cursor += 1;
                Token::Punctuation
            }
            _ => {
                cursor += 1;
                continue;
            }
        };
        tokens.push((start..cursor, token));
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_array_limit_is_inclusive_and_only_counts_scalar_values() {
        let raw = r#"[[0,0,0],[0,0,0,0],[null,true,"a,]"],[{}],[],[1.2300,4e+09]]"#;
        let pretty = format_json(raw, Some(3));
        assert_eq!(
            pretty,
            r#"[
  [0, 0, 0],
  [
    0,
    0,
    0,
    0
  ],
  [null, true, "a,]"],
  [
    {}
  ],
  [],
  [1.2300, 4e+09]
]"#
        );
        assert_eq!(format_json(&pretty, None), raw);
        assert_eq!(format_json("[[0]]", Some(10)), "[\n  [0]\n]");
    }

    #[test]
    fn formatting_only_changes_whitespace_outside_strings() {
        let raw = r#"{ "z" : [ {}, [], " a   \"x\" \u00e9 " ], "a" : 1.2300, "a": 4e+09 }"#;
        let compact = r#"{"z":[{},[]," a   \"x\" \u00e9 "],"a":1.2300,"a":4e+09}"#;
        assert_eq!(format_json(raw, None), compact);
        let pretty = format_json(compact, Some(3));
        assert_eq!(
            pretty,
            r#"{
  "z": [
    {},
    [],
    " a   \"x\" \u00e9 "
  ],
  "a": 1.2300,
  "a": 4e+09
}"#
        );
        assert_eq!(format_json(&pretty, None), compact);
    }

    #[test]
    fn highlights_keys_strings_and_literals_without_splitting_unicode() {
        let text = r#"{"étiquette": "valeur\"—", "temp": -1.5, "ok": true}"#;
        let spans = json_tokens(text);
        let styled: Vec<_> = spans
            .into_iter()
            .filter(|(_, token)| *token != Token::Punctuation)
            .map(|(span, token)| (&text[span], token))
            .collect();
        assert_eq!(
            styled,
            [
                (r#""étiquette""#, Token::Key),
                (r#""valeur\"—""#, Token::String),
                (r#""temp""#, Token::Key),
                ("-1.5", Token::Literal),
                (r#""ok""#, Token::Key),
                ("true", Token::Literal),
            ]
        );
    }

    #[test]
    fn bytes_align_offsets_groups_and_partial_ascii_rows() {
        assert_eq!(
            hex_row(0x100, b"ABC 0123456789\x7f\xff", 16),
            "00000100  41 42 43 20 30 31 32 33  34 35 36 37 38 39 7F FF  ABC 0123456789.."
        );
        for columns in [8, 16] {
            let line = hex_row(0x10, b"\0a~", columns);
            assert!(line.starts_with("00000010  00 61 7E "));
            assert_eq!(&line[ascii_start(columns)..], ".a~");
        }
    }
}
