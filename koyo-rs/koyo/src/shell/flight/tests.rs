use std::time::Duration;

use gpui_kit::{Bounds, point, px, size};

use super::{DISSOLVE, Look, Sprite, spring, stage_round};

/// A rectangle `width` by `height` at `x`, `y`.
fn at(x: f32, y: f32, width: f32, height: f32) -> Bounds<gpui_kit::Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
}

#[test]
fn a_spring_is_quick_off_the_mark_glides_in_and_never_overshoots() {
    assert!(spring(0.).abs() < f32::EPSILON);
    assert!(spring(0.25) > 0.6, "most of the way in its first quarter");
    let steps: Vec<f32> = (0..=20).map(|step| spring(step as f32 / 20.)).collect();
    assert!(
        steps.windows(2).all(|pair| pair[0] <= pair[1]),
        "it only goes on"
    );
    assert!(
        (spring(1.) - 1.).abs() < f32::EPSILON,
        "where it lands at its end"
    );
}

#[test]
fn a_sprite_goes_from_where_it_starts_to_where_it_lands_and_holds_there() {
    let length = Duration::from_millis(200);
    let (from, to) = (at(0., 0., 100., 20.), at(100., 200., 300., 220.));
    let sprite = Sprite::new(Look::Chip("app".into()), (from, to), (10., 12.), length);
    let (origin, shape, going) = sprite.at(Duration::ZERO);
    assert_eq!((origin, shape.size, going), (from.origin, from.size, true));
    assert!((shape.corners - 10.).abs() < f32::EPSILON);
    let (origin, shape, going) = sprite.at(length);
    assert_eq!((origin, shape.size, going), (to.origin, to.size, false));
    assert!((shape.corners - 12.).abs() < f32::EPSILON);
}

#[test]
fn a_cards_picture_shows_late_as_it_grows_and_goes_early_as_it_shrinks() {
    let length = Duration::from_millis(200);
    let (row, card) = (at(0., 0., 240., 30.), at(0., 0., 212., 212.));
    let look = || Look::Chip("app".into());
    let out = Sprite::new(look(), (row, card), (10., 12.), length).picture((0., 1.));
    assert!(out.at(length / 5).1.picture.abs() < f32::EPSILON, "not yet");
    assert!((out.at(length).1.picture - 1.).abs() < f32::EPSILON);
    let back = Sprite::new(look(), (card, row), (12., 10.), length).picture((1., 0.));
    assert!(
        back.at(length / 4).1.picture.abs() < f32::EPSILON,
        "gone first"
    );
}

#[test]
fn a_window_fades_onto_its_row_over_the_end_of_its_way_and_one_dissolves_its_card() {
    let length = Duration::from_millis(200);
    let (window, row) = (at(0., 0., 800., 600.), at(10., 10., 240., 30.));
    let look = || Look::Chip("app".into());
    let landing = Sprite::new(look(), (window, row), (16., 10.), length).landing();
    assert!(
        (landing.opacity(length / 2) - 1.).abs() < f32::EPSILON,
        "whole halfway"
    );
    assert!(landing.opacity(length * 3 / 4) < 1.);
    assert!(
        landing.opacity(length).abs() < f32::EPSILON,
        "gone as it lands"
    );

    let grown = Sprite::still(look(), row, 16.).over(look(), row);
    assert!(
        grown.opacity(Duration::ZERO).abs() < f32::EPSILON,
        "coming in"
    );
    assert!(
        grown.at(Duration::ZERO).2,
        "the card over it still dissolving"
    );
    assert!(!grown.at(DISSOLVE).2);
}

#[test]
fn a_stage_takes_in_what_flies_with_room_for_its_shadow() {
    let stage = stage_round(&[at(100., 100., 50., 50.), at(300., 20., 100., 100.)]);
    assert_eq!(stage, at(52., -28., 396., 226.));
}
