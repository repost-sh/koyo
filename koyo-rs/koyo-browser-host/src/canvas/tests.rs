use super::parse;

#[test]
fn what_the_watcher_says_is_a_colour_only_of_its_shape() {
    assert_eq!(parse("18 18 18"), Some([18, 18, 18]));
    assert_eq!(parse("255 255 255"), Some([255; 3]));
    assert_eq!(parse(""), None);
    assert_eq!(parse("red"), None);
    assert_eq!(parse("1 2"), None);
    assert_eq!(parse("1 2 3 4"), None);
}
