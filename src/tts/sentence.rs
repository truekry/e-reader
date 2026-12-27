//! Sentence boundaries in original block text and splitting of long speech.
//!
//! Ranges are Unicode scalar (character) indices into `Block.plain_text`, end
//! exclusive. Byte offsets are never exposed.

use unicode_segmentation::UnicodeSegmentation;

/// Longest speech chunk sent to the engine, in Unicode characters.
const MAX_SPEECH_CHARS: usize = 300;

/// Pause after a spoken sentence, mapped to a duration by the speech worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pause {
    Sentence,
    Line,
    Paragraph,
}

/// One original sentence with its character range in `Block.plain_text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sentence {
    pub block: usize,
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub pause: Pause,
}

/// Common abbreviations that keep a sentence going even before an uppercase
/// word. Dotted forms such as `z.B.` and initials are covered separately.
const ABBREVIATIONS: &[&str] = &[
    "abb", "abs", "approx", "aug", "bd", "bzw", "ca", "co", "dec", "dept", "dr", "etc", "evtl",
    "exkl", "feb", "fr", "frl", "ggf", "hr", "inc", "inkl", "jan", "jr", "jul", "jun", "ltd",
    "max", "min", "mio", "mrd", "mr", "mrs", "ms", "nov", "nr", "oct", "prof", "sa", "sept", "sog",
    "sr", "st", "str", "tel", "vgl", "vs",
];

fn is_closing(ch: char) -> bool {
    matches!(
        ch,
        '"' | '\'' | '“' | '”' | '’' | '‘' | '»' | '«' | ')' | ']' | '}'
    )
}

/// True when a break after `segment` splits an abbreviation or initial from the
/// rest of its sentence (`Dr. Smith`, `z.B. das`, `J. R. R. Tolkien`).
fn continues_sentence(segment: &str) -> bool {
    let mut s = segment.trim_end();
    while let Some(ch) = s.chars().last() {
        if is_closing(ch) {
            s = &s[..s.len() - ch.len_utf8()];
        } else {
            break;
        }
    }
    let Some(prefix) = s.strip_suffix('.') else {
        return false;
    };
    if prefix.ends_with('.') {
        return false;
    }
    let token = prefix
        .rsplit(|ch: char| !(ch.is_alphabetic() || ch == '.'))
        .next()
        .unwrap_or("");
    let token = token.trim_matches('.');
    if token.is_empty() {
        return false;
    }
    if ABBREVIATIONS.contains(&token.to_lowercase().as_str()) {
        return true;
    }
    // Single letters and dotted abbreviations: `z.`, `J.`, `z.B.`, `U.S.`, `e.g.`.
    token.split('.').all(|part| part.chars().count() == 1)
}

fn is_special(ch: char) -> bool {
    !ch.is_alphanumeric() && !ch.is_whitespace()
}

fn is_horizontal_space(ch: char) -> bool {
    ch.is_whitespace() && !matches!(ch, '\n' | '\r')
}

/// Keep regular sentence punctuation before a decorative divider.
fn separator_runs(text: &str) -> Vec<(usize, usize)> {
    let mut runs = Vec::new();
    let mut i = 0usize;
    while i < text.len() {
        let ch = text[i..].chars().next().expect("character boundary");
        if !is_special(ch) {
            i += ch.len_utf8();
            continue;
        }
        let start = i;
        let mut count = 1usize;
        let mut cursor = i + ch.len_utf8();
        let mut end = cursor;
        loop {
            let mut next = cursor;
            while let Some(space) = text[next..].chars().next() {
                if is_horizontal_space(space) {
                    next += space.len_utf8();
                } else {
                    break;
                }
            }
            let Some(candidate) = text[next..].chars().next() else {
                break;
            };
            let ornament = |c| {
                is_special(c)
                    && !is_closing(c)
                    && !matches!(c, '.' | ',' | '?' | '!' | ':' | ';' | '…')
            };
            if candidate != ch && !(ornament(ch) && ornament(candidate)) {
                break;
            }
            count += 1;
            cursor = next + candidate.len_utf8();
            end = cursor;
        }
        if count >= 3 {
            while let Some(trailing) = text[end..].chars().next() {
                if is_special(trailing) {
                    end += trailing.len_utf8();
                } else {
                    break;
                }
            }
            runs.push((start, end));
            i = end;
        } else {
            i += ch.len_utf8();
        }
    }
    runs
}

fn line_breaks(text: &str) -> usize {
    let mut count = 0usize;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            count += 1;
        } else if ch == '\n' {
            count += 1;
        }
    }
    count
}

/// Index of the first sentence at or after the character `(block, offset)` in
/// chapter order: starts the sentence containing the anchor, else the next one.
pub fn sentence_index_at(sentences: &[Sentence], block: usize, offset: usize) -> usize {
    sentences.partition_point(|s| s.block < block || (s.block == block && s.end <= offset))
}

/// Trimmed byte ranges `(start, end)` of the sentences in `text`.
pub(super) fn sentence_byte_ranges(text: &str) -> Vec<(usize, usize)> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    let markers = separator_runs(text);
    let mut bounds: Vec<usize> = vec![0];
    for (byte, _) in text.split_sentence_bound_indices() {
        if byte > 0 && byte < text.len() {
            bounds.push(byte);
        }
    }
    for &(start, end) in &markers {
        if start > 0 && start < text.len() {
            bounds.push(start);
        }
        if end > 0 && end < text.len() {
            bounds.push(end);
        }
    }
    // A line feed is always a sentence boundary, even without punctuation.
    for (byte, ch) in text.char_indices() {
        if ch == '\n' {
            let after = byte + 1;
            if after > 0 && after < text.len() {
                bounds.push(after);
            }
        }
    }
    // UAX #29 does not break after a typographic ellipsis; treat `…` followed
    // by whitespace (and optional closing quotes) as a sentence end when the
    // next sentence starts with an uppercase letter or opening quote.
    for (byte, ch) in text.char_indices() {
        if ch != '…' {
            continue;
        }
        let mut after = byte + ch.len_utf8();
        while let Some(next) = text[after..].chars().next() {
            if is_closing(next) {
                after += next.len_utf8();
            } else {
                break;
            }
        }
        if after < text.len()
            && text[after..]
                .chars()
                .next()
                .is_some_and(char::is_whitespace)
        {
            let next = text[after..].chars().find(|c| !c.is_whitespace());
            if next.is_some_and(|c| {
                c.is_uppercase() || matches!(c, '„' | '“' | '”' | '"' | '\'' | '«' | '»' | '(')
            }) {
                bounds.push(after);
            }
        }
    }
    bounds.push(text.len());
    bounds.sort_unstable();
    bounds.dedup();

    let mut merged: Vec<(usize, usize)> = Vec::new();
    let mut markers = markers.into_iter().peekable();
    for pair in bounds.windows(2) {
        let segment = &text[pair[0]..pair[1]];
        let trimmed = segment.trim();
        if trimmed.is_empty() {
            continue;
        }
        let start = pair[0] + (segment.len() - segment.trim_start().len());
        let end = start + trimmed.len();
        while markers.peek().is_some_and(|&(_, stop)| stop <= start) {
            markers.next();
        }
        if markers
            .peek()
            .is_some_and(|&(begin, stop)| start >= begin && end <= stop)
        {
            continue;
        }
        if let Some(last) = merged.last_mut() {
            if continues_sentence(&text[last.0..last.1]) {
                let gap = &text[last.1..start];
                let breaks = gap
                    .chars()
                    .any(|ch| matches!(ch, '\n' | '\r') || is_special(ch));
                if !breaks {
                    last.1 = end;
                    continue;
                }
            }
        }
        merged.push((start, end));
    }
    merged
}

/// Trimmed character ranges `(start, end)` of the sentences in `text`.
pub fn sentence_ranges(text: &str) -> Vec<(usize, usize)> {
    let merged = sentence_byte_ranges(text);
    let mut out = Vec::with_capacity(merged.len());
    let mut cursor_byte = 0usize;
    let mut cursor_char = 0usize;
    for (start_byte, end_byte) in merged {
        cursor_char += text[cursor_byte..start_byte].chars().count();
        let start = cursor_char;
        cursor_char += text[start_byte..end_byte].chars().count();
        cursor_byte = end_byte;
        out.push((start, cursor_char));
    }
    out
}

/// True when `text` has spoken content: at least one letter or number.
/// Punctuation-only fragments such as an isolated quote are never synthesized.
pub(crate) fn is_speakable(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

/// All sentences of one block's plain text with their original character ranges.
pub(crate) fn block_sentences(block: usize, text: &str) -> Vec<Sentence> {
    let merged = sentence_byte_ranges(text);
    let mut out = Vec::with_capacity(merged.len());
    let mut cursor_byte = 0usize;
    let mut cursor_char = 0usize;
    for (index, &(start_byte, end_byte)) in merged.iter().enumerate() {
        cursor_char += text[cursor_byte..start_byte].chars().count();
        let start = cursor_char;
        cursor_char += text[start_byte..end_byte].chars().count();
        let end = cursor_char;
        cursor_byte = end_byte;
        let pause = if let Some(&(next_start, _)) = merged.get(index + 1) {
            match line_breaks(&text[end_byte..next_start]) {
                0 => Pause::Sentence,
                1 => Pause::Line,
                _ => Pause::Paragraph,
            }
        } else {
            Pause::Paragraph
        };
        let text = &text[start_byte..end_byte];
        if !is_speakable(text) {
            continue;
        }
        out.push(Sentence {
            block,
            start,
            end,
            text: text.to_owned(),
            pause,
        });
    }
    if let Some(last) = out.last_mut() {
        last.pause = Pause::Paragraph;
    }
    out
}

/// Split a speech copy longer than about 300 characters at word boundaries.
/// Short text comes back as one trimmed slice. On an overlong word without
/// whitespace the split falls back to a character boundary.
pub fn split_long(text: &str) -> Vec<&str> {
    let trimmed = text.trim();
    let mut remaining = trimmed.chars().count();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if remaining <= MAX_SPEECH_CHARS {
        return vec![trimmed];
    }
    let mut parts = Vec::new();
    let mut start = 0usize;
    while start < trimmed.len() {
        let mut ws_bytes = 0usize;
        let mut ws_chars = 0usize;
        for ch in trimmed[start..].chars() {
            if !ch.is_whitespace() {
                break;
            }
            ws_bytes += ch.len_utf8();
            ws_chars += 1;
        }
        start += ws_bytes;
        remaining -= ws_chars;
        if start >= trimmed.len() {
            break;
        }
        let rest = &trimmed[start..];
        if remaining <= MAX_SPEECH_CHARS {
            parts.push(rest);
            break;
        }
        // Last whitespace boundary within the first MAX_SPEECH_CHARS characters.
        let mut boundary: Option<(usize, usize)> = None;
        for (count, (byte, ch)) in rest.char_indices().enumerate() {
            if ch.is_whitespace() && byte > 0 {
                boundary = Some((byte, count));
            }
            if count >= MAX_SPEECH_CHARS {
                break;
            }
        }
        let (part, advanced_bytes, advanced_chars) = match boundary {
            Some((byte, chars)) => (rest[..byte].trim_end(), byte, chars),
            None => {
                let hard = rest
                    .char_indices()
                    .nth(MAX_SPEECH_CHARS)
                    .map(|(byte, _)| byte)
                    .unwrap_or(rest.len());
                (&rest[..hard], hard, rest[..hard].chars().count())
            }
        };
        parts.push(part);
        start += advanced_bytes;
        remaining -= advanced_chars;
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(text: &str) -> Vec<String> {
        let chars: Vec<char> = text.chars().collect();
        sentence_ranges(text)
            .into_iter()
            .map(|(start, end)| chars[start..end].iter().collect())
            .collect()
    }

    #[test]
    fn is_speakable_accepts_words_numbers_and_rejects_punctuation_only() {
        for text in ["Wort", "Äpfel", "L’été", "42", "3,50 €", "Öl 7", "„Grüße…“"] {
            assert!(is_speakable(text), "speakable {text:?}");
        }
        for text in ["", " ", "\"", "„“", "« »", "…", "?!", "– –", "* * *"] {
            assert!(!is_speakable(text), "not speakable {text:?}");
        }
    }

    #[test]
    fn isolated_quotes_around_ellipses_do_not_reach_speech() {
        // Literal `" ...` after a line break: the isolated quote is dropped and
        // both neighbors keep their exact offsets and pauses.
        let text = "Er sagte:\n\" ...\nDann kam er.";
        let sentences = block_sentences(1, text);
        assert_eq!(
            sentences
                .iter()
                .map(|s| s.text.as_str())
                .collect::<Vec<_>>(),
            ["Er sagte:", "Dann kam er."]
        );
        assert_eq!((sentences[0].start, sentences[0].end), (0, 9));
        assert_eq!((sentences[1].start, sentences[1].end), (16, 28));
        assert_eq!(sentences[0].pause, Pause::Line);
        assert_eq!(sentences[1].pause, Pause::Paragraph);
        let chars: Vec<char> = text.chars().collect();
        for sentence in &sentences {
            assert_eq!(
                sentence.text,
                chars[sentence.start..sentence.end]
                    .iter()
                    .collect::<String>()
            );
            assert!(is_speakable(&sentence.text));
        }

        // Inline `" ...` between two sentences.
        let sentences = block_sentences(0, "Erster Satz. \" ... Zweiter Satz.");
        assert_eq!(
            sentences
                .iter()
                .map(|s| s.text.as_str())
                .collect::<Vec<_>>(),
            ["Erster Satz.", "Zweiter Satz."]
        );
        assert_eq!((sentences[0].start, sentences[0].end), (0, 12));
        assert_eq!((sentences[1].start, sentences[1].end), (19, 32));
        assert_eq!(sentences[0].pause, Pause::Sentence);
        assert_eq!(sentences[1].pause, Pause::Paragraph);
        assert!(block_sentences(0, "\" ...").is_empty());

        // German/French quotation marks around the ellipsis marker.
        for (text, expected) in [
            (
                "Er sagte:\n„ ...\nDann kam er.",
                vec!["Er sagte:", "Dann kam er."],
            ),
            (
                "Il dit :\n« ...\nPuis il partit.",
                vec!["Il dit :", "Puis il partit."],
            ),
        ] {
            assert_eq!(
                block_sentences(0, text)
                    .iter()
                    .map(|s| s.text.as_str())
                    .collect::<Vec<_>>(),
                expected,
                "text {text:?}"
            );
        }
        for text in ["„...“", "« ... »", "\" ... \"", "»…«"] {
            assert!(block_sentences(0, text).is_empty(), "quote-only {text:?}");
        }

        // Unicode ellipsis plus an isolated straight quote line.
        let sentences = block_sentences(0, "Er sagte:\n\" …\nDann kam er.");
        assert_eq!(
            sentences
                .iter()
                .map(|s| s.text.as_str())
                .collect::<Vec<_>>(),
            ["Er sagte:", "Dann kam er."]
        );
        assert_eq!((sentences[0].start, sentences[0].end), (0, 9));
        assert_eq!((sentences[1].start, sentences[1].end), (14, 26));
        assert_eq!(sentences[0].pause, Pause::Line);
        assert_eq!(sentences[1].pause, Pause::Paragraph);
        for text in ["…", "\"…\"", "„…“"] {
            assert!(block_sentences(0, text).is_empty(), "ellipsis {text:?}");
        }

        // Trailing isolated quote: the previous sentence becomes the last one.
        let sentences = block_sentences(0, "Nur ein Satz. \"");
        assert_eq!(
            sentences
                .iter()
                .map(|s| s.text.as_str())
                .collect::<Vec<_>>(),
            ["Nur ein Satz."]
        );
        assert_eq!(sentences[0].pause, Pause::Paragraph);

        // Negative control: direct speech around ellipses stays intact.
        let sentences = block_sentences(0, "Er sagte: „Warte…“ Dann kam er.");
        assert_eq!(
            sentences
                .iter()
                .map(|s| s.text.as_str())
                .collect::<Vec<_>>(),
            ["Er sagte: „Warte…“", "Dann kam er."]
        );
        assert_eq!(sentences[0].pause, Pause::Sentence);
        assert_eq!(sentences[1].pause, Pause::Paragraph);
    }

    #[test]
    fn punctuation_only_lines_are_skipped_but_normal_text_stays_speakable() {
        for line in ["\"", "“", "„“", "« »", "…", "?!", "– –", "* * *", "\" ..."] {
            assert!(block_sentences(0, line).is_empty(), "symbol line {line:?}");
        }

        // Pure symbol lines between real sentences never swallow a neighbor.
        let sentences = block_sentences(0, "Erster Satz.\n\"\n…\nZweiter Satz.");
        assert_eq!(
            sentences
                .iter()
                .map(|s| s.text.as_str())
                .collect::<Vec<_>>(),
            ["Erster Satz.", "Zweiter Satz."]
        );
        assert_eq!((sentences[0].start, sentences[0].end), (0, 12));
        assert_eq!((sentences[1].start, sentences[1].end), (17, 30));
        assert_eq!(sentences[0].pause, Pause::Line);
        assert_eq!(sentences[1].pause, Pause::Paragraph);

        // Negative control: direct speech, apostrophes, numbers and Unicode.
        for (text, expected) in [
            (
                "Er sagte: „Hallo!“ Dann ging er.",
                vec!["Er sagte: „Hallo!“", "Dann ging er."],
            ),
            (
                "He said \"Hi.\" Then left.",
                vec!["He said \"Hi.\"", "Then left."],
            ),
            (
                "Il dit : « Bonjour mon ami ». Puis il partit.",
                vec!["Il dit : « Bonjour mon ami ».", "Puis il partit."],
            ),
            (
                "L’été à Paris coûte 3,50 €. C’est vrai !",
                vec!["L’été à Paris coûte 3,50 €.", "C’est vrai !"],
            ),
        ] {
            let sentences = block_sentences(0, text);
            assert_eq!(
                sentences
                    .iter()
                    .map(|s| s.text.as_str())
                    .collect::<Vec<_>>(),
                expected,
                "text {text:?}"
            );
            assert!(sentences.iter().all(|s| is_speakable(&s.text)));
            assert_eq!(sentences.last().unwrap().pause, Pause::Paragraph);
        }
    }

    #[test]
    fn single_and_multiple_sentences_use_character_ranges() {
        assert_eq!(sentence_ranges(""), Vec::<(usize, usize)>::new());
        assert_eq!(sentence_ranges("   \n\t "), Vec::<(usize, usize)>::new());
        assert_eq!(texts("One sentence only"), ["One sentence only"]);

        let text = "Äpfel sind rot. Birnen sind grün! Ende?";
        let ranges = sentence_ranges(text);
        assert_eq!(ranges, vec![(0, 15), (16, 33), (34, 39)]);
        let chars: Vec<char> = text.chars().collect();
        let slices: Vec<String> = ranges
            .iter()
            .map(|&(s, e)| chars[s..e].iter().collect())
            .collect();
        assert_eq!(slices, ["Äpfel sind rot.", "Birnen sind grün!", "Ende?"]);
    }

    #[test]
    fn sentence_end_with_quotes_stays_together() {
        assert_eq!(
            texts("Er sagte: „Hallo!“ Dann ging er."),
            vec!["Er sagte: „Hallo!“", "Dann ging er."]
        );
        assert_eq!(
            texts("He said \"Hi.\" Then left."),
            vec!["He said \"Hi.\"", "Then left."]
        );
        assert_eq!(
            texts("Sie fragte: „Wirklich?“ Er nickte."),
            vec!["Sie fragte: „Wirklich?“", "Er nickte."]
        );
        assert_eq!(
            texts("Er sagte: „Ende.“ Dann ging er."),
            vec!["Er sagte: „Ende.“", "Dann ging er."]
        );
        assert_eq!(texts("Er sagte: „Ende.“"), vec!["Er sagte: „Ende.“"]);
    }

    #[test]
    fn abbreviations_decimals_and_ellipses_do_not_split_wrongly() {
        assert_eq!(
            texts("Dr. Smith went home. He was tired."),
            vec!["Dr. Smith went home.", "He was tired."]
        );
        assert_eq!(
            texts("Prof. Dr. Müller kommt. Freut mich."),
            vec!["Prof. Dr. Müller kommt.", "Freut mich."]
        );
        assert_eq!(
            texts("Siehe z.B. das Buch. Danach kam mehr."),
            vec!["Siehe z.B. das Buch.", "Danach kam mehr."]
        );
        assert_eq!(
            texts("Das ist usw. und so fort. Ende."),
            vec!["Das ist usw. und so fort.", "Ende."]
        );
        assert_eq!(
            texts("J. R. R. Tolkien schrieb. Es war gut."),
            vec!["J. R. R. Tolkien schrieb.", "Es war gut."]
        );
        assert_eq!(
            texts("Klammer (Dr. Smith) Ende."),
            vec!["Klammer (Dr. Smith) Ende."]
        );
        assert_eq!(
            texts("Das kostet 3.14 Euro. Teuer."),
            vec!["Das kostet 3.14 Euro.", "Teuer."]
        );
        assert_eq!(
            texts("Warte... Dann kam er. Wirklich?"),
            vec!["Warte", "Dann kam er.", "Wirklich?"]
        );
        assert_eq!(
            texts("Warte… Dann kam er. Wirklich?"),
            vec!["Warte…", "Dann kam er.", "Wirklich?"]
        );
        assert_eq!(
            texts("„Warte…“ Dann kam er."),
            vec!["„Warte…“", "Dann kam er."]
        );
        assert_eq!(
            texts("Warte… dann kam er doch noch."),
            vec!["Warte… dann kam er doch noch."]
        );
        assert_eq!(
            texts("Wirklich?! Ja. Nein…"),
            vec!["Wirklich?!", "Ja.", "Nein…"]
        );
        // Common words ending a sentence in `-.` are not abbreviations.
        assert_eq!(
            texts("He said no. She left."),
            vec!["He said no.", "She left."]
        );
        assert_eq!(
            texts("Das ist eine Art. Danach kam mehr."),
            vec!["Das ist eine Art.", "Danach kam mehr."]
        );
    }

    #[test]
    fn block_sentences_map_to_original_text() {
        let text = "Erster Satz. Zweiter Satz mit Dr. Müller. Dritter!";
        let sentences = block_sentences(4, text);
        assert_eq!(sentences.len(), 3);
        let chars: Vec<char> = text.chars().collect();
        for s in &sentences {
            assert_eq!(s.block, 4);
            let slice: String = chars[s.start..s.end].iter().collect();
            assert_eq!(slice, s.text);
        }
        assert_eq!(sentences[0].text, "Erster Satz.");
        assert_eq!(sentences[1].text, "Zweiter Satz mit Dr. Müller.");
        assert_eq!(sentences[2].text, "Dritter!");
        assert_eq!(sentences[0].pause, Pause::Sentence);
        assert_eq!(sentences[1].pause, Pause::Sentence);
        assert_eq!(sentences[2].pause, Pause::Paragraph);
        assert!(block_sentences(0, "").is_empty());
    }

    #[test]
    fn separator_rows_split_and_are_not_synthesized() {
        for marker in [
            "***",
            "* * *",
            "---",
            "- - -",
            "___",
            "_ _ _",
            "...",
            ". . .",
            "~~~",
            "===",
            "###",
            "***/",
            "*-*",
            "= + =",
            "— — —",
            "· · ·",
        ] {
            let spaced = format!("Erster Satz {marker} Zweiter Satz.");
            assert_eq!(
                texts(&spaced),
                vec!["Erster Satz", "Zweiter Satz."],
                "marker {marker:?}"
            );
            assert_eq!(sentence_ranges(&spaced).len(), 2, "marker {marker:?}");
            let inline = format!("Erster Satz{marker}Zweiter Satz.");
            assert_eq!(
                texts(&inline),
                vec!["Erster Satz", "Zweiter Satz."],
                "inline marker {marker:?}"
            );
        }
        // Standalone marker blocks yield no speakable sentence.
        for marker in ["- - - - - - -", "***", "___", "..."] {
            assert!(block_sentences(0, marker).is_empty(), "marker {marker:?}");
            assert!(sentence_ranges(marker).is_empty(), "marker {marker:?}");
        }
        // Marker at block edges is dropped; the original ranges stay exact.
        assert_eq!(texts("*** Erster Satz."), vec!["Erster Satz."]);
        assert_eq!(texts("Erster Satz. ***"), vec!["Erster Satz."]);
        assert_eq!(
            texts("Erster Satz.***Zweiter Satz."),
            vec!["Erster Satz.", "Zweiter Satz."]
        );
        assert_eq!(
            texts("Erster Satz!***Zweiter Satz."),
            vec!["Erster Satz!", "Zweiter Satz."]
        );
        // Abbreviation merging never bridges a separator row.
        assert_eq!(texts("Dr. *** Müller kam."), vec!["Dr.", "Müller kam."]);
        assert_eq!(
            texts("Siehe z.B. - - - danach."),
            vec!["Siehe z.B.", "danach."]
        );
    }

    #[test]
    fn newlines_are_always_boundaries_with_pauses() {
        let text = "Äpfel\nBirnen";
        assert_eq!(sentence_ranges(text), vec![(0, 5), (6, 12)]);
        let lines = block_sentences(1, text);
        assert_eq!(
            lines.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(),
            ["Äpfel", "Birnen"]
        );
        assert_eq!(lines[0].pause, Pause::Line);
        assert_eq!(lines[1].pause, Pause::Paragraph);

        // Line breaks beat abbreviation continuation.
        let abbrev = block_sentences(0, "Dr.\nSmith kommt.");
        assert_eq!(
            abbrev.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(),
            ["Dr.", "Smith kommt."]
        );
        assert_eq!(abbrev[0].pause, Pause::Line);
        assert_eq!(abbrev[1].pause, Pause::Paragraph);

        // A blank line becomes a paragraph pause.
        let blank = block_sentences(0, "Erster Satz.\n\nZweiter Satz.");
        assert_eq!(
            blank.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(),
            ["Erster Satz.", "Zweiter Satz."]
        );
        assert_eq!(blank[0].pause, Pause::Paragraph);
        assert_eq!(blank[1].pause, Pause::Paragraph);

        let spaced = block_sentences(0, "Erster Satz.\n \nZweiter Satz.");
        assert_eq!(spaced[0].pause, Pause::Paragraph);

        // A separator across a line break stays two separate marker lines.
        assert!(block_sentences(0, "***\n***").is_empty());
    }

    #[test]
    fn marker_boundaries_keep_unicode_offsets_and_pauses() {
        let text = "Grüße***Öl!";
        assert_eq!(sentence_ranges(text), vec![(0, 5), (8, 11)]);

        let text = "Grüße *** Öl!";
        assert_eq!(sentence_ranges(text), vec![(0, 5), (10, 13)]);
        let chars: Vec<char> = text.chars().collect();
        assert_eq!(chars[0..5].iter().collect::<String>(), "Grüße");
        assert_eq!(chars[10..13].iter().collect::<String>(), "Öl!");

        let sentences = block_sentences(2, text);
        assert_eq!(sentences.len(), 2);
        assert_eq!(sentences[0].block, 2);
        assert_eq!(sentences[0].start, 0);
        assert_eq!(sentences[0].end, 5);
        assert_eq!(sentences[0].text, "Grüße");
        assert_eq!(sentences[0].pause, Pause::Sentence);
        assert_eq!(sentences[1].start, 10);
        assert_eq!(sentences[1].end, 13);
        assert_eq!(sentences[1].text, "Öl!");
        assert_eq!(sentences[1].pause, Pause::Paragraph);

        let text = "Äpfel***\nÖl";
        assert_eq!(texts(text), vec!["Äpfel", "Öl"]);
        let sentences = block_sentences(0, text);
        assert_eq!(sentences[0].pause, Pause::Line);

        // The dictionary ranges skip markers but keep the original text gap.
        let text = "Äpfel *** Birnen";
        let ranges = sentence_byte_ranges(text);
        let slices: Vec<&str> = ranges.iter().map(|&(s, e)| &text[s..e]).collect();
        assert_eq!(slices, vec!["Äpfel", "Birnen"]);
        assert!(text[ranges[0].1..ranges[1].0].contains("***"));
    }

    #[test]
    fn three_dots_and_normal_punctuation() {
        assert_eq!(
            texts("Warte... Dann kam er."),
            vec!["Warte", "Dann kam er."]
        );
        assert_eq!(
            texts("Warte . . . Dann kam er."),
            vec!["Warte", "Dann kam er."]
        );
        assert_eq!(
            texts("Warte... dann kam er."),
            vec!["Warte", "dann kam er."]
        );
        assert_eq!(
            texts("Warte.... Dann kam er."),
            vec!["Warte", "Dann kam er."]
        );
        // The single typographic ellipsis keeps its existing handling.
        assert_eq!(texts("Warte… Dann kam er."), vec!["Warte…", "Dann kam er."]);
        assert_eq!(texts("Warte… dann kam er."), vec!["Warte… dann kam er."]);
        // Normal punctuation is not a separator row.
        assert_eq!(texts("Was?! Ja. Gut."), vec!["Was?!", "Ja.", "Gut."]);
        assert_eq!(
            texts("Er sagte: „Hallo!“ Dann ging er."),
            vec!["Er sagte: „Hallo!“", "Dann ging er."]
        );
        assert_eq!(
            texts("Das kostet 3.14 Euro. Teuer."),
            vec!["Das kostet 3.14 Euro.", "Teuer."]
        );
        assert_eq!(
            texts("Zwei Punkte .. bleiben."),
            vec!["Zwei Punkte .. bleiben."]
        );
    }

    #[test]
    fn split_long_keeps_short_text_and_splits_at_word_boundaries() {
        assert!(split_long("").is_empty());
        assert!(split_long(" \n\t ").is_empty());
        assert_eq!(split_long("Kurzer Satz."), vec!["Kurzer Satz."]);

        let exact = "a".repeat(MAX_SPEECH_CHARS);
        assert_eq!(split_long(&exact), vec![exact.as_str()]);

        let words: Vec<String> = (0..80).map(|i| format!("Wort{i}")).collect();
        let long = words.join(" ");
        assert!(long.chars().count() > MAX_SPEECH_CHARS);
        let parts = split_long(&long);
        assert!(parts.len() >= 2);
        for part in &parts {
            assert!(part.chars().count() <= MAX_SPEECH_CHARS, "part too long");
            assert_eq!(part.trim(), *part);
            assert!(long.contains(*part));
        }
        assert_eq!(parts.join(" "), long);
        // Every part ends at a word boundary, not inside a word.
        for part in &parts {
            assert!(part.ends_with(|c: char| c.is_ascii_digit()));
        }

        let with_umlauts = "Äpfel und Öl ".repeat(40);
        let long = with_umlauts.trim();
        let parts = split_long(long);
        assert!(parts.len() >= 2);
        for part in &parts {
            assert!(part.chars().count() <= MAX_SPEECH_CHARS);
            assert!(long.contains(*part));
        }
        assert_eq!(parts.join(" "), long);
    }

    #[test]
    fn split_long_falls_back_for_a_word_without_whitespace() {
        let long = "x".repeat(MAX_SPEECH_CHARS + 25);
        let parts = split_long(&long);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].chars().count(), MAX_SPEECH_CHARS);
        assert_eq!(parts[1].chars().count(), 25);
        assert_eq!(parts.concat(), long);

        let unicode = "ü".repeat(MAX_SPEECH_CHARS + 10);
        let parts = split_long(&unicode);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].chars().count(), MAX_SPEECH_CHARS);
        assert_eq!(parts[1].chars().count(), 10);
        assert_eq!(parts.concat(), unicode);
    }

    #[test]
    fn split_long_handles_irregular_whitespace_and_many_parts() {
        let text = format!("{}   {}", "ä".repeat(200), "word ".repeat(120));
        let long = text.trim();
        let parts = split_long(long);
        assert!(parts.len() >= 3, "parts={}", parts.len());
        for part in &parts {
            assert!(part.chars().count() <= MAX_SPEECH_CHARS);
            assert_eq!(part.trim(), *part);
            assert!(long.contains(*part));
        }
        let joined: Vec<&str> = parts
            .iter()
            .flat_map(|part| part.split_whitespace())
            .collect();
        let original: Vec<&str> = long.split_whitespace().collect();
        assert_eq!(joined, original);
        // A whitespace-only tail after the last part is dropped, never emitted.
        assert!(parts.iter().all(|part| !part.is_empty()));

        // Character ranges stay exact for a long block with many sentences.
        let block: String = (0..500).map(|i| format!("Satz Nummer {i}. ")).collect();
        let sentences = block_sentences(3, &block);
        assert_eq!(sentences.len(), 500);
        let chars: Vec<char> = block.chars().collect();
        assert_eq!(sentences.last().unwrap().end, chars.len() - 1);
        for (i, s) in sentences.iter().enumerate() {
            assert_eq!(s.block, 3);
            let slice: String = chars[s.start..s.end].iter().collect();
            assert_eq!(slice, s.text);
            assert_eq!(s.text, format!("Satz Nummer {i}."));
        }
        let ranges = sentence_ranges(&block);
        let expected: Vec<(usize, usize)> = sentences.iter().map(|s| (s.start, s.end)).collect();
        assert_eq!(ranges, expected);
    }

    #[test]
    fn sentence_index_at_finds_containing_or_next_sentence() {
        let sentences = [
            Sentence {
                block: 0,
                start: 0,
                end: 6,
                text: "First.".into(),
                pause: Pause::Sentence,
            },
            Sentence {
                block: 0,
                start: 7,
                end: 15,
                text: "Second.".into(),
                pause: Pause::Paragraph,
            },
            Sentence {
                block: 2,
                start: 0,
                end: 5,
                text: "Third.".into(),
                pause: Pause::Paragraph,
            },
        ];
        assert_eq!(sentence_index_at(&sentences, 0, 0), 0);
        assert_eq!(sentence_index_at(&sentences, 0, 3), 0, "inside first");
        // Ranges are end-exclusive: the gap after "First." starts "Second.".
        assert_eq!(sentence_index_at(&sentences, 0, 6), 1, "end is exclusive");
        assert_eq!(sentence_index_at(&sentences, 0, 7), 1, "start is inclusive");
        assert_eq!(sentence_index_at(&sentences, 0, 14), 1);
        assert_eq!(
            sentence_index_at(&sentences, 0, 15),
            2,
            "skips to next block"
        );
        assert_eq!(
            sentence_index_at(&sentences, 1, 0),
            2,
            "image block skipped"
        );
        assert_eq!(sentence_index_at(&sentences, 2, 4), 2);
        assert_eq!(sentence_index_at(&sentences, 2, 5), 3, "after last");
        assert_eq!(sentence_index_at(&sentences, 3, 0), 3, "after last block");
        assert_eq!(sentence_index_at(&[], 0, 0), 0);
    }
}
