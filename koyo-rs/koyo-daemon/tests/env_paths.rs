//! The data folder `KOYO_DATA_DIR` names, the same wherever the process works: the app works in
//! that folder (`work_in`), so a relative one would name a folder inside it once it had moved
//! there. The only test in its binary, as it sets the environment the whole process reads.

use std::path::Path;

use koyo_daemon::{data_dir, work_in};

#[test]
fn the_data_folder_is_the_same_after_the_move_into_it_and_a_relative_one_is_none() {
    let scratch = Path::new(env!("KOYO_TARGET_DIR"))
        .join("test-paths")
        .join(format!("env-paths-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).unwrap();
    let scratch = std::fs::canonicalize(&scratch).unwrap();

    // SAFETY: the only test in this binary, so no other thread reads the environment.
    unsafe { std::env::set_var("KOYO_DATA_DIR", "relative/data") };
    let before = data_dir();
    work_in(&scratch).unwrap();
    assert_eq!(
        (before, data_dir()),
        (None, None),
        "a relative folder names none, before the move or after"
    );

    // SAFETY: the only test in this binary, so no other thread reads the environment.
    unsafe { std::env::set_var("KOYO_DATA_DIR", &scratch) };
    let before = data_dir();
    work_in(&scratch.join("moved")).unwrap();
    assert_eq!(
        (before, data_dir()),
        (Some(scratch.clone()), Some(scratch.clone())),
        "an absolute folder is itself, before the move and after"
    );
    std::fs::remove_dir_all(&scratch).unwrap();
}
