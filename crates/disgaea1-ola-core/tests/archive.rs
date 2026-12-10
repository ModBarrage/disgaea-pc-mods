//! Synthetic plain layouts, offset bounds and compressed rewrite behavior.
#![forbid(unsafe_code)]

use disgaea1_ola_core::{Archive, CHUNK_SIZE, Cola, Kind, Member, encode};

#[test]
fn sola_and_km3_keep_id_tables_and_member_extents() {
    let sola = [2, 0, 0, 0, 16, 0, 0, 0, 32, 0, 0, 0, 0x34, 0x12, 0xCD, 0xAB]
        .into_iter()
        .chain([0x50; 16])
        .chain([0xCE; 16])
        .collect::<Vec<_>>();
    let s = Archive::parse(&sola, Kind::Sola).unwrap();
    assert_eq!(s.entries()[0].id, Some(0x1234));
    assert_eq!(s.entries()[1].id, Some(0xABCD));
    assert_eq!(s.member(0), Some([0x50; 16].as_slice()));
    assert_eq!(s.member(1), Some([0xCE; 16].as_slice()));
    assert_eq!(s.write().unwrap(), sola);
    assert!(Archive::parse(&sola, Kind::Ola).is_err());

    let mut km3 = vec![0; 32];
    km3[..20].copy_from_slice(&[
        2, 0, 0, 0, 32, 0, 0, 0, 16, 0, 0, 0, 32, 0, 0, 0, 9, 0, 15, 0,
    ]);
    km3.extend([0xA5; 16]);
    km3.extend([0xBA; 32]);
    let k = Archive::parse(&km3, Kind::Km3).unwrap();
    assert_eq!(k.entries()[0].id, Some(9));
    assert_eq!(k.entries()[1].id, Some(15));
    assert_eq!(k.member(0), Some([0xA5; 16].as_slice()));
    assert_eq!(k.member(1), Some([0xBA; 32].as_slice()));
    assert_eq!(k.write().unwrap(), km3);
    assert_eq!(
        Archive::parse(&km3[..79], Kind::Km3).unwrap_err().offset,
        12
    );
}

#[test]
fn scene_framing_refuses_precise_extent_and_header_errors() {
    let members = [Member {
        id: None,
        data: &[0xa5; 16],
    }; 4];
    let bytes = encode(Kind::Scene, &members).unwrap();
    assert_eq!(
        Archive::parse(&bytes, Kind::Scene).unwrap().entries(),
        members
    );
    assert!(Archive::parse(&bytes, Kind::Ola).is_err());
    assert!(Archive::parse(&bytes, Kind::Sola).is_err());
    assert!(Archive::parse(&bytes, Kind::Km3).is_err());
    assert!(Cola::parse(&bytes).is_err());
    for (at, byte, reason) in [
        (0, 3, "scene primary count"),
        (1, 1, "scene reserved"),
        (2, 2, "scene secondary-pass flag"),
        (4, 1, "scene animation"),
        (6, 1, "scene reserved"),
        (8, 80, "scene size"),
        (12, 16, "first scene member"),
        (16, 32, "scene member must be nonempty"),
        (16, 49, "scene member must be nonempty"),
        (16, 112, "scene member must be nonempty"),
        (29, 1, "scene header padding"),
    ] {
        let mut changed = bytes.clone();
        changed[at] = byte;
        let e = Archive::parse(&changed, Kind::Scene).unwrap_err();
        assert_eq!(e.offset, at);
        assert!(e.to_string().contains(reason), "{e}");
    }
    let mut wrong_pass = bytes;
    wrong_pass[2] = 1;
    assert_eq!(
        Archive::parse(&wrong_pass, Kind::Scene).unwrap_err().offset,
        12
    );

    let mut two_passes = encode(Kind::Scene, &[members[0]; 8]).unwrap();
    // The eighth offset repeats the seventh, leaving the seventh extent empty.
    two_passes.copy_within(36..40, 40);
    assert_eq!(
        Archive::parse(&two_passes, Kind::Scene).unwrap_err().offset,
        40
    );

    let mut id = members;
    id[1].id = Some(9);
    assert_eq!(encode(Kind::Scene, &id).unwrap_err().offset, 16);
    let mut empty = members;
    empty[1].data = &[];
    assert_eq!(encode(Kind::Scene, &empty).unwrap_err().offset, 16);
    let mut uneven = members;
    uneven[1].data = &[1; 15];
    assert_eq!(encode(Kind::Scene, &uneven).unwrap_err().offset, 16);
    assert_eq!(encode(Kind::Scene, &members[..3]).unwrap_err().offset, 0);
}

#[test]
fn malformed_count_and_descending_offset_fail_at_their_fields() {
    let broken = [255, 255, 255, 255, 12, 0, 0, 0];
    assert_eq!(Archive::parse(&broken, Kind::Ola).unwrap_err().offset, 0);
    let broken = [2, 0, 0, 0, 16, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0];
    assert_eq!(Archive::parse(&broken, Kind::Ola).unwrap_err().offset, 8);
    assert_eq!(
        Cola::parse(&[1, 0, 0, 0, 4, 0, 0, 0]).unwrap_err().offset,
        4
    );
}

#[test]
fn cola_keeps_prior_chunks_and_nonzero_tail_on_equal_length_edits() {
    let mut full = vec![23; CHUNK_SIZE + 128];
    let logical = CHUNK_SIZE + 101;
    full[logical..].fill(0xD3);
    let literal = Cola::compress(&full).unwrap();
    let second = u32::from_le_bytes(literal[12..16].try_into().unwrap()) as usize;
    // Give the first chunk different commands from the writer's literal-only
    // encoder: one word, 4095 left copies of 16 words, and a copy of 15 words.
    let mut stored = literal[..48].to_vec();
    stored.extend(4097_u16.to_le_bytes());
    stored.push(0);
    stored.extend(std::iter::repeat_n(0xCF, 4095));
    stored.extend([0xCE, 23, 23]);
    stored.resize(stored.len().next_multiple_of(4), 0);
    let new_second = stored.len();
    stored[12..16].copy_from_slice(&u32::try_from(new_second).unwrap().to_le_bytes());
    stored.extend_from_slice(&literal[second..]);
    // Editing the second chunk should preserve an opaque header byte.
    stored[new_second + 16] = 0xB4;
    let a = Cola::parse(&stored).unwrap();
    assert_eq!(a.decompress_to(logical).unwrap(), &full[..logical]);
    assert_eq!(a.rewrite(&full[..logical], logical).unwrap(), stored);
    assert!(a.decompress_to(CHUNK_SIZE).is_err());

    let mut edit = full[..logical].to_vec();
    edit[CHUNK_SIZE + 1] = 9;
    let rewritten = a.rewrite(&edit, logical).unwrap();
    let b = Cola::parse(&rewritten).unwrap();
    assert_eq!(a.chunks()[0].original(), b.chunks()[0].original());
    assert_ne!(a.chunks()[1].original(), b.chunks()[1].original());
    assert_eq!(b.chunks()[1].original()[16], 0xB4);
    assert_eq!(&b.decompress().unwrap()[logical..], &[0xD3; 27]);
    assert_eq!(b.decompress_to(logical).unwrap(), edit);

    edit.push(0xBB);
    let longer = a.rewrite(&edit, logical).unwrap();
    let c = Cola::parse(&longer).unwrap();
    assert_eq!(a.chunks()[0].original(), c.chunks()[0].original());
    assert_eq!(&c.decompress().unwrap()[logical + 1..], &[0; 26]);
    assert_eq!(c.decompress_to(logical + 1).unwrap(), edit);
}

#[test]
fn aligned_ola_recomputes_changed_member_offsets() {
    let edited = [7; 32];
    let neighbor = [11; 16];
    let members = [
        Member {
            id: None,
            data: &edited,
        },
        Member {
            id: None,
            data: &neighbor,
        },
    ];
    let bytes = encode(Kind::Ola, &members).unwrap();
    assert_eq!(
        &bytes[..16],
        &[2, 0, 0, 0, 16, 0, 0, 0, 48, 0, 0, 0, 0, 0, 0, 0]
    );
    let round = Archive::parse(&bytes, Kind::Ola).unwrap();
    assert_eq!(round.member(0).unwrap(), &edited);
    assert_eq!(round.member(1).unwrap(), &neighbor);
}

#[test]
fn rejects_unheld_packed_archives_at_the_first_offset() {
    let packed = [2, 0, 0, 0, 12, 0, 0, 0, 14, 0, 0, 0, b'a', b'b', b'X', b'Y'];
    let e = Archive::parse(&packed, Kind::Ola).unwrap_err();
    assert_eq!(e.offset, 4);
    assert!(e.to_string().contains("unaligned ola"), "{e}");
}

#[test]
fn cola_names_the_failing_stride_or_method_field() {
    fn wrap(imy: &[u8]) -> Vec<u8> {
        [1, 0, 0, 0, 0, 0, 2, 0, 12, 0, 0, 0]
            .into_iter()
            .chain(imy.iter().copied())
            .collect()
    }
    let stride = disgaea1_imy_core::compress_words(&[1; 128], 64).unwrap();
    let err = Cola::parse(&wrap(&stride)).unwrap_err();
    assert_eq!(err.offset, 20);
    assert!(err.to_string().contains("stride 64"), "{err}");
    let mut font = b"IMY\0".to_vec();
    font.extend(164_u32.to_le_bytes());
    font.extend([128, 0, 0, 8, 1, 0, 1, 0]);
    font.extend([0; 16]);
    font.extend([0x39, 0x48, 0x72, 0xff]);
    font.extend([4, 0, 15, 15, 15, 15]);
    font.extend([23; 128]);
    font.resize(font.len().next_multiple_of(4), 0);
    assert!(disgaea1_imy_core::Stream::parse(&font).is_ok());
    let err = Cola::parse(&wrap(&font)).unwrap_err();
    assert_eq!(err.offset, 22);
    assert!(err.to_string().contains("method 0"), "{err}");
}
