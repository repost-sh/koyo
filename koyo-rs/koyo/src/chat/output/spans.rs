//! A diff line's code in stretches of one look each, and the room and tints around it.

use std::ops::Range;

use super::highlight::Token;

/// The width of a digit of a line number, in the code's font at its size.
const DIGIT_WIDTH: f32 = 7.3;

/// How wide a line number's column is for a file of `lines` lines.
pub fn number_width(lines: usize) -> f32 {
    let digits = lines.max(1).ilog10() + 1;
    digits.max(2) as f32 * DIGIT_WIDTH + 12.
}

/// Room left of the code, and right of it.
pub const CODE_LEFT: f32 = 8.;
pub const CODE_RIGHT: f32 = 12.;
/// Room right of a line number.
pub const NUMBER_RIGHT: f32 = 6.;
/// How strongly an added or removed line's tint shows: behind the line, behind its numbers too,
/// and behind the words it changed.
pub const LINE_TINT: f32 = 0.1;
pub const NUMBERS_TINT: f32 = 0.08;
pub const WORDS_TINT: f32 = 0.3;

/// A stretch of a line's code in one look: the kind of token it's in, if it's in one, and
/// whether it's among the words a change changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub len: usize,
    pub kind: Option<Token>,
    pub marked: bool,
}

/// The spans of a line `len` bytes long: in the kinds of its `tokens`, which are in order and
/// don't overlap, plain elsewhere, with the changed `words` marked.
pub fn spans(len: usize, tokens: &[(Range<u32>, Token)], words: &[Range<usize>]) -> Vec<Span> {
    let mut edges: Vec<usize> = vec![0, len];
    for (range, _) in tokens {
        edges.extend([range.start as usize, range.end as usize]);
    }
    for range in words {
        edges.extend([range.start, range.end]);
    }
    edges.retain(|&edge| edge <= len);
    edges.sort_unstable();
    edges.dedup();
    let mut spans: Vec<Span> = Vec::new();
    let mut token = tokens.iter().peekable();
    for pair in edges.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        while token
            .next_if(|(range, _)| range.end as usize <= start)
            .is_some()
        {}
        let kind = token
            .peek()
            .filter(|(range, _)| range.start as usize <= start)
            .map(|(_, kind)| *kind);
        let marked = (words.iter()).any(|word| word.start <= start && end <= word.end);
        match spans.last_mut() {
            Some(last) if last.kind == kind && last.marked == marked => last.len += end - start,
            _ => spans.push(Span {
                len: end - start,
                kind,
                marked,
            }),
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[expect(clippy::single_range_in_vec_init, reason = "one changed word's bytes")]
    fn spans_cover_the_line_in_kinds_and_marks() {
        let spans = spans(11, &[(0..2, Token::Keyword)], &[(3..8)]);
        let looks: Vec<_> = (spans.iter())
            .map(|span| (span.len, span.kind.is_some(), span.marked))
            .collect();
        assert_eq!(
            looks,
            [
                (2, true, false),
                (1, false, false),
                (5, false, true),
                (3, false, false)
            ]
        );
    }

    #[test]
    fn a_plain_line_is_one_span_and_an_empty_one_none() {
        let looks: Vec<_> = (spans(5, &[], &[]).iter())
            .map(|span| (span.len, span.kind.is_some(), span.marked))
            .collect();
        assert_eq!(looks, [(5, false, false)]);
        assert!(spans(0, &[], &[]).is_empty());
    }
}
