//! Geo effect speed: the mod-menu option `geo-speed/geo-speed`, its row on
//! the game's own Settings screen, the speed file, and the arithmetic that
//! runs the Geo animations two or four times as fast. The game's addresses
//! were read from its code and checked in the running stock game; the hooks
//! that use this module are in `windows::geo`.
//!
//! While the option is on, page 1 of Settings has a twelfth row: "Geo
//! Speed", whose value is 1x, 2x or 4x, takes Next Page's index 10 and
//! place, and Next Page moves down to index 11, the last row. Thirteen code
//! edits make it: the page's row count, box height, mouse hover bound and
//! mouse click height grow by one row; Next Page's label is drawn one row
//! lower (two draw paths, two immediates each); the update's jump table
//! sends index 10 to its default case and the bound's branch sends index 11
//! to Next Page's case; and three calls of the screen's update and draw
//! (the draw, the help line and the value-change sound) go through hooks. At
//! 2x and 4x 29 more edits make the speed group: the three callers of the
//! Geo chain state machine (RVA 0x46090) and the three of the Bonus Gauge
//! drain (RVA 0x455c0), which run its blocking steps faster, the drain's
//! tick, which keeps the stock one every 5 frames, its rank-up chime, which
//! a Geo sequence's faster gauge plays shortened (`crate::sound`), and
//! twenty edits that
//! put what the chain starts on the same clock: its two visual
//! effects, three delayed sounds, eight cursor and focus glides, one zoom,
//! two damage popups and the hit pose's length inside `sub_46090`, the
//! camera follow in `sub_5c0f0` in a Geo sequence, and the popups' fade
//! in `sub_d02a0`, by the speed a popup was given; the DLL also puts each
//! fast popup back on the stock path at the end of every frame. The last
//! edit is in the scene script VM (`sub_b6420`): while a script holds the
//! player's input locked, its `Wait` counts the stock frames a faster Geo
//! sequence stood for ([`Waits`]), so a scene that waits over a sequence it
//! started goes on as soon after it as in stock. With the option off, or
//! at 1x for the second group, every byte is stock.

use std::sync::atomic::{AtomicU32, Ordering};

use crate::modmenu::Memory;

/// The option's key in the menu file and the options file.
pub(crate) const KEY: &str = "geo-speed/geo-speed";
/// First line of the speed file, `mods\geo-speed.txt`.
const FILE_HEADER: &str = "disgaea1-geo-speed 1";
/// A speed file holds at most this many bytes; a reader stops one past it.
pub(crate) const MAX_FILE: u64 = 64;

/// The new row's index on page 1: Next Page's stock index and place.
pub(crate) const ROW: u32 = 10;
/// Next Page's index on page 1 while the new row is there: the last.
pub(crate) const NEXT_PAGE: u32 = 11;
/// Next Page's stock index.
const STOCK_NEXT_PAGE: u32 = 10;
/// Page 1's first row is drawn at this y, each next one 16 lower (RVA
/// 0x7e388..0x7e38b draws the cursor the same way).
const FIRST_ROW_Y: usize = 0x11;
/// The Settings page whose rows the new row joins.
pub(crate) const PAGE: u32 = 1;
/// The stock procedures the hooked calls reach, by RVA: one copy for the
/// site tables and the hooks that call them on.
pub(crate) const DRAW: usize = 0x7_c6e0;
pub(crate) const HELP_LINE: usize = 0xb_3d40;
pub(crate) const SOUND: usize = 0xd_e090;
pub(crate) const CHAIN: usize = 0x4_6090;
pub(crate) const BONUS: usize = 0x4_55c0;
/// What the chain starts its effects with: a visual effect (`ecx`, `edx`,
/// seven stack words the caller removes; the fourth is the playback speed),
/// a sound after a delay (`cx`, `dx`, two words the caller removes; the
/// second is the delay in frames), a glide of an actor or the camera's
/// focus and the camera's follow of it (`this`, x, y, z, frames; four words
/// the callee removes), a camera zoom (`this`, target, frames; two words),
/// and a unit's damage with its popup (`edx` the unit, two words the caller
/// removes).
pub(crate) const EFFECT: usize = 0x7_8d50;
pub(crate) const DELAYED_SOUND: usize = 0x7_8820;
pub(crate) const GLIDE: usize = 0x6_cab0;
pub(crate) const ZOOM: usize = 0xf_84a0;
pub(crate) const FOLLOW: usize = 0xf_8350;
pub(crate) const DAMAGE: usize = 0x7_6090;
/// A damage popup's per-frame update, the callback its handler slot holds
/// (RVA 0xd089e).
pub(crate) const POPUP_UPDATE: usize = 0xd_02a0;

/// The game data the hooks read and write, by RVA: the Settings page (VA
/// 0x5b26d8), its live cursor (VA 0x6772c0), the page-1 cursor it keeps
/// while closed (VA 0x664750), the Geo chain's state (VA 0x6645f8) and its
/// countdown (VA 0x8895d4).
pub(crate) const SETTINGS_PAGE: usize = 0x1b_26d8;
pub(crate) const CURSOR: usize = 0x27_72c0;
pub(crate) const KEPT_CURSOR: usize = 0x26_4750;
pub(crate) const CHAIN_STATE: usize = 0x26_45f8;
pub(crate) const COUNTDOWN: usize = 0x48_95d4;
/// The battle phase (VA 0x889618) and the enemy turn's step (VA 0x889904),
/// the camera's zoom target, step and frames left (VA 0x730a4c, 0x730a50,
/// 0x730a54: `g_CameraState` + 0xcc), and the handler slot table (VA
/// 0x6cfa70: 1024 slots of 0x14 bytes, a callback then a record pointer).
pub(crate) const BATTLE_PHASE: usize = 0x48_9618;
pub(crate) const ENEMY_STEP: usize = 0x48_9904;
pub(crate) const ZOOM_WORDS: usize = 0x33_0a4c;
pub(crate) const SLOTS: usize = 0x2c_fa70;
pub(crate) const SLOT_COUNT: usize = 1024;
pub(crate) const SLOT_SIZE: usize = 0x14;
/// The script lock (VA 0x6b75a8): scene opcode 0x05 stores 1 (RVA 0xb66da)
/// and 0x06 stores 0 (RVA 0xb66fa) unless bit 0 of the byte at VA 0x6194d9
/// is set; the scene runtime's reset also writes it (RVA 0xbd4cb). While it
/// is not 0 the player's input is locked and a scene script drives the game.
pub(crate) const SCRIPT_LOCK: usize = 0x2b_75a8;

/// The scene phase global reads this while the phase whose Settings rows 5
/// to 10 are greyed and inert runs (RVA 0x7cf82, 0x80c89); the new row
/// follows them there.
pub(crate) const GREYED_PHASE: u32 = 0xa1;

/// Geo animations at stock speed, twice or four times as fast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Speed {
    One,
    Two,
    Four,
}

impl Speed {
    /// A fresh install, or a speed file that is missing or refused.
    pub(crate) const DEFAULT: Self = Self::Two;

    /// Stock calls one frame is worth.
    pub(crate) const fn factor(self) -> u32 {
        match self {
            Self::One => 1,
            Self::Two => 2,
            Self::Four => 4,
        }
    }

    /// The speed of a factor `factor` returns.
    pub(crate) const fn from_factor(factor: u32) -> Option<Self> {
        match factor {
            1 => Some(Self::One),
            2 => Some(Self::Two),
            4 => Some(Self::Four),
            _ => None,
        }
    }

    /// The next speed in the order 1x, 2x, 4x, wrapping at both ends, as the
    /// Settings screen's numeric rows do: right and confirm go up, left down.
    pub(crate) const fn step(self, up: bool) -> Self {
        match (self, up) {
            (Self::One, true) | (Self::Four, false) => Self::Two,
            (Self::Two, true) | (Self::One, false) => Self::Four,
            (Self::Four, true) | (Self::Two, false) => Self::One,
        }
    }

    /// "1x", "2x" or "4x" in the game's full-width CP932, NUL-terminated.
    pub(crate) const fn label(self) -> &'static [u8] {
        match self {
            Self::One => &[0x82, 0x50, 0x82, 0x98, 0],
            Self::Two => &[0x82, 0x51, 0x82, 0x98, 0],
            Self::Four => &[0x82, 0x53, 0x82, 0x98, 0],
        }
    }
}

/// "Geo Speed" in full-width CP932, as the Settings screen's own labels are.
pub(crate) const LABEL: &[u8] = &[
    0x82, 0x66, 0x82, 0x85, 0x82, 0x8f, 0x81, 0x40, 0x82, 0x72, 0x82, 0x90, 0x82, 0x85, 0x82, 0x85,
    0x82, 0x84, 0,
];
/// The help line under the row: "Speed of Geo Panel effects".
pub(crate) const HELP: &[u8] = &[
    0x82, 0x72, 0x82, 0x90, 0x82, 0x85, 0x82, 0x85, 0x82, 0x84, 0x81, 0x40, 0x82, 0x8f, 0x82, 0x86,
    0x81, 0x40, 0x82, 0x66, 0x82, 0x85, 0x82, 0x8f, 0x81, 0x40, 0x82, 0x6f, 0x82, 0x81, 0x82, 0x8e,
    0x82, 0x85, 0x82, 0x8c, 0x81, 0x40, 0x82, 0x85, 0x82, 0x86, 0x82, 0x86, 0x82, 0x85, 0x82, 0x83,
    0x82, 0x94, 0x82, 0x93, 0,
];

/// The option is on among the applied `(key, on)` pairs of the mod list.
pub(crate) fn enabled<'a>(mut applied: impl Iterator<Item = (&'a str, bool)>) -> bool {
    applied.any(|(key, on)| on && key == KEY)
}

/// The Settings cursor is on the new row, with its edits in place.
pub(crate) const fn on_row(row_on: bool, page: Option<usize>, cursor: Option<usize>) -> bool {
    row_on
        && matches!(page, Some(page) if page == PAGE as usize)
        && matches!(cursor, Some(cursor) if cursor == ROW as usize)
}

/// The y at which page 1's row `index` is drawn.
pub(crate) const fn row_y(index: u32) -> usize {
    FIRST_ROW_Y + index as usize * 16
}

/// Which text the help line shows on page 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HelpLine {
    /// What the screen picked.
    Stock,
    /// The new row's own text.
    Row,
    /// Page 1's help pointer at this index: Next Page's, now that its index
    /// is past the 11 pointers (VA 0x8be60c[11], ends 0x8be638).
    Entry(u32),
}

/// The help line for the Settings cursor.
pub(crate) const fn help_line(
    row_on: bool,
    page: Option<usize>,
    cursor: Option<usize>,
) -> HelpLine {
    if !row_on || !matches!(page, Some(page) if page == PAGE as usize) {
        return HelpLine::Stock;
    }
    match cursor {
        Some(cursor) if cursor == ROW as usize => HelpLine::Row,
        Some(cursor) if cursor == NEXT_PAGE as usize => HelpLine::Entry(STOCK_NEXT_PAGE),
        _ => HelpLine::Stock,
    }
}

/// The new row is greyed and keeps its value in this scene phase, as page
/// 1's rows 5 to 10 do.
pub(crate) const fn greyed(phase: Option<usize>) -> bool {
    matches!(phase, Some(phase) if phase == GREYED_PHASE as usize)
}

/// Read the speed file: its header, then `speed 1`, `speed 2` or `speed 4`.
pub(crate) fn parse_file(text: &str) -> Result<Speed, String> {
    if u64::try_from(text.len()).map_or(true, |length| length > MAX_FILE) {
        return Err(format!("a speed file holds at most {MAX_FILE} bytes"));
    }
    let mut lines = text.lines();
    if lines.next() != Some(FILE_HEADER) {
        return Err(format!("expected {FILE_HEADER:?} on line 1"));
    }
    let speed = lines
        .next()
        .and_then(|line| line.strip_prefix("speed "))
        .and_then(|factor| match factor {
            "1" => Some(Speed::One),
            "2" => Some(Speed::Two),
            "4" => Some(Speed::Four),
            _ => None,
        })
        .ok_or("expected speed 1, 2 or 4 on line 2")?;
    if lines.next().is_some() {
        return Err("expected two lines".into());
    }
    Ok(speed)
}

/// The speed file for `speed`.
pub(crate) fn file_text(speed: Speed) -> String {
    format!("{FILE_HEADER}\nspeed {}\n", speed.factor())
}

/// The Settings value change for a press the screen accepted on the new
/// row: down for left, which the screen reads as -1 (RVA 0x809a9), up for
/// right, confirm or a mouse click. A left pressed with one of those is no
/// change, and the screen does not get this far (RVA 0x809b3).
pub(crate) const fn changed(speed: Speed, left_input: u8) -> Speed {
    speed.step(left_input != 2)
}

/// Where a page-1 cursor goes when the new row goes: one on Next Page
/// follows it back to index 10. One on the row itself is then on Next Page,
/// which takes the row's place.
pub(crate) const fn without_row(cursor: u32) -> Option<u32> {
    if cursor == NEXT_PAGE {
        Some(STOCK_NEXT_PAGE)
    } else {
        None
    }
}

/// Where a page-1 cursor goes when the new row comes: one on Next Page
/// follows it down to index 11.
pub(crate) const fn with_row(cursor: u32) -> Option<u32> {
    if cursor == STOCK_NEXT_PAGE {
        Some(NEXT_PAGE)
    } else {
        None
    }
}

/// Move a page-1 cursor on Next Page, the live one or the one kept while the
/// screen is closed, after the row has come (`on`) or gone. False when a
/// move it needed did not verify.
pub(crate) fn move_cursor(memory: &mut impl Memory, on: bool) -> bool {
    let moved = |word: [u8; 4]| {
        let cursor = u32::from_le_bytes(word);
        if on {
            with_row(cursor)
        } else {
            without_row(cursor)
        }
    };
    let mut done = true;
    let mut word = [0; 4];
    if memory.read(KEPT_CURSOR, &mut word)
        && let Some(cursor) = moved(word)
    {
        done &= memory.write(KEPT_CURSOR, &cursor.to_le_bytes());
    }
    let mut page = [0; 4];
    if memory.read(SETTINGS_PAGE, &mut page)
        && u32::from_le_bytes(page) == PAGE
        && memory.read(CURSOR, &mut word)
        && let Some(cursor) = moved(word)
    {
        done &= memory.write(CURSOR, &cursor.to_le_bytes());
    }
    done
}

/// One frame of the Geo chain at `factor` with `owed` calls carried: the
/// countdown is lowered by the calls [`chain_skip`] allows, then `stock`
/// (RVA 0x46090) is called once. Returns its result, the calls owed to
/// the next frame (none once the chain is done, and none when the lowered
/// countdown did not verify, since those calls may already be spent), and
/// the stock calls this frame stood for: the one made and those taken as a
/// lowered countdown.
pub(crate) fn chain_frame(
    memory: &mut impl Memory,
    factor: u32,
    owed: u32,
    stock: impl FnOnce() -> usize,
) -> (usize, u32, u32) {
    let credit = owed + factor.max(1) - 1;
    let (mut state, mut countdown) = ([0; 4], [0; 4]);
    let mut skip = 0;
    let mut known = true;
    if memory.read(CHAIN_STATE, &mut state) && memory.read(COUNTDOWN, &mut countdown) {
        let countdown = i32::from_le_bytes(countdown);
        skip = chain_skip(u32::from_le_bytes(state), countdown, credit);
        let lowered = countdown - i32::try_from(skip).unwrap_or(0);
        if skip > 0 && !memory.write(COUNTDOWN, &lowered.to_le_bytes()) {
            skip = 0;
            known = false;
        }
    }
    let done = stock();
    let owed = if done == 0 && known {
        (credit - skip).min(MAX_OWED)
    } else {
        0
    };
    (done, owed, 1 + skip)
}

/// The scene script VM's wait countdown in a script-locked scene, kept in
/// step with a faster Geo sequence. `sub_b6420` runs once a frame for each
/// scene context and, while the context's countdown (+ 0x20, set by `Wait`,
/// scene opcode 0x01, and by 0x0b) is above 0, only lowers it by one (RVA
/// 0xb651f). A scene that drives a battle itself waits a fixed number of
/// frames over the Geo sequence it started: the story's Geo Effects tutorial
/// (SCRIPT 11309) presses its attack through and then waits 600 frames,
/// sized for the stock chain and gauge. A frame of a faster sequence stands
/// for several stock frames ([`chain_frame`], [`bonus_frame`]); the
/// countdown loses that many on the next frame, so the scene goes on as
/// many frames after the sequence as in stock. The count is whatever the
/// hooks ran faster, a gauge drained faster outside a chain included; a
/// hook that made its one stock call counts one. Outside a script lock,
/// and on a frame after one in which no Geo hook ran faster, a countdown
/// loses one, as in stock.
pub(crate) struct Waits {
    /// The stock frames the Geo hooks stood for in the frame so far.
    stood: AtomicU32,
}

impl Waits {
    pub(crate) const fn new() -> Self {
        Self {
            stood: AtomicU32::new(0),
        }
    }

    /// A Geo hook's frame stood for `calls` stock frames. The chain and the
    /// gauge run in different battle phases; were two hooks to run in one
    /// frame, stock would have run both in one frame too, so the larger
    /// count stands.
    pub(crate) fn stood(&self, calls: u32) {
        self.stood.fetch_max(calls, Ordering::AcqRel);
    }

    /// The end of a frame: what each wait countdown loses on the next
    /// frame's call of the VM, which the hook at RVA 0xb651f reads. It is
    /// the stock frames this frame's Geo hooks stood for when that is more
    /// than one and a script holds the lock (`locked`, asked only then);
    /// 1, the stock step, otherwise. The count starts again.
    pub(crate) fn frame_end(&self, locked: impl FnOnce() -> bool) -> u32 {
        let stood = self.stood.swap(0, Ordering::AcqRel);
        if stood > 1 && locked() { stood } else { 1 }
    }
}

/// A wait countdown of `left` (above 0, as the VM tests before the hooked
/// `dec`, RVA 0xb64d0) after one call at the frame's `step`, with the
/// script lock as that call finds it (`locked`): a scene that unlocked
/// earlier in the frame leaves the others the stock step. Never below 0,
/// where the VM goes on; with a step of 1 the stock `dec`. The hook's own
/// arithmetic, here for the tests.
#[cfg(test)]
pub(crate) const fn wait_left(left: i32, step: u32, locked: bool) -> i32 {
    let lowered = left.saturating_sub_unsigned(if locked { step } else { 1 });
    if lowered < 0 { 0 } else { lowered }
}

/// One frame of the Bonus Gauge drain at `factor`: up to `factor` calls of
/// `stock` (RVA 0x455c0), stopping at the first that is done. Returns that
/// call's result, or the last call's, and the calls made: the stock frames
/// this frame stood for.
pub(crate) fn bonus_frame(factor: u32, mut stock: impl FnMut() -> usize) -> (usize, u32) {
    let most = factor.max(1);
    for made in 1..most {
        let done = stock();
        if done != 0 {
            return (done, made);
        }
    }
    (stock(), most)
}

/// The points left in the Bonus Gauge drain (VA 0x889584), which a stock
/// call reads before it moves one (RVA 0x455ec, 0x4563c).
pub(crate) const GAUGE_POINTS: usize = 0x48_9584;

/// The gauge's first points: `points` when the drain starts a gauge (it
/// left none after its last frame, or holds more than it left), `start`
/// otherwise.
const fn gauge_start(start: u32, left: u32, points: u32) -> u32 {
    if left == 0 || points > left {
        points
    } else {
        start
    }
}

/// Whether the drain's tick (sound 0x1a, the call at RVA 0x4561e) plays in
/// a stock call with `points` left, a multiple of 5, in a gauge of `start`
/// points drained `factor` calls a frame. Stock plays one every 5 points,
/// one every 5 frames; `factor` calls a frame keep one tick in `factor`, so
/// they too play one every 5 frames: those at a multiple of `5 * factor`
/// points, the last 5 frames before the gauge ends as in stock. A gauge
/// shorter than that keeps its first tick.
const fn tick_plays(points: u32, start: u32, factor: u32) -> bool {
    let every = 5 * factor;
    factor <= 1 || points.is_multiple_of(every) || (start < every && points == start - start % 5)
}

/// The gauge hook's state, which the tick hook reads: the factor while a
/// gauge call makes its stock calls (1 outside one), the points its gauge
/// started with and those it left after its last frame.
pub(crate) struct Gauge {
    factor: AtomicU32,
    start: AtomicU32,
    left: AtomicU32,
}

impl Gauge {
    pub(crate) const fn new() -> Self {
        Self {
            factor: AtomicU32::new(1),
            start: AtomicU32::new(0),
            left: AtomicU32::new(0),
        }
    }

    /// One gauge call at `factor` ([`bonus_frame`]), `points` reading the
    /// drain's points left: the gauge's start is taken before the stock
    /// calls, the tick sees `factor` during them, and the points left are
    /// kept after them. Returns [`bonus_frame`]'s result and calls made.
    pub(crate) fn frame(
        &self,
        factor: u32,
        points: impl Fn() -> u32,
        stock: impl FnMut() -> usize,
    ) -> (usize, u32) {
        let start = gauge_start(
            self.start.load(Ordering::Acquire),
            self.left.load(Ordering::Acquire),
            points(),
        );
        self.start.store(start, Ordering::Release);
        self.factor.store(factor, Ordering::Release);
        let done = bonus_frame(factor, stock);
        self.factor.store(1, Ordering::Release);
        self.left.store(points(), Ordering::Release);
        done
    }

    /// The stock calls the running gauge call makes a frame: 1 outside one.
    pub(crate) fn calls(&self) -> u32 {
        self.factor.load(Ordering::Acquire)
    }

    /// Whether the tick plays with `points` left ([`tick_plays`]).
    pub(crate) fn tick(&self, points: u32) -> bool {
        tick_plays(
            points,
            self.start.load(Ordering::Acquire),
            self.factor.load(Ordering::Acquire),
        )
    }

    /// Forget the last gauge, so the next call starts one: the speed group
    /// was put in or taken out, which can leave a gauge undrained.
    pub(crate) fn reset(&self) {
        self.left.store(0, Ordering::Release);
    }
}

/// How many of `credit` extra stock calls of the Geo chain state machine
/// one frame can take before its single real call, given its state (VA
/// 0x6645f8) and countdown (VA 0x8895d4). A stock call in state 1
/// decrements the countdown and acts once it reaches 0 (RVA 0x4622c,
/// 0x4653d, 0x46240): a call that starts at 1 or less acts. One in state 2
/// decrements it and acts once it is below 0 (RVA 0x460dc, 0x460fd): a call
/// that starts at 0 or less acts. A call that does not act does nothing
/// else that lasts, so taking it as a lowered countdown is the same as
/// making it. State 0 has no countdown: it acts on every call.
pub(crate) fn chain_skip(state: u32, countdown: i32, credit: u32) -> u32 {
    let first_acting = match state {
        1 => 1,
        2 => 0,
        _ => return 0,
    };
    let quiet = countdown.saturating_sub(first_acting).max(0);
    credit.min(u32::try_from(quiet).unwrap_or(0))
}

/// Extra stock calls owed to the chain are carried to the next frame up to
/// this many: each flip at 4x leaves at most three.
pub(crate) const MAX_OWED: u32 = 16;

/// The speed as a multiplier, for a factor above 1 that a speed has.
fn speedup(factor: u32) -> Option<f32> {
    match Speed::from_factor(factor)? {
        Speed::One => None,
        Speed::Two => Some(2.0),
        Speed::Four => Some(4.0),
    }
}

/// The stack words a hooked call of the chain's effects passes, by hook:
/// how many there are and which one the speed changes.
pub(crate) const fn stack_words(hook: Hook) -> Option<(usize, usize)> {
    match hook {
        Hook::Effect => Some((7, 3)),
        Hook::DelayedSound | Hook::Zoom => Some((2, 1)),
        Hook::Glide | Hook::Follow => Some((4, 3)),
        _ => None,
    }
}

/// Make one hooked call's stack words what `factor` needs, in place:
/// - the visual effect's playback speed (the effect's frame advances by it
///   each frame, RVA 0x78bdf) times the speed;
/// - the delay of a delayed sound (one frame less each frame, the sound at
///   the first frame it is 0 or less, RVA 0x787cd): it plays at frame
///   `(delay + 1) / factor`, rounded, instead of `delay + 1`;
/// - a glide's frames divided by the speed and rounded to a whole number,
///   at least 1: the glide steps `distance / frames` for the whole number of
///   frames (`cvttss2si`, RVA 0x6cb5d), so a fraction would stop it short;
/// - a zoom's frames divided by the speed: it steps toward its target and
///   stops on it (RVA 0xf8bb4, 0xf8868), so any number of frames above 0 is
///   whole;
/// - the camera follow's frames while `geo` (a Geo sequence runs,
///   [`in_sequence`]): [`follow_frames`] of the frames stock set in each of
///   the stock frames it stands for ([`stock_follow`]).
///
/// A zero, negative or not-a-number duration, a non-positive delay, a
/// factor of 1 or one no speed has, and a hook with no stack word to change
/// leave the words as they are. False when `words` is not the hook's.
pub(crate) fn adjust_call(hook: Hook, words: &mut [u32], factor: u32, geo: bool) -> bool {
    let Some((count, index)) = stack_words(hook) else {
        return false;
    };
    if words.len() != count {
        return false;
    }
    let Some(speed) = speedup(factor) else {
        return true;
    };
    let word = words[index];
    let frames = f32::from_bits(word);
    words[index] = match hook {
        Hook::Effect => (frames * speed).to_bits(),
        Hook::DelayedSound => sound_delay(word.cast_signed(), factor).cast_unsigned(),
        Hook::Glide if frames > 0.0 => (frames / speed).round().max(1.0).to_bits(),
        Hook::Zoom if frames > 0.0 => (frames / speed).to_bits(),
        Hook::Follow if geo => follow_frames(stock_follow(frames, speed), speed).to_bits(),
        _ => word,
    };
    true
}

/// The follow's frames stock would have set in each of the `speed` stock
/// frames one frame at that speed stands for. `sub_5c0f0` sets five frames
/// a whole tile between the focus and the point the camera follows (the
/// larger of x and z, at least one tile: RVA 0x5c435..0x5c503), and that
/// point is the focus of the frame before, so the tiles are how far the
/// focus moved in one frame. A frame at k moves it k stock frames' worth:
/// stock saw `tiles / k` whole tiles a frame (`floor(floor(d) / k)` is
/// `floor(d / k)`). Frames that are not five a tile stay.
fn stock_follow(frames: f32, speed: f32) -> f32 {
    let tiles = frames / 5.0;
    if speed <= 1.0 || !(1.0..=4096.0).contains(&tiles) || tiles.fract() != 0.0 {
        return frames;
    }
    5.0 * (tiles / speed).floor().max(1.0)
}

/// The camera follow's frames at `speed`. `sub_5c0f0` sets the follow again
/// every frame of a Geo sequence (RVA 0x5c4e5..0x5c566, five frames a tile
/// of distance, five when it is within one), and each call steps the camera
/// `gap / frames` toward the target (RVA 0xf83b5..0xf840d): a stock frame
/// closes `1 / frames` of the gap. One frame at the speed closes what
/// `speed` stock frames do, `1 - (1 - 1 / frames)^speed`. Frames of 1 or
/// fewer (a snap) or not a number stay.
fn follow_frames(frames: f32, speed: f32) -> f32 {
    if frames.is_nan() || frames <= 1.0 {
        return frames;
    }
    1.0 / (1.0 - (1.0 - 1.0 / frames).powf(speed))
}

/// A delayed sound's delay at `factor`: it plays `(delay + 1) / factor`
/// frames after it is queued, rounded half up, instead of `delay + 1`.
fn sound_delay(delay: i32, factor: u32) -> i32 {
    let Ok(factor) = i32::try_from(factor) else {
        return delay;
    };
    if delay <= 0 || factor <= 1 {
        return delay;
    }
    let plays = (2 * (delay + 1) + factor) / (2 * factor);
    (plays - 1).max(0)
}

/// The hit pose's length in frames (`mov eax, 0xa` at RVA 0x468df, stored
/// at actor + 0x24a and counted down once a frame, RVA 0x6c97c).
pub(crate) const FLINCH: u32 = 10;

/// The hit pose's length at `factor`, rounded up.
pub(crate) fn flinch_frames(factor: u32) -> u32 {
    match speedup(factor) {
        Some(_) => FLINCH.div_ceil(factor).max(1),
        None => FLINCH,
    }
}

/// A Geo phase: the player's chain or gauge (battle phase 0x96 or 0xa0),
/// or the enemy turn's (phase 0xc8, steps 10 and 11; RVA 0x4cb66 jumps to
/// the chain's caller for 10, the gauge's for 11).
pub(crate) const fn geo_phase(phase: u32, step: u32) -> bool {
    matches!(phase, 0x96 | 0xa0) || (phase == 0xc8 && matches!(step, 10 | 11))
}

/// In a Geo sequence: the chain's own phase (0x96, or the enemy turn's
/// step 10), or a gauge phase reached from it, `chained` saying the chain
/// hook ran with no frame outside a Geo phase ([`geo_phase`]) since. The
/// gauge phase 0xa0 also follows an ordinary attack, with no chain before
/// it; the camera follow is sped up only inside the sequence.
pub(crate) const fn in_sequence(phase: u32, step: u32, chained: bool) -> bool {
    phase == 0x96 || (phase == 0xc8 && step == 10) || (chained && geo_phase(phase, step))
}

/// The latch at the end of a frame, from `chained` (set by the chain hook
/// in it or kept from before) and the phase words: kept while the frame
/// ended in a Geo phase, cleared by any other frame or unreadable words.
/// Only the chain hook sets it.
pub(crate) const fn chained_after_frame(chained: bool, words: Option<(u32, u32)>) -> bool {
    chained && matches!(words, Some((phase, step)) if geo_phase(phase, step))
}

/// The stock procedure a hook's trampoline goes on to: the callee of the
/// sites it is reached from. None for the hooks that do the work
/// themselves or wrap a call in Rust.
pub(crate) const fn callee(hook: Hook) -> Option<usize> {
    match hook {
        Hook::Effect => Some(EFFECT),
        Hook::DelayedSound => Some(DELAYED_SOUND),
        Hook::Glide => Some(GLIDE),
        Hook::Zoom => Some(ZOOM),
        Hook::Follow => Some(FOLLOW),
        Hook::Damage => Some(DAMAGE),
        _ => None,
    }
}

/// The gauge's factor: `factor` in a Geo sequence, 1 in the gauge phase
/// after an ordinary attack (a Geo phase the chain did not lead to) and
/// when the phase words cannot be read. The third caller (RVA 0x5bdda,
/// case 0xa0 of the switch on the state at VA 0x88961c, entry 22 of the
/// jump table at RVA 0x5bf8c) runs outside these phases and keeps `factor`.
pub(crate) const fn gauge_factor(factor: u32, words: Option<(u32, u32)>, chained: bool) -> u32 {
    match words {
        Some((phase, step)) if geo_phase(phase, step) && !in_sequence(phase, step, chained) => 1,
        Some(_) => factor,
        None => 1,
    }
}

/// The length the rank-up chime is shortened by: the gauge call's `calls` a
/// frame (2 or 4) in a Geo sequence ([`in_sequence`]), 1 (stock) anywhere
/// else, including the third caller's gauge (RVA 0x5bdda, outside the Geo
/// phases) and an unreadable battle phase.
pub(crate) const fn chime_factor(calls: u32, words: Option<(u32, u32)>, chained: bool) -> u32 {
    match words {
        Some((phase, step)) if in_sequence(phase, step, chained) && matches!(calls, 2 | 4) => calls,
        _ => 1,
    }
}

/// The frames a zoom out the chain starts takes in stock (RVA 0x46406 and
/// 0x46cd9 store 30.0 with the target 1500.0 and step `(1500 - zoom) / 30`).
const ZOOM_OUT_FRAMES: f32 = 30.0;
const ZOOM_OUT_TARGET: f32 = 1500.0;

/// The camera's zoom target, step and frames left (three words from VA
/// 0x730a4c) read before and after one stock call of the chain. A zoom out
/// that call started (the words changed, to 30 frames toward 1500) is made
/// `factor` times as fast: the step times the speed, the frames divided by
/// it. None when there is nothing to change.
pub(crate) fn zoom_out(before: [u32; 3], after: [u32; 3], factor: u32) -> Option<[u32; 3]> {
    let speed = speedup(factor)?;
    if after == before
        || after[0] != ZOOM_OUT_TARGET.to_bits()
        || after[2] != ZOOM_OUT_FRAMES.to_bits()
    {
        return None;
    }
    let step = f32::from_bits(after[1]) * speed;
    Some([
        after[0],
        step.to_bits(),
        (ZOOM_OUT_FRAMES / speed).to_bits(),
    ])
}

/// A damage popup record (`sub_d0850` allocates 0x114 bytes).
pub(crate) const POPUP_SIZE: usize = 0x114;
/// Its fields: arrays of 8 singles, one per digit, for x (+ 0x14), y
/// (+ 0x34), x speed (+ 0x54), y speed (+ 0x74) and gravity (+ 0xb4), and of
/// words for the bounce counts (+ 0xd6) and start delays (+ 0xe6); the
/// digit count, its life in frames, its mode, the byte the speed is kept in
/// (written 0 by every spawn, RVA 0xd0a40, and read nowhere in stock) and
/// its alpha.
const POPUP_VX: usize = 0x54;
const POPUP_VY: usize = 0x74;
const POPUP_GRAVITY: usize = 0xb4;
const POPUP_DIGITS: usize = 0xd4;
const POPUP_DELAY: usize = 0xe6;
const POPUP_LIFE: usize = 0xf6;
const POPUP_MODE: usize = 0x10e;
pub(crate) const POPUP_TAG: usize = 0x10f;
pub(crate) const POPUP_ALPHA: usize = 0x111;
const POPUP_MAX_DIGITS: usize = 8;
/// A mode-1 popup starts fading once its life is below this (RVA 0xd02b6).
const POPUP_FADE_LIFE: u16 = 0xf0;

/// A damage popup just spawned, made to run `factor` times as fast: each
/// frame of it is `factor` stock frames. Each digit moves by `vy += g;
/// y += vy; x += vx` a frame (RVA 0xd038b..0xd03aa) and bounces off the
/// ground (y above 0: y speed reversed and damped, RVA 0xd03b7); with x
/// speed times k, gravity times k² and y speed `k * vy - g * k * (k - 1) /
/// 2` a frame of it lands where every k-th stock frame does until the first
/// bounce, and the bounces that follow keep the same damping. Start delays are divided by k, rounded up; a mode-1
/// popup's life before its fade is too; the speed is kept in the tag byte,
/// which makes the patched fade (RVA 0xd02dd) take k alpha steps a frame.
/// None when the speed is 1, the record is not a fresh popup's (its tag is
/// set, or it has no digits or more than 8) or not 0x114 bytes.
pub(crate) fn popup_scaled(record: &[u8], factor: u32) -> Option<Vec<u8>> {
    let speed = speedup(factor)?;
    if record.len() != POPUP_SIZE || record[POPUP_TAG] != 0 {
        return None;
    }
    let digits = usize::from(word16(record, POPUP_DIGITS));
    if digits == 0 || digits > POPUP_MAX_DIGITS {
        return None;
    }
    let mut out = record.to_vec();
    let float = |at: usize| f32::from_le_bytes(record[at..at + 4].try_into().unwrap_or([0; 4]));
    let factor16 = u16::try_from(factor).ok()?;
    for digit in 0..digits {
        let (vx, vy, gravity) = (
            POPUP_VX + 4 * digit,
            POPUP_VY + 4 * digit,
            POPUP_GRAVITY + 4 * digit,
        );
        let g = float(gravity);
        let new_vy = speed * float(vy) - g * speed * (speed - 1.0) / 2.0;
        out[vx..vx + 4].copy_from_slice(&(float(vx) * speed).to_le_bytes());
        out[vy..vy + 4].copy_from_slice(&new_vy.to_le_bytes());
        out[gravity..gravity + 4].copy_from_slice(&(g * speed * speed).to_le_bytes());
        let delay = POPUP_DELAY + 2 * digit;
        let scaled = word16(record, delay).div_ceil(factor16);
        out[delay..delay + 2].copy_from_slice(&scaled.to_le_bytes());
    }
    let life = word16(record, POPUP_LIFE);
    if record[POPUP_MODE] == 1 && life > POPUP_FADE_LIFE {
        let shorter = POPUP_FADE_LIFE + (life - POPUP_FADE_LIFE).div_ceil(factor16);
        out[POPUP_LIFE..POPUP_LIFE + 2].copy_from_slice(&shorter.to_le_bytes());
    }
    out[POPUP_TAG] = u8::try_from(factor).ok()?;
    Some(out)
}

/// The bounce's restitution: the double at VA 0x5983f0, 0.699999988079071,
/// which is this single widened. The update multiplies a single y speed by
/// it in the x87 and stores a single: the product of two singles is exact
/// in a double, so its rounding to a single is this single product's.
const POPUP_RESTITUTION: f32 = 0.7;
const POPUP_X: usize = 0x14;
const POPUP_Y: usize = 0x34;
const POPUP_BOUNCES: usize = 0xd6;

/// One stock update of a popup record (`sub_d02a0`): the fade first (from
/// the first digit's third bounce, RVA 0xd02ce, or a mode-1 popup's life
/// below 0xf0; one alpha step, freed at 0 or below), then per digit a start
/// delay counted down or the move and the bounce (RVA 0xd038b..0xd03ca),
/// then the life (RVA 0xd07e2, freed at 0 or below). False once freed.
fn stock_update(record: &mut [u8], digits: usize) -> bool {
    let life = word16(record, POPUP_LIFE).cast_signed();
    if (record[POPUP_MODE] == 1 && life < 0xf0) || word16(record, POPUP_BOUNCES) >= 3 {
        record[POPUP_ALPHA] = record[POPUP_ALPHA].wrapping_sub(1);
        if record[POPUP_ALPHA].cast_signed() <= 0 {
            return false;
        }
    }
    for digit in 0..digits {
        let delay_at = POPUP_DELAY + 2 * digit;
        let delay = word16(record, delay_at).cast_signed();
        if delay > 0 {
            put16(record, delay_at, (delay - 1).cast_unsigned());
            continue;
        }
        let vy = float32(record, POPUP_VY + 4 * digit) + float32(record, POPUP_GRAVITY + 4 * digit);
        let x = float32(record, POPUP_X + 4 * digit) + float32(record, POPUP_VX + 4 * digit);
        let y = float32(record, POPUP_Y + 4 * digit) + vy;
        put32(record, POPUP_X + 4 * digit, x);
        if y > 0.0 {
            let bounces = POPUP_BOUNCES + 2 * digit;
            put16(record, bounces, word16(record, bounces).wrapping_add(1));
            put32(record, POPUP_Y + 4 * digit, 0.0);
            put32(record, POPUP_VY + 4 * digit, -vy * POPUP_RESTITUTION);
        } else {
            put32(record, POPUP_Y + 4 * digit, y);
            put32(record, POPUP_VY + 4 * digit, vy);
        }
    }
    let life = word16(record, POPUP_LIFE).wrapping_sub(1);
    put16(record, POPUP_LIFE, life);
    life.cast_signed() > 0
}

/// A fast popup set at the end of a frame so that its next update lands
/// on the stock path. `origin` is the record as its spawn wrote it,
/// `current` the fast record now, with `u` updates run (the origin's life
/// less its own: a mode-0 popup's life is not scaled). The stock record
/// after `(u + 1) * factor` updates is where the next update is to leave
/// each digit: a digit still delayed there keeps its place with a delay one
/// update longer than that record's divided by the factor (rounded up); a
/// moving one is set back by one fast step, its y speed written as
/// [`popup_scaled`] writes a fresh one, so the update's step lands it on
/// the stock position, bounces inside the `factor` stock updates included.
/// The bounce counts are the stock ones, and the alpha is the stock one
/// plus the fade the update takes (the factor, once the first digit has
/// bounced three times). A popup stock frees within those updates is left
/// one alpha step from its end with the fade on, so that update frees it.
/// None unless `current` is `origin`'s fast record at `factor`: both 0x114
/// bytes, mode 0, the origin untagged and `current` tagged with `factor`,
/// the same digits and no more updates run than the origin's life.
pub(crate) fn popup_corrected(origin: &[u8], current: &[u8], factor: u32) -> Option<Vec<u8>> {
    let speed = speedup(factor)?;
    if origin.len() != POPUP_SIZE
        || current.len() != POPUP_SIZE
        || origin[POPUP_MODE] != 0
        || current[POPUP_MODE] != 0
        || origin[POPUP_TAG] != 0
        || u32::from(current[POPUP_TAG]) != factor
    {
        return None;
    }
    let digits = word16(origin, POPUP_DIGITS);
    if digits == 0
        || usize::from(digits) > POPUP_MAX_DIGITS
        || word16(current, POPUP_DIGITS) != digits
    {
        return None;
    }
    let digits = usize::from(digits);
    let updates = word16(origin, POPUP_LIFE).checked_sub(word16(current, POPUP_LIFE))?;
    let factor8 = u8::try_from(factor).ok()?;
    let factor16 = u16::from(factor8);
    let mut stock = origin.to_vec();
    let mut out = current.to_vec();
    let target = (u32::from(updates) + 1) * factor;
    if !(0..target).all(|_| stock_update(&mut stock, digits)) {
        out[POPUP_ALPHA] = 1;
        let bounces = word16(&out, POPUP_BOUNCES).max(3);
        put16(&mut out, POPUP_BOUNCES, bounces);
        return Some(out);
    }
    for digit in 0..digits {
        let (x, y, vy) = (
            POPUP_X + 4 * digit,
            POPUP_Y + 4 * digit,
            POPUP_VY + 4 * digit,
        );
        let bounces = POPUP_BOUNCES + 2 * digit;
        out[bounces..bounces + 2].copy_from_slice(&stock[bounces..bounces + 2]);
        let delay_at = POPUP_DELAY + 2 * digit;
        let delay = word16(&stock, delay_at).cast_signed();
        if delay > 0 {
            let left = delay.cast_unsigned().div_ceil(factor16) + 1;
            put16(&mut out, delay_at, left);
            for at in [x, y, vy] {
                out[at..at + 4].copy_from_slice(&stock[at..at + 4]);
            }
            continue;
        }
        put16(&mut out, delay_at, 0);
        // The update: vy += g; x += vx; y += vy (singles, RVA 0xd038b).
        let g = float32(&out, POPUP_GRAVITY + 4 * digit);
        let stock_g = float32(origin, POPUP_GRAVITY + 4 * digit);
        let step = speed * float32(&stock, vy) - stock_g * speed * (speed - 1.0) / 2.0;
        let before = step - g;
        let moved = before + g;
        let mut from = float32(&stock, y) - moved;
        if from + moved > 0.0 {
            from = -moved;
        }
        put32(&mut out, vy, before);
        put32(&mut out, y, from);
        let vx = float32(&out, POPUP_VX + 4 * digit);
        put32(&mut out, x, float32(&stock, x) - vx);
    }
    out[POPUP_ALPHA] = if word16(&stock, POPUP_BOUNCES) >= 3 {
        stock[POPUP_ALPHA].wrapping_add(factor8)
    } else {
        stock[POPUP_ALPHA]
    };
    Some(out)
}

fn float32(bytes: &[u8], at: usize) -> f32 {
    f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn put16(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn put32(bytes: &mut [u8], at: usize, value: f32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn word16(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

/// The records of damage popups that the handler slot table `after` holds
/// and `before` did not (same slot, now the popup update's callback with a
/// new record): those one call spawned. None unless both are the whole
/// table.
pub(crate) fn new_popups(before: &[u8], after: &[u8], update: u32) -> Vec<u32> {
    let whole = SLOT_COUNT * SLOT_SIZE;
    if before.len() != whole || after.len() != whole {
        return Vec::new();
    }
    let slot = |table: &[u8], index: usize| {
        let at = index * SLOT_SIZE;
        table.get(at..at + 8).map(|bytes| {
            (
                u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
                u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
            )
        })
    };
    (0..SLOT_COUNT)
        .filter_map(|index| {
            let (callback, record) = slot(after, index)?;
            let was = slot(before, index)?;
            (callback == update && record != 0 && was != (callback, record)).then_some(record)
        })
        .collect()
}

/// The records of the damage popups the handler slot table holds (slots
/// whose callback is the popup update), none unless it is the whole table.
pub(crate) fn popup_records(table: &[u8], update: u32) -> Vec<u32> {
    if table.len() != SLOT_COUNT * SLOT_SIZE {
        return Vec::new();
    }
    table
        .as_chunks::<SLOT_SIZE>()
        .0
        .iter()
        .filter_map(|slot| {
            let callback = u32::from_le_bytes([slot[0], slot[1], slot[2], slot[3]]);
            let record = u32::from_le_bytes([slot[4], slot[5], slot[6], slot[7]]);
            (callback == update && record != 0).then_some(record)
        })
        .collect()
}

/// One code edit, at an RVA of the admitted image.
pub(crate) struct Site {
    pub(crate) rva: usize,
    pub(crate) edit: Edit,
}

/// What a site holds in stock and what it holds patched.
pub(crate) enum Edit {
    /// The instruction's stock bytes and the same instruction with a new
    /// immediate.
    Bytes {
        stock: &'static [u8],
        patched: &'static [u8],
    },
    /// A `call rel32` to `target`, pointed at a hook instead.
    Call { target: usize, hook: Hook },
    /// A `ja rel32` to `target`, sent to `to` instead (both RVAs).
    Branch { target: usize, to: usize },
    /// A jump table entry: the loaded address of `target`, made `to`'s.
    Entry { target: usize, to: usize },
    /// Whole instructions, `stock`, replaced by a `call rel32` to a hook
    /// that does their work, then `nop`s to the same length.
    Code { stock: &'static [u8], hook: Hook },
}

/// The hooks a patched call reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hook {
    /// The Settings draw (RVA 0x7c6e0), then the new row.
    Draw,
    /// The help line (RVA 0xb3d40), with the new row's text on its row.
    Help,
    /// The value-change sound (RVA 0xde090), after the new row's change.
    Change,
    /// The Geo chain state machine (RVA 0x46090), with the countdown ahead.
    Chain,
    /// The Bonus Gauge drain (RVA 0x455c0), called up to the speed's factor.
    Bonus,
    /// The drain's tick (RVA 0xde090, sound 0x1a), played when
    /// [`tick_plays`].
    Tick,
    /// The drain's rank-up chime (RVA 0xde090, sound 0x18), played as in
    /// stock after the chime gate is set ([`chime_factor`]).
    Chime,
    /// A visual effect (RVA 0x78d50) at the speed's playback speed.
    Effect,
    /// A delayed sound (RVA 0x78820) with the delay divided by the speed.
    DelayedSound,
    /// A cursor or focus glide (RVA 0x6cab0) in fewer whole frames.
    Glide,
    /// A camera zoom (RVA 0xf84a0) in fewer frames.
    Zoom,
    /// The camera follow (RVA 0xf8350), closing as k stock frames do in a
    /// Geo sequence.
    Follow,
    /// A unit's damage (RVA 0x76090), then its new popup made as fast.
    Damage,
    /// The hit pose's length (`mov eax, 0xa`), divided by the speed.
    Flinch,
    /// A popup's fade step (`dec byte ptr [ebx+0x111]; mov al, [ebx+0x111];
    /// test al, al`), by the speed its tag byte holds, 1 for none.
    Fade,
    /// A scene wait's countdown step (`dec dword ptr [esi+0x20]; mov ecx,
    /// 0`), by the stock frames a faster Geo sequence stood for ([`Waits`]).
    Wait,
}

/// The new Settings row (`sub_80630`, `sub_7c6e0`).
pub(crate) const ROW_SITES: [Site; 13] = [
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
    // cmp ecx, 0xa; ja 0x80c7e: an index past the jump table goes to the
    // default case; with the row, only 11 does, and it goes to Next Page's.
    Site {
        rva: 0x8_0bf3,
        edit: Edit::Branch {
            target: 0x8_0c7e,
            to: 0x8_0e30,
        },
    },
    // The jump table's entry 10 (VA 0x481828, Next Page's case): the
    // default case, which plays the change sound, where the row changes.
    Site {
        rva: 0x8_1828,
        edit: Edit::Entry {
            target: 0x8_0e30,
            to: 0x8_0c7e,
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

const fn call_site(rva: usize, target: usize, hook: Hook) -> Site {
    Site {
        rva,
        edit: Edit::Call { target, hook },
    }
}

/// The speed group. First the callers of the two Geo procedures: the
/// player's battle phases 0x96 and 0xa0 (`sub_5c0f0`), the enemy turn's
/// sub-states 10 and 11 (`sub_4cb50`), and mode 5; then the drain's tick
/// and rank-up chime inside `sub_455c0`. Then what the chain starts (every call below but
/// the follow is inside `sub_46090`): its Clear-All blast (effect 0x58)
/// and tile flash (0x57); the Clear-All's three delayed sounds (0x132,
/// 0x34, 0x390); the cursor (`ecx` 0x778a10) and focus (0x730ba0) glides
/// of the Clear-All, each tile, the return and the start of a wave; the
/// return zoom; the camera follow of the focus and of a unit in
/// `sub_5c0f0` (only in a Geo sequence); the damage of the Clear-All and of
/// a wave; a wave's hit pose; a popup's fade; and, in the scene script VM
/// (`sub_b6420`), a wait's countdown.
pub(crate) const SPEED_SITES: [Site; 29] = [
    call_site(0x6_3c92, CHAIN, Hook::Chain),
    call_site(0x4_cb6d, CHAIN, Hook::Chain),
    call_site(0x6_4e27, CHAIN, Hook::Chain),
    call_site(0x6_3cc6, BONUS, Hook::Bonus),
    call_site(0x4_cb8a, BONUS, Hook::Bonus),
    call_site(0x5_bdda, BONUS, Hook::Bonus),
    call_site(0x4_561e, SOUND, Hook::Tick),
    call_site(0x4_567b, SOUND, Hook::Chime),
    call_site(0x4_64a0, EFFECT, Hook::Effect),
    call_site(0x4_66db, EFFECT, Hook::Effect),
    call_site(0x4_64d3, DELAYED_SOUND, Hook::DelayedSound),
    call_site(0x4_64e7, DELAYED_SOUND, Hook::DelayedSound),
    call_site(0x4_64fd, DELAYED_SOUND, Hook::DelayedSound),
    call_site(0x4_63c7, GLIDE, Hook::Glide),
    call_site(0x4_63f2, GLIDE, Hook::Glide),
    call_site(0x4_6783, GLIDE, Hook::Glide),
    call_site(0x4_67ae, GLIDE, Hook::Glide),
    call_site(0x4_6993, GLIDE, Hook::Glide),
    call_site(0x4_69be, GLIDE, Hook::Glide),
    call_site(0x4_6c9d, GLIDE, Hook::Glide),
    call_site(0x4_6cc8, GLIDE, Hook::Glide),
    call_site(0x4_69e5, ZOOM, Hook::Zoom),
    call_site(0x5_c52a, FOLLOW, Hook::Follow),
    call_site(0x5_c566, FOLLOW, Hook::Follow),
    call_site(0x4_618f, DAMAGE, Hook::Damage),
    call_site(0x4_68c5, DAMAGE, Hook::Damage),
    // mov eax, 0xa: the hit pose's frames, stored at RVA 0x468e4.
    Site {
        rva: 0x4_68df,
        edit: Edit::Code {
            stock: &[0xb8, 0x0a, 0, 0, 0],
            hook: Hook::Flinch,
        },
    },
    // dec byte ptr [ebx+0x111]; mov al, [ebx+0x111]; test al, al: one
    // basic block, entered only at its start (the jle at RVA 0xd02eb
    // reads the test's flags).
    Site {
        rva: 0xd_02dd,
        edit: Edit::Code {
            stock: &[
                0xfe, 0x8b, 0x11, 0x01, 0, 0, 0x8a, 0x83, 0x11, 0x01, 0, 0, 0x84, 0xc0,
            ],
            hook: Hook::Fade,
        },
    },
    // dec dword ptr [esi+0x20]; mov ecx, 0: a scene context's wait
    // countdown, reached only at its start (the je at RVA 0xb64dd and the
    // fall from 0xb651a); the cmove at RVA 0xb652a reads the dec's zero
    // flag.
    Site {
        rva: 0xb_651f,
        edit: Edit::Code {
            stock: &[0xff, 0x4e, 0x20, 0xb9, 0, 0, 0, 0],
            hook: Hook::Wait,
        },
    },
];

/// A `call rel32` at `at` that reaches `to`, both absolute addresses.
fn call(at: usize, to: usize) -> Vec<u8> {
    let mut bytes = vec![0xe8];
    bytes.extend(to.wrapping_sub(at.wrapping_add(5)).to_le_bytes()[..4].iter());
    bytes
}

/// A `ja rel32` at `at` that reaches `to`.
fn branch(at: usize, to: usize) -> Vec<u8> {
    let mut bytes = vec![0x0f, 0x87];
    bytes.extend(to.wrapping_sub(at.wrapping_add(6)).to_le_bytes()[..4].iter());
    bytes
}

/// A 32-bit address word.
fn word(address: usize) -> Vec<u8> {
    address.to_le_bytes()[..4].to_vec()
}

impl Site {
    /// The stock and patched bytes, for an image at `base` whose hooks
    /// `hooks` names.
    pub(crate) fn bytes(&self, base: usize, hooks: &impl Fn(Hook) -> usize) -> (Vec<u8>, Vec<u8>) {
        match self.edit {
            Edit::Bytes { stock, patched } => (stock.to_vec(), patched.to_vec()),
            Edit::Call { target, hook } => {
                let at = base.wrapping_add(self.rva);
                (call(at, base.wrapping_add(target)), call(at, hooks(hook)))
            }
            Edit::Branch { target, to } => (branch(self.rva, target), branch(self.rva, to)),
            Edit::Entry { target, to } => {
                (word(base.wrapping_add(target)), word(base.wrapping_add(to)))
            }
            Edit::Code { stock, hook } => {
                let mut patched = call(base.wrapping_add(self.rva), hooks(hook));
                patched.resize(stock.len().max(patched.len()), 0x90);
                (stock.to_vec(), patched)
            }
        }
    }
}

/// Why `switch` changed nothing, or what it could not undo.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Switch {
    /// A site did not hold the bytes it should before the switch; nothing
    /// was written.
    Unexpected(usize),
    /// A write did not verify; that site and every site written before it
    /// hold their bytes from before the switch.
    Unwritten(usize),
    /// A write did not verify and a site could not be put back.
    Broken(usize),
}

/// Patch every site (`on`) or put every one back to stock. All sites are
/// checked before any is written, and a failed write puts back its own site,
/// which it may have changed before failing, and the ones written before it.
/// `memory` addresses are RVAs.
pub(crate) fn switch(
    memory: &mut impl Memory,
    base: usize,
    sites: &[Site],
    hooks: &impl Fn(Hook) -> usize,
    on: bool,
) -> Result<(), Switch> {
    let plan: Vec<(usize, Vec<u8>, Vec<u8>)> = sites
        .iter()
        .map(|site| {
            let (stock, patched) = site.bytes(base, hooks);
            if on {
                (site.rva, stock, patched)
            } else {
                (site.rva, patched, stock)
            }
        })
        .collect();
    for (rva, from, _) in &plan {
        let mut held = vec![0; from.len()];
        if !memory.read(*rva, &mut held) || held != *from {
            return Err(Switch::Unexpected(*rva));
        }
    }
    for (done, (rva, _, to)) in plan.iter().enumerate() {
        if memory.write(*rva, to) {
            continue;
        }
        for (back, from, _) in plan[..=done].iter().rev() {
            if !put_back(memory, *back, from) {
                return Err(Switch::Broken(*back));
            }
        }
        return Err(Switch::Unwritten(*rva));
    }
    Ok(())
}

/// `rva` holds `from` as read back, already or after one write. The write's
/// own result is not the answer: a write can store its bytes and still
/// report a failure (a flush or a protection restore).
fn put_back(memory: &mut impl Memory, rva: usize, from: &[u8]) -> bool {
    let mut held = vec![0; from.len()];
    if memory.read(rva, &mut held) && held == from {
        return true;
    }
    let _written = memory.write(rva, from);
    memory.read(rva, &mut held) && held == from
}

#[cfg(test)]
mod tests {
    use super::{
        BATTLE_PHASE, BONUS, CHAIN, CHAIN_STATE, COUNTDOWN, CURSOR, DRAW, ENEMY_STEP, Edit, FLINCH,
        GAUGE_POINTS, Gauge, HELP, HELP_LINE, HelpLine, Hook, KEPT_CURSOR, LABEL, MAX_OWED,
        NEXT_PAGE, POPUP_ALPHA, POPUP_SIZE, POPUP_TAG, POPUP_UPDATE, ROW, ROW_SITES, SCRIPT_LOCK,
        SETTINGS_PAGE, SLOT_COUNT, SLOT_SIZE, SLOTS, SOUND, SPEED_SITES, Site, Speed, Switch,
        Waits, ZOOM_WORDS, adjust_call, bonus_frame, callee, chain_frame, chain_skip,
        chained_after_frame, changed, chime_factor, enabled, file_text, flinch_frames,
        gauge_factor, gauge_start, geo_phase, greyed, help_line, in_sequence, move_cursor,
        new_popups, on_row, parse_file, popup_corrected, popup_records, popup_scaled, row_y,
        switch, wait_left, with_row, without_row, zoom_out,
    };
    use crate::modmenu::Memory;
    use std::cell::{Cell, RefCell};

    /// 24 bytes of `dis1_st.exe` (SHA-256 61328136…297d1) from 8 before each
    /// site, read with `xxd -s <RVA - 0xc00 - 8> -l 24 -p` (the .text
    /// section's file offset is its RVA - 0xc00).
    const SPECIMEN: [(usize, &str); 42] = [
        (0x4_64a0, "ba5800000083c9ffe8ab28030083c41cba800000006a0051"),
        (0x4_66db, "e4d35f0000000000e87026030083c41cba280000006a0151"),
        (0x4_64d3, "006a196822560000e848230300ba5a0000006a1e68225600"),
        (0x4_64e7, "68225600008d4adae8342303006a466822560000ba800000"),
        (0x4_64fd, "000000b990030000e81e23030083c418c705d49588007800"),
        (0x4_63c7, "2404d945f8d91c24e8e4660200d905e488590083ec10b9a0"),
        (0x4_63f2, "2404d945f8d91c24e8b9660200d905280a7300dc2d508859"),
        (0x4_6783, "2404d945f8d91c24e828630200d905b088590083ec10b9a0"),
        (0x4_67ae, "2404d945f8d91c24e8fd6202000fb6145df14166000fb60c"),
        (0x4_6993, "2404d945f4d91c24e818610200d905d088590083ec10b9a0"),
        (0x4_69be, "2404d945f4d91c24e8ed6002000fb70522db650083ec08d9"),
        (0x4_6c9d, "2404d945f8d91c24e80e5e0200d905e488590083ec10b9a0"),
        (0x4_6cc8, "2404d945f8d91c24e8e35d0200d905280a7300dc2d508859"),
        (0x4_69e5, "5c2404f30f110424e8b61a0b00b994897300908079e70075"),
        (0x5_c52a, "00d95c2404d91c24e821be0900eb4069c92c040000ddd883"),
        (0x5_c566, "b980097300d91c24e8e5bd0900eb04ddd8ddd8c7055c1f70"),
        (0x4_618f, "01578d96fffbffffe8fcfe020083c408b8800c000081c62c"),
        (0x4_68c5, "050000eb036a0057e8c6f70200dd0540835900b805000000"),
        (0x4_68df, "e083c408668946c5b80a000000668946d781c62c04000081"),
        (0xd_02dd, "031bc0400bc87414fe8b110100008a831101000084c00f8e"),
        (0xb_651f, "e55dc3a05b476600ff4e20b9000000000fb6c00f44c1a25b"),
        (0x8_06ac, "ffff0b000000750cc78564fdffff0b000000eb1a833dd826"),
        (0x8_0bf3, "0dc072670083f90a0f8785000000ff248d00184800803d38"),
        (0x8_1828, "dd0d4800010e4800300e4800a30e4800170f48008c0f4800"),
        (0x7_d30a, "052882590083ec10bab3000000d9542404d91c24506838d5"),
        (0x7_d331, "e94a1000006a0050bab1000000e92b100000a1586f6e0081"),
        (0x7_d3cb, "052882590083ec10bab3000000d9542404d91c24516838d5"),
        (0x7_d3f5, "e9860f00006a0051bab10000008d4f06e9640f000083f902"),
        (0x7_c927, "0083fa01750e6aff68b8000000ba0c000000eb1783fa0275"),
        (0x8_0783, "c110898d68fdffff81f9bc0000007cc7e9e8000000833dd8"),
        (0x8_096b, "94c00bc8753b6a0168bc000000a140476600ba0c00000003"),
        (0x8_09c2, "00be010000008bcfe819bdffff803d8e40660000740b8b95"),
        (0x7_e457, "0c8dd4e58b0033d2e8e45803008b8c24640100005f5e33cc"),
        (0x8_114b, "006a00516a008bcee840cf050083c40ce968f8ffff813d9c"),
        (0x6_3c92, "9d130000ddd8ddd8e8f923feff85c00f8496130000c70518"),
        (0x4_cb6d, "00ff2485e8d84400e81e95ffff85c00f84670d0000c70504"),
        (0x6_4e27, "74feffe90e020000e86412feff85c00f8401020000c70504"),
        (0x6_3cc6, "69130000ddd8ddd8e8f518feff85c07427803db24a6d0000"),
        (0x4_cb8a, "00005f5e8be55dc3e8318affff85c00f846101000032c9e8"),
        (0x5_bdda, "00e978c8ffffddd8e8e197feff85c00f8469c8ffff803db2"),
        (0x4_561e, "515151b91a000000e86d8a0900668b3526db650083c40c8b"),
        (0x4_567b, "0066893526db6500e8108a090083c40c5f33c05e59c3cccc"),
    ];
    const HOOK_BASE: usize = 0x1000_0000;
    const BASE: usize = 0x40_0000;

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
            .collect()
    }

    fn hooks(hook: Hook) -> usize {
        HOOK_BASE + hook as usize * 0x100
    }

    /// An image of the specimen windows, at RVAs, that counts its writes.
    struct Image {
        bytes: Vec<(usize, u8)>,
        writes: usize,
        /// A write here fails before storing anything.
        fail_at: Option<usize>,
        /// A write here stores its bytes and then reports a failure, as a
        /// failed flush or protection restore does.
        stored_then_fail_at: Option<usize>,
    }

    impl Image {
        fn specimen() -> Self {
            let mut bytes = Vec::new();
            for (rva, window) in SPECIMEN {
                for (offset, byte) in hex(window).into_iter().enumerate() {
                    bytes.push((rva - 8 + offset, byte));
                }
            }
            Self {
                bytes,
                writes: 0,
                fail_at: None,
                stored_then_fail_at: None,
            }
        }

        fn byte(&mut self, rva: usize) -> Option<&mut u8> {
            self.bytes
                .iter_mut()
                .find(|(at, _)| *at == rva)
                .map(|(_, byte)| byte)
        }
    }

    impl Memory for Image {
        fn read(&mut self, address: usize, bytes: &mut [u8]) -> bool {
            for (offset, out) in bytes.iter_mut().enumerate() {
                let Some(byte) = self.byte(address + offset) else {
                    return false;
                };
                *out = *byte;
            }
            true
        }

        fn write(&mut self, address: usize, bytes: &[u8]) -> bool {
            self.writes += 1;
            if self.fail_at == Some(address) {
                return false;
            }
            for (offset, value) in bytes.iter().enumerate() {
                let Some(byte) = self.byte(address + offset) else {
                    return false;
                };
                *byte = *value;
            }
            if self.stored_then_fail_at == Some(address) {
                // Once: the put-back write that follows succeeds.
                self.stored_then_fail_at = None;
                return false;
            }
            true
        }
    }

    fn snapshot(image: &Image) -> Vec<(usize, u8)> {
        image.bytes.clone()
    }

    #[test]
    fn every_site_holds_its_stock_bytes_in_the_specimen() {
        let mut image = Image::specimen();
        for site in ROW_SITES.iter().chain(&SPEED_SITES) {
            let (stock, patched) = site.bytes(BASE, &hooks);
            let mut held = vec![0; stock.len()];
            assert!(image.read(site.rva, &mut held), "{:#x} is a site", site.rva);
            assert_eq!(held, stock, "stock bytes at {:#x}", site.rva);
            assert_eq!(stock.len(), patched.len());
            if let Edit::Bytes { stock, patched } = site.edit {
                let changed = stock.iter().zip(patched).filter(|(a, b)| a != b).count();
                assert_eq!(changed, 1, "one immediate byte at {:#x}", site.rva);
            }
            if let Edit::Code { stock, .. } = site.edit {
                assert!(stock.len() >= 5, "room for a call at {:#x}", site.rva);
                assert_eq!(patched[0], 0xe8);
                assert!(patched[5..].iter().all(|&byte| byte == 0x90));
            }
        }
    }

    fn site(rva: usize) -> &'static Site {
        ROW_SITES.iter().find(|site| site.rva == rva).unwrap()
    }

    fn immediate(rva: usize) -> (u8, u8) {
        match site(rva).edit {
            Edit::Bytes { stock, patched } => {
                let at = stock.iter().zip(patched).position(|(a, b)| a != b).unwrap();
                (stock[at], patched[at])
            }
            _ => unreachable!("{rva:#x} is an immediate"),
        }
    }

    #[test]
    fn the_rows_grow_by_one_row_of_sixteen() {
        // 11 rows: box 11 * 16 + 8, hover from y 0xc to below 0xbc.
        assert_eq!(immediate(0x8_06ac), (11, 12));
        assert_eq!(immediate(0x7_c927), (11 * 16 + 8, 12 * 16 + 8));
        assert_eq!(immediate(0x8_0783), (0xc + 11 * 16, 0xc + 12 * 16));
        assert_eq!(immediate(0x8_096b), (0xc + 11 * 16, 0xc + 12 * 16));
        assert_eq!(ROW_SITES.len(), 13);
    }

    #[test]
    fn the_row_takes_next_pages_place_and_next_page_moves_down_one() {
        // The new row is index 10, drawn where Next Page was; Next Page is
        // index 11, one row lower.
        assert_eq!((ROW, NEXT_PAGE), (10, 11));
        assert_eq!(row_y(ROW), 0xb1);
        assert_eq!(row_y(NEXT_PAGE), 0xc1);
        // Next Page's label, in both of its draw paths: y 0xb1 (the plain
        // text call) and 0xb3 (the scaled one) move down 16.
        for rva in [0x7_d331, 0x7_d3f5] {
            assert_eq!(immediate(rva), (0xb1, 0xc1), "{rva:#x}");
        }
        for rva in [0x7_d30a, 0x7_d3cb] {
            assert_eq!(immediate(rva), (0xb3, 0xc3), "{rva:#x}");
        }
    }

    #[test]
    fn index_ten_changes_the_row_and_index_eleven_turns_the_page() {
        // The jump table's entry 10 (Next Page's case, RVA 0x80e30) becomes
        // the default (RVA 0x80c7e), where the row's change is made; the
        // bound's `ja`, taken for index 11 only, goes to Next Page's case.
        let Edit::Entry { target, to } = site(0x8_1828).edit else {
            panic!("the jump table entry");
        };
        assert_eq!((target, to), (0x8_0e30, 0x8_0c7e));
        let Edit::Branch { target, to } = site(0x8_0bf3).edit else {
            panic!("the bound's branch");
        };
        assert_eq!((target, to), (0x8_0c7e, 0x8_0e30));
        // The entry holds a loaded address: the image's base plus the RVA.
        for base in [BASE, 0x0b4_0000] {
            let (stock, patched) = site(0x8_1828).bytes(base, &hooks);
            assert_eq!(stock, u32::try_from(base + 0x8_0e30).unwrap().to_le_bytes());
            assert_eq!(
                patched,
                u32::try_from(base + 0x8_0c7e).unwrap().to_le_bytes()
            );
        }
        // `ja rel32` from the end of its six bytes.
        let (stock, patched) = site(0x8_0bf3).bytes(BASE, &hooks);
        assert_eq!(stock, [0x0f, 0x87, 0x85, 0, 0, 0]);
        assert_eq!(patched, [0x0f, 0x87, 0x37, 0x02, 0, 0]);
    }

    #[test]
    fn a_patched_call_reaches_its_hook_from_the_loaded_image() {
        let base = 0x0b4_0000;
        let site = &SPEED_SITES[0];
        let (stock, patched) = site.bytes(base, &hooks);
        let after = base + site.rva + 5;
        let operand = |bytes: &[u8]| u32::from_le_bytes(bytes[1..5].try_into().unwrap()) as usize;
        assert_eq!(stock[0], 0xe8);
        assert_eq!(
            after.wrapping_add(operand(&stock)) & 0xffff_ffff,
            base + 0x4_6090
        );
        assert_eq!(
            after.wrapping_add(operand(&patched)) & 0xffff_ffff,
            hooks(Hook::Chain)
        );
    }

    #[test]
    fn switching_on_then_off_puts_every_byte_back() {
        let mut image = Image::specimen();
        let stock = snapshot(&image);
        for sites in [&ROW_SITES[..], &SPEED_SITES[..]] {
            assert_eq!(switch(&mut image, BASE, sites, &hooks, true), Ok(()));
            assert_ne!(snapshot(&image), stock);
            for site in sites {
                let (_, patched) = site.bytes(BASE, &hooks);
                let mut held = vec![0; patched.len()];
                assert!(image.read(site.rva, &mut held));
                assert_eq!(held, patched);
            }
            // Twice on is a site that no longer holds stock bytes.
            assert_eq!(
                switch(&mut image, BASE, sites, &hooks, true),
                Err(Switch::Unexpected(sites[0].rva))
            );
            assert_eq!(switch(&mut image, BASE, sites, &hooks, false), Ok(()));
            assert_eq!(snapshot(&image), stock);
        }
    }

    #[test]
    fn one_unexpected_byte_writes_nothing() {
        let mut image = Image::specimen();
        let last = ROW_SITES[ROW_SITES.len() - 1].rva;
        *image.byte(last + 2).unwrap() ^= 1;
        let before = snapshot(&image);
        assert_eq!(
            switch(&mut image, BASE, &ROW_SITES, &hooks, true),
            Err(Switch::Unexpected(last))
        );
        assert_eq!(image.writes, 0);
        assert_eq!(snapshot(&image), before);
    }

    #[test]
    fn a_failed_write_puts_back_the_sites_before_it() {
        let mut image = Image::specimen();
        let stock = snapshot(&image);
        image.fail_at = Some(SPEED_SITES[3].rva);
        assert_eq!(
            switch(&mut image, BASE, &SPEED_SITES, &hooks, true),
            Err(Switch::Unwritten(SPEED_SITES[3].rva))
        );
        assert_eq!(snapshot(&image), stock);
    }

    #[test]
    fn a_write_that_stores_then_fails_is_put_back_too() {
        // On: the failing site and the three before it go back to stock.
        let mut image = Image::specimen();
        let stock = snapshot(&image);
        image.stored_then_fail_at = Some(SPEED_SITES[3].rva);
        assert_eq!(
            switch(&mut image, BASE, &SPEED_SITES, &hooks, true),
            Err(Switch::Unwritten(SPEED_SITES[3].rva))
        );
        assert_eq!(snapshot(&image), stock);
        // Off: they go back to patched, and the group can still come off.
        assert_eq!(switch(&mut image, BASE, &ROW_SITES, &hooks, true), Ok(()));
        let patched = snapshot(&image);
        image.stored_then_fail_at = Some(ROW_SITES[0].rva);
        assert_eq!(
            switch(&mut image, BASE, &ROW_SITES, &hooks, false),
            Err(Switch::Unwritten(ROW_SITES[0].rva))
        );
        assert_eq!(snapshot(&image), patched);
        assert_eq!(switch(&mut image, BASE, &ROW_SITES, &hooks, false), Ok(()));
        assert_eq!(snapshot(&image), stock);
    }

    #[test]
    fn every_site_is_its_own_and_every_call_reaches_its_own_procedure_and_hook() {
        // Independent of the tables: each site once, with the stock
        // procedure its specimen bytes call and the hook it gets.
        let calls = [
            (0x8_09c2, 0x7_c6e0, Hook::Draw),
            (0x7_e457, 0xb_3d40, Hook::Help),
            (0x8_114b, 0xd_e090, Hook::Change),
            (0x6_3c92, 0x4_6090, Hook::Chain),
            (0x4_cb6d, 0x4_6090, Hook::Chain),
            (0x6_4e27, 0x4_6090, Hook::Chain),
            (0x6_3cc6, 0x4_55c0, Hook::Bonus),
            (0x4_cb8a, 0x4_55c0, Hook::Bonus),
            (0x5_bdda, 0x4_55c0, Hook::Bonus),
            (0x4_561e, 0xd_e090, Hook::Tick),
            // `mov ecx, 0x18` (RVA 0x4566f) before it: the rank-up chime.
            (0x4_567b, 0xd_e090, Hook::Chime),
            // `petool call list --from 0x46090` on the specimen: the two
            // effects, three delayed sounds, eight glides, the zoom, the
            // two damage calls; and the two follow calls of `sub_5c0f0`
            // whose block runs in phases 0x96, 0xa0 and 0xc8 (RVA 0x5c421).
            (0x4_64a0, 0x7_8d50, Hook::Effect),
            (0x4_66db, 0x7_8d50, Hook::Effect),
            (0x4_64d3, 0x7_8820, Hook::DelayedSound),
            (0x4_64e7, 0x7_8820, Hook::DelayedSound),
            (0x4_64fd, 0x7_8820, Hook::DelayedSound),
            (0x4_63c7, 0x6_cab0, Hook::Glide),
            (0x4_63f2, 0x6_cab0, Hook::Glide),
            (0x4_6783, 0x6_cab0, Hook::Glide),
            (0x4_67ae, 0x6_cab0, Hook::Glide),
            (0x4_6993, 0x6_cab0, Hook::Glide),
            (0x4_69be, 0x6_cab0, Hook::Glide),
            (0x4_6c9d, 0x6_cab0, Hook::Glide),
            (0x4_6cc8, 0x6_cab0, Hook::Glide),
            (0x4_69e5, 0xf_84a0, Hook::Zoom),
            (0x5_c52a, 0xf_8350, Hook::Follow),
            (0x5_c566, 0xf_8350, Hook::Follow),
            (0x4_618f, 0x7_6090, Hook::Damage),
            (0x4_68c5, 0x7_6090, Hook::Damage),
        ];
        let mut rvas: Vec<usize> = ROW_SITES
            .iter()
            .chain(&SPEED_SITES)
            .map(|s| s.rva)
            .collect();
        rvas.sort_unstable();
        let mut specimen: Vec<usize> = SPECIMEN.iter().map(|(rva, _)| *rva).collect();
        specimen.sort_unstable();
        assert_eq!(rvas, specimen, "each specimen site once");
        let mut found = Vec::new();
        for site in ROW_SITES.iter().chain(&SPEED_SITES) {
            if let Edit::Call { target, hook } = site.edit {
                found.push((site.rva, target, hook));
            }
        }
        found.sort_unstable_by_key(|(rva, _, _)| *rva);
        let mut want = calls.to_vec();
        want.sort_unstable_by_key(|(rva, _, _)| *rva);
        assert_eq!(found, want);
        assert_eq!(
            [DRAW, HELP_LINE, SOUND, CHAIN, BONUS],
            [0x7_c6e0, 0xb_3d40, 0xd_e090, 0x4_6090, 0x4_55c0]
        );
        // The three code sites, each once, with its own hook.
        let mut code = Vec::new();
        for site in ROW_SITES.iter().chain(&SPEED_SITES) {
            if let Edit::Code { stock, hook } = site.edit {
                code.push((site.rva, stock.len(), hook));
            }
        }
        assert_eq!(
            code,
            [
                (0x4_68df, 5, Hook::Flinch),
                (0xd_02dd, 14, Hook::Fade),
                (0xb_651f, 8, Hook::Wait),
            ]
        );
        for site in SPEED_SITES
            .iter()
            .filter(|s| matches!(s.edit, Edit::Code { .. }))
        {
            let Edit::Code { hook, .. } = site.edit else {
                continue;
            };
            let (_, patched) = site.bytes(0x0b4_0000, &hooks);
            let after = 0x0b4_0000 + site.rva + 5;
            let operand = u32::from_le_bytes(patched[1..5].try_into().unwrap()) as usize;
            assert_eq!(after.wrapping_add(operand) & 0xffff_ffff, hooks(hook));
        }
        // Each patched call reaches its own hook from a relocated image.
        let base = 0x0b4_0000;
        for site in ROW_SITES.iter().chain(&SPEED_SITES) {
            let Edit::Call { target, hook } = site.edit else {
                continue;
            };
            let (stock, patched) = site.bytes(base, &hooks);
            let after = base + site.rva + 5;
            let reach = |bytes: &[u8]| {
                after.wrapping_add(u32::from_le_bytes(bytes[1..5].try_into().unwrap()) as usize)
                    & 0xffff_ffff
            };
            assert_eq!(reach(&stock), base + target);
            assert_eq!(reach(&patched), hooks(hook));
        }
    }

    /// Game words by RVA, every write refused when `refuse` is set.
    struct Words {
        words: Vec<(usize, u32)>,
        refuse: bool,
    }

    impl Memory for Words {
        fn read(&mut self, address: usize, bytes: &mut [u8]) -> bool {
            let Some((_, word)) = self.words.iter().find(|(at, _)| *at == address) else {
                return false;
            };
            bytes.copy_from_slice(&word.to_le_bytes()[..bytes.len()]);
            true
        }

        fn write(&mut self, address: usize, bytes: &[u8]) -> bool {
            if self.refuse {
                return false;
            }
            let Some((_, word)) = self.words.iter_mut().find(|(at, _)| *at == address) else {
                return false;
            };
            *word = u32::from_le_bytes(bytes.try_into().unwrap());
            true
        }
    }

    fn word(memory: &mut Words, address: usize) -> u32 {
        let mut bytes = [0; 4];
        assert!(memory.read(address, &mut bytes));
        u32::from_le_bytes(bytes)
    }

    #[test]
    fn the_settings_cursors_follow_next_page_at_their_own_addresses() {
        let at = |page: u32, cursor: u32, kept: u32| Words {
            words: vec![(SETTINGS_PAGE, page), (CURSOR, cursor), (KEPT_CURSOR, kept)],
            refuse: false,
        };
        assert_eq!(
            (SETTINGS_PAGE, CURSOR, KEPT_CURSOR),
            (0x1b_26d8, 0x27_72c0, 0x26_4750)
        );
        let mut memory = at(1, 10, 10);
        assert!(move_cursor(&mut memory, true));
        assert_eq!(
            (word(&mut memory, CURSOR), word(&mut memory, KEPT_CURSOR)),
            (11, 11)
        );
        assert!(move_cursor(&mut memory, false));
        assert_eq!(
            (word(&mut memory, CURSOR), word(&mut memory, KEPT_CURSOR)),
            (10, 10)
        );
        // Page 2's cursor is its own; the kept page-1 cursor still moves.
        let mut memory = at(2, 11, 11);
        assert!(move_cursor(&mut memory, false));
        assert_eq!(
            (word(&mut memory, CURSOR), word(&mut memory, KEPT_CURSOR)),
            (11, 10)
        );
        // Other rows stay.
        let mut memory = at(1, 3, 0);
        assert!(move_cursor(&mut memory, true));
        assert_eq!(
            (word(&mut memory, CURSOR), word(&mut memory, KEPT_CURSOR)),
            (3, 0)
        );
        // A move that does not verify is reported.
        let mut memory = at(1, 11, 11);
        memory.refuse = true;
        assert!(!move_cursor(&mut memory, false));
        assert!(move_cursor(&mut memory, true), "nothing to move");
    }

    #[test]
    fn the_gauge_takes_up_to_factor_stock_calls_and_stops_at_its_end() {
        for (factor, done_on, calls, result) in [
            (1, 0, 1, 0),
            (2, 0, 2, 0),
            (4, 0, 4, 0),
            (4, 1, 1, 7),
            (4, 2, 2, 7),
            (4, 4, 4, 7),
            (0, 0, 1, 0),
        ] {
            let mut made = 0;
            let got = bonus_frame(factor, || {
                made += 1;
                if made == done_on { 7 } else { 0 }
            });
            // The count it reports is the calls it made.
            assert_eq!(
                (made, got),
                (calls, (result, calls)),
                "factor {factor}, done on {done_on}"
            );
        }
    }

    /// The stock drain (RVA 0x455c0..0x45688) through [`Gauge::frame`] at
    /// `factor`, its tick through [`Gauge::tick`], for a gauge of `start`
    /// points and `gauge` held, until it is done or holds `stop` points or
    /// fewer: each tick that plays as (frame, points), each rank-up's frame,
    /// and the last frame.
    fn drain(
        state: &Gauge,
        start: u32,
        gauge: u32,
        factor: u32,
        stop: u32,
    ) -> (Vec<(u32, u32)>, Vec<u32>, u32) {
        let (points, mut gauge) = (Cell::new(start), gauge);
        let (mut ticks, mut ranks) = (Vec::new(), Vec::new());
        for frame in 0.. {
            let (done, _) = state.frame(
                factor,
                || points.get(),
                || {
                    let left = points.get();
                    if left < 1 {
                        return 1;
                    }
                    if left.is_multiple_of(5) && state.tick(left) {
                        ticks.push((frame, left));
                    }
                    points.set(left - 1);
                    gauge += 1;
                    if gauge >= 100 {
                        gauge -= 100;
                        ranks.push(frame);
                    }
                    0
                },
            );
            if done != 0 || (stop > 0 && points.get() <= stop) {
                return (ticks, ranks, frame);
            }
        }
        unreachable!()
    }

    #[test]
    fn the_gauge_ticks_once_every_five_frames_at_every_speed_ending_as_stock_does() {
        for (start, held) in [
            (150, 0),
            (150, 60),
            (37, 0),
            (12, 0),
            (4, 0),
            (5, 0),
            (100, 99),
        ] {
            let (stock, stock_ranks, _) = drain(&Gauge::new(), start, held, 1, 0);
            // 1x plays every stock tick: one at each multiple of 5 points.
            let every: Vec<u32> = (1..=start / 5).rev().map(|k| k * 5).collect();
            assert_eq!(stock.iter().map(|t| t.1).collect::<Vec<_>>(), every);
            for factor in [2, 4] {
                let (ticks, ranks, done) = drain(&Gauge::new(), start, held, factor, 0);
                let every = 5 * factor;
                if start >= every {
                    // Exactly the multiples of 5 * factor, one every 5 frames,
                    // the last 5 frames' points before the end, as in stock.
                    let kept: Vec<u32> = (1..=start / every).rev().map(|k| k * every).collect();
                    assert_eq!(
                        ticks.iter().map(|t| t.1).collect::<Vec<_>>(),
                        kept,
                        "{start} points at {factor}x"
                    );
                    for pair in ticks.windows(2) {
                        assert_eq!(
                            pair[1].0 - pair[0].0,
                            5,
                            "{start} points at {factor}x: ticks {ticks:?}"
                        );
                    }
                    assert!(done - ticks.last().unwrap().0 <= 5);
                } else {
                    // A gauge shorter than that keeps only its first tick.
                    assert_eq!(
                        ticks.iter().map(|t| t.1).collect::<Vec<_>>(),
                        stock.first().map(|t| t.1).into_iter().collect::<Vec<_>>(),
                        "{start} points at {factor}x"
                    );
                }
                // Every rank-up still plays.
                assert_eq!(ranks.len(), stock_ranks.len());
            }
        }
        // The points the hook reads are the drain's: `mov edi, [0x889584]` at
        // RVA 0x455ec (its first read) and `mov [0x889584], edi` at 0x4563c
        // (the store of one point less, after the tick's call).
        let address = u32::try_from(BASE + GAUGE_POINTS).unwrap().to_le_bytes();
        assert_eq!(hex("8b3d84958800")[2..], address);
        assert_eq!(hex("893d84958800")[2..], address);
        // A second gauge drained after the first starts its own count.
        assert_eq!(gauge_start(150, 0, 12), 12);
        assert_eq!(gauge_start(150, 3, 12), 12);
        assert_eq!(gauge_start(150, 40, 36), 150);
        // One state through two gauges: a finished one leaves none, so the
        // next short gauge keeps its first tick.
        let state = Gauge::new();
        drain(&state, 150, 0, 4, 0);
        assert_eq!(drain(&state, 12, 0, 4, 0).0, [(0, 10)]);
        // A gauge left undrained (here near 40 points) hides the next short
        // gauge's tick; a reset, as on a speed-group switch, makes that
        // gauge a new one again.
        drain(&state, 150, 0, 4, 40);
        assert_eq!(drain(&state, 12, 0, 4, 0).0, []);
        drain(&state, 150, 0, 4, 40);
        state.reset();
        assert_eq!(drain(&state, 12, 0, 4, 0).0, [(0, 10)]);
        // Outside a gauge call every tick plays.
        assert!(Gauge::new().tick(15));
    }

    #[test]
    fn the_chime_sees_the_calls_of_the_gauge_call_it_is_reached_from() {
        // The chime's call (RVA 0x4567b) is inside the drain, so it runs
        // during one of the gauge call's stock calls; outside one, 1.
        let state = Gauge::new();
        assert_eq!(state.calls(), 1);
        for factor in [1, 2, 4] {
            let seen = Cell::new(0);
            let (_, made) = state.frame(
                factor,
                || 150,
                || {
                    seen.set(state.calls());
                    0
                },
            );
            assert_eq!(made, factor, "the calls a full frame made");
            assert_eq!(seen.get(), factor);
            assert_eq!(state.calls(), 1);
        }
    }

    #[test]
    fn the_speeds_cycle_one_two_four_and_wrap() {
        let mut speed = Speed::One;
        let mut up = Vec::new();
        for _ in 0..4 {
            speed = speed.step(true);
            up.push(speed.factor());
        }
        assert_eq!(up, [2, 4, 1, 2]);
        let mut down = Vec::new();
        for _ in 0..4 {
            speed = speed.step(false);
            down.push(speed.factor());
        }
        assert_eq!(down, [1, 4, 2, 1]);
        assert_eq!(Speed::DEFAULT, Speed::Two);
        // Left reads 2 on a new press; right, confirm and a click go up.
        assert_eq!(changed(Speed::Two, 2), Speed::One);
        assert_eq!(changed(Speed::Two, 0), Speed::Four);
        assert_eq!(changed(Speed::Two, 1), Speed::Four);
        for speed in [Speed::One, Speed::Two, Speed::Four] {
            assert_eq!(Speed::from_factor(speed.factor()), Some(speed));
        }
        assert_eq!(Speed::from_factor(3), None);
    }

    /// The loader's own conversion: digits from 0x824F, capitals from
    /// 0x8260, small letters from 0x8281, space 0x8140.
    fn full_width(text: &str) -> Vec<u8> {
        let mut bytes = Vec::new();
        for byte in text.bytes() {
            bytes.extend(match byte {
                b'0'..=b'9' => [0x82, 0x4f + byte - b'0'],
                b'A'..=b'Z' => [0x82, 0x60 + byte - b'A'],
                b'a'..=b'z' => [0x82, 0x81 + byte - b'a'],
                _ => [0x81, 0x40],
            });
        }
        bytes.push(0);
        bytes
    }

    #[test]
    fn the_row_draws_full_width_text() {
        assert_eq!(LABEL, full_width("Geo Speed"));
        assert_eq!(HELP, full_width("Speed of Geo Panel effects"));
        assert_eq!(Speed::One.label(), full_width("1x"));
        assert_eq!(Speed::Two.label(), full_width("2x"));
        assert_eq!(Speed::Four.label(), full_width("4x"));
    }

    #[test]
    fn the_speed_file_round_trips_and_refuses_anything_else() {
        for speed in [Speed::One, Speed::Two, Speed::Four] {
            assert_eq!(parse_file(&file_text(speed)), Ok(speed));
        }
        assert_eq!(file_text(Speed::Four), "disgaea1-geo-speed 1\nspeed 4\n");
        for text in [
            "",
            "disgaea1-geo-speed 2\nspeed 2\n",
            "disgaea1-geo-speed 1\n",
            "disgaea1-geo-speed 1\nspeed 3\n",
            "disgaea1-geo-speed 1\nspeed 02\n",
            "disgaea1-geo-speed 1\nspeed 2\nspeed 4\n",
            "disgaea1-geo-speed 1\nspeed  2\n",
        ] {
            assert!(parse_file(text).is_err(), "{text:?}");
        }
        let long = format!("{}{}", file_text(Speed::Two), " ".repeat(64));
        assert_eq!(
            parse_file(&long),
            Err("a speed file holds at most 64 bytes".into())
        );
    }

    #[test]
    fn the_row_follows_the_option_page_cursor_and_phase() {
        let applied = |pairs: &[(&'static str, bool)]| enabled(pairs.iter().copied());
        assert!(applied(&[
            ("sample/sample-mode", false),
            ("geo-speed/geo-speed", true)
        ]));
        assert!(!applied(&[("geo-speed/geo-speed", false)]));
        assert!(!applied(&[
            ("geo-speed/other", true),
            ("sample/geo-speed", true)
        ]));
        assert!(!applied(&[]));
        assert!(on_row(true, Some(1), Some(10)));
        assert!(!on_row(false, Some(1), Some(10)));
        assert!(
            !on_row(true, Some(2), Some(10)),
            "page 2 has its own row 10"
        );
        assert!(!on_row(true, Some(1), Some(11)), "Next Page");
        assert!(!on_row(true, None, Some(10)));
        assert!(greyed(Some(0xa1)));
        assert!(!greyed(Some(0x65)));
        assert!(!greyed(None));
    }

    #[test]
    fn a_cursor_on_next_page_follows_it_when_the_row_comes_and_goes() {
        // Off: Next Page at 11 goes back to 10; the row's own index 10 is
        // Next Page's stock index, so a cursor there lands on Next Page.
        assert_eq!(without_row(11), Some(10));
        assert_eq!(without_row(10), None);
        assert_eq!(without_row(0), None);
        // On: a cursor kept on Next Page (10) follows it to 11.
        assert_eq!(with_row(10), Some(11));
        assert_eq!(with_row(11), None);
        assert_eq!(with_row(9), None);
    }

    #[test]
    fn the_help_line_follows_the_moved_rows() {
        assert_eq!(help_line(true, Some(1), Some(10)), HelpLine::Row);
        // Index 11 reads past page 1's 11 help pointers; Next Page's is
        // entry 10.
        assert_eq!(help_line(true, Some(1), Some(11)), HelpLine::Entry(10));
        assert_eq!(help_line(true, Some(1), Some(9)), HelpLine::Stock);
        assert_eq!(help_line(true, Some(2), Some(11)), HelpLine::Stock);
        assert_eq!(help_line(false, Some(1), Some(10)), HelpLine::Stock);
        assert_eq!(help_line(false, Some(1), Some(11)), HelpLine::Stock);
        assert_eq!(help_line(true, None, Some(11)), HelpLine::Stock);
    }

    /// The stock state machine of RVA 0x46090 as its countdown sees it: a
    /// chain of `waves` (tile intervals per wave, `clear` true for a
    /// Clear-All). Each call is one stock frame.
    struct Chain {
        state: u32,
        countdown: i32,
        waves: Vec<(Vec<i32>, bool)>,
        wave: usize,
        tile: usize,
        /// Tile flips, wave ends and Clear-All ends, in call order.
        events: Vec<(usize, usize)>,
    }

    impl Chain {
        fn new(waves: Vec<(Vec<i32>, bool)>) -> Self {
            Self {
                state: 0,
                countdown: -1,
                waves,
                wave: 0,
                tile: 0,
                events: Vec::new(),
            }
        }

        /// One stock call; true when the chain is done.
        fn call(&mut self) -> bool {
            match self.state {
                0 => {
                    if self.wave == self.waves.len() {
                        return true;
                    }
                    self.tile = 0;
                    self.countdown = 60;
                    self.state = 1;
                }
                1 => {
                    self.countdown -= 1;
                    if self.countdown > 0 {
                        return false;
                    }
                    let (tiles, clear) = &self.waves[self.wave];
                    if self.tile < tiles.len() {
                        self.events.push((self.wave, self.tile));
                        self.countdown = tiles[self.tile];
                        self.tile += 1;
                        if self.tile == tiles.len() {
                            self.countdown = 60;
                        }
                    } else {
                        self.events.push((self.wave, usize::MAX));
                        self.countdown = if *clear { 120 } else { 0 };
                        self.state = 2;
                    }
                }
                _ => {
                    self.countdown -= 1;
                    if self.countdown >= 0 {
                        return false;
                    }
                    self.wave += 1;
                    self.state = 0;
                }
            }
            false
        }
    }

    /// The chain's state and countdown words at their RVAs.
    struct Data<'a>(&'a RefCell<Chain>);

    impl Memory for Data<'_> {
        fn read(&mut self, address: usize, bytes: &mut [u8]) -> bool {
            let chain = self.0.borrow();
            let word = match address {
                CHAIN_STATE => chain.state.to_le_bytes(),
                COUNTDOWN => chain.countdown.to_le_bytes(),
                _ => return false,
            };
            bytes.copy_from_slice(&word[..bytes.len()]);
            true
        }

        fn write(&mut self, address: usize, bytes: &[u8]) -> bool {
            if address != COUNTDOWN {
                return false;
            }
            self.0.borrow_mut().countdown = i32::from_le_bytes(bytes.try_into().unwrap());
            true
        }
    }

    /// Frames of the chain through [`chain_frame`] at `factor`, with its
    /// events, the most events one frame saw and the stock calls its frames
    /// stood for.
    fn run(waves: &[(Vec<i32>, bool)], factor: u32) -> (usize, Vec<(usize, usize)>, usize, usize) {
        let chain = RefCell::new(Chain::new(waves.to_vec()));
        let mut frames = 0;
        let mut owed = 0;
        let mut most_events = 0;
        let mut stood = 0;
        loop {
            frames += 1;
            let before = chain.borrow().events.len();
            let (done, next, calls) = chain_frame(&mut Data(&chain), factor, owed, || {
                usize::from(chain.borrow_mut().call())
            });
            stood += usize::try_from(calls).unwrap();
            most_events = most_events.max(chain.borrow().events.len() - before);
            if done != 0 {
                assert_eq!(next, 0, "nothing is carried past the chain's end");
                return (frames, chain.into_inner().events, most_events, stood);
            }
            assert!(next <= MAX_OWED);
            owed = next;
        }
    }

    fn wave(tiles: i32) -> Vec<i32> {
        (0..tiles).map(|index| (15 - index / 4).max(6)).collect()
    }

    #[test]
    fn the_chain_runs_in_a_half_and_a_quarter_of_its_frames_with_the_same_events() {
        for waves in [
            vec![(wave(49), false)],
            vec![(wave(56), true)],
            vec![(wave(49), false), (wave(49), false)],
            vec![(wave(1), false), (wave(3), true)],
        ] {
            let (stock, events, _, stood) = run(&waves, 1);
            assert_eq!(stood, stock, "a stock frame stands for itself");
            for factor in [2, 4] {
                let (frames, fast, most, stood) = run(&waves, factor);
                assert_eq!(fast, events, "the same flips in the same order");
                assert_eq!(stood, stock, "{factor}x stands for every stock frame once");
                assert!(most <= 1, "at most one flip a frame");
                let ideal = stock.div_ceil(usize::try_from(factor).unwrap());
                // A frame of state 0 (one call each wave and the last)
                // takes a whole frame.
                assert!(
                    frames >= ideal && frames <= ideal + waves.len() + 1,
                    "{factor}x: {frames} frames for {stock} stock"
                );
            }
        }
    }

    #[test]
    fn the_chain_frame_works_at_the_chain_words_and_spends_nothing_unknown() {
        assert_eq!((CHAIN_STATE, COUNTDOWN), (0x26_45f8, 0x48_95d4));
        // 4x, countdown 10 in state 1: three calls taken as a lowered
        // countdown, then one stock call (10 - 3 - 1 = 6 left).
        let mut memory = Words {
            words: vec![(CHAIN_STATE, 1), (COUNTDOWN, 10)],
            refuse: false,
        };
        let mut calls = 0;
        let (done, owed, stood) = chain_frame(&mut memory, 4, 0, || {
            calls += 1;
            0
        });
        assert_eq!((done, owed, calls, stood), (0, 0, 1, 4));
        assert_eq!(word(&mut memory, COUNTDOWN), 7);
        // A lowered countdown that does not verify carries nothing and
        // stands for the one call made.
        memory.refuse = true;
        let (done, owed, stood) = chain_frame(&mut memory, 4, 2, || 0);
        assert_eq!((done, owed, stood), (0, 0, 1));
        // Unreadable words: no skip, the whole credit carried (up to 16).
        let mut empty = Words {
            words: Vec::new(),
            refuse: false,
        };
        assert_eq!(chain_frame(&mut empty, 4, 15, || 0), (0, MAX_OWED, 1));
        assert_eq!(chain_frame(&mut empty, 2, 0, || 0), (0, 1, 1));
        // 1x: one stock call, nothing owed.
        assert_eq!(chain_frame(&mut empty, 1, 0, || 0), (0, 0, 1));
        assert_eq!(chain_frame(&mut empty, 4, 3, || 5), (5, 0, 1));
    }

    #[test]
    fn a_locked_scenes_wait_loses_the_stock_frames_a_geo_frame_stood_for() {
        let waits = Waits::new();
        // Stock until a Geo hook runs: no hook, the frame ends at 1.
        assert_eq!(waits.frame_end(|| true), 1);
        // A chain frame that stood for four stock frames, under the lock:
        // the next frame's waits lose four; the frame after, one again.
        waits.stood(4);
        assert_eq!(waits.frame_end(|| true), 4);
        assert_eq!(waits.frame_end(|| true), 1);
        // Without the lock the player drives the battle: one, as in stock,
        // and the count is not kept for a later frame.
        waits.stood(4);
        assert_eq!(waits.frame_end(|| false), 1);
        assert_eq!(waits.frame_end(|| true), 1);
        // Two hooks in one frame: stock ran both in one frame.
        waits.stood(2);
        waits.stood(4);
        waits.stood(1);
        assert_eq!(waits.frame_end(|| true), 4);
        // A hook that made its one stock call stands for its own frame, and
        // the lock is not read for it, nor on a frame with no hook.
        waits.stood(1);
        assert_eq!(waits.frame_end(|| unreachable!("no credit to give")), 1);
        assert_eq!(waits.frame_end(|| unreachable!("no credit to give")), 1);
        // The chain's largest count: its one call and its largest credit.
        assert_eq!(chain_skip(1, 600, MAX_OWED + 3) + 1, 20);
        waits.stood(20);
        assert_eq!(waits.frame_end(|| true), 20);
    }

    /// A scene `Wait` of `wait` frames under the script lock, started
    /// `before` frames ahead of a Geo sequence at `factor`: a chain of
    /// `waves` and then a Bonus Gauge of `points`, through [`chain_frame`],
    /// [`Gauge::frame`], [`Waits`] and the hook's arithmetic. Returns the
    /// frame the gauge is done in and the frame the wait is over in.
    fn scripted(
        waves: &[(Vec<i32>, bool)],
        points: u32,
        factor: u32,
        wait: i32,
        before: usize,
    ) -> (usize, usize) {
        let chain = RefCell::new(Chain::new(waves.to_vec()));
        let (gauge, left_points) = (Gauge::new(), Cell::new(points));
        let waits = Waits::new();
        let (mut left, mut owed, mut step) = (wait, 0, 1);
        let (mut chain_done, mut gauge_done, mut wait_over) = (false, None, None);
        for frame in 0.. {
            // The scene VM's call: the wait is over on the call that finds
            // nothing left (RVA 0xb64d0).
            if left > 0 {
                left = wait_left(left, step, true);
            } else if wait_over.is_none() {
                wait_over = Some(frame);
            }
            // The battle's call: the chain's phase, then the gauge's.
            if frame >= before && !chain_done {
                let (done, next, calls) = chain_frame(&mut Data(&chain), factor, owed, || {
                    usize::from(chain.borrow_mut().call())
                });
                waits.stood(calls);
                owed = next;
                chain_done = done != 0;
            } else if chain_done && gauge_done.is_none() {
                // The stock drain: a point a call, done on the call that
                // finds none (RVA 0x455f2).
                let (done, calls) = gauge.frame(
                    factor,
                    || left_points.get(),
                    || {
                        let points = left_points.get();
                        if points < 1 {
                            return 1;
                        }
                        left_points.set(points - 1);
                        0
                    },
                );
                waits.stood(calls);
                if done != 0 {
                    gauge_done = Some(frame);
                }
            }
            step = waits.frame_end(|| true);
            if let (Some(done), Some(over)) = (gauge_done, wait_over) {
                return (done, over);
            }
        }
        unreachable!()
    }

    #[test]
    fn a_scripted_wait_ends_as_long_after_a_faster_sequence_as_after_the_stock_one() {
        // The hook's arithmetic: the stock `dec` at 1, never below 0, and
        // the stock step once the lock is clear.
        assert_eq!(wait_left(600, 1, true), 599);
        assert_eq!(wait_left(1, 1, true), 0);
        assert_eq!(wait_left(3, 4, true), 0);
        assert_eq!(wait_left(600, 20, true), 580);
        assert_eq!(wait_left(i32::MAX, u32::MAX, true), 0);
        assert_eq!(wait_left(10, 4, false), 9);
        for waves in [
            vec![(wave(49), false)],
            vec![(wave(56), true)],
            vec![(wave(49), false), (wave(49), false)],
            vec![(wave(1), false), (wave(3), true)],
        ] {
            // A gauge that ends on a full frame, in the middle of one, and
            // on its first call; and none.
            for points in [0, 1, 29, 30, 150] {
                for before in [0, 37] {
                    let (stock_done, stock_over) = scripted(&waves, points, 1, 1500, before);
                    assert_eq!(stock_over, 1500, "a stock wait takes its frames");
                    let slack = stock_over - stock_done;
                    for factor in [2, 4] {
                        let (done, over) = scripted(&waves, points, factor, 1500, before);
                        assert!(done < stock_done, "{factor}x: the sequence is faster");
                        // The wait is one frame behind the sequence's last.
                        assert!(
                            (over - done).abs_diff(slack) <= 1,
                            "{factor}x, {points} points: {} frames after the sequence, \
                             {slack} in stock",
                            over - done
                        );
                    }
                }
            }
        }
        // The tutorial's own numbers: 600 frames, the chain 104 frames in,
        // 29 panels and a 29-frame drain; stock leaves a handful of frames
        // and so does every speed.
        let waves = vec![(wave(29), false)];
        let (stock_done, stock_over) = scripted(&waves, 29, 1, 600, 104);
        assert_eq!(stock_over, 600);
        for factor in [2, 4] {
            let (done, over) = scripted(&waves, 29, factor, 600, 104);
            assert!((over - done).abs_diff(stock_over - stock_done) <= 1);
            assert!(over < stock_over - 200, "{factor}x: the wait is shorter");
        }
        // A wait shorter than the sequence ends inside it at every speed.
        let waves = vec![(wave(49), false)];
        let (stock_done, stock_over) = scripted(&waves, 30, 1, 200, 0);
        assert!(stock_over < stock_done);
        let (done, over) = scripted(&waves, 30, 4, 200, 0);
        assert!(over < done && over <= stock_over.div_ceil(4) + 1);
    }

    #[test]
    fn nothing_is_skipped_where_a_call_acts() {
        assert_eq!(chain_skip(0, 60, 3), 0);
        assert_eq!(chain_skip(1, 1, 3), 0);
        assert_eq!(chain_skip(1, 2, 3), 1);
        assert_eq!(chain_skip(1, 60, 3), 3);
        assert_eq!(chain_skip(1, -1, 3), 0);
        assert_eq!(chain_skip(2, 0, 3), 0);
        assert_eq!(chain_skip(2, 1, 3), 1);
        assert_eq!(chain_skip(2, 120, 20), 20);
        assert_eq!(chain_skip(2, i32::MIN, 3), 0);
        assert_eq!(chain_skip(3, 60, 3), 0);
    }

    fn adjusted(hook: Hook, words: &[u32], factor: u32, geo: bool) -> Vec<u32> {
        let mut words = words.to_vec();
        assert!(adjust_call(hook, &mut words, factor, geo));
        words
    }

    fn float_word(value: f32) -> u32 {
        value.to_bits()
    }

    #[test]
    fn the_chains_effects_take_the_speed_at_their_own_stack_word() {
        // The effect call at RVA 0x464a0: seven words, the playback speed
        // (1.0) fourth.
        let effect = [0xd2, 0x42, 0x3a, float_word(1.0), 0, 0, 0];
        for (factor, speed) in [(1, 1.0), (2, 2.0), (4, 4.0), (3, 1.0)] {
            let words = adjusted(Hook::Effect, &effect, factor, true);
            assert_eq!(f32::from_bits(words[3]), speed, "{factor}x");
            assert_eq!((&words[..3], &words[4..]), (&effect[..3], &effect[4..]));
        }
        // The delayed sounds: 25, 30 and 70 play at frames 26, 31 and 71,
        // so 13, 16 and 36 at 2x and 7, 8 and 18 at 4x.
        for (delay, two, four) in [(25, 12, 6), (30, 15, 7), (70, 35, 17)] {
            assert_eq!(
                adjusted(Hook::DelayedSound, &[0x5622, delay], 2, true),
                [0x5622, two]
            );
            assert_eq!(
                adjusted(Hook::DelayedSound, &[0x5622, delay], 4, true),
                [0x5622, four]
            );
            assert_eq!(
                adjusted(Hook::DelayedSound, &[0x5622, delay], 1, true),
                [0x5622, delay]
            );
        }
        for delay in [0, -1i32] {
            let words = [0x5622, delay.cast_unsigned()];
            assert_eq!(adjusted(Hook::DelayedSound, &words, 4, true), words);
        }
        // Glides: whole frames, at least one.
        for (frames, two, four) in [
            (30.0, 15.0, 8.0),
            (10.0, 5.0, 3.0),
            (20.0, 10.0, 5.0),
            (1.0, 1.0, 1.0),
        ] {
            let words = [1, 2, 3, float_word(frames)];
            assert_eq!(
                f32::from_bits(adjusted(Hook::Glide, &words, 2, false)[3]),
                two
            );
            assert_eq!(
                f32::from_bits(adjusted(Hook::Glide, &words, 4, false)[3]),
                four
            );
        }
        for frames in [0.0, -5.0, f32::NAN] {
            let words = [1, 2, 3, float_word(frames)];
            assert_eq!(adjusted(Hook::Glide, &words, 4, true), words);
            assert_eq!(adjusted(Hook::Zoom, &words[2..], 4, true), words[2..]);
        }
        // The zoom at RVA 0x469e5 (20 frames) and the follow (five a tile),
        // the follow only in a Geo sequence.
        let zoom = [float_word(1500.0), float_word(20.0)];
        assert_eq!(adjusted(Hook::Zoom, &zoom, 2, false)[1], float_word(10.0));
        assert_eq!(adjusted(Hook::Zoom, &zoom, 4, false)[1], float_word(5.0));
        // The follow is set again every frame, so a stock frame closes 1 /
        // frames of the gap: one frame at k closes what k stock frames do.
        // Its frames are five a whole tile the focus moved since the last
        // frame (at least five); a frame at k moves the focus k stock
        // frames' worth, so stock saw a k-th of those tiles each frame
        // (`live/hud/4x`: two tiles, 10 frames, where stock saw 5).
        for (frames, two, four) in [
            (5.0f32, 5.0f32, 5.0f32),
            (10.0, 5.0, 5.0),
            (15.0, 5.0, 5.0),
            (20.0, 10.0, 5.0),
            (45.0, 20.0, 10.0),
        ] {
            let follow = [1, 2, 3, float_word(frames)];
            for (factor, stock) in [(2u32, two), (4, four)] {
                let quick = f32::from_bits(adjusted(Hook::Follow, &follow, factor, true)[3]);
                let stock_left =
                    (1.0 - 1.0 / f64::from(stock)).powi(i32::try_from(factor).unwrap());
                let quick_left = 1.0 - 1.0 / f64::from(quick);
                assert!(
                    (stock_left - quick_left).abs() < 1e-6,
                    "{frames} frames at {factor}x: {quick}"
                );
            }
            assert_eq!(adjusted(Hook::Follow, &follow, 4, false), follow);
        }
        // Frames that are not five a tile keep the per-frame rule.
        let follow = [1, 2, 3, float_word(8.0)];
        let quick = f32::from_bits(adjusted(Hook::Follow, &follow, 4, true)[3]);
        assert!((1.0 - 1.0 / f64::from(quick) - (1.0 - 1.0 / 8.0f64).powi(4)).abs() < 1e-6);
        // A snap (one frame or fewer) stays one.
        for frames in [1.0f32, 0.5, 0.0, f32::NAN] {
            let follow = [1, 2, 3, float_word(frames)];
            assert_eq!(adjusted(Hook::Follow, &follow, 4, true), follow);
        }
        // A word count that is not the hook's, or a hook with none, refuses.
        assert!(!adjust_call(Hook::Effect, &mut [0; 6], 4, true));
        assert!(!adjust_call(Hook::Glide, &mut [0; 5], 4, true));
        assert!(!adjust_call(Hook::Chain, &mut [0; 4], 4, true));
        assert!(!adjust_call(Hook::Damage, &mut [0; 2], 4, true));
    }

    #[test]
    fn the_flinch_and_the_geo_phases() {
        assert_eq!(
            (FLINCH, flinch_frames(1), flinch_frames(2), flinch_frames(4)),
            (10, 10, 5, 3)
        );
        assert_eq!(flinch_frames(3), 10);
        assert_eq!(BATTLE_PHASE, 0x48_9618);
        assert_eq!(ENEMY_STEP, 0x48_9904);
        assert!(geo_phase(0x96, 0) && geo_phase(0xa0, 99));
        assert!(geo_phase(0xc8, 10) && geo_phase(0xc8, 11));
        assert!(!geo_phase(0xc8, 9) && !geo_phase(0xc8, 12));
        assert!(!geo_phase(0x63, 10) && !geo_phase(0xaa, 10) && !geo_phase(0, 0));
        // The gauge after an ordinary attack (no chain before it) is not one.
        assert!(in_sequence(0xa0, 0, true) && in_sequence(0xc8, 11, true));
        assert!(!in_sequence(0xa0, 0, false) && !in_sequence(0xc8, 11, false));
        // The chain's own phase is one before its hook first runs in it.
        assert!(in_sequence(0x96, 0, false) && in_sequence(0xc8, 10, false));
        // The gauge: fast after the chain, stock after an ordinary attack.
        assert_eq!(gauge_factor(4, Some((0xa0, 0)), true), 4);
        assert_eq!(gauge_factor(4, Some((0xa0, 0)), false), 1);
        assert_eq!(gauge_factor(2, Some((0xc8, 11)), false), 1);
        assert_eq!(gauge_factor(2, Some((0xc8, 11)), true), 2);
        assert_eq!(gauge_factor(4, Some((0x2af9, 11)), false), 4);
        // Unreadable phase words: one stock call.
        assert_eq!(gauge_factor(4, None, false), 1);
        assert_eq!(gauge_factor(4, None, true), 1);
        assert!(!in_sequence(0, 0, true) && !in_sequence(0xc8, 12, true));
    }

    #[test]
    fn the_sequence_latch_follows_the_frames_of_a_battle() {
        // Each frame: the phase words, whether the chain hook ran in it,
        // then the follow's and the 4x gauge's choice in it.
        let frames = [
            ((0xa0, 0), false, false, 1), // an ordinary attack's gauge
            ((0, 0), false, false, 4),    // outside: the third caller's rule
            ((0x96, 0), true, true, 4),   // the chain
            ((0x96, 0), true, true, 4),
            ((0xa0, 0), false, true, 4), // its gauge
            ((0, 0), false, false, 4),
            ((0xa0, 0), false, false, 1), // an attack after the chain
            ((0xc8, 10), true, true, 4),  // the enemy turn's chain
            ((0xc8, 11), false, true, 4), // its gauge
            ((0xc8, 3), false, false, 4),
            ((0xc8, 11), false, false, 1), // a later step 11 with no chain
        ];
        let mut chained = false;
        for (index, ((phase, step), chain, follow, gauge)) in frames.into_iter().enumerate() {
            chained |= chain;
            let words = Some((phase, step));
            assert_eq!(
                (
                    in_sequence(phase, step, chained),
                    gauge_factor(4, words, chained)
                ),
                (follow, gauge),
                "frame {index}"
            );
            // The chime is shortened in the sequence's own gauge only: not
            // after an ordinary attack, nor in the third caller's 4x gauge.
            let chime = chime_factor(gauge_factor(4, words, chained), words, chained);
            assert_eq!(chime, if follow { 4 } else { 1 }, "frame {index}");
            chained = chained_after_frame(chained, words);
        }
        // At 2x the same; 1x, 3 or an unreadable frame leave it stock.
        assert_eq!(chime_factor(2, Some((0xa0, 0)), true), 2);
        assert_eq!(chime_factor(1, Some((0xa0, 0)), true), 1);
        assert_eq!(chime_factor(3, Some((0x96, 0)), true), 1);
        assert_eq!(chime_factor(4, None, true), 1);
        // Only the chain hook sets the latch; an unreadable frame clears it.
        assert!(!chained_after_frame(false, Some((0x96, 0))));
        assert!(!chained_after_frame(true, None));
        assert!(chained_after_frame(true, Some((0xc8, 11))));
    }

    #[test]
    fn each_trampoline_jumps_to_its_sites_stock_procedure() {
        for site in &SPEED_SITES {
            if let Edit::Call { target, hook } = site.edit
                && let Some(callee) = callee(hook)
            {
                assert_eq!(callee, target, "RVA {:#x}", site.rva);
            }
        }
        for hook in [
            Hook::Effect,
            Hook::DelayedSound,
            Hook::Glide,
            Hook::Zoom,
            Hook::Follow,
            Hook::Damage,
        ] {
            assert!(callee(hook).is_some(), "{hook:?}");
        }
        for hook in [
            Hook::Chain,
            Hook::Bonus,
            Hook::Flinch,
            Hook::Fade,
            Hook::Wait,
            Hook::Draw,
        ] {
            assert_eq!(callee(hook), None, "{hook:?}");
        }
    }

    /// Data the hooks read, each in the specimen instruction that names it:
    /// the instruction's RVA and bytes (`xxd` of the specimen), where its
    /// 32-bit address or displacement sits, and what it holds.
    const DATA: [(usize, &str, usize, usize); 8] = [
        // mov dword ptr [0x730a54], 30.0: the zoom's frames, ZOOM_WORDS + 8.
        (
            0x4_6406,
            "c705540a73000000f041",
            2,
            ZOOM_WORDS + 8 + 0x40_0000,
        ),
        // mov dword ptr [0x730a4c], 1500.0: the zoom's target.
        (0x4_6410, "c7054c0a73000080bb44", 2, ZOOM_WORDS + 0x40_0000),
        // mov eax, [0x889904]: the enemy turn's step, read first in sub_4cb50.
        (0x4_cb53, "a104998800", 1, ENEMY_STEP + 0x40_0000),
        // mov eax, [0x889618]: the battle phase in sub_5c0f0.
        (0x5_c6e6, "a118968800", 1, BATTLE_PHASE + 0x40_0000),
        // mov byte ptr [edi+0x10f], al: the spawn's tag byte.
        (0xd_0a42, "88870f010000", 2, POPUP_TAG),
        // dec byte ptr [ebx+0x111]: the fade's alpha.
        (0xd_02dd, "fe8b11010000", 2, POPUP_ALPHA),
        // fld qword ptr [0x5983f0]: the bounce's restitution.
        (0xd_0329, "dd05f0835900", 2, 0x59_83f0),
        // mov dword ptr [0x6b75a8], 1: scene opcode 0x05 sets the script lock.
        (0xb_66da, "c705a8756b0001000000", 2, SCRIPT_LOCK + 0x40_0000),
    ];

    #[test]
    fn the_data_the_hooks_read_is_where_the_specimen_reads_it() {
        for (rva, text, at, value) in DATA {
            let bytes = hex(text);
            let operand = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
            assert_eq!(operand as usize, value, "RVA {rva:#x}");
        }
    }

    #[test]
    fn a_zoom_out_the_chain_starts_is_made_as_fast_and_nothing_else() {
        let before = [float_word(800.0), float_word(0.0), float_word(0.0)];
        let after = [float_word(1500.0), float_word(23.0), float_word(30.0)];
        assert_eq!(
            zoom_out(before, after, 2),
            Some([float_word(1500.0), float_word(46.0), float_word(15.0)])
        );
        assert_eq!(
            zoom_out(before, after, 4),
            Some([float_word(1500.0), float_word(92.0), float_word(7.5)])
        );
        assert_eq!(zoom_out(before, after, 1), None);
        assert_eq!(zoom_out(after, after, 4), None);
        let other = [float_word(1500.0), float_word(23.0), float_word(29.0)];
        assert_eq!(zoom_out(before, other, 4), None);
        let elsewhere = [float_word(1400.0), float_word(23.0), float_word(30.0)];
        assert_eq!(zoom_out(before, elsewhere, 4), None);
        assert_eq!(ZOOM_WORDS, 0x33_0a4c);
    }

    /// A popup record as `sub_d0850` writes one: `digits` digits at mode
    /// `mode`, each with y speed `vy`, gravity `g` and start delay `delay * i`.
    fn popup(digits: usize, mode: u8, vy: f32, g: f32, delay: u16) -> Vec<u8> {
        let mut record = vec![0u8; POPUP_SIZE];
        for i in 0..digits {
            let put = |record: &mut Vec<u8>, at: usize, value: f32| {
                record[at..at + 4].copy_from_slice(&value.to_le_bytes());
            };
            put(
                &mut record,
                0x14 + 4 * i,
                10.0 * f32::from(u8::try_from(i).unwrap()),
            );
            put(&mut record, 0x54 + 4 * i, 1.5);
            put(&mut record, 0x74 + 4 * i, vy);
            put(&mut record, 0xb4 + 4 * i, g);
            let d = delay * u16::try_from(i).unwrap();
            record[0xe6 + 2 * i..0xe8 + 2 * i].copy_from_slice(&d.to_le_bytes());
        }
        record[0xd4..0xd6].copy_from_slice(&u16::try_from(digits).unwrap().to_le_bytes());
        record[0xf6..0xf8].copy_from_slice(&300u16.to_le_bytes());
        record[0x10e] = mode;
        record[0x111] = 0x20;
        record
    }

    fn get(record: &[u8], at: usize) -> f32 {
        f32::from_le_bytes(record[at..at + 4].try_into().unwrap())
    }

    /// One digit's flight as the update moves it (RVA 0xd038b): y speed,
    /// then y and x, until it first reaches the ground (y above 0).
    fn flight(mut x: f32, mut y: f32, vx: f32, mut vy: f32, g: f32) -> Vec<(f32, f32)> {
        let mut points = vec![(x, y)];
        while y <= 0.0 && points.len() < 400 {
            vy += g;
            y += vy;
            x += vx;
            points.push((x, y));
        }
        points
    }

    #[test]
    fn a_fast_popup_lands_where_every_kth_stock_frame_does() {
        assert_eq!(
            (POPUP_SIZE, POPUP_TAG, POPUP_ALPHA, POPUP_UPDATE),
            (0x114, 0x10f, 0x111, 0xd_02a0)
        );
        // The Geo damage popup: mode 0, y speed -60, gravity 7 (RVA 0xd0a00).
        let record = popup(3, 0, -60.0, 7.0, 0);
        for factor in [2u32, 4] {
            let fast = popup_scaled(&record, factor).unwrap();
            assert_eq!(fast[POPUP_TAG], u8::try_from(factor).unwrap());
            for digit in 0..3 {
                let x = get(&record, 0x14 + 4 * digit);
                let stock = flight(x, 0.0, 1.5, -60.0, 7.0);
                let quick = flight(
                    x,
                    0.0,
                    get(&fast, 0x54 + 4 * digit),
                    get(&fast, 0x74 + 4 * digit),
                    get(&fast, 0xb4 + 4 * digit),
                );
                let k = factor as usize;
                let landed = stock.len() - 1;
                for (frame, &(qx, qy)) in quick.iter().enumerate().take(landed / k + 1) {
                    let (sx, sy) = stock[frame * k];
                    assert!(
                        (qx - sx).abs() < 1e-3 && (qy - sy).abs() < 1e-3,
                        "{factor}x frame {frame}"
                    );
                }
            }
            // Only the speeds, the delays, the life and the tag change.
            let mut same = record.clone();
            for at in (0x54..0xd4).chain(0xe6..0xf8).chain([POPUP_TAG]) {
                same[at] = fast[at];
            }
            assert_eq!(same, fast);
        }
    }

    #[test]
    fn a_popups_delays_and_mode_one_life_shrink_and_a_tagged_one_is_left() {
        // Mode 1 (RVA 0xd09c0): digits start 2 frames apart; life 300 fades
        // from 240.
        let record = popup(4, 1, -10.0, 0.0, 2);
        let fast = popup_scaled(&record, 4).unwrap();
        let delays: Vec<u16> = (0..4).map(|i| super::word16(&fast, 0xe6 + 2 * i)).collect();
        assert_eq!(delays, [0, 1, 1, 2]);
        assert_eq!(super::word16(&fast, 0xf6), 0xf0 + 15);
        assert_eq!(
            super::word16(&popup_scaled(&record, 2).unwrap(), 0xf6),
            0xf0 + 30
        );
        // Mode 0 keeps its life: its fade starts at its third bounce.
        let mode0 = popup(2, 0, -60.0, 7.0, 0);
        assert_eq!(super::word16(&popup_scaled(&mode0, 4).unwrap(), 0xf6), 300);
        // Refused: 1x, already tagged, no digits, nine digits, a short record.
        assert_eq!(popup_scaled(&record, 1), None);
        assert_eq!(popup_scaled(&fast, 4), None);
        assert_eq!(popup_scaled(&popup(0, 0, -60.0, 7.0, 0), 4), None);
        let mut nine = popup(8, 0, -60.0, 7.0, 0);
        nine[0xd4] = 9;
        assert_eq!(popup_scaled(&nine, 4), None);
        assert_eq!(popup_scaled(&record[..POPUP_SIZE - 1], 4), None);
    }

    fn put_word(record: &mut [u8], at: usize, value: u16) {
        record[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn put_float(record: &mut [u8], at: usize, value: f32) {
        record[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    /// One update of a popup as the patched game runs it, read from
    /// `sub_d02a0`: the fade first (RVA 0xd02ce: from the first digit's
    /// third bounce, or a mode-1 popup's life below 0xf0; the alpha byte
    /// down by the tag, at least 1, RVA 0xd02dd, freed at 0 or below), then
    /// per digit a start delay counted down (RVA 0xd0350) or the move and
    /// the bounce (RVA 0xd038b..0xd03ca, restitution the double at VA
    /// 0x5983f0), then the life (RVA 0xd07e2, freed at 0 or below). With
    /// tag 0 it is the stock update. False once the record is freed.
    fn game_update(record: &mut [u8]) -> bool {
        let word = |record: &[u8], at: usize| u16::from_le_bytes([record[at], record[at + 1]]);
        let life = word(record, 0xf6).cast_signed();
        if (record[0x10e] == 1 && life < 0xf0) || word(record, 0xd6) >= 3 {
            record[0x111] = record[0x111].wrapping_sub(record[0x10f].max(1));
            if record[0x111].cast_signed() <= 0 {
                return false;
            }
        }
        for i in 0..usize::from(word(record, 0xd4)) {
            let delay = word(record, 0xe6 + 2 * i).cast_signed();
            if delay > 0 {
                put_word(record, 0xe6 + 2 * i, (delay - 1).cast_unsigned());
                continue;
            }
            let vy = get(record, 0x74 + 4 * i) + get(record, 0xb4 + 4 * i);
            let x = get(record, 0x14 + 4 * i) + get(record, 0x54 + 4 * i);
            let y = get(record, 0x34 + 4 * i) + vy;
            put_float(record, 0x14 + 4 * i, x);
            if y > 0.0 {
                let bounces = word(record, 0xd6 + 2 * i).wrapping_add(1);
                put_word(record, 0xd6 + 2 * i, bounces);
                put_float(record, 0x34 + 4 * i, 0.0);
                put_float(record, 0x74 + 4 * i, -vy * 0.7);
            } else {
                put_float(record, 0x34 + 4 * i, y);
                put_float(record, 0x74 + 4 * i, vy);
            }
        }
        let life = word(record, 0xf6).wrapping_sub(1);
        put_word(record, 0xf6, life);
        life.cast_signed() > 0
    }

    /// A popup run at `factor` with the frame-end correction (or without),
    /// against the stock popup at `factor` times its frames: the frame it is
    /// freed in and the largest drawn distance from stock (positions, and
    /// the alpha and bounce counts, which count as 1000 when they differ).
    fn fast_run(origin: &[u8], factor: u32, correct: bool) -> (usize, f32) {
        let k = factor as usize;
        let mut stock = origin.to_vec();
        let mut fast = popup_scaled(origin, factor).unwrap();
        let digits = usize::from(super::word16(origin, 0xd4));
        let mut far = 0.0f32;
        for frame in 1..2000 {
            if correct && let Some(corrected) = popup_corrected(origin, &fast, factor) {
                fast = corrected;
            }
            let mut stock_alive = true;
            for _ in 0..k {
                stock_alive = stock_alive && game_update(&mut stock);
            }
            if !game_update(&mut fast) {
                return (frame, far);
            }
            if !stock_alive {
                continue;
            }
            if fast[0x111] != stock[0x111] {
                far = far.max(1000.0);
            }
            for i in 0..digits {
                if super::word16(&fast, 0xd6 + 2 * i) != super::word16(&stock, 0xd6 + 2 * i) {
                    far = far.max(1000.0);
                }
                for at in [0x14 + 4 * i, 0x34 + 4 * i] {
                    far = far.max((get(&fast, at) - get(&stock, at)).abs());
                }
            }
        }
        panic!("the fast popup was never freed");
    }

    #[test]
    fn a_fast_popup_is_drawn_on_the_stock_path_every_frame() {
        // The Geo damage popup's flight (mode 0, gravity 7), digits starting
        // 3 frames apart (a start inside a fast frame's stock updates),
        // bouncing three times and fading from the first digit's third.
        // Six digits 2 updates apart, as a mode-0 spawn writes them (delay
        // 2i, RVA 0xd0a92), y speed a multiple of 15 (RVA 0xd0a23).
        assert_eq!(
            f64::from(super::POPUP_RESTITUTION).to_bits(),
            0x3fe6_6666_6000_0000
        );
        for origin in [popup(3, 0, -60.0, 7.0, 3), popup(6, 0, -75.0, 7.0, 2)] {
            let mut stock = origin.clone();
            let mut end = 1usize;
            while game_update(&mut stock) {
                end += 1;
            }
            for factor in [2u32, 4] {
                let k = factor as usize;
                let (frame, far) = fast_run(&origin, factor, true);
                assert_eq!(
                    frame,
                    end.div_ceil(k),
                    "{factor}x: stock ends at update {end}"
                );
                assert!(far < 0.05, "{factor}x: {far} off stock");
                // Without the correction the flight leaves the stock path.
                let (raw_frame, raw_far) = fast_run(&origin, factor, false);
                assert!(
                    raw_far > 1.0,
                    "{factor}x uncorrected: frame {raw_frame}, {raw_far}"
                );
            }
        }
        let origin = popup(3, 0, -60.0, 7.0, 3);
        // Corrected only when it is the fast record of this popup.
        let fast = popup_scaled(&origin, 4).unwrap();
        assert_eq!(popup_corrected(&origin, &fast, 2), None);
        assert_eq!(popup_corrected(&fast, &fast, 4), None);
        let mut other = fast.clone();
        other[0xd4] = 2;
        assert_eq!(popup_corrected(&origin, &other, 4), None);
        let mut older = fast.clone();
        older[0xf6..0xf8].copy_from_slice(&301u16.to_le_bytes());
        assert_eq!(popup_corrected(&origin, &older, 4), None);
        let mode1 = popup(3, 1, -10.0, 0.0, 2);
        assert_eq!(
            popup_corrected(&mode1, &popup_scaled(&mode1, 4).unwrap(), 4),
            None
        );
        assert_eq!(popup_corrected(&origin, &fast[..POPUP_SIZE - 1], 4), None);
    }

    #[test]
    fn only_the_slots_a_call_filled_with_a_popup_are_new() {
        assert_eq!((SLOTS, SLOT_COUNT, SLOT_SIZE), (0x2c_fa70, 1024, 0x14));
        let update = 0x4d_02a0u32;
        let mut before = vec![0u8; SLOT_COUNT * SLOT_SIZE];
        let put = |table: &mut Vec<u8>, index: usize, callback: u32, record: u32| {
            let at = index * SLOT_SIZE;
            table[at..at + 4].copy_from_slice(&callback.to_le_bytes());
            table[at + 4..at + 8].copy_from_slice(&record.to_le_bytes());
        };
        put(&mut before, 1023, update, 0x100);
        put(&mut before, 5, 0x4a_0000, 0x200);
        let mut after = before.clone();
        put(&mut after, 1022, update, 0x300);
        put(&mut after, 4, 0x4a_0000, 0x400);
        put(&mut after, 3, update, 0);
        put(&mut after, 0, update, 0x500);
        assert_eq!(new_popups(&before, &after, update), [0x500, 0x300]);
        // A freed slot used again with a new record is new; the same one is not.
        put(&mut after, 1023, update, 0x600);
        assert_eq!(new_popups(&before, &after, update), [0x500, 0x300, 0x600]);
        assert_eq!(new_popups(&after, &after, update), []);
        assert_eq!(new_popups(&before[..100], &after, update), []);
        // The popups alive: every slot the update holds with a record.
        assert_eq!(popup_records(&after, update), [0x500, 0x300, 0x600]);
        assert_eq!(popup_records(&after[..100], update), []);
    }
}
