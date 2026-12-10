//! Public parser and member reader behavior with synthetic archives.

#![forbid(unsafe_code)]

use pspfsv1_core::{Archive, Error};
use std::io::{self, Cursor, Read, Seek, SeekFrom};

fn header(count: u64) -> Vec<u8> {
    let mut bytes = b"PSPFS_V1".to_vec();
    bytes.extend(count.to_le_bytes());
    bytes
}

fn record(name: &[u8], decompressed_size: u32, stored_len: u32, offset: u32) -> [u8; 52] {
    let mut row = [0; 52];
    row[..name.len()].copy_from_slice(name);
    row[40..44].copy_from_slice(&decompressed_size.to_le_bytes());
    row[44..48].copy_from_slice(&stored_len.to_le_bytes());
    row[48..52].copy_from_slice(&offset.to_le_bytes());
    row
}

#[test]
fn preserves_indices_and_duplicate_names_in_directory_order() {
    let mut bytes = header(3);
    bytes.extend(record(b"DUMMY.DAT", 80, 2, 177));
    bytes.extend(record(b"dummy.dat", 0, 3, 173));
    bytes.extend(record(b"DUMMY.DAT", 0, 2, 174));
    bytes.extend(b"_abc_de!");
    let mut source = Cursor::new(bytes);
    source.set_position(171);
    let mut archive = Archive::open(source).unwrap();
    let entries = archive.entries();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].index, 0);
    assert_eq!(entries[0].name, "DUMMY.DAT");
    assert_eq!(entries[0].decompressed_size, 80);
    assert_eq!(entries[0].stored_len, 2);
    assert_eq!(entries[0].offset, 177);
    assert_eq!(
        archive
            .entries_named("DUMMY.DAT")
            .map(|entry| entry.index)
            .collect::<Vec<_>>(),
        [0, 2]
    );
    assert_eq!(archive.entries_named("dummy.dat").next().unwrap().index, 1);
    assert!(archive.entries_named("missing").next().is_none());

    for (index, expected) in [(1, &b"abc"[..]), (0, &b"de"[..]), (2, &b"bc"[..])] {
        let mut bytes = Vec::new();
        archive
            .member(index)
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        assert_eq!(bytes, expected);
    }
    assert!(matches!(
        archive.member(3),
        Err(Error::InvalidIndex { index: 3 })
    ));
    assert!(matches!(
        archive.member(9),
        Err(Error::InvalidIndex { index: 9 })
    ));
}

#[test]
fn accepts_distinct_entries_sharing_a_payload() {
    let mut bytes = header(2);
    bytes.extend(record(b"FIRST", 0, 3, 120));
    bytes.extend(record(b"SECOND", 0, 3, 120));
    bytes.extend(b"abc");
    let mut archive = Archive::open(Cursor::new(bytes)).unwrap();
    for index in [0, 1] {
        let mut payload = Vec::new();
        archive
            .member(index)
            .unwrap()
            .read_to_end(&mut payload)
            .unwrap();
        assert_eq!(payload, b"abc");
    }
}

#[test]
fn accepts_empty_directory_and_an_empty_member_at_eof() {
    assert!(
        Archive::open(Cursor::new(header(0)))
            .unwrap()
            .entries()
            .is_empty()
    );
    let mut bytes = header(1);
    bytes.extend(record(b"EMPTY.DAT", 0, 0, 68));
    let mut archive = Archive::open(Cursor::new(bytes)).unwrap();
    assert_eq!(archive.member(0).unwrap().read(&mut [0]).unwrap(), 0);
}

#[test]
fn distinguishes_short_header_wrong_magic_and_unsupported_count() {
    assert!(matches!(
        Archive::open(Cursor::new(&b"PS_FS_V1"[..])),
        Err(Error::MissingHeader)
    ));
    let mut bytes = header(0);
    bytes[..8].copy_from_slice(b"NOT_PSPF");
    assert!(matches!(
        Archive::open(Cursor::new(bytes)),
        Err(Error::WrongMagic)
    ));
    assert!(matches!(
        Archive::open(Cursor::new(header(1_u64 << 32))),
        Err(Error::UnsupportedCount { upper_word: 1 })
    ));
}

#[test]
fn rejects_short_directory_and_large_counts_before_reading_entries() {
    let mut bytes = header(1);
    bytes.extend([0; 51]);
    assert!(matches!(
        Archive::open(Cursor::new(bytes)),
        Err(Error::IncompleteDirectory)
    ));
    assert!(matches!(
        Archive::open(Cursor::new(header(u64::from(u32::MAX)))),
        Err(Error::IncompleteDirectory)
    ));
    let mut bytes = header(2);
    bytes.extend(record(b"", 0, 0, 120));
    assert!(matches!(
        Archive::open(Cursor::new(bytes)),
        Err(Error::IncompleteDirectory)
    ));
}

#[test]
fn reports_record_read_eof_after_a_passing_length_check() {
    #[derive(Debug)]
    struct ShortDirectory(Cursor<Vec<u8>>);

    impl Read for ShortDirectory {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.0.read(buf)
        }
    }

    impl Seek for ShortDirectory {
        fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
            // Advertise a complete directory, then supply a short record on read.
            let from = if from == SeekFrom::End(0) {
                SeekFrom::End(1)
            } else {
                from
            };
            self.0.seek(from)
        }
    }

    let mut bytes = header(1);
    bytes.extend([0; 51]);
    assert!(matches!(
        Archive::open(ShortDirectory(Cursor::new(bytes))),
        Err(Error::IncompleteDirectory)
    ));
}

#[test]
fn rejects_malformed_names_at_their_directory_index() {
    for name in [
        &b""[..],
        &[b'A'; 40],
        &b"A\xff"[..],
        "é".as_bytes(),
        &b"A\0Z"[..],
    ] {
        let mut bytes = header(2);
        bytes.extend(record(b"OK", 0, 0, 120));
        bytes.extend(record(name, 0, 0, 120));
        assert!(matches!(
            Archive::open(Cursor::new(bytes)),
            Err(Error::InvalidName { index: 1 })
        ));
    }
}

#[test]
fn rejects_ranges_inside_the_directory_or_past_eof() {
    for (offset, length) in [(119, 0), (120, 1), (121, 0), (u32::MAX - 2, 6)] {
        let mut bytes = header(2);
        bytes.extend(record(b"FIRST.DAT", 0, 0, 120));
        bytes.extend(record(b"MEMBER.DAT", 0, length, offset));
        assert!(matches!(
            Archive::open(Cursor::new(bytes)),
            Err(Error::InvalidRange { index: 1 })
        ));
    }
}

#[test]
fn preserves_underlying_io_errors() {
    #[derive(Debug)]
    struct FailedSeek;
    impl Read for FailedSeek {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            unreachable!()
        }
    }
    impl Seek for FailedSeek {
        fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
            Err(io::ErrorKind::PermissionDenied.into())
        }
    }
    #[derive(Debug)]
    struct FailedRead(Cursor<[u8; 16]>);
    impl Read for FailedRead {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::ErrorKind::PermissionDenied.into())
        }
    }
    impl Seek for FailedRead {
        fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
            self.0.seek(from)
        }
    }

    assert!(matches!(
        Archive::open(FailedSeek),
        Err(Error::Io(error)) if error.kind() == io::ErrorKind::PermissionDenied
    ));
    assert!(matches!(
        Archive::open(FailedRead(Cursor::new([0; 16]))),
        Err(Error::Io(error)) if error.kind() == io::ErrorKind::PermissionDenied
    ));
}

#[test]
fn writer_preserves_physical_order_and_aliases_then_detaches_an_edited_alias() {
    use pspfsv1_core::{Group, Layout, Member, write_archive};
    use std::io::{Cursor, Read};

    let rows = [
        Member {
            name: "ALIAS_A",
            decompressed_size: 6,
        },
        Member {
            name: "NEIGHBOR",
            decompressed_size: 0,
        },
        Member {
            name: "ALIAS_B",
            decompressed_size: 6,
        },
    ];
    let layout = Layout {
        sectors: true,
        groups: vec![
            Group {
                indices: vec![1],
                extra_zeros: 512,
            },
            Group {
                indices: vec![0, 2],
                extra_zeros: 0,
            },
        ],
        tail_zeros: 0,
    };
    let unchanged: &[&[u8]] = &[b"same", b"neighbor", b"same"];
    let mut stored = Vec::new();
    write_archive(&mut stored, &rows, &layout, |i| {
        Ok(Cursor::new(unchanged[i]))
    })
    .unwrap();
    let mut a = pspfsv1_core::Archive::open(Cursor::new(&stored)).unwrap();
    assert_eq!(
        a.entries().iter().map(|e| e.offset).collect::<Vec<_>>(),
        [1536, 1024, 1536]
    );
    assert_eq!(a.layout().unwrap(), layout);
    assert_eq!(stored.len(), 2048);

    let changed: &[&[u8]] = &[b"same", b"neighbor", b"different and longer"];
    let mut edited = Vec::new();
    write_archive(&mut edited, &rows, &layout, |i| Ok(Cursor::new(changed[i]))).unwrap();
    let mut reread = pspfsv1_core::Archive::open(Cursor::new(edited)).unwrap();
    assert_eq!(
        reread
            .entries()
            .iter()
            .map(|e| e.offset)
            .collect::<Vec<_>>(),
        [1536, 1024, 2048]
    );
    for (i, want) in changed.iter().enumerate() {
        let mut bytes = Vec::new();
        reread.member(i).unwrap().read_to_end(&mut bytes).unwrap();
        assert_eq!(&bytes, want);
    }
}

#[test]
fn editing_first_alias_keeps_the_other_two_shared() {
    use pspfsv1_core::{Group, Layout, Member, write_archive};
    let mut bytes = Vec::new();
    let payloads: [&[u8]; 3] = [b"edit", b"same", b"same"];
    write_archive(
        &mut bytes,
        &[
            Member {
                name: "A",
                decompressed_size: 0,
            },
            Member {
                name: "B",
                decompressed_size: 0,
            },
            Member {
                name: "C",
                decompressed_size: 0,
            },
        ],
        &Layout {
            groups: vec![Group {
                indices: vec![0, 1, 2],
                extra_zeros: 0,
            }],
            ..Layout::default()
        },
        |i| Ok(Cursor::new(payloads[i])),
    )
    .unwrap();
    let mut read = Archive::open(Cursor::new(bytes)).unwrap();
    assert_ne!(read.entries()[0].offset, read.entries()[1].offset);
    assert_eq!(read.entries()[1].offset, read.entries()[2].offset);
    for (index, want) in payloads.iter().enumerate() {
        let mut got = Vec::new();
        read.member(index).unwrap().read_to_end(&mut got).unwrap();
        assert_eq!(&got, want);
    }
}

#[test]
fn names_the_known_alternate_magic_at_zero() {
    let mut bytes = header(0);
    bytes[..8].copy_from_slice(b"PS_FS_V1");
    let error = Archive::open(Cursor::new(bytes)).unwrap_err().to_string();
    assert!(
        error.contains("unsupported PS_FS_V1") && error.contains("0x0"),
        "{error}"
    );
}
