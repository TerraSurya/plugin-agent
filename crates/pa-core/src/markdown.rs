//! CommonMark-aware Markdown scanning primitives shared across `pa-core`
//! (`tokens`, `reducer`, and `router`).

/// Stateful tracker for fenced code blocks following CommonMark rules:
/// - At most 3 leading ASCII spaces (leading tabs or 4+ spaces are not fences).
/// - Opening fence is 3+ consecutive `` ` `` or `~` characters.
/// - Backtick fence info strings may not contain `` ` `` (prevents inline code
///   like ```` ```foo``` ```` from opening a fence).
/// - Closing fence matches the fence character, has at least as many characters,
///   and contains only optional spaces/tabs afterwards.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FenceTracker {
    active: Option<(char, usize)>,
}

impl FenceTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `true` if currently inside a fenced code block.
    pub fn is_in_fence(&self) -> bool {
        self.active.is_some()
    }

    /// Processes a single line, updating fence state.
    /// Returns `true` if the line belongs to a fenced code block (opening fence,
    /// interior line, or closing fence).
    pub fn step(&mut self, line: &str) -> bool {
        if let Some((fence_char, fence_len)) = self.active {
            if is_closing_fence(line, fence_char, fence_len) {
                self.active = None;
            }
            return true;
        }
        if let Some((fence_char, fence_len)) = parse_opening_fence(line) {
            self.active = Some((fence_char, fence_len));
            return true;
        }
        false
    }
}

fn strip_up_to_three_spaces(line: &str) -> Option<&str> {
    let bytes = line.as_bytes();
    let mut spaces = 0usize;
    while spaces < bytes.len() && bytes[spaces] == b' ' {
        spaces += 1;
        if spaces > 3 {
            return None;
        }
    }
    if bytes.get(spaces) == Some(&b'\t') {
        return None;
    }
    Some(&line[spaces..])
}

/// Parses a CommonMark opening code fence (` ``` ` or `~~~`, `<= 3` leading spaces).
pub fn parse_opening_fence(line: &str) -> Option<(char, usize)> {
    let rest = strip_up_to_three_spaces(line)?;
    let first = rest.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let count = rest.bytes().take_while(|&b| b == first as u8).count();
    if count < 3 {
        return None;
    }
    let info = &rest[count..];
    if first == '`' && info.contains('`') {
        return None;
    }
    Some((first, count))
}

/// Checks whether `line` closes a fenced code block started with `(fence_char, min_len)`.
pub fn is_closing_fence(line: &str, fence_char: char, min_len: usize) -> bool {
    let Some(rest) = strip_up_to_three_spaces(line) else {
        return false;
    };
    let count = rest.bytes().take_while(|&b| b == fence_char as u8).count();
    if count < min_len {
        return false;
    }
    rest[count..].bytes().all(|b| b == b' ' || b == b'\t')
}

/// Parses a CommonMark ATX heading (`#`..`######` with `<= 3` leading spaces).
pub fn parse_atx_heading(line: &str) -> Option<(usize, &str)> {
    let trimmed = strip_up_to_three_spaces(line)?;
    let level = trimmed.bytes().take_while(|&b| b == b'#').count();
    if level == 0 || level > 6 {
        return None;
    }
    let rest = &trimmed[level..];
    if !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    Some((level, rest.trim()))
}

/// Parses a CommonMark level-2 ATX heading (`## ` or `##\t`, `<= 3` leading spaces).
pub fn parse_h2_heading(line: &str) -> Option<&str> {
    match parse_atx_heading(line) {
        Some((2, text)) => Some(text),
        _ => None,
    }
}

/// Strips HTML comments (`<!-- ... -->`) outside inline backtick code spans.
/// Tracks multi-line comments via `in_comment`.
pub fn strip_html_comments(line: &str, mut in_comment: bool) -> (String, bool) {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;

    while !rest.is_empty() {
        if in_comment {
            if let Some(end_idx) = rest.find("-->") {
                rest = &rest[end_idx + 3..];
                in_comment = false;
            } else {
                rest = "";
            }
            continue;
        }

        if rest.starts_with('`') {
            let tick_len = rest.bytes().take_while(|&b| b == b'`').count();
            let after_open = &rest[tick_len..];
            if let Some(close_end) = find_matching_backtick_run(after_open, tick_len) {
                let span_len = tick_len + close_end;
                out.push_str(&rest[..span_len]);
                rest = &rest[span_len..];
            } else {
                out.push_str(&rest[..tick_len]);
                rest = after_open;
            }
            continue;
        }

        if rest.starts_with("<!--") {
            rest = &rest[4..];
            in_comment = true;
            continue;
        }

        let next_special = rest
            .char_indices()
            .find_map(|(idx, ch)| {
                if ch == '`' || (ch == '<' && rest[idx..].starts_with("<!--")) {
                    Some(idx)
                } else {
                    None
                }
            })
            .unwrap_or(rest.len());

        out.push_str(&rest[..next_special]);
        rest = &rest[next_special..];
    }

    (out, in_comment)
}

/// Finds the byte offset immediately after a matching backtick run of exact length `tick_len`.
fn find_matching_backtick_run(text: &str, tick_len: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let start = i;
            while i < bytes.len() && bytes[i] == b'`' {
                i += 1;
            }
            if i - start == tick_len {
                return Some(i);
            }
        } else {
            i += 1;
        }
    }
    None
}

fn is_abbreviation_before_dot(prefix: &str) -> bool {
    let token = prefix
        .rsplit(|c: char| c.is_whitespace() || matches!(c, '(' | '[' | '"' | '\''))
        .next()
        .unwrap_or("");
    if token.is_empty() {
        return false;
    }
    // Acronyms / dotted abbreviations like `e.g`, `i.e`, `u.s`.
    if token.contains('.') {
        return true;
    }
    matches!(
        token.to_ascii_lowercase().as_str(),
        "e.g"
            | "i.e"
            | "etc"
            | "vs"
            | "cf"
            | "al"
            | "mr"
            | "mrs"
            | "ms"
            | "dr"
            | "prof"
            | "sr"
            | "jr"
            | "st"
            | "no"
            | "fig"
            | "ref"
            | "approx"
            | "dept"
            | "inc"
            | "ltd"
            | "vol"
            | "v"
    )
}

/// Extracts the first sentence from `text`, avoiding splits on common
/// abbreviations (e.g. `e.g.`, `i.e.`, `etc.`, `Dr.`).
pub fn extract_first_sentence(text: &str) -> &str {
    let mut chars = text.char_indices().peekable();
    while let Some((idx, ch)) = chars.next() {
        if matches!(ch, '.' | '!' | '?')
            && let Some(&(_, next_ch)) = chars.peek()
            && next_ch.is_whitespace()
        {
            if ch == '.' && is_abbreviation_before_dot(&text[..idx]) {
                continue;
            }
            return &text[..=idx];
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commonmark_fence_rules() {
        assert_eq!(parse_opening_fence("```rust"), Some(('`', 3)));
        assert_eq!(parse_opening_fence("   ~~~md"), Some(('~', 3)));
        assert_eq!(parse_opening_fence("````md"), Some(('`', 4)));
        // 4 leading spaces or leading tab are indented code blocks, not fences.
        assert_eq!(parse_opening_fence("    ```rust"), None);
        assert_eq!(parse_opening_fence("\t```rust"), None);
        // Backtick info strings containing backticks are inline code spans.
        assert_eq!(parse_opening_fence("```inline```"), None);
        assert_eq!(parse_opening_fence("```a `b` c"), None);
        // Tilde fences allow backticks in info strings.
        assert_eq!(parse_opening_fence("~~~a `b`"), Some(('~', 3)));

        assert!(is_closing_fence("```", '`', 3));
        assert!(is_closing_fence("   ````   ", '`', 3));
        assert!(!is_closing_fence("```", '`', 4));
        assert!(!is_closing_fence("    ```", '`', 3));
        assert!(!is_closing_fence("```extra", '`', 3));
        assert!(!is_closing_fence("~~~", '`', 3));
    }

    #[test]
    fn strip_html_comments_preserves_inline_code_spans() {
        let (out, in_comment) = strip_html_comments("Use `<!--` to start a comment.", false);
        assert!(!in_comment);
        assert_eq!(out, "Use `<!--` to start a comment.");

        let (out2, in_comment2) =
            strip_html_comments("Keep ``<!-- raw -->`` <!-- drop --> end.", false);
        assert!(!in_comment2);
        assert_eq!(out2, "Keep ``<!-- raw -->``  end.");

        let (out3, in_comment3) = strip_html_comments("Start <!-- open", false);
        assert!(in_comment3);
        assert_eq!(out3, "Start ");

        let (out4, in_comment4) = strip_html_comments("still hidden --> visible", true);
        assert!(!in_comment4);
        assert_eq!(out4, " visible");
    }

    #[test]
    fn atx_heading_enforces_commonmark_indent() {
        assert_eq!(parse_atx_heading("## Title"), Some((2, "Title")));
        assert_eq!(parse_atx_heading("   ### Sub"), Some((3, "Sub")));
        assert_eq!(parse_atx_heading("    ## Not Heading"), None);
        assert_eq!(parse_atx_heading("\t## Not Heading"), None);
        assert_eq!(parse_atx_heading("##NoSpace"), None);
        assert_eq!(parse_h2_heading("## Only Two"), Some("Only Two"));
        assert_eq!(parse_h2_heading("### Three"), None);
    }

    #[test]
    fn extract_first_sentence_handles_abbreviations() {
        assert_eq!(
            extract_first_sentence("Handles files, e.g. Rust and TOML. Second sentence."),
            "Handles files, e.g. Rust and TOML."
        );
        assert_eq!(
            extract_first_sentence("Use i.e. strict checks! More details."),
            "Use i.e. strict checks!"
        );
        assert_eq!(
            extract_first_sentence("Ask Dr. Smith today. Follow up tomorrow."),
            "Ask Dr. Smith today."
        );
        assert_eq!(
            extract_first_sentence("Simple summary. Extra detail."),
            "Simple summary."
        );
    }
}
