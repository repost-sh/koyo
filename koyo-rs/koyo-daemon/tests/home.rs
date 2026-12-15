//! This user's folders, which `dirs` finds from `HOME`, the same wherever the process works: the
//! app works in its data folder (`work_in`), so a relative `HOME` would name a folder inside it
//! once it had moved there. The only test in its binary, as it sets the environment the whole
//! process reads.

use koyo_daemon::{data_dir, own_data_dir};

#[test]
fn a_relative_home_names_no_data_folder() {
    // SAFETY: the only test in this binary, so no other thread reads the environment.
    unsafe {
        std::env::set_var("HOME", "relative/home");
        std::env::remove_var("KOYO_DATA_DIR");
        std::env::remove_var("XDG_DATA_HOME");
    }
    assert_eq!(
        (own_data_dir(), data_dir()),
        (None, None),
        "a relative home names no data folder"
    );
}
