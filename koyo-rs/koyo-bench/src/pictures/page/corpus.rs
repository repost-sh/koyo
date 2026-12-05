//! The words the article page is set in: this repository's docs, their headings for its
//! contents and their prose, markup taken out, for its body.

use std::fs;
use std::path::Path;

use anyhow::{Context as _, Result};

pub struct Corpus {
    pub headings: Vec<String>,
    pub paragraphs: Vec<String>,
}

impl Corpus {
    /// Every `docs/*.md` of the checkout, in name order.
    pub fn load(checkout: &Path) -> Result<Corpus> {
        let dir = checkout.join("docs");
        let mut files: Vec<_> = fs::read_dir(&dir)
            .with_context(|| format!("listing {}", dir.display()))?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.extension().is_some_and(|extension| extension == "md"))
            .collect();
        files.sort();
        let mut corpus = Corpus {
            headings: Vec::new(),
            paragraphs: Vec::new(),
        };
        for file in files {
            let text =
                fs::read_to_string(&file).with_context(|| format!("reading {}", file.display()))?;
            corpus.take(&text);
        }
        Ok(corpus)
    }

    fn take(&mut self, markdown: &str) {
        let mut paragraph = String::new();
        let mut in_code = false;
        for line in markdown.lines().map(str::trim) {
            if line.starts_with("```") {
                in_code = !in_code;
                continue;
            }
            let ends_paragraph = in_code || line.is_empty() || line.starts_with(['#', '|', '-']);
            if ends_paragraph && !paragraph.is_empty() {
                self.paragraphs.push(std::mem::take(&mut paragraph));
            }
            if in_code {
                continue;
            }
            if let Some(heading) = line.strip_prefix('#') {
                self.headings.push(plain(heading.trim_start_matches('#').trim()));
            } else if !ends_paragraph {
                if !paragraph.is_empty() {
                    paragraph.push(' ');
                }
                paragraph.push_str(&plain(line));
            }
        }
        if !paragraph.is_empty() {
            self.paragraphs.push(paragraph);
        }
    }

    /// Paragraphs from the first, until there are `characters` of them.
    pub fn body(&self, characters: usize) -> String {
        let mut body = String::new();
        for paragraph in &self.paragraphs {
            if body.len() >= characters {
                break;
            }
            body.push_str(paragraph);
            body.push_str("\n\n");
        }
        body
    }
}

/// Markdown's markup taken out of a line: emphasis and code marks, and links down to their
/// text.
fn plain(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ']' if chars.peek() == Some(&'(') => {
                for skipped in chars.by_ref() {
                    if skipped == ')' {
                        break;
                    }
                }
            }
            '*' | '`' | '[' | ']' => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_comes_out_and_prose_is_joined_into_paragraphs() {
        let mut corpus = Corpus {
            headings: Vec::new(),
            paragraphs: Vec::new(),
        };
        corpus.take(
            "# The **switcher**\n\nIt shows [each tab](tabs.md) as `a picture`,\nkept small.\n\n\
             ```rust\nlet x = 1;\n```\n| a | b |\nLast one.\n",
        );
        assert_eq!(corpus.headings, ["The switcher"]);
        assert_eq!(
            corpus.paragraphs,
            ["It shows each tab as a picture, kept small.", "Last one."]
        );
    }
}
