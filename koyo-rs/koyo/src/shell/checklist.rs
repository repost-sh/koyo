//! A checklist as Koyo draws one (`crate::checklist`): each line's mark beside its words, level
//! with their first line, what's said beside the words after them, quieter, or under them where
//! the line hasn't the room, and how much of what a line says is done as a bar under it where
//! that's counted: a spinner while what it says is under way (`modal::wheel`), a check
//! once it's done, an X where it failed, the three the same size. A step's mark is under the
//! words of the line it's a step of; a line said as it is, with no mark, starts where a marked
//! line's words do, so a line's words keep their place as its mark comes, changes or goes; a line
//! said in place of a wait, as a sheet's while its host answers, turns beside a spinner until what
//! took its place says it (`waited`). Add Server's sheet and a move's, the Environment panel, and
//! the rows that say how something stands draw their lines here.

use gpui_kit::assets::IconName;
use gpui_kit::component::Size;
use gpui_kit::{AnyElement, Div, IntoElement, ParentElement as _, Styled as _, div, px, relative};

use super::{cut_to_fit, icon};
use crate::checklist::{Line, Mark};
use crate::modal;
use crate::theme::Palette;

/// Between a mark and its words.
const GAP: f32 = 8.;
/// Between a line's words and what's said beside them.
const ASIDE: f32 = 6.;
/// How thick a bar of how much is done is, and the room over and under it.
const BAR: f32 = 3.;
/// Between a checklist's lines.
const SPACING: f32 = 4.;
/// How tall a line of a sheet's or a panel's checklist is.
const TEXT_LINE: f32 = 20.;
/// What a mark's room holds to be a line of words tall: a space of no width.
const NO_WIDTH: &str = "\u{200B}";

/// How big a checklist's words are, and its marks with them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scale {
    /// A sheet's or a panel's words, a line each as tall as the sheet's lines.
    Text,
    /// A row's small words, as under a worktree's branch or a setting's name, as tall as a line
    /// of them is wherever else they're said, so a row's line keeps its place when what it says
    /// stops being under way.
    Small,
}

impl Scale {
    /// How big a mark is.
    pub fn mark(self) -> f32 {
        match self {
            Scale::Text => 14.,
            Scale::Small => 12.,
        }
    }

    /// Words of this size.
    fn words(self, words: Div) -> Div {
        match self {
            Scale::Text => words.text_sm().line_height(px(TEXT_LINE)),
            Scale::Small => words.text_xs(),
        }
    }

    /// How far a marked line's words are from its mark's start: where a step's mark goes, and
    /// what's said under a line, so it starts under that line's words.
    pub fn indent(self) -> f32 {
        self.mark() + GAP
    }
}

/// The lines of a checklist, `lines`, in the sheet's or a panel's words.
pub fn checklist(lines: &[Line], p: Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(SPACING))
        .text_color(p.text)
        .children(lines.iter().map(|said| line(said, Scale::Text, p)))
}

/// A line of a checklist, `said`, at `scale`: beside its mark, or, with none, where a marked
/// line's words start; a step under the words of the line it's a step of.
pub fn line(said: &Line, scale: Scale, p: Palette) -> Div {
    let step = if said.step { scale.indent() } else { 0. };
    let words = words(said, p);
    match said.mark {
        Some(mark) => marked(mark, words, scale, p).pl(px(step)),
        None => scale.words(div().pl(px(step + scale.indent()))).child(words),
    }
}

/// A line's words, and what's said beside them, quieter, or under them where the line hasn't the
/// room.
fn words(said: &Line, p: Palette) -> AnyElement {
    let Some(aside) = &said.aside else {
        return said.words.clone().into_any_element();
    };
    (div().flex().flex_wrap().gap_x(px(ASIDE)))
        .child(said.words.clone())
        .child(div().text_color(p.muted).child(aside.clone()))
        .into_any_element()
}

/// How much of what a line says is done, `share` of it, as a bar under the line's words, at
/// `scale`, as a chat's details card shows how full its context is.
pub fn bar(share: f32, scale: Scale, p: Palette) -> Div {
    let done = div().h_full().rounded_full().bg(p.accent).w(relative(share));
    let track = div().h(px(BAR)).w_full().rounded_full().bg(p.hairline).child(done);
    div().pl(px(scale.indent())).py(px(BAR)).child(track)
}

/// A line said in place of a wait, `said`, at `scale`: beside its mark while it has one, as while
/// what it says is under way, and once it has none, as words with no room for a mark, as what
/// took the wait's place says.
pub fn waited(said: &Line, scale: Scale, p: Palette) -> Div {
    match said.mark {
        Some(_) => line(said, scale, p),
        None => scale.words(div()).child(said.words.clone()),
    }
}

/// A line, `said`, among words of another size than a checklist's, in their size and colour, cut
/// to fit: its words beside its mark, `scale`'s size, as a download's state under its name; or,
/// with no mark, its words alone.
pub fn inline(said: &Line, scale: Scale, p: Palette) -> Div {
    let words = cut_to_fit(said.words.clone());
    let Some(mark) = said.mark else {
        return words;
    };
    (div().min_w_0().flex().items_center().gap(px(GAP)))
        .child(div().flex_shrink_0().child(self::mark(mark, scale.mark(), p)))
        .child(words)
}

/// `words` at `scale`, beside the mark of what they say standing as `mark` says. The mark's room
/// is a line of words of the same size with nothing in it but a space of no width, so it's as
/// tall as the words' first line, whatever the text's style makes that, and the mark stands
/// level with it.
fn marked(mark: Mark, words: impl IntoElement, scale: Scale, p: Palette) -> Div {
    let level = div().absolute().inset_0().flex().items_center();
    let room = scale
        .words(div())
        .relative()
        .flex_shrink_0()
        .w(px(scale.mark()))
        .child(NO_WIDTH)
        .child(level.child(self::mark(mark, scale.mark(), p)));
    div()
        .flex()
        .items_start()
        .gap(px(GAP))
        .child(room)
        .child(scale.words(div().flex_1().min_w_0()).child(words))
}

/// The mark of what stands as `mark` says, `size` across.
pub fn mark(mark: Mark, size: f32, p: Palette) -> AnyElement {
    match mark {
        Mark::Working => modal::wheel(Size::Size(px(size)), p.muted).into_any_element(),
        Mark::Done => icon(IconName::CircleCheck, size).text_color(p.added).into_any_element(),
        Mark::Failed => icon(IconName::CircleX, size).text_color(p.removed).into_any_element(),
    }
}
