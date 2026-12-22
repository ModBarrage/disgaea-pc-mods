//! Narrative ownership is independent of input lock, actor and foreground count.

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Scene {
    pub phase: usize,
    pub menu: usize,
    pub active: usize,
    pub key: usize,
    pub location: usize,
    pub selector: usize,
    pub matched: usize,
    pub wait: u8,
    pub row: usize,
    pub current: usize,
    pub first: usize,
    pub title: usize,
    pub script: usize,
}

impl Scene {
    // sub_bf7e0 stores the matched ID but not its index. Locate the PC in
    // the live sorted directory, whose length changes when packs are loaded.
    // read() is relative to the header array, followed by the bytecode.
    pub(super) fn locate(
        &mut self,
        count: usize,
        pc: usize,
        read: impl Fn(usize) -> Option<usize>,
    ) -> Option<()> {
        let code = count.checked_mul(32)?;
        let (mut low, mut high) = (0, count);
        while low < high {
            let mid = usize::midpoint(low, high);
            if read(mid * 32)? <= pc {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        let i = low.checked_sub(1)?;
        self.row = i;
        self.current = read(i * 32 + 4)?;
        if matches!(self.current, 101 | 299_801) {
            self.first = read(code.checked_add(read(i * 32)?)?)?;
        }
        if self.current != self.matched && read(i.checked_sub(1)? * 32 + 4)? != self.matched {
            return None;
        }
        Some(())
    }

    // Keep the right edge fixed. Battle owns the upper corner for its
    // terrain height even during a locked tutorial or scripted action.
    pub(super) fn prompt_box(self, advance: usize) -> Option<(usize, usize, usize)> {
        // dd2c0 reserves six units left and five right. At most twelve
        // full-width tokens, at most fourteen units each (button icons).
        if !(1..=168).contains(&advance) {
            return None;
        }
        let width = 68.max(advance + 11);
        Some((471 - width, if self.phase == 11 { 48 } else { 8 }, width))
    }

    pub(super) fn narrative(self) -> bool {
        if self.active == 0 {
            return self.phase == 101
                && matches!((self.title, self.script), (40, 99) | (10, 10050));
        }
        if self.active != 1
            || self.key != self.matched
            || self.location != 0
            || self.selector != 0
            || !matches!(self.wait, 0..=2 | 4)
            || (self.phase == 21 && self.menu != 0)
        {
            return false;
        }
        // A route stub with key zero (including replay and the native alternate
        // openers) is never itself authority. GotoTalk selects the actual row
        // synchronously. The two questions and their label text belong to the
        // player, not just the frames on which the VM has already set wait 3.
        let id = self.matched;
        if self.current != id && !fallthrough(id, self.current) {
            return false;
        }
        if matches!(id, 2_002_941..=2_002_953) {
            return self.phase == 121;
        }
        if !matches!(self.phase, 10 | 11 | 20 | 21 | 101 | 160 | 2000) {
            return false;
        }
        // The launcher replaces 101 with a mode router and relocates the
        // original to 299801. Only StartScene 10101 identifies the opening;
        // neither the router nor a setup script is a narrative selection.
        if matches!(id, 101 | 299_801) {
            return self.first == (10101 << 8) | 0x0b;
        }
        if id >= 2_000_000 {
            // Only the physical gift/reveal variants. Their ordinary NPC or
            // browser siblings in the very same selection group stay native.
            return self.phase == 21
                && matches!(
                    (self.row, id),
                    (45, 2_002_803)
                        | (47, 2_002_817)
                        | (172, 2_002_127)
                        | (174, 2_002_128)
                        | (212, 2_002_215)
                        | (214, 2_002_229)
                        | (272, 2_002_322)
                        | (274, 2_002_330)
                        | (493, 2_002_900)
                        | (495, 2_002_912)
                        | (564, 2_002_852)
                        | (567, 2_002_853)
                        | (590, 2_002_778)
                        | (599, 2_002_784)
                        | (607, 2_002_872)
                );
        }
        matches!(id, 103..=108 | 110..=113 | 121 | 201..=206 | 301..=307 | 309..=311
            | 401..=407 | 501..=507 | 509..=512 | 601..=611 | 701..=707 | 801..=806
            | 901..=908 | 1001..=1007 | 1101..=1107 | 1201..=1207 | 1301..=1309
            | 1401..=1416 | 1501..=1510 | 1512..=1527 | 1701..=1708 | 1751..=1758
            | 1801..=1809 | 1851..=1860)
    }
}

// These StartScene trailers have no terminator. The PC advances into the
// next physical program without another selection or a new matched ID.
fn fallthrough(id: usize, current: usize) -> bool {
    matches!(
        (id, current),
        (107, 108)
            | (205, 206)
            | (309, 306)
            | (406, 407)
            | (509, 506)
            | (608, 609)
            | (706, 707)
            | (805, 806)
            | (907, 908)
            | (1006, 1007)
            | (1106, 1107)
            | (1308, 1309)
            | (310, 311)
            | (510, 511)
            | (1703, 1704)
            | (1707, 1708)
            | (1751, 1752)
            | (1757, 1758)
            | (1808, 1809)
            | (1859, 1860)
    )
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Frame {
    #[default]
    Idle,
    Prompt,
    Fade(u8),
    Resolve,
}

#[derive(Default)]
pub(super) struct Skip {
    frame: Frame,
    released: bool,
    visible: bool,
    last: Option<(Progress, std::time::Duration)>,
    started: std::time::Duration,
    returning: bool,
}

// VM PC and counter, foreground script PC and countdown. Do not count the
// always-running field clock or a background animation as story progress.
pub(super) type Progress = [usize; 4];

impl Skip {
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    pub(super) fn can_press(&self, presented: bool) -> bool {
        self.frame == Frame::Prompt && self.released && (self.visible || presented)
    }

    pub(super) fn skipping(&self) -> bool {
        !self.returning && matches!(self.frame, Frame::Fade(_) | Frame::Resolve)
    }

    pub(super) fn step(
        &mut self,
        owner: bool,
        down: Option<bool>,
        drawn: Frame,
        progress: Progress,
        now: std::time::Duration,
    ) -> Frame {
        use std::time::Duration;
        if !owner || down.is_none() {
            let fade = match self.frame {
                Frame::Resolve => 7,
                Frame::Fade(n) => n - 1,
                _ => 0,
            };
            self.reset();
            if fade > 0 && down.is_some() {
                self.returning = true;
                self.frame = Frame::Fade(fade);
            }
            return self.frame;
        }
        if self.returning {
            self.reset();
        }
        if self.skipping() {
            if self.last.is_none_or(|(old, _)| old != progress) {
                self.last = Some((progress, now));
            }
            if self
                .last
                .is_some_and(|(_, since)| now.saturating_sub(since) >= Duration::from_secs(3))
                || now.saturating_sub(self.started) >= Duration::from_secs(120)
                || (matches!(self.frame, Frame::Fade(_))
                    && now.saturating_sub(self.started) >= Duration::from_secs(2))
            {
                self.reset();
                return Frame::Idle;
            }
        }
        self.frame = match self.frame {
            Frame::Idle => {
                self.released = down == Some(false);
                Frame::Prompt
            }
            Frame::Prompt => {
                self.visible |= drawn == Frame::Prompt;
                let trigger = self.can_press(false) && down == Some(true);
                self.released = down == Some(false);
                if trigger {
                    self.started = now;
                    Frame::Fade(1)
                } else {
                    Frame::Prompt
                }
            }
            Frame::Fade(n) if drawn != self.frame => Frame::Fade(n),
            Frame::Fade(8) | Frame::Resolve => Frame::Resolve,
            Frame::Fade(n) => Frame::Fade(n + 1),
        };
        self.frame
    }
}

// First entries of the live keyboard and pad maps supplied to sub_3a430.
// The default pad button is the same Triangle token used in the Camp tutorial.
pub(super) fn label(pad: bool, binding: u8) -> [u8; 32] {
    let mut label = [0; 32];
    let mut bytes = if pad && binding == 3 {
        vec![0x81, 0xa2]
    } else {
        let key = match (pad, binding) {
            (true, 0) => "A".into(),
            (true, 1) => "B".into(),
            (true, 2) => "X".into(),
            (true, 4) => "LB".into(),
            (true, 5) => "RB".into(),
            (true, 28) => "Up".into(),
            (true, 29) => "Rt".into(),
            (true, 30) => "Dn".into(),
            (true, 31) => "Lt".into(),
            (true, n) => format!("P{n}"),
            (false, b'A'..=b'Z' | b'0'..=b'9') => char::from(binding).to_string(),
            (false, 9) => "Tab".into(),
            (false, 17) => "Ctrl".into(),
            (false, n) => format!("VK{n}"),
        };
        let mut token = vec![0x81, 0x6d];
        if let Ok(mut text) = crate::modmenu::full_width(&key) {
            text.pop();
            token.extend(text);
        }
        token.extend([0x81, 0x6e]);
        token
    };
    bytes.extend(b"\x81\x40\x82\x72\x82\x8b\x82\x89\x82\x90");
    label[..bytes.len()].copy_from_slice(&bytes);
    label
}

pub(super) fn credit(id: usize) -> bool {
    matches!(
        id,
        31103
            | 51102
            | 141_352
            | 141_433
            | 141_529
            | 141_602
            | 150_204
            | 150_506
            | 152_516
            | 186_098
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn talk(id: usize, row: usize) -> Scene {
        Scene {
            phase: 21,
            active: 1,
            key: id,
            matched: id,
            current: id,
            first: if id == 101 { 0x0027_750b } else { 0 },
            row,
            ..Scene::default()
        }
    }

    #[test]
    fn selected_story_not_stale_id_or_shared_room_or_facility() {
        let opening = talk(101, 1234);
        for phase in [101, 20, 21, 2000] {
            assert!(Scene { phase, ..opening }.narrative());
        }
        for other in [
            Scene {
                active: 0,
                ..opening
            },
            Scene {
                menu: 10,
                ..opening
            },
            Scene {
                key: 0,
                location: 5104,
                selector: 109,
                ..opening
            },
            Scene {
                current: 103,
                ..opening
            },
            Scene { wait: 3, ..opening },
            Scene { wait: 5, ..opening },
            Scene {
                phase: 110,
                ..opening
            },
            Scene {
                phase: 111,
                ..opening
            },
            Scene {
                phase: 31,
                ..opening
            },
            talk(308, 1261),
            talk(508, 1281),
            talk(1601, 1395),
            talk(2_002_900, 492),
            talk(2_002_912, 494),
            talk(2_002_700, 0),
            talk(2_002_081, 0),
            talk(30, 1214),
            talk(2_002_921, 501),
        ] {
            assert!(!other.narrative(), "{other:?}");
        }
        for story in [
            talk(2_002_900, 493),
            talk(2_002_912, 495),
            Scene {
                current: 108,
                ..talk(107, 1246)
            },
            Scene {
                current: 1860,
                ..talk(1859, 1517)
            },
            Scene {
                phase: 11,
                ..talk(610, 1296)
            },
        ] {
            assert!(story.narrative(), "{story:?}");
        }
    }

    // The launcher puts its mode router in row 101 and appends the stock
    // opening as 299801 beside its own menu TALK 299803.
    #[test]
    fn the_relocated_opening_is_a_story_and_the_mode_router_is_not() {
        const STAGE: usize = (10101 << 8) | 0x0b;
        let ids = [101, 103, 299_801, 299_803];
        let owns = |row: usize, phase, opcode| {
            let mut s = Scene {
                phase,
                ..talk(ids[row], 0)
            };
            s.locate(ids.len(), row * 16 + 5, |at| {
                if at >= ids.len() * 32 {
                    assert_eq!(at, ids.len() * 32 + row * 16);
                    return Some(opcode);
                }
                match at % 32 {
                    0 => Some(at / 32 * 16),
                    4 => ids.get(at / 32).copied(),
                    _ => None,
                }
            })
            .unwrap();
            assert_eq!((s.row, s.current), (row, ids[row]));
            s.narrative()
        };
        for phase in [101, 2000, 20, 21] {
            assert!(owns(2, phase, STAGE), "phase {phase}");
            assert!(!owns(2, phase, 0x0104_930c));
            assert!(!owns(0, phase, 0x0104_930c));
            assert!(!owns(3, phase, STAGE));
        }
        assert!(!owns(2, 11, 0) && !owns(2, 110, STAGE) && !owns(2, 31, STAGE));
    }

    #[test]
    fn continuation_needs_both_adjacency_and_the_selected_trailer() {
        let locate = |ids: [usize; 3], pc| {
            let mut s = talk(107, 0);
            s.locate(3, pc, |at| match at % 32 {
                0 => Some(at / 32 * 16),
                4 => ids.get(at / 32).copied(),
                _ => None,
            })?;
            Some(s.narrative())
        };
        assert_eq!(locate([107, 108, 110], 17), Some(true));
        assert_eq!(locate([107, 110, 108], 17), Some(false));
        assert_eq!(locate([107, 110, 108], 33), None);
    }

    #[test]
    fn only_the_actual_title_presentation_task_owns_boot() {
        for (title, script) in [(40, 99), (10, 10050)] {
            let boot = Scene {
                phase: 101,
                title,
                script,
                ..Scene::default()
            };
            assert!(boot.narrative());
            for other in [
                Scene { phase: 100, ..boot },
                Scene { title: 0, ..boot },
                Scene { title: 100, ..boot },
                Scene { script: 0, ..boot },
                Scene {
                    script: 2_100_000,
                    ..boot
                },
            ] {
                assert!(!other.narrative());
            }
        }
    }

    #[test]
    fn prompt_and_each_fade_level_must_have_reached_the_renderer() {
        use std::time::Duration;
        let mut skip = Skip::default();
        let mut step = |key, drawn| skip.step(true, Some(key), drawn, [0; 4], Duration::ZERO);
        assert_eq!(step(false, Frame::Idle), Frame::Prompt);
        assert_eq!(step(true, Frame::Idle), Frame::Prompt);
        assert_eq!(step(true, Frame::Prompt), Frame::Prompt);
        assert_eq!(step(false, Frame::Idle), Frame::Prompt);
        assert_eq!(step(true, Frame::Idle), Frame::Fade(1));
        for n in 1..=8 {
            assert_eq!(step(true, Frame::Idle), Frame::Fade(n));
            assert_eq!(
                step(true, Frame::Fade(n)),
                if n == 8 {
                    Frame::Resolve
                } else {
                    Frame::Fade(n + 1)
                }
            );
        }
        assert_eq!(
            skip.step(false, Some(true), Frame::Idle, [0; 4], Duration::ZERO),
            Frame::Fade(7)
        );
        assert_eq!(
            skip.step(true, Some(true), Frame::Idle, [0; 4], Duration::ZERO),
            Frame::Prompt
        );
        assert_eq!(
            skip.step(true, Some(true), Frame::Prompt, [0; 4], Duration::ZERO),
            Frame::Prompt
        );
    }

    #[test]
    fn missing_input_stalled_vm_or_endless_progress_relinquishes_control() {
        use std::time::Duration;
        let running = || Skip {
            frame: Frame::Resolve,
            last: Some(([1; 4], Duration::ZERO)),
            ..Skip::default()
        };
        assert_eq!(
            running().step(true, None, Frame::Idle, [1; 4], Duration::ZERO),
            Frame::Idle
        );
        assert_eq!(
            running().step(
                true,
                Some(false),
                Frame::Idle,
                [1; 4],
                Duration::from_secs(3)
            ),
            Frame::Idle
        );
        assert_eq!(
            running().step(
                true,
                Some(false),
                Frame::Idle,
                [2; 4],
                Duration::from_secs(3)
            ),
            Frame::Resolve
        );
        assert_eq!(
            running().step(
                true,
                Some(false),
                Frame::Idle,
                [2; 4],
                Duration::from_secs(120)
            ),
            Frame::Idle
        );
        let mut entry = Skip {
            frame: Frame::Fade(8),
            ..Skip::default()
        };
        for (ms, expected) in [(1999, Frame::Fade(8)), (2000, Frame::Idle)] {
            assert_eq!(
                entry.step(
                    true,
                    Some(false),
                    Frame::Idle,
                    [ms; 4],
                    Duration::from_millis(ms as u64)
                ),
                expected
            );
        }
        let mut exit = running();
        for level in (1..=7).rev() {
            assert_eq!(
                exit.step(false, Some(true), Frame::Idle, [0; 4], Duration::ZERO),
                Frame::Fade(level)
            );
        }
        assert_eq!(
            exit.step(false, Some(true), Frame::Idle, [0; 4], Duration::ZERO),
            Frame::Idle
        );
        assert!(credit(141_602) && credit(186_098));
        assert!(!credit(141_601) && !credit(169_900) && !credit(10199));
    }

    #[test]
    fn battle_prompt_clears_the_height_and_gauge_without_moving_the_room_prompt() {
        let mut scene = talk(113, 0);
        for phase in [10, 20, 21, 101, 121, 160, 2000] {
            scene.phase = phase;
            assert_eq!(scene.prompt_box(44), Some((403, 8, 68)));
        }
        // The 952x536 tutorial picture projects the 68x23 box at (403,8)
        // to [806,942) x [8,54). The height reaches row 80. The gauge above
        // dialogue starts at 368, higher than either ordinary battle gauge.
        scene.phase = 11;
        let (x, y, _) = scene.prompt_box(44).unwrap();
        let top = 2 * y - 8;
        assert!(top > 80, "height crosses the prompt at pixel y={top}");
        assert!(top + 46 <= 368);
        assert_eq!((2 * x, top), (806, 88));
        assert_eq!((2 * (x + 68), top + 46), (942, 134));
    }

    #[test]
    fn native_advances_fit_the_prompt_including_remaps() {
        for (advance, width) in [
            (44, 68),
            (57, 68),
            (58, 69),
            (63, 74),
            (75, 86),
            (156, 167),
            (168, 179),
        ] {
            for (phase, top) in [(21, 8), (11, 48)] {
                let scene = Scene {
                    phase,
                    ..Scene::default()
                };
                let (x, y, w) = scene.prompt_box(advance).unwrap();
                assert!(
                    6 + advance + 5 <= w,
                    "native advance {advance} exceeds box {w}"
                );
                assert_eq!((x + w, y, w), (471, top, width));
                assert!(x >= 292 && y + 23 < 188);
            }
        }
        for invalid in [0, 169, usize::MAX] {
            assert_eq!(Scene::default().prompt_box(invalid), None);
        }
    }

    #[test]
    #[ignore = "set DIS1_STOCK_TABLES to a directory with the stock dis1_st.exe and extracted TALK.DAT"]
    fn stock_glyph_metrics_cover_all_event_labels() {
        let dir = std::path::PathBuf::from(std::env::var_os("DIS1_STOCK_TABLES").unwrap());
        let image = std::fs::read(dir.join("dis1_st.exe")).unwrap();
        // f3930: icons at f39fe, language zero at f3b09, language one
        // at f3a72. f3800 uses two metric ranges for our CP932 keycaps.
        let measure = |pad, key, language| {
            let mut width = 0;
            for &pair in label(pad, key).as_chunks::<2>().0 {
                let code = usize::from(u16::from_be_bytes(pair));
                if code == 0 {
                    break;
                }
                width += match code {
                    0x81a2 => 14,
                    _ if language == 0 => 13,
                    _ => {
                        let at = match code {
                            0x8140..=0x81ab => 0x13_5ac8 + code - 0x8140,
                            0x824f..=0x829a => 0x13_5b57 + code - 0x824f,
                            _ => panic!("unexpected code {code:x}"),
                        };
                        1 + (usize::from(image[at]) - 1) * 12 / 20
                    }
                };
            }
            width
        };
        assert_eq!(measure(false, b'I', 1), 44);
        assert_eq!(measure(true, 3, 1), 42);
        assert_eq!(measure(true, 0, 1), 48);
        assert_eq!(measure(false, 17, 1), 63);
        assert_eq!(measure(false, 255, 1), 75);
        for language in [0, 1] {
            for pad in [true, false] {
                let mut largest = 0;
                for key in 0..=255 {
                    let advance = measure(pad, key, language);
                    largest = largest.max(advance);
                    let (left, _, width) = Scene::default().prompt_box(advance).unwrap();
                    assert!(left >= 292 && left + width == 471 && width >= advance + 11);
                }
                println!("language {language}, pad {pad}, max advance {largest}");
            }
        }
    }

    #[test]
    fn follows_the_live_binding_not_a_fixed_confirm_glyph() {
        assert_eq!(&label(false, b'I')[..6], b"\x81\x6d\x82\x68\x81\x6e");
        assert_eq!(&label(false, b'J')[..6], b"\x81\x6d\x82\x69\x81\x6e");
        assert_eq!(&label(true, 3)[..4], b"\x81\xa2\x81\x40");
        assert_eq!(&label(true, 0)[..6], b"\x81\x6d\x82\x60\x81\x6e");
        for n in 0..=255 {
            for pad in [true, false] {
                let bytes = label(pad, n);
                let end = bytes.iter().position(|b| *b == 0).unwrap();
                assert!(bytes[..end].ends_with(b"\x81\x40\x82\x72\x82\x8b\x82\x89\x82\x90"));
            }
        }
    }

    fn hub_variants(count: usize, word: impl Fn(usize) -> usize) {
        let mut siblings = Vec::new();
        for (expected, id) in [
            (45, 803),
            (47, 817),
            (172, 127),
            (174, 128),
            (212, 215),
            (214, 229),
            (272, 322),
            (274, 330),
            (493, 900),
            (495, 912),
            (564, 852),
            (567, 853),
            (590, 778),
            (599, 784),
            (607, 872),
        ] {
            let id = id + 2_002_000;
            assert_eq!(word(12 + 32 * expected), id, "{count} rows: hub {expected}");
            for i in (0..count).filter(|&i| word(12 + 32 * i) == id) {
                let mut scene = talk(id, i);
                scene
                    .locate(count, word(8 + 32 * i), |offset| Some(word(8 + offset)))
                    .unwrap();
                assert_eq!(scene.narrative(), i == expected, "{count} rows: {i} {id}");
                if i != expected {
                    siblings.push(i);
                }
            }
        }
        assert!(siblings.contains(&492) && siblings.contains(&494));
        println!("{count} rows: 15 hub variants, ordinary siblings {siblings:?}");
    }

    #[test]
    #[ignore = "set DIS1_MERGED_TABLES and DIS1_TUTORIAL_TABLES to extracted tables"]
    fn merged_and_tutorial_tables_leave_setup_native() {
        for (name, expected) in [("DIS1_MERGED_TABLES", 1522), ("DIS1_TUTORIAL_TABLES", 1530)] {
            let dir = std::path::PathBuf::from(std::env::var_os(name).unwrap());
            let data = std::fs::read(dir.join("TALK.DAT")).unwrap();
            let word = |at| u32::from_le_bytes(data[at..at + 4].try_into().unwrap()) as usize;
            let count = word(4);
            assert_eq!(count, expected);
            hub_variants(count, word);
            let mut checked = [0; 5];
            for i in 0..count {
                let at = 8 + 32 * i;
                let id = word(at + 4);
                let start = word(at);
                let op = word(8 + count * 32 + start);
                let mut scene = talk(id, i);
                scene
                    .locate(count, start, |offset| Some(word(8 + offset)))
                    .unwrap();
                assert_eq!((scene.row, scene.current), (i, id));
                match id {
                    101 => {
                        assert_ne!(op, 0x0027_750b);
                        assert!(!scene.narrative(), "{name} 101 is a router, not a story");
                        checked[0] += 1;
                    }
                    299_803 => {
                        assert!(!scene.narrative());
                        checked[1] += 1;
                    }
                    299_801 => {
                        assert_eq!(op, 0x0027_750b);
                        assert!(scene.narrative());
                        checked[2] += 1;
                    }
                    113 | 104 => {
                        assert!(scene.narrative());
                        checked[3] += 1;
                    }
                    251_001 => assert!(!scene.narrative()),
                    0 if word(at + 8) == 0x0002_0068 => {
                        assert!(!scene.narrative());
                        checked[4] += 1;
                    }
                    _ => (),
                }
            }
            println!("{name} router, mode, opening, 113/104, map 104 returns: {checked:?}");
            assert_eq!(checked[0], 1);
            if count == 1522 {
                assert_eq!(&checked[1..3], &[1, 1]);
            }
            assert_eq!(checked[3], 2);
            assert!(checked[4] > 0);
        }
    }

    // Explicit offline witness; no game files are needed by the normal suite.
    #[test]
    #[ignore = "set DIS1_STOCK_TABLES to a directory with the stock dis1_st.exe and extracted TALK.DAT"]
    fn stock_directory_census() {
        let dir = std::path::PathBuf::from(std::env::var_os("DIS1_STOCK_TABLES").unwrap());
        let data = std::fs::read(dir.join("TALK.DAT")).unwrap();
        let word = |at| u32::from_le_bytes(data[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!((word(0), word(4)), (1520, 1520));
        let mut counts = [0; 4];
        let mut routes = [0; 6];
        hub_variants(1520, word);
        let mut alternates = Vec::new();
        let mut falls = 0;
        for i in 0..1520 {
            let at = 8 + 32 * i;
            let id = word(at + 4);
            for &f in data[at + 16..at + 32].as_chunks::<2>().0 {
                assert_ne!(u16::from_le_bytes(f), 3607, "filter row {i}");
            }
            let mut row = Scene {
                phase: if (2_002_941..=2_002_953).contains(&id) {
                    121
                } else {
                    21
                },
                ..talk(id, i)
            };
            row.locate(1520, word(at), |offset| Some(word(8 + offset)))
                .unwrap();
            assert_eq!((row.row, row.current), (i, id));
            let story = row.narrative();
            if (1601..=1688).contains(&id) {
                assert!(!story);
                alternates.push(id);
            }
            if i + 1 < 1520 && fallthrough(id, word(at + 36)) {
                row.locate(1520, word(at + 32), |offset| Some(word(8 + offset)))
                    .unwrap();
                assert_eq!(
                    (row.matched, row.row, row.current),
                    (id, i + 1, word(at + 36))
                );
                assert!(row.narrative());
                falls += 1;
            }
            if (1234..1395).contains(&i) || (1483..1518).contains(&i) {
                assert_eq!(story, !matches!(id, 308 | 508), "row {i} id {id}");
                counts[0] += 1;
            } else if id == 0 {
                assert!(!story);
                let mut address = 8 + 32 * 1520 + word(at);
                while matches!(data[address], 9 | 10) {
                    address += 3;
                }
                let destination = if data[address] == 0x0c {
                    word(address + 1) & 0xff_ffff
                } else {
                    0
                };
                let follows = talk(destination, 0).narrative();
                match (word(at + 8) >> 16, follows, destination) {
                    (1, true, _) => routes[0] += 1,
                    (1, false, 1601..=1688) => routes[1] += 1,
                    (1, false, 0) => routes[2] += 1,
                    (2, true, _) => routes[3] += 1,
                    (2, false, 0) => routes[4] += 1,
                    (109..=111, true, 110 | 111 | 121) if word(at + 8) & 0xffff == 5104 => {
                        routes[5] += 1;
                    }
                    (100..=115, false, 0) => (),
                    other => panic!("unexpected router {i}: {other:?}"),
                }
                counts[1] += 1;
            } else if story {
                assert!(id >= 2_002_000, "unexpected story {i}: {id}");
                counts[2] += 1;
            } else {
                counts[3] += 1;
            }
        }
        println!("story (including decisions), routers, hub stories, other: {counts:?}");
        println!("pre, alternate, replay, post, return, castle: {routes:?}; fallthroughs {falls}");
        assert_eq!(routes, [88, 88, 126, 47, 196, 5]);
        alternates.sort_unstable();
        assert_eq!(alternates, (1601..=1688).collect::<Vec<_>>());
        assert_eq!(falls, 20);
        assert_eq!(counts, [196, 557, 28, 739]);
    }
}
