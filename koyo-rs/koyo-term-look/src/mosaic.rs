//! The smooth mosaics of Symbols for Legacy Computing, U+1FB3C to U+1FB67, after Ghostty's
//! `SmoothMosaic`: each a polygon through the corners and the thirds of a cell's sides that a
//! picture of four rows of three marks with `#`, `-` left empty.

use crate::canvas::{Canvas, Fraction, ON};
use crate::geometry::at;

/// U+1FB3C to U+1FB67, each four rows of three, top to bottom.
const PICTURES: [&[u8; 12]; 44] = [
    b"------#--##-",
    b"------#--###",
    b"---#--#--##-",
    b"---#--##-###",
    b"#--#--##-##-",
    b"-###########",
    b"--##########",
    b"-##-########",
    b"--#-########",
    b"-##-##-#####",
    b"-----#######",
    b"--------#-##",
    b"--------####",
    b"-----#--#-##",
    b"-----#-#####",
    b"--#--#-##-##",
    b"##-#########",
    b"#--#########",
    b"##-##-######",
    b"#--##-######",
    b"##-##-##-###",
    b"---#--######",
    b"#########-##",
    b"#########--#",
    b"######-##-##",
    b"######-##--#",
    b"###-##-##-##",
    b"##-#--------",
    b"####--------",
    b"##-#--#-----",
    b"#####-#-----",
    b"##-##-#--#--",
    b"#######-----",
    b"###########-",
    b"##########--",
    b"########-##-",
    b"########-#--",
    b"#####-##-##-",
    b"-##--#------",
    b"###--#------",
    b"-##--#--#---",
    b"###-##--#---",
    b"-##-##--#--#",
    b"######--#---",
];

pub(crate) fn draw(cp: u32, canvas: &mut Canvas) {
    let Some(picture) = PICTURES.get(cp.wrapping_sub(0x1FB3C) as usize) else {
        return;
    };
    let on = |row: usize, col: usize| picture[row * 3 + col] == b'#';
    let (w, h) = (canvas.w(), canvas.h());
    let (upper, lower) = (
        Fraction::THIRD.of(canvas.height),
        Fraction::TWO_THIRDS.of(canvas.height),
    );
    let center = Fraction::HALF.of(canvas.width);
    let corners = [
        (on(0, 0), at(0., 0.)),
        (on(1, 0) && !(on(0, 0) && on(2, 0)), at(0., upper)),
        (on(2, 0) && !(on(1, 0) && on(3, 0)), at(0., lower)),
        (on(3, 0), at(0., h)),
        (on(3, 1) && !(on(3, 0) && on(3, 2)), at(center, h)),
        (on(3, 2), at(w, h)),
        (on(2, 2) && !(on(3, 2) && on(1, 2)), at(w, lower)),
        (on(1, 2) && !(on(2, 2) && on(0, 2)), at(w, upper)),
        (on(0, 2), at(w, 0.)),
        (on(0, 1) && !(on(0, 2) && on(0, 0)), at(center, 0.)),
    ];
    let points = corners.iter().filter(|(on, _)| *on).map(|&(_, p)| p).collect();
    canvas.polygon(points, ON);
}
