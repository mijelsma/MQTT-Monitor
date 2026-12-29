use std::fmt::Write as _;
use std::ops::Range;

use gpui_kit::{HighlightStyle, StyledText};

use crate::theme::Palette;

pub const BYTE_PREVIEW_LIMIT: usize = 256;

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

pub fn hex_preview(bytes: &[u8]) -> String {
    let mut text = String::new();
    for offset in (0..bytes.len()).step_by(16) {
        if offset != 0 {
            text.push('\n');
        }
        write!(text, "{offset:04X}   ").expect("writes to String succeed");
        for (index, byte) in bytes[offset..].iter().take(16).enumerate() {
            if index != 0 {
                text.push(' ');
            }
            write!(text, "{byte:02X}").expect("writes to String succeed");
        }
    }
    text
}

pub fn json_text(text: &str, theme: Palette) -> StyledText {
    StyledText::new(text.to_owned()).with_highlights(json_tokens(text).into_iter().map(
        |(range, token)| {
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
        },
    ))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Token {
    Key,
    String,
    Literal,
    Punctuation,
}

// The input has already been validated and formatted using serde_json.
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
        assert_eq!(hex_preview(&[0x01, 0x7f, 0xff]), "0000   01 7F FF");
    }
}
