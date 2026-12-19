//! Where each page's rows go and the client height that fits the page (SPEC B55). Rows are
//! laid out top-down from the launcher's margin; the button row sits one [`GAP`] under the
//! page's last line, and the client area ends one [`MARGIN`] under the buttons. The width is
//! fixed. The window measures each text with the message font and passes its height in
//! pixels; this arithmetic is the same on every machine.

/// Layout in 96-DPI pixels.
pub const MARGIN: i32 = 16;
/// The client width.
pub const WIDTH: i32 = 480;
/// The heading's row.
pub const HEADING: i32 = 20;
/// From the heading to the text under it.
pub const HEADING_GAP: i32 = 6;
/// The folder label's row.
pub const LABEL: i32 = 18;
/// From the label to the field.
pub const LABEL_GAP: i32 = 4;
/// The folder field and Browse.
pub const FIELD: i32 = 26;
/// A check box's row.
pub const BOX: i32 = 20;
/// Between the two shortcut boxes.
pub const BOX_GAP: i32 = 4;
/// The standard gap between groups, and above the button row.
pub const GAP: i32 = 12;
/// A button's width.
pub const BUTTON_WIDTH: i32 = 100;
/// The default button's width on the ready page.
pub const WIDE_BUTTON: i32 = 130;
/// A button's height.
pub const BUTTON_HEIGHT: i32 = 28;

/// `pixels` at 96 DPI, at `dpi`.
#[must_use]
pub fn scale(dpi: u32, pixels: i32) -> i32 {
    pixels * i32::try_from(dpi).unwrap_or(96) / 96
}

/// The client width at `dpi`.
#[must_use]
pub fn width(dpi: u32) -> i32 {
    scale(dpi, WIDTH)
}

/// The width a line of text has at `dpi`: the client width less both margins.
#[must_use]
pub fn inner(dpi: u32) -> i32 {
    scale(dpi, WIDTH - 2 * MARGIN)
}

/// The ready page's rows: the y of each, top-down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ready {
    /// The line under the heading.
    pub intro_y: i32,
    /// Its height.
    pub intro_height: i32,
    /// The folder label.
    pub label_y: i32,
    /// The folder field and Browse.
    pub field_y: i32,
    /// The desktop box.
    pub desktop_y: i32,
    /// The Start menu box.
    pub start_menu_y: i32,
    /// The status sentence, when there is one.
    pub message_y: i32,
    /// Its height, 0 when there is none.
    pub message_height: i32,
    /// The button row.
    pub buttons_y: i32,
    /// The client height.
    pub height: i32,
}

/// The ready page, its intro `intro` pixels high and its status sentence `message` pixels
/// high, `None` when there is none.
#[must_use]
pub fn ready(dpi: u32, intro: i32, message: Option<i32>) -> Ready {
    let s = |pixels| scale(dpi, pixels);
    let intro_y = s(MARGIN) + s(HEADING) + s(HEADING_GAP);
    let label_y = intro_y + intro + s(GAP);
    let field_y = label_y + s(LABEL) + s(LABEL_GAP);
    let desktop_y = field_y + s(FIELD) + s(GAP);
    let start_menu_y = desktop_y + s(BOX) + s(BOX_GAP);
    let boxes_end = start_menu_y + s(BOX);
    let message_y = boxes_end + s(GAP);
    let last = message.map_or(boxes_end, |height| message_y + height);
    let buttons_y = last + s(GAP);
    Ready {
        intro_y,
        intro_height: intro,
        label_y,
        field_y,
        desktop_y,
        start_menu_y,
        message_y,
        message_height: message.unwrap_or(0),
        buttons_y,
        height: buttons_y + s(BUTTON_HEIGHT) + s(MARGIN),
    }
}

/// The last page's rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Done {
    /// The lines under the heading.
    pub lines_y: i32,
    /// Their height.
    pub lines_height: i32,
    /// The Start box, when it shows.
    pub start_now_y: i32,
    /// The button row.
    pub buttons_y: i32,
    /// The client height.
    pub height: i32,
}

/// The last page, its lines `lines` pixels high, with or without the Start box.
#[must_use]
pub fn done(dpi: u32, lines: i32, start_now: bool) -> Done {
    let s = |pixels| scale(dpi, pixels);
    let lines_y = s(MARGIN) + s(HEADING) + s(HEADING_GAP);
    let start_now_y = lines_y + lines + s(GAP);
    let last = if start_now {
        start_now_y + s(BOX)
    } else {
        lines_y + lines
    };
    let buttons_y = last + s(GAP);
    Done {
        lines_y,
        lines_height: lines,
        start_now_y,
        buttons_y,
        height: buttons_y + s(BUTTON_HEIGHT) + s(MARGIN),
    }
}

/// The progress page's client height: the heading between two margins.
#[must_use]
pub fn working(dpi: u32) -> i32 {
    scale(dpi, MARGIN) + scale(dpi, HEADING) + scale(dpi, MARGIN)
}
