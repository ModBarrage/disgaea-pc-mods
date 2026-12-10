//! Synthetic PC script fixtures; no game bytes. Binary bounds of the codec alone.
use disgaea1_script_core::File;

fn talk() -> Vec<u8> {
    let mut bytes = vec![2, 0, 0, 0, 2, 0, 0, 0];
    bytes.extend([0, 0, 0, 0, 19, 0, 0, 0]);
    bytes.extend([0; 24]);
    bytes.extend([4, 0, 0, 0, 29, 0, 0, 0]);
    bytes.extend([0; 24]);
    bytes.extend([1, b'A', 0, 255, 1, b'B', 0, 255]);
    bytes
}

#[test]
fn malformed_offsets_and_filters_are_bounded() {
    let original = talk();
    for len in 0..original.len() {
        assert!(
            File::parse(&original[..len], "talk").is_err(),
            "prefix {len}"
        );
    }
    let mut alias = original.clone();
    alias[40..44].fill(0);
    assert_eq!(File::parse(&alias, "talk").unwrap_err().offset, Some(40));
    let mut filter = original;
    filter[20] = 5;
    assert_eq!(File::parse(&filter, "talk").unwrap_err().offset, Some(20));
}

#[test]
fn malformed_script_reports_return_length_and_conditional_bounds() {
    for (body, offset, message) in [
        (&[2, 1][..], 13, "top-level SCRIPT return has a body"),
        (
            &[7, 18, 0, 0, 2, 0],
            15,
            "SCRIPT conditional extends beyond its enclosing block",
        ),
        (
            &[7, 1, 0, 2, 2, 0],
            15,
            "SCRIPT comparison count exceeds conditional body",
        ),
    ] {
        let mut file = vec![1, 0, 0, 0, 0, 0, 0, 0, 7, 0, 0, 0];
        file.extend(body);
        file.resize(file.len().next_multiple_of(16), 0);
        let err = File::parse(&file, "script").unwrap_err();
        assert_eq!((err.offset, err.message.as_str()), (Some(offset), message));
    }
}
