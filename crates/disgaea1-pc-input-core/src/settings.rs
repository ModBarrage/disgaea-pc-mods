//! The shared Page 1 layout and guarded transitions between its row sets.

use crate::geo::{self, Edit, Hook, Site, Switch};
use crate::modmenu::Memory;

pub(crate) const PAGE: usize = 1;
pub(crate) const PAGE_RVA: usize = 0x1b_26d8;
pub(crate) const CURSOR: usize = 0x27_72c0;
pub(crate) const KEPT_CURSOR: usize = 0x26_4750;
pub(crate) const STOCK_NEXT: usize = 10;
pub(crate) const DRAW: usize = 0x7_c6e0;
pub(crate) const HELP_LINE: usize = 0xb_3d40;
pub(crate) const SOUND: usize = 0xd_e090;
pub(crate) const NEXT_CASE: usize = 0x8_0e30;
pub(crate) const VALUE_CASE: usize = 0x8_0c7e;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    Geo,
    Walk,
    Enemy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rows(u8);

impl Rows {
    pub(crate) const fn new(geo: bool, walk: bool) -> Self {
        Self((geo as u8) | ((walk as u8) << 1))
    }

    pub(crate) const fn from_bits(bits: u8) -> Self {
        Self(bits)
    }

    pub(crate) const fn with_enemy(self, enemy: bool) -> Self {
        Self(self.0 | ((enemy as u8) << 2))
    }

    pub(crate) const fn bits(self) -> u8 {
        self.0
    }

    fn count(self) -> usize {
        self.0.count_ones() as usize
    }

    pub(crate) fn next(self) -> usize {
        STOCK_NEXT + self.count()
    }

    pub(crate) fn entries(self) -> impl Iterator<Item = Row> {
        [(1, Row::Geo), (2, Row::Walk), (4, Row::Enemy)]
            .into_iter()
            .filter_map(move |(bit, row)| (self.0 & bit != 0).then_some(row))
    }

    pub(crate) fn at(self, cursor: usize) -> Option<Row> {
        self.entries().nth(cursor.checked_sub(STOCK_NEXT)?)
    }

    fn remap(self, after: Self, cursor: usize) -> usize {
        if cursor < STOCK_NEXT {
            return cursor;
        }
        self.at(cursor)
            .and_then(|row| after.entries().position(|entry| entry == row))
            .map_or_else(|| after.next(), |index| STOCK_NEXT + index)
    }
}

pub(crate) const fn row_y(index: usize) -> usize {
    0x11 + index * 16
}

pub(crate) fn can_change(phase: Option<usize>) -> bool {
    phase.is_some_and(|phase| phase != 0xa1)
}

pub(crate) struct Enter {
    spent: bool,
    reported: bool,
    seen_down: bool,
}

impl Enter {
    pub(crate) const fn new() -> Self {
        Self {
            spent: false,
            reported: false,
            seen_down: false,
        }
    }

    pub(crate) fn accept(&mut self, direct: bool) -> bool {
        if direct {
            return true;
        }
        self.reported = true;
        !std::mem::replace(&mut self.spent, true)
    }

    pub(crate) fn finish_frame(&mut self, down: Option<bool>) {
        let reported = std::mem::take(&mut self.reported);
        self.seen_down |= self.spent && down == Some(true);
        if self.seen_down && !reported && down == Some(false) {
            self.spent = false;
            self.seen_down = false;
        }
    }
}

fn site_bytes(site: &Site, base: usize, hooks: &impl Fn(Hook) -> usize, rows: Rows) -> Vec<u8> {
    let (stock, mut patched) = site.bytes(base, hooks);
    let count = rows.count();
    if count == 0 {
        return stock;
    }
    if matches!(site.edit, Edit::Bytes { .. }) && count > 1 {
        for (before, after) in stock.into_iter().zip(&mut patched) {
            let delta = *after - before;
            for _ in 1..count {
                *after += delta;
            }
        }
    }
    patched
}

pub(crate) fn switch(
    memory: &mut impl Memory,
    base: usize,
    hooks: &impl Fn(Hook) -> usize,
    before: Rows,
    after: Rows,
) -> Result<(), Switch> {
    if before == after {
        return Ok(());
    }
    let mut page = [0; 4];
    if !memory.read(PAGE_RVA, &mut page) {
        return Err(Switch::Unexpected(PAGE_RVA));
    }
    let mut edits = Vec::new();
    let on_page = u32::from_le_bytes(page) as usize == PAGE;
    for address in [KEPT_CURSOR, CURSOR]
        .into_iter()
        .take(if on_page { 2 } else { 1 })
    {
        let mut word = [0; 4];
        if !memory.read(address, &mut word) {
            return Err(Switch::Unexpected(address));
        }
        let cursor = u32::from_le_bytes(word) as usize;
        let next =
            u32::try_from(before.remap(after, cursor)).map_err(|_| Switch::Unexpected(address))?;
        if word != next.to_le_bytes() {
            edits.push((address, word.to_vec(), next.to_le_bytes().to_vec()));
        }
    }
    if before.count() != after.count() {
        edits.extend(ROW_SITES.iter().map(|site| {
            (
                site.rva,
                site_bytes(site, base, hooks, before),
                site_bytes(site, base, hooks, after),
            )
        }));
    }
    geo::switch_bytes(memory, &edits)
}

/// Settings Page 1 (`sub_80630`, `sub_7c6e0`), with one extra row in each immediate.
pub(crate) const ROW_SITES: [Site; 12] = [
    // mov dword ptr [ebp-0x29c], 0xb: page 1's row count.
    Site {
        rva: 0x8_06ac,
        edit: Edit::Bytes {
            stock: &[0xc7, 0x85, 0x64, 0xfd, 0xff, 0xff, 0x0b, 0, 0, 0],
            patched: &[0xc7, 0x85, 0x64, 0xfd, 0xff, 0xff, 0x0c, 0, 0, 0],
        },
    },
    // push 0xb8: page 1's box height, rows * 16 + 8.
    Site {
        rva: 0x7_c927,
        edit: Edit::Bytes {
            stock: &[0x68, 0xb8, 0, 0, 0],
            patched: &[0x68, 0xc8, 0, 0, 0],
        },
    },
    // cmp ecx, 0xbc: page 1's mouse hover loop stops below the last row.
    Site {
        rva: 0x8_0783,
        edit: Edit::Bytes {
            stock: &[0x81, 0xf9, 0xbc, 0, 0, 0],
            patched: &[0x81, 0xf9, 0xcc, 0, 0, 0],
        },
    },
    // push 0xbc: the height of page 1's box a mouse click counts in.
    Site {
        rva: 0x8_096b,
        edit: Edit::Bytes {
            stock: &[0x68, 0xbc, 0, 0, 0],
            patched: &[0x68, 0xcc, 0, 0, 0],
        },
    },
    // cmp ecx, 10; ja to the default case. Keep the stock jump table;
    // the hook routes extra rows and Next Page before that table is reached.
    Site {
        rva: 0x8_0bf0,
        edit: Edit::Code {
            stock: &[0x83, 0xf9, 0x0a, 0x0f, 0x87, 0x85, 0, 0, 0],
            hook: Hook::SettingsDispatch,
        },
    },
    // mov edx, 0xb3 and mov edx, 0xb1: Next Page's label y in each of its
    // two draw blocks (scaled text, plain text), one row lower.
    Site {
        rva: 0x7_d30a,
        edit: Edit::Bytes {
            stock: &[0xba, 0xb3, 0, 0, 0],
            patched: &[0xba, 0xc3, 0, 0, 0],
        },
    },
    Site {
        rva: 0x7_d331,
        edit: Edit::Bytes {
            stock: &[0xba, 0xb1, 0, 0, 0],
            patched: &[0xba, 0xc1, 0, 0, 0],
        },
    },
    Site {
        rva: 0x7_d3cb,
        edit: Edit::Bytes {
            stock: &[0xba, 0xb3, 0, 0, 0],
            patched: &[0xba, 0xc3, 0, 0, 0],
        },
    },
    Site {
        rva: 0x7_d3f5,
        edit: Edit::Bytes {
            stock: &[0xba, 0xb1, 0, 0, 0],
            patched: &[0xba, 0xc1, 0, 0, 0],
        },
    },
    Site {
        rva: 0x8_09c2,
        edit: Edit::Call {
            target: DRAW,
            hook: Hook::Draw,
        },
    },
    Site {
        rva: 0x7_e457,
        edit: Edit::Call {
            target: HELP_LINE,
            hook: Hook::Help,
        },
    },
    Site {
        rva: 0x8_114b,
        edit: Edit::Call {
            target: SOUND,
            hook: Hook::Change,
        },
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn early_enter_spends_the_press_until_a_later_release() {
        let mut enter = Enter::new();
        assert!(enter.accept(false));
        enter.finish_frame(Some(false));
        enter.finish_frame(Some(false));
        assert!(!enter.accept(false));
        enter.finish_frame(Some(true));
        assert!(
            enter.accept(true),
            "a direct input has its own native press"
        );
        enter.finish_frame(None);
        assert!(!enter.accept(false));
        enter.finish_frame(Some(false));
        assert!(
            !enter.accept(false),
            "an up frame reporting Enter cannot rearm it"
        );
        enter.finish_frame(Some(false));
        enter.finish_frame(Some(false));
        assert!(enter.accept(false));
    }

    #[test]
    fn settings_page_has_room_for_three_mod_rows() {
        let both = Rows::new(true, true);
        let all = both.with_enemy(true);
        assert_eq!(all.at(12), Some(Row::Enemy));
        assert_eq!(row_y(all.next()), 225);
        assert_eq!(site_bytes(&ROW_SITES[0], 0x40_0000, &|_| 0, all)[6], 14);
        assert_eq!(site_bytes(&ROW_SITES[1], 0x40_0000, &|_| 0, all)[1], 232);
        let patched = site_bytes(&ROW_SITES[0], 0x40_0000, &|_| 0, both);
        assert_eq!(&patched[6..], &[13, 0, 0, 0]);
        assert_eq!(site_bytes(&ROW_SITES[1], 0x40_0000, &|_| 0, both)[1], 216);
        for site in &ROW_SITES[2..4] {
            let bytes = site_bytes(site, 0x40_0000, &|_| 0, both);
            let at = if bytes[0] == 0x68 { 1 } else { 2 };
            assert_eq!(bytes[at], 220);
        }
        assert_eq!(row_y(12), 209);
        assert_eq!(NEXT_CASE, 0x8_0e30);
        assert_eq!(VALUE_CASE, 0x8_0c7e);
    }

    #[test]
    fn layout_and_cursor_identity_survive_every_toggle_combination() {
        let stock = Rows::new(false, false);
        let geo = Rows::new(true, false);
        let walk = Rows::new(false, true);
        let both = Rows::new(true, true);
        let layouts = [
            (stock, &[][..]),
            (geo, &[Row::Geo][..]),
            (walk, &[Row::Walk][..]),
            (both, &[Row::Geo, Row::Walk][..]),
            (stock.with_enemy(true), &[Row::Enemy][..]),
            (geo.with_enemy(true), &[Row::Geo, Row::Enemy][..]),
            (walk.with_enemy(true), &[Row::Walk, Row::Enemy][..]),
            (
                both.with_enemy(true),
                &[Row::Geo, Row::Walk, Row::Enemy][..],
            ),
        ];
        for (rows, expected) in layouts {
            assert_eq!(Rows::from_bits(rows.bits()), rows);
            assert_eq!(rows.entries().collect::<Vec<_>>(), expected);
            assert_eq!(rows.next(), 10 + expected.len());
            assert_eq!(rows.at(rows.next()), None);
            assert_eq!(row_y(rows.next()), 177 + expected.len() * 16);
            for (after, target) in layouts {
                for (index, row) in expected.iter().enumerate() {
                    let mapped = target.iter().position(|r| r == row).unwrap_or(target.len());
                    assert_eq!(rows.remap(after, 10 + index), 10 + mapped);
                }
                assert_eq!(rows.remap(after, rows.next()), after.next());
                assert_eq!(rows.remap(after, 9), 9);
                assert_eq!(rows.remap(after, usize::MAX), after.next());
            }
        }
        assert_eq!(walk.remap(both, 10), 11);
        assert_eq!(both.remap(walk, 11), 10);
        assert_eq!(both.remap(walk, 10), 11);
        assert_eq!(both.remap(geo, 11), 11);
        assert!(!can_change(Some(0xa1)));
        assert!(!can_change(None));
        assert!(can_change(Some(0x65)));
    }
}
