//! Independent malformed-fixture witnesses for IMY offsets and output limits.
#![forbid(unsafe_code)]

use disgaea1_imy_core::{Stream, compress_words};

fn frame(op: u8, data: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0; 35];
    bytes[..16].copy_from_slice(b"IMY\0\x22\0\0\0\x02\0\x10\x08\x01\0\0\0");
    bytes[32] = 1;
    bytes[34] = op;
    bytes.extend(data);
    bytes
}

#[test]
fn rejects_overrun_short_literal_and_uninitialized_references() {
    for (op, data, why) in [
        (1, &[7, 9, 11, 13][..], "command exceeds the decoded size"),
        (0, &[7][..], "literal read exceeds the input"),
        (
            0x10,
            &[7, 9][..],
            "literal lookback precedes consumed literals",
        ),
        (0xC0, &[7, 9][..], "spatial lookback precedes decoded words"),
    ] {
        let err = Stream::parse(&frame(op, data)).unwrap_err();
        assert_eq!(err.offset, 34);
        assert!(err.to_string().contains(why), "{err}");
    }
}

#[test]
fn names_unheld_methods_and_retains_unknown_header_values() {
    let mut bytes = frame(0, &[7, 9]);
    bytes[10] = 3;
    let err = Stream::parse(&bytes).unwrap_err();
    assert_eq!(err.offset, 10);
    assert!(err.to_string().contains("unsupported IMY method 0x03"));
    bytes[10] = 16;
    bytes[18] = 0xED;
    let s = Stream::parse(&bytes).unwrap();
    let encoded = s.reencode(&[11, 13]).unwrap();
    assert_eq!(encoded[18], 0xED);
    assert_eq!(s.original(), bytes);
    assert_eq!(Stream::parse(&encoded).unwrap().decode().unwrap(), [11, 13]);
    assert!(compress_words(&[2], 2).is_err());
}
