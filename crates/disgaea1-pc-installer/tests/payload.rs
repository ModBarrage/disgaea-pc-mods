//! The payload (SPEC B30-B31): the list `build.rs` holds a payload folder to is the list Setup
//! checks the embedded files against.

use disgaea1_pc_installer::expected_paths;

const RELEASE: [&str; 7] = include!("../src/release-paths.in");

#[test]
fn the_build_scripts_list_is_the_installers() {
    assert_eq!(RELEASE.map(str::to_owned).to_vec(), expected_paths());
}
