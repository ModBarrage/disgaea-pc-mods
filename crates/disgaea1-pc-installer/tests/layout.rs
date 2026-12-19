//! Each page's rows and client height (SPEC B55): the page's last line, one gap, the buttons,
//! one margin. Text heights stand for wrapped lines of the message font: one line is at least
//! a label row (18 px at 96 DPI, 27 at 144); two and three lines are 30 and 45 px at 96 DPI,
//! 46 and 69 at 144.

use disgaea1_pc_installer::layout::{self, Done, Ready};

/// The intro of both ready pages wraps to two lines in the window (pc-tests/v2 captures).
const INTRO: [(u32, i32); 2] = [(96, 30), (144, 46)];
/// A status sentence of none, one, two and three lines.
const STATUS: [(u32, [Option<i32>; 4]); 2] = [
    (96, [None, Some(18), Some(30), Some(45)]),
    (144, [None, Some(27), Some(46), Some(69)]),
];

fn intro(dpi: u32) -> i32 {
    INTRO.iter().find(|(d, _)| *d == dpi).expect("dpi").1
}

#[test]
fn the_ready_page_is_as_high_as_its_status_sentence_needs() {
    let heights: Vec<(u32, Vec<i32>)> = STATUS
        .iter()
        .map(|(dpi, statuses)| {
            (
                *dpi,
                statuses
                    .iter()
                    .map(|status| layout::ready(*dpi, intro(*dpi), *status).height)
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        heights,
        vec![
            (96, vec![244, 274, 286, 301]),
            (144, vec![367, 412, 431, 454]),
        ]
    );
}

#[test]
fn the_ready_rows_go_top_down_and_the_buttons_sit_one_gap_under_the_last_line() {
    for (dpi, statuses) in STATUS {
        let s = |pixels| layout::scale(dpi, pixels);
        for status in statuses {
            let page: Ready = layout::ready(dpi, intro(dpi), status);
            assert_eq!(page.intro_y, s(16) + s(20) + s(6));
            assert_eq!(page.label_y, page.intro_y + page.intro_height + s(12));
            assert_eq!(page.field_y, page.label_y + s(18) + s(4));
            assert_eq!(page.desktop_y, page.field_y + s(26) + s(12));
            assert_eq!(page.start_menu_y, page.desktop_y + s(20) + s(4));
            assert_eq!(page.message_y, page.start_menu_y + s(20) + s(12));
            assert_eq!(page.message_height, status.unwrap_or(0));
            let last = status.map_or(page.start_menu_y + s(20), |height| page.message_y + height);
            assert_eq!(page.buttons_y - last, s(layout::GAP), "{dpi} {status:?}");
            assert_eq!(page.height, page.buttons_y + s(28) + s(16));
        }
    }
}

#[test]
fn the_last_page_is_as_high_as_its_lines() {
    // An install (three paragraphs, the Start box), a failure (two paragraphs, no box) and a
    // Remove (one line, no box), at 96 and 144 DPI.
    let cases = [
        (96, 90, true, 220),
        (96, 75, false, 173),
        (96, 18, false, 116),
        (144, 138, true, 333),
        (144, 115, false, 262),
        (144, 27, false, 174),
    ];
    for (dpi, lines, start_now, height) in cases {
        let s = |pixels| layout::scale(dpi, pixels);
        let page: Done = layout::done(dpi, lines, start_now);
        assert_eq!(page.height, height, "{dpi} {lines} {start_now}");
        assert_eq!(page.lines_y, s(16) + s(20) + s(6));
        assert_eq!(page.lines_height, lines);
        assert_eq!(page.start_now_y, page.lines_y + lines + s(12));
        let last = if start_now {
            page.start_now_y + s(20)
        } else {
            page.lines_y + lines
        };
        assert_eq!(page.buttons_y - last, s(layout::GAP));
        assert_eq!(page.height, page.buttons_y + s(28) + s(16));
    }
}

#[test]
fn the_progress_page_is_its_heading_between_two_margins() {
    assert_eq!(layout::working(96), 52);
    assert_eq!(layout::working(144), 78);
}

#[test]
fn the_width_is_fixed() {
    assert_eq!(layout::width(96), 480);
    assert_eq!(layout::width(144), 720);
    assert_eq!(layout::inner(96), 448);
    assert_eq!(layout::inner(144), 672);
}
