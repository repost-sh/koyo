use super::*;

fn code() -> JoinCode {
    "KOYO:100.101.102.103:6278/48219937".parse().unwrap()
}

/// The QR code of the code the spec shows, `#` a dark module, as Core Image's QR detector read
/// it back when it was taken: `KOYO:100.101.102.103:6278/48219937`.
const PICTURE: &str = "
#######.###.#.##..#######
#.....#.###..####.#.....#
#.###.#..##..##.#.#.###.#
#.###.#.#.#.#.....#.###.#
#.###.#...#.#.....#.###.#
#.....#......#....#.....#
#######.#.#.#.#.#.#######
........##....##.........
#.##.###....#...#.#..#.##
#.##...##..#...#..#.#....
##.##.##.#.##.##..####.#.
.#.##..#.##.#.#.#...##...
#.....###..#.####.######.
.#.##..###.#..####..####.
.#..###..##.#..#...#.#.##
#..#.#......#...###....##
...#.##.##.#.##.#####..##
........##..###.#...#.###
#######.#..##..##.#.##..#
#.....#.##..##..#...#....
#.###.#....#.##.#####.###
#.###.#.#.#.#.##.##.....#
#.###.#.#.##.##...#.####.
#.....#..#.....#.#..###.#
#######.##..#..#.....##.#
";

#[test]
fn the_spec_codes_modules_are_the_picture() {
    let picture: Vec<String> = (modules(&code()).unwrap().iter())
        .map(|row| {
            row.iter()
                .map(|dark| if *dark { '#' } else { '.' })
                .collect()
        })
        .collect();
    assert_eq!(picture.join("\n"), PICTURE.trim());
}

#[test]
fn a_terminal_draws_two_rows_of_modules_a_line_dark_on_light_inside_the_quiet_zone() {
    let modules = [
        vec![true, false, true],
        vec![false, true, true],
        vec![true, true, false],
    ];
    let light = " ".repeat(11);
    let lines = [
        light.clone(),
        light.clone(),
        "    ▀▄█    ".to_owned(),
        "    ▀▀     ".to_owned(),
        light.clone(),
        light,
    ];
    let expected: Vec<String> = (lines.iter())
        .map(|line| format!("\x1b[38;5;16;48;5;231m{line}\x1b[0m"))
        .collect();
    assert_eq!(drawn(&modules), expected.join("\n"));
}
