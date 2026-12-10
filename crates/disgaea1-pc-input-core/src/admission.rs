//! The admitted build of `dis1_st.exe` (SHA-256 6132813...297d1): what
//! `windows::admit` checks at load before anything is changed.

/// File header timestamp of the admitted build.
pub const TIME_DATE_STAMP: usize = 0x57f4_e441;
/// Entry point RVA of the admitted build.
pub const ENTRY_POINT: usize = 0x12_3d1c;
/// Image size of the admitted build.
pub const SIZE_OF_IMAGE: usize = 0x57_5000;
/// RVA of the `g_GLRenderContext` pointer (VA 0x5bae70 at the preferred
/// base).
pub const RENDER_CONTEXT: usize = 0x1b_ae70;
/// `mov ecx, [g_GLRenderContext]` in the input reader's gate.
pub const CONTEXT_READ: usize = 0x3_a522;

/// An import slot of the game and one `call dword ptr [slot]` through it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallSite {
    /// The import slot's RVA.
    pub slot: usize,
    /// The RVA of one call the game makes through it.
    pub call: usize,
}

/// Eight import calls of the input, focus, window and display code whose
/// bytes admission expects, as a fingerprint of the build around them.
pub const CALL_SITES: [CallSite; 8] = [
    CallSite {
        slot: 0x12_8394,
        call: 0x3_a51c,
    },
    CallSite {
        slot: 0x12_839c,
        call: 0x3_a5d6,
    },
    CallSite {
        slot: 0x12_8440,
        call: 0x3_a512,
    },
    CallSite {
        slot: 0x12_8424,
        call: 0x10_8b8f,
    },
    CallSite {
        slot: 0x12_83a8,
        call: 0x3_b05d,
    },
    CallSite {
        slot: 0x12_83c4,
        call: 0x11_0f68,
    },
    CallSite {
        slot: 0x12_83c0,
        call: 0x3_df29,
    },
    CallSite {
        slot: 0x12_83b8,
        call: 0x11_16fd,
    },
];
