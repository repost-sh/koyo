use tree_sitter::{Language as Grammar, Node, Parser};

use crate::language::ParseFailed;

use super::{Spot, spots_in};

/// A file held to the check other than Rust, by the grammar it's written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Text {
    /// The agent host's.
    TypeScript,
    Tsx,
    /// The phone app's.
    Swift,
    /// A script a shipped build carries and runs, whose words a terminal or a panel shows.
    Shell,
}

/// What a node of a file's tree is, for the check.
enum Piece {
    /// A string's text as it's written.
    Written,
    /// An escape in a string, which may stand for an ellipsis.
    Escape,
    /// What holds no string a person reads: a comment.
    Silent,
    /// Neither, so its children are looked at.
    Within,
}

impl Text {
    fn grammar(self) -> Grammar {
        match self {
            Self::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Self::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Self::Swift => tree_sitter_swift::LANGUAGE.into(),
            Self::Shell => tree_sitter_bash::LANGUAGE.into(),
        }
    }

    fn piece(self, node: Node<'_>) -> Piece {
        match (self, node.kind()) {
            (_, "comment" | "multiline_comment") => Piece::Silent,
            (Self::TypeScript | Self::Tsx, "string_fragment")
            | (
                Self::Swift,
                "line_str_text" | "multi_line_str_text" | "raw_str_part" | "raw_str_end_part",
            ) => Piece::Written,
            (Self::TypeScript | Self::Tsx, "escape_sequence") | (Self::Swift, "str_escaped_char") => {
                Piece::Escape
            }
            (Self::Shell, _) if node.child_count() == 0 => Piece::Written,
            _ => Piece::Within,
        }
    }
}

/// The ellipses in the strings of `text`, written as `kind`: every word of a script.
pub fn spots(kind: Text, text: &str) -> Result<Vec<Spot>, ParseFailed> {
    let mut parser = Parser::new();
    parser
        .set_language(&kind.grammar())
        .map_err(ParseFailed::Grammar)?;
    let tree = parser.parse(text, None).ok_or(ParseFailed::Abandoned)?;
    let mut spots = Vec::new();
    visit(kind, tree.root_node(), text, &mut spots);
    Ok(spots)
}

fn visit(kind: Text, node: Node<'_>, text: &str, spots: &mut Vec<Spot>) {
    match kind.piece(node) {
        Piece::Written => spots.extend(spots_in(text, node.byte_range(), false)),
        Piece::Escape => spots.extend(spots_in(text, node.byte_range(), true)),
        Piece::Silent => {}
        Piece::Within => {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                visit(kind, child, text, spots);
            }
        }
    }
}
