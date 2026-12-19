use super::{render_keys, ChordLines, ChordSpan, Options, Result, SCALE};

struct Token {
    start: usize,
    end: usize,
    pitches: Vec<u8>,
    brackets: Option<(char, char)>,
}

enum Line {
    Neutral,
    Unsupported,
    InvalidHeading,
    Heading(i32),
    Music(Vec<Token>),
}

fn pitch(key: char, extended: bool) -> Option<u8> {
    SCALE
        .iter()
        .enumerate()
        .find(|&(index, &symbol)| {
            char::from(symbol) == key && extended != (15..=75).contains(&index)
        })
        .map(|(index, _)| 21 + index as u8)
}

fn tokens(line: &str) -> Option<Vec<Token>> {
    let mut chars = line.char_indices().peekable();
    let mut tokens = Vec::new();
    while let Some((start, c)) = chars.next() {
        if c.is_whitespace() || "|¦–—‒―,.-".contains(c) {
            continue;
        }
        let brackets = match c {
            '[' => Some(('[', ']')),
            '{' => Some(('{', '}')),
            _ => None,
        };
        let mut pitches = Vec::new();
        if let Some((_, close)) = brackets {
            let mut extended = false;
            loop {
                match chars.next()?.1 {
                    c if c == close => break,
                    c if c.is_whitespace() => {}
                    ':' => {
                        extended = true;
                        pitches.push(pitch(chars.next()?.1, true)?);
                    }
                    '\'' if extended => {
                        extended = false;
                        pitches.push(pitch(chars.next()?.1, false)?);
                    }
                    key => pitches.push(pitch(key, extended)?),
                }
            }
            if pitches.is_empty() {
                return None;
            }
        } else {
            pitches.push(if c == ':' {
                pitch(chars.next()?.1, true)?
            } else {
                pitch(c, false)?
            });
        }
        let end = chars.peek().map_or(line.len(), |&(index, _)| index);
        tokens.push(Token {
            start,
            end,
            pitches,
            brackets,
        });
    }
    Some(tokens)
}

fn read_heading(trimmed: &str, in_comment: &mut bool) -> Option<Line> {
    if *in_comment || trimmed.starts_with("<!--") {
        *in_comment = !trimmed.contains("-->");
        return Some(Line::Neutral);
    }
    if let Some((name, value)) = trimmed.split_once(':') {
        if name.eq_ignore_ascii_case("Transpose by") {
            let mut parts = value.split_whitespace();
            let value = parts.next().and_then(|part| part.parse::<i32>().ok());
            let valid_hint = parts.next().is_none_or(|part| {
                part.strip_prefix('(')
                    .and_then(|s| s.strip_suffix(')'))
                    .and_then(|s| s.strip_prefix(['+', '-']))
                    .is_some_and(|s| !s.is_empty() && s.bytes().all(|n| n.is_ascii_digit()))
            });
            return Some(
                if let Some(value) =
                    value.filter(|n| (-50..=50).contains(n) && valid_hint && parts.next().is_none())
                {
                    Line::Heading(value)
                } else {
                    Line::InvalidHeading
                },
            );
        }
    }
    None
}

pub fn transpose_sequence(text: &str) -> Result<Vec<i8>> {
    let mut sequence = Vec::new();
    let mut comment = false;
    for line in text.lines() {
        match read_heading(line.trim(), &mut comment) {
            Some(Line::Heading(value)) if sequence.len() < 512 => sequence.push(value as i8),
            Some(Line::Heading(_) | Line::InvalidHeading) => {
                return Err(
                    "Sheet needs at most 512 valid transpose headings from −50 to 50.".into(),
                );
            }
            _ => {}
        }
    }
    Ok(sequence)
}

fn read_line(line: &str, in_comment: &mut bool) -> Line {
    let trimmed = line.trim();
    if let Some(heading) = read_heading(trimmed, in_comment) {
        return heading;
    }
    if trimmed.contains(" = ") {
        return Line::Neutral;
    }
    match tokens(line) {
        Some(tokens) if tokens.is_empty() => Line::Neutral,
        Some(tokens) => Line::Music(tokens),
        None => Line::Unsupported,
    }
}

pub fn imported_spans(text: &str) -> ChordLines {
    let mut chord = 0;
    let mut in_comment = false;
    text.split('\n')
        .map(|line| {
            let Line::Music(tokens) = read_line(line, &mut in_comment) else {
                return Vec::new();
            };
            let mut bytes = 0;
            let mut column = 0;
            tokens
                .into_iter()
                .map(|token| {
                    let start = column + line[bytes..token.start].encode_utf16().count();
                    column = start + line[token.start..token.end].encode_utf16().count();
                    bytes = token.end;
                    let span = ChordSpan {
                        chord,
                        start,
                        end: column,
                    };
                    chord += 1;
                    span
                })
                .collect()
        })
        .collect()
}

fn heading(output: &mut String, value: i32, newline: &str) {
    if !output.is_empty() && !output.ends_with('\n') {
        output.push_str(newline);
    }
    output.push_str(&format!("Transpose by: {value}{newline}"));
}

pub fn transpose_imported(
    text: &str,
    first: usize,
    last: usize,
    value: i32,
) -> Result<(String, usize)> {
    if first > last || !(-50..=50).contains(&value) {
        return Err("Invalid transpose range.".into());
    }
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut output = String::with_capacity(text.len());
    let mut in_comment = false;
    let mut chord = 0;
    let mut original = 0;
    let mut shown = None;
    let mut restore = false;
    let mut before_start = Vec::new();
    let mut folded = 0;
    let options = Options::default();
    for line in text.split_inclusive('\n') {
        match read_line(line, &mut in_comment) {
            Line::InvalidHeading => {
                return Err("Fix the invalid transpose heading before editing this sheet.".into())
            }
            Line::Heading(previous) => {
                original = previous;
                if chord == first {
                    before_start.push((line, Some(previous)));
                } else if !(first..=last).contains(&chord) {
                    if restore {
                        // The original heading's relative hint can refer to a replaced value.
                        heading(&mut output, previous, newline);
                    } else {
                        output.push_str(line);
                    }
                    shown = Some(previous);
                    restore = false;
                }
            }
            Line::Neutral => {
                if before_start.is_empty() {
                    output.push_str(line);
                } else {
                    before_start.push((line, None));
                }
            }
            Line::Unsupported => {
                if chord > first && chord <= last {
                    return Err(
                        "The selected range crosses a line with unrecognized VP notation.".into(),
                    );
                }
                for (line, value) in before_start.drain(..) {
                    output.push_str(line);
                    shown = value.or(shown);
                }
                if restore {
                    if shown != Some(original) {
                        heading(&mut output, original, newline);
                        shown = Some(original);
                    }
                    restore = false;
                }
                output.push_str(line);
            }
            Line::Music(tokens) => {
                for (line, value) in before_start.drain(..) {
                    if value.is_none() {
                        output.push_str(line);
                    }
                }
                let mut bytes = 0;
                for token in tokens {
                    output.push_str(&line[bytes..token.start]);
                    let selected = (first..=last).contains(&chord);
                    let target = if selected { value } else { original };
                    if (selected || restore || chord == 0) && shown != Some(target) {
                        heading(&mut output, target, newline);
                        shown = Some(target);
                    }
                    restore = chord == last;
                    if selected && value != original {
                        let mut pitches = token.pitches;
                        for note in &mut pitches {
                            let pitch = i32::from(*note) + original - value;
                            let playable = if pitch < 21 {
                                21 + (pitch - 21).rem_euclid(12)
                            } else if pitch > 108 {
                                108 - (108 - pitch).rem_euclid(12)
                            } else {
                                pitch
                            };
                            folded += usize::from(pitch != playable);
                            *note = playable as u8;
                        }
                        pitches.sort_unstable();
                        pitches.dedup();
                        output.push_str(&render_keys(&pitches, token.brackets, &options));
                    } else {
                        output.push_str(&line[token.start..token.end]);
                    }
                    bytes = token.end;
                    chord += 1;
                }
                output.push_str(&line[bytes..]);
            }
        }
    }
    if last >= chord {
        return Err("The selected range is no longer on this sheet.".into());
    }
    Ok((output, folded))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitor_reads_absolute_steps_and_rejects_partial_sequences() {
        let text = "<!--\nTranspose by: 9\n-->\nTranspose by: +2\r\n[etu]\ntranspose by: -3 (-5)\nTranspose by: -3 (+0)";
        assert_eq!(transpose_sequence(text).unwrap(), [2, -3, -3]);
        assert!(transpose_sequence("a b c").unwrap().is_empty());
        for invalid in ["51", "-51", "oops", "1 extra"] {
            assert!(transpose_sequence(&format!("{text}\nTranspose by: {invalid}")).is_err());
        }
        assert!(transpose_sequence(&"Transpose by: 0\n".repeat(513)).is_err());
    }

    #[test]
    fn rewrites_chords_and_preserves_pitches_across_existing_headings() {
        let text =
            "Transpose by: 2\r\n1 [2@] - 3\r\n<!-- tempo -->\r\nTranspose by: -1 (-3)\r\n4 5";
        let (edited, folded) = transpose_imported(text, 1, 2, 3).unwrap();
        assert_eq!(folded, 0);
        assert_eq!(edited, "Transpose by: 2\r\n1 \r\nTranspose by: 3\r\n[!2] - @\r\n<!-- tempo -->\r\nTranspose by: -1\r\n4 5");
        let (edited_again, _) = transpose_imported(&edited, 0, 3, 0).unwrap();
        assert_eq!(
            edited_again,
            "Transpose by: 0\r\n2 \r\n[34] - $\r\n<!-- tempo -->\r\n3 \r\nTranspose by: -1\r\n5"
        );
    }

    #[test]
    fn folds_only_selected_notes_and_restores_the_previous_value() {
        let text = ":1 | :j";
        let (low, folded) = transpose_imported(text, 0, 0, 12).unwrap();
        assert_eq!(folded, 1);
        assert_eq!(low, "Transpose by: 12\n:1 | \nTranspose by: 0\n:j");
        let (both, folded) = transpose_imported(&low, 1, 1, -12).unwrap();
        assert_eq!(folded, 1);
        assert_eq!(both, "Transpose by: 12\n:1 | \nTranspose by: -12\n:j");
    }

    #[test]
    fn spans_skip_comments_and_opaque_lines_and_bad_ranges_do_not_apply() {
        let text = "<!--\n[34]\n-->\n[2@] — {34} :1\nVerse #1:\n5";
        let spans = imported_spans(text);
        assert_eq!(
            spans[3],
            [
                ChordSpan {
                    chord: 0,
                    start: 0,
                    end: 4
                },
                ChordSpan {
                    chord: 1,
                    start: 7,
                    end: 11
                },
                ChordSpan {
                    chord: 2,
                    start: 12,
                    end: 14
                },
            ]
        );
        assert_eq!(spans[5][0].chord, 3);
        assert!(transpose_imported(text, 1, 3, 2).is_err());
        assert!(transpose_imported(text, 0, 4, 2).is_err());
        assert!(transpose_imported("Transpose by: nope\n1", 0, 0, 2).is_err());
    }

    #[test]
    fn preserves_an_opaque_intro_and_its_transpose_context() {
        let text = "Transpose by: 2\nVerse #1:\n2 - 3";
        let (result, _) = transpose_imported(text, 0, 0, 3).unwrap();
        assert_eq!(
            result,
            "Transpose by: 2\nVerse #1:\nTranspose by: 3\n! - \nTranspose by: 2\n3"
        );
    }
}
