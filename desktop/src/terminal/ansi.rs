//! Decode SGR styles only. Device output never controls the cursor, clipboard or host.
use gpui_kit::{FontStyle, FontWeight, HighlightStyle, Hsla, StyledText, rgb};
use std::ops::Range;

const COLORS: [u32; 16] = [
    0x525866, 0xf07178, 0x82d99c, 0xeec35e, 0x78a9ff, 0xc792ea, 0x6ddbd8, 0xd4d8df, 0x9299a8,
    0xff8691, 0xa5eeaf, 0xffdf83, 0x97beff, 0xe1afff, 0x96edec, 0xffffff,
];

fn indexed(n: u8) -> Hsla {
    let value = match n {
        0..=15 => COLORS[n as usize],
        16..=231 => {
            let n = n - 16;
            let component = |c: u8| if c == 0 { 0 } else { 55 + 40 * u32::from(c) };
            component(n / 36) << 16 | component(n / 6 % 6) << 8 | component(n % 6)
        }
        _ => (8 + 10 * u32::from(n - 232)) * 0x010101,
    };
    rgb(value).into()
}

fn sgr(params: &str, style: &mut HighlightStyle) {
    let mut codes = params.split(';').map(|s| {
        if s.is_empty() {
            Some(0)
        } else {
            s.parse::<u8>().ok()
        }
    });
    while let Some(Some(code)) = codes.next() {
        match code {
            0 => *style = HighlightStyle::default(),
            1 => style.font_weight = Some(FontWeight::BOLD),
            2 => style.fade_out = Some(0.35),
            3 => style.font_style = Some(FontStyle::Italic),
            22 => {
                style.font_weight = None;
                style.fade_out = None;
            }
            23 => style.font_style = None,
            30..=37 => style.color = Some(indexed(code - 30)),
            90..=97 => style.color = Some(indexed(code - 90 + 8)),
            39 => style.color = None,
            40..=47 => style.background_color = Some(indexed(code - 40)),
            100..=107 => style.background_color = Some(indexed(code - 100 + 8)),
            49 => style.background_color = None,
            38 | 48 => {
                let color = match codes.next().flatten() {
                    Some(5) => codes.next().flatten().map(indexed),
                    Some(2) => match (
                        codes.next().flatten(),
                        codes.next().flatten(),
                        codes.next().flatten(),
                    ) {
                        (Some(r), Some(g), Some(b)) => {
                            Some(rgb(u32::from_be_bytes([0, r, g, b])).into())
                        }
                        _ => None,
                    },
                    _ => None,
                };
                if code == 38 {
                    style.color = color;
                } else {
                    style.background_color = color;
                }
            }
            _ => {}
        }
    }
}

#[derive(Default)]
pub(super) struct Line {
    pub text: String,
    runs: Vec<(Range<usize>, HighlightStyle)>,
}

impl Line {
    pub fn styled(self) -> StyledText {
        StyledText::new(self.text).with_highlights(self.runs)
    }

    fn finish_run(&mut self, start: usize, style: HighlightStyle) {
        if start < self.text.len() && style != HighlightStyle::default() {
            self.runs.push((start..self.text.len(), style));
        }
    }
}

pub(super) fn decode(raw: &str) -> Line {
    let mut line = Line::default();
    let mut style = HighlightStyle::default();
    let mut start = 0;
    let mut input = raw.trim_end_matches(['\r', '\n']).chars().peekable();
    while let Some(ch) = input.next() {
        match ch {
            '\x1b' => match input.next() {
                Some('[') => {
                    let mut params = String::new();
                    for c in input.by_ref() {
                        if ('@'..='~').contains(&c) {
                            if c == 'm' && params.len() <= 96 {
                                line.finish_run(start, style);
                                start = line.text.len();
                                sgr(&params, &mut style);
                            }
                            break;
                        }
                        if params.len() <= 96 {
                            params.push(c);
                        }
                    }
                }
                Some(']' | 'P' | '^' | '_') => {
                    while let Some(c) = input.next() {
                        if c == '\x07' || (c == '\x1b' && input.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\t' => line.text.push_str("    "),
            '\r' if input.peek() == Some(&'\n') => {}
            '\r' | '\n' => line.text.push('\n'),
            c if !c.is_control() => line.text.push(c),
            _ => {}
        }
    }
    line.finish_run(start, style);
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn esphome_colors_and_resets_follow_utf8_boundaries() {
        let line =
            decode("° \x1b[0;32m[I] café\x1b[0m \x1b[1;33m[W]\x1b[m\r\n\x1b[31m[E]\x1b[0m\r\n");
        assert_eq!(line.text, "° [I] café [W]\n[E]");
        assert_eq!(line.runs.len(), 3);
        assert_eq!(&line.text[line.runs[0].0.clone()], "[I] café");
        assert_eq!(line.runs[0].1.color, Some(indexed(2)));
        assert_eq!(line.runs[1].1.color, Some(indexed(3)));
        assert_eq!(line.runs[1].1.font_weight, Some(FontWeight::BOLD));
        assert_eq!(line.runs[2].1.color, Some(indexed(1)));
        assert_eq!(line.runs[2].1.font_weight, None);
    }

    #[test]
    fn strips_control_strings_and_handles_extended_colors() {
        let line = decode("\x1b]52;c;ignored\x07\x1b[2J\x1b[38;5;196;48;2;1;2;3mOK\x1b[0m!\x1b[");
        assert_eq!(line.text, "OK!");
        assert_eq!(line.runs[0].1.color, Some(rgb(0xff0000).into()));
        assert_eq!(line.runs[0].1.background_color, Some(rgb(0x010203).into()));
        assert_eq!(line.runs[0].0, 0..2);
    }
}
