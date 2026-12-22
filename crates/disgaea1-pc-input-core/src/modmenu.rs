//! The mod list a loader hands the game: its file, its rows, what each input
//! does and what each frame reads and writes. Drawing and the game's
//! addresses are in `windows::menu`.
//!
//! The list has one row per option, then Back. Flipping an option row takes
//! effect at once, as a value changed on the game's Settings screen does:
//! the option's flag is written and the options are saved. Back, or cancel,
//! closes the list.
//!
//! Besides the game's input bytes the list takes what the game's menus read
//! through their own helper procedures ([`Helpers`]): the pointer over a row
//! moves the cursor there, a left click in the list or Enter confirms the
//! cursor's row, and Esc, Backspace or a right click cancels.
//!
//! While the game runs the list owns each option's state: it starts from the
//! state the menu file gives, every frame puts an option's flag back when the
//! game has changed it, and a flipped row changes the state and has it saved.

/// First line of a menu file.
const HEADER: &str = "disgaea1-mod-menu 2";
/// First lines of the menu files older loaders wrote, refused by name.
const OLD_HEADERS: [&str; 1] = ["disgaea1-mod-menu 1"];
/// First line of the options file a flipped row saves.
const SAVED_HEADER: &str = "disgaea1-mod-options 1";
/// The scenario flag bitmap holds flags 0..0x1000.
const FLAG_LIMIT: u16 = 0x1000;
/// More rows than this do not fit the box above the dialogue band.
const MAX_OPTIONS: usize = 8;
const MAX_LABEL: usize = 20;
/// The loader's pack and option ids are at most this long.
const MAX_ID: usize = 32;
/// A menu file holds at most this many bytes; a reader stops one past it.
pub(crate) const MAX_FILE: u64 = 4096;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Menu {
    /// A script sets this flag to open the list; the list clears it on closing.
    pub(crate) open: u16,
    /// The list sets this flag on closing; the script that opened it waits for it.
    pub(crate) done: u16,
    pub(crate) options: Vec<Choice>,
    /// Saved options of packs this launch does not load: each key and its
    /// state, saved again unchanged.
    pub(crate) kept: Vec<(String, bool)>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Choice {
    /// The scenario flag the option's pack reads.
    pub(crate) flag: u16,
    /// `<pack>/<option>`, the key the options file saves it under.
    pub(crate) key: String,
    /// The state saved at launch.
    pub(crate) on: bool,
    /// NUL-terminated full-width CP932, as the game's own menu labels are.
    pub(crate) label: Vec<u8>,
}

/// Parse a menu file: the header, `open <flag>`, `done <flag>`, then one
/// `option <flag> <key> on|off <label>` line per row and any number of
/// `keep <key> on|off` lines.
pub(crate) fn parse(text: &str) -> Result<Menu, String> {
    if u64::try_from(text.len()).map_or(true, |length| length > MAX_FILE) {
        return Err(format!("a menu file holds at most {MAX_FILE} bytes"));
    }
    let mut lines = text.lines();
    match lines.next() {
        Some(HEADER) => {}
        Some(old) if OLD_HEADERS.contains(&old) => {
            return Err(format!(
                "{old:?} is an older loader's menu file; this DLL reads {HEADER:?}"
            ));
        }
        _ => return Err(format!("expected {HEADER:?} on line 1")),
    }
    let open = flag_id(lines.next().and_then(|line| line.strip_prefix("open ")))?;
    let done = flag_id(lines.next().and_then(|line| line.strip_prefix("done ")))?;
    let mut options = Vec::new();
    let mut kept = Vec::new();
    for line in lines {
        if let Some(rest) = line.strip_prefix("option ") {
            let mut fields = rest.splitn(4, ' ');
            let (Some(number), Some(key), Some(state), Some(label)) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                return Err(format!(
                    "expected option <flag> <key> on|off <label>, found {line:?}"
                ));
            };
            options.push(Choice {
                flag: flag_id(Some(number))?,
                key: key_id(key)?,
                on: state_word(state)?,
                label: full_width(label)?,
            });
        } else if let Some(rest) = line.strip_prefix("keep ") {
            let Some((key, state)) = rest.split_once(' ') else {
                return Err(format!("expected keep <key> on|off, found {line:?}"));
            };
            kept.push((key_id(key)?, state_word(state)?));
        } else {
            return Err(format!("expected an option or keep line, found {line:?}"));
        }
    }
    if options.is_empty() || options.len() > MAX_OPTIONS {
        return Err(format!("expected 1 to {MAX_OPTIONS} options"));
    }
    let mut flags: Vec<u16> = options.iter().map(|option| option.flag).collect();
    flags.extend([open, done]);
    flags.sort_unstable();
    if flags.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err("every flag must be distinct".into());
    }
    let mut keys: Vec<&str> = options.iter().map(|option| option.key.as_str()).collect();
    keys.extend(kept.iter().map(|(key, _)| key.as_str()));
    keys.sort_unstable();
    if keys.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err("every key must be distinct".into());
    }
    Ok(Menu {
        open,
        done,
        options,
        kept,
    })
}

/// A key `<pack>/<option>`, each id 1 to 32 lowercase letters, digits and
/// hyphens, not starting with a hyphen, as the loader's ids are.
fn key_id(text: &str) -> Result<String, String> {
    let id = |part: &str| {
        (1..=MAX_ID).contains(&part.len())
            && !part.starts_with('-')
            && part
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    };
    match text.split_once('/') {
        Some((pack, option)) if id(pack) && id(option) => Ok(text.to_owned()),
        _ => Err(format!(
            "expected a key <pack>/<option> of lowercase letters, digits and hyphens, found {text:?}"
        )),
    }
}

fn state_word(text: &str) -> Result<bool, String> {
    match text {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(format!("expected on or off, found {text:?}")),
    }
}

/// The options file a flipped row saves: its header, then one `<key> on|off`
/// line for every option at its applied state and every kept line, by key.
pub(crate) fn saved(menu: &Menu, applied: &[bool]) -> String {
    let options = menu.options.iter().map(|option| option.key.as_str());
    let kept = menu.kept.iter().map(|(key, on)| (key.as_str(), *on));
    let mut rows: Vec<(&str, bool)> = options.zip(applied.iter().copied()).chain(kept).collect();
    rows.sort_unstable();
    let mut text = format!("{SAVED_HEADER}\n");
    for (key, on) in rows {
        text.push_str(key);
        text.push_str(if on { " on\n" } else { " off\n" });
    }
    text
}

/// A flag number in canonical decimal: no sign, no leading zero.
fn flag_id(text: Option<&str>) -> Result<u16, String> {
    text.and_then(|text| {
        let flag: u16 = text.parse().ok()?;
        (flag.to_string() == text && (100..FLAG_LIMIT).contains(&flag)).then_some(flag)
    })
    .ok_or_else(|| "expected a flag from 100 to 4095".into())
}

/// ASCII letters, digits and spaces as full-width CP932 with a NUL: digits
/// from 0x824F, capitals from 0x8260, small letters from 0x8281, space 0x8140.
pub(super) fn full_width(label: &str) -> Result<Vec<u8>, String> {
    if label.is_empty() || label.len() > MAX_LABEL {
        return Err(format!("a label has 1 to {MAX_LABEL} characters"));
    }
    let mut bytes = Vec::with_capacity(label.len() * 2 + 1);
    for byte in label.bytes() {
        let low = match byte {
            b'0'..=b'9' => 0x4f + (byte - b'0'),
            b'A'..=b'Z' => 0x60 + (byte - b'A'),
            b'a'..=b'z' => 0x81 + (byte - b'a'),
            b' ' => {
                bytes.extend([0x81, 0x40]);
                continue;
            }
            _ => return Err("a label holds letters, digits and spaces only".into()),
        };
        bytes.extend([0x82, low]);
    }
    bytes.push(0);
    Ok(bytes)
}

/// What one frame of the game's menu input asks of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Press {
    None,
    Up,
    Down,
    /// Left or right.
    Flip,
    Confirm,
    Cancel,
}

/// From the game's menu gate byte and its 16 input bytes. The game's menus
/// take input only while the gate is 2 or more. An input byte is 2 on a new
/// press and 1 on a repeat tick: index 4 is up, 5 right, 6 down, 7 left, 13
/// cancel and 14 confirm. Up and down count while held, as the game repeats
/// them; the others count on the frame of a new press. Cancel wins, then up
/// or down.
fn press(gate: u8, bytes: &[u8; 16]) -> Press {
    if gate < 2 {
        Press::None
    } else if bytes[13] == 2 {
        Press::Cancel
    } else if bytes[4] != 0 {
        Press::Up
    } else if bytes[6] != 0 {
        Press::Down
    } else if bytes[5] == 2 || bytes[7] == 2 {
        Press::Flip
    } else if bytes[14] == 2 {
        Press::Confirm
    } else {
        Press::None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// Keep the list open.
    Open,
    /// Flip the option on this row and keep the list open.
    Flip(usize),
    /// Close the list.
    Back,
}

/// The list's place on the game's 480 by 272 screen, the Settings screen's
/// geometry: the box's right edge at x 0x1c0 and its top at y 0xc, 0xb4
/// wide, rows 16 apart, each row's text drawn at y 0x11 + 16 × row.
pub(crate) const RIGHT: u16 = 0x1c0;
pub(crate) const WIDTH: u16 = 0xb4;
pub(crate) const LEFT: u16 = RIGHT - WIDTH;
pub(crate) const TOP: u16 = 0xc;
pub(crate) const FIRST_ROW: u16 = 0x11;
pub(crate) const ROW_HEIGHT: u16 = 16;

/// A rectangle on the game's screen as its hit tests take it: a point
/// counts when it lies strictly inside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Area {
    pub(crate) left: u16,
    pub(crate) top: u16,
    pub(crate) right: u16,
    pub(crate) bottom: u16,
}

/// Row `row`'s hover area: the box's width, from y 0xc + 16 × row, 16 high,
/// as the Settings screen's hover loop tests its rows (RVA 0x80741..0x80789).
pub(crate) fn row_area(row: u16) -> Area {
    let top = TOP + row * ROW_HEIGHT;
    Area {
        left: LEFT,
        top,
        right: RIGHT,
        bottom: top + ROW_HEIGHT,
    }
}

/// The area a click counts in: every row, as the Settings screen's click
/// test spans its rows (RVA 0x80969..0x8097f, height 0xbc for 11 rows).
pub(crate) fn rows_area(rows: u16) -> Area {
    Area {
        left: LEFT,
        top: TOP,
        right: RIGHT,
        bottom: TOP + rows * ROW_HEIGHT,
    }
}

/// The game's own input helpers, called as its menus call them, once a frame
/// while the menu input gate is open. Each reads the game's input state as
/// the input poll left it and applies the game's own conditions: its window
/// has the focus, and for the pointer the player's Settings > Mouse is on.
pub(crate) trait Helpers {
    /// The pointer moved this frame and lies inside `area` (`sub_10f3d0`).
    fn hovered(&mut self, area: Area) -> bool;
    /// The pointer lies inside `area` and a left click finished this frame
    /// or Enter was newly pressed (`sub_10fe30`).
    fn clicked(&mut self, area: Area) -> bool;
    /// Enter was newly pressed (`sub_10f790`).
    fn entered(&mut self) -> bool;
    /// Esc or Backspace was newly pressed, or a right click finished
    /// (`sub_10f950`).
    fn backed(&mut self) -> bool;
    /// Enter is down in the key state the input poll left; `None` when
    /// that state could not be read.
    fn enter_down(&mut self) -> Option<bool>;
}

/// The open list: a cursor over the option rows, then Back.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct List {
    pub(crate) cursor: usize,
    options: usize,
    /// A confirm has acted since Enter was last seen up. The game reports a
    /// new Enter press twice for one press about half the time (measured
    /// 2026-12-04: its Settings screen stepped a volume by two for 6 of 12
    /// presses), and the first report can come before the key state shows
    /// Enter down, so a confirm spends it whatever that state says and only
    /// a later frame that sees Enter up re-arms it. A list opens with it
    /// set, so the press that opened it acts only there.
    enter_spent: bool,
}

impl List {
    /// Open on the first of this many option rows.
    fn new(options: usize) -> Self {
        Self {
            cursor: 0,
            options,
            enter_spent: true,
        }
    }

    /// Option rows plus Back.
    pub(crate) fn rows(&self) -> usize {
        self.options + 1
    }

    /// A key press alone: the cursor's move, then the press on its row.
    #[cfg(test)]
    fn step(&mut self, press: Press) -> Outcome {
        self.travel(press);
        self.act(press)
    }

    /// Move the cursor for up or down, wrapping.
    fn travel(&mut self, press: Press) {
        let rows = self.rows();
        match press {
            Press::Up => self.cursor = (self.cursor + rows - 1) % rows,
            Press::Down => self.cursor = (self.cursor + 1) % rows,
            Press::None | Press::Flip | Press::Confirm | Press::Cancel => {}
        }
    }

    /// What a flip, confirm or cancel does on the cursor's row.
    fn act(&self, press: Press) -> Outcome {
        match press {
            Press::Flip | Press::Confirm if self.cursor < self.options => {
                Outcome::Flip(self.cursor)
            }
            Press::Cancel | Press::Confirm => Outcome::Back,
            Press::None | Press::Up | Press::Down | Press::Flip => Outcome::Open,
        }
    }

    /// The first row whose area the pointer moved into, as the Settings
    /// screen's hover loop takes the first row it finds.
    fn hovered(&self, helpers: &mut impl Helpers) -> Option<usize> {
        let rows = u16::try_from(self.rows()).ok()?;
        (0..rows)
            .find(|&row| helpers.hovered(row_area(row)))
            .map(usize::from)
    }
}

/// The game's memory as the list uses it. A write counts only once it reads back.
pub(crate) trait Memory {
    fn read(&mut self, address: usize, bytes: &mut [u8]) -> bool;
    fn write(&mut self, address: usize, bytes: &[u8]) -> bool;
}

/// Where the list's three pieces of game state live.
pub(crate) struct Places {
    /// The scenario flag bitmap: flag n is bit n & 7 of byte n >> 3.
    pub(crate) flags: usize,
    /// The 16 input bytes.
    pub(crate) input: usize,
    /// The menu input gate byte.
    pub(crate) gate: usize,
}

impl Places {
    fn flag(&self, memory: &mut impl Memory, id: u16) -> Option<bool> {
        let mut byte = [0];
        memory
            .read(self.flags + usize::from(id >> 3), &mut byte)
            .then(|| byte[0] & (1 << (id & 7)) != 0)
    }

    fn set_flag(&self, memory: &mut impl Memory, id: u16, on: bool) -> bool {
        let address = self.flags + usize::from(id >> 3);
        let mut byte = [0];
        if !memory.read(address, &mut byte) {
            return false;
        }
        let bit = 1 << (id & 7);
        byte[0] = if on { byte[0] | bit } else { byte[0] & !bit };
        memory.write(address, &byte)
    }
}

/// What a frame left for the caller to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Frame {
    /// Nothing to draw.
    Idle,
    /// Draw the open list.
    Draw,
    /// A write on closing did not verify; later frames retry it. Reported once.
    Unwritten,
}

/// The game's own menu sound for what a press did, as its Settings screen
/// plays them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sound {
    /// The cursor moved.
    Move,
    /// A row flipped.
    Change,
    /// The list was left.
    Leave,
}

impl Sound {
    /// The game's sound number: its Settings screen plays 3 when the cursor
    /// moves, 1 when a value changes and 7 when it is left.
    pub(crate) const fn id(self) -> usize {
        match self {
            Self::Move => 3,
            Self::Change => 1,
            Self::Leave => 7,
        }
    }
}

/// The list across frames, from the open flag to a verified close, and the
/// options' applied state across the whole launch.
#[derive(Debug)]
pub(crate) struct Session {
    /// Each option's applied state, in menu order; its flag follows it.
    applied: Vec<bool>,
    list: Option<List>,
    /// A close could not finish and was reported. Its writes are retried
    /// each frame until all verify.
    closing: bool,
    /// This frame's sounds, in order: the cursor's move, then what the
    /// press did; kept through a close in the same frame.
    sounds: [Option<Sound>; 2],
    /// This frame's press flipped a row: the applied state is to be saved.
    changed: bool,
    /// Option flags the last frame put back.
    restored: usize,
}

impl Session {
    /// A launch's session, every option applied as the menu file saved it.
    pub(crate) fn new(menu: &Menu) -> Self {
        Self {
            applied: menu.options.iter().map(|option| option.on).collect(),
            list: None,
            closing: false,
            sounds: [None; 2],
            changed: false,
            restored: 0,
        }
    }

    pub(crate) fn list(&self) -> Option<&List> {
        self.list.as_ref()
    }

    /// Each option's applied state, in menu order.
    pub(crate) fn applied(&self) -> &[bool] {
        &self.applied
    }

    /// The sounds the last frame calls for, in the order they play: the
    /// cursor's move, then what the press did.
    pub(crate) fn sounds(&self) -> impl Iterator<Item = Sound> + '_ {
        self.sounds.iter().flatten().copied()
    }

    /// The last sound the last frame calls for, if it did anything.
    #[cfg(test)]
    pub(crate) fn sound(&self) -> Option<Sound> {
        self.sounds().last()
    }

    /// Whether the last frame's press flipped a row, so that the applied
    /// state is to be saved.
    pub(crate) fn changed(&self) -> bool {
        self.changed
    }

    /// How many option flags the last frame put back.
    pub(crate) fn restored(&self) -> usize {
        self.restored
    }

    /// One frame, after the game's own update: the list, then each option's
    /// flag put back to its applied state.
    pub(crate) fn frame(
        &mut self,
        memory: &mut impl Memory,
        helpers: &mut impl Helpers,
        places: &Places,
        menu: &Menu,
    ) -> Frame {
        self.sounds = [None; 2];
        self.changed = false;
        let frame = self.list_frame(memory, helpers, places, menu);
        self.restore(memory, places, menu);
        frame
    }

    /// Put back each option flag that differs from its applied state: the
    /// game clears the scenario flags at Start and on a return to the title.
    /// An unreadable or unwritable flag is tried again next frame.
    fn restore(&mut self, memory: &mut impl Memory, places: &Places, menu: &Menu) {
        self.restored = 0;
        for (option, &on) in menu.options.iter().zip(&self.applied) {
            if places
                .flag(memory, option.flag)
                .is_some_and(|flag| flag != on)
                && places.set_flag(memory, option.flag, on)
            {
                self.restored += 1;
            }
        }
    }

    fn list_frame(
        &mut self,
        memory: &mut impl Memory,
        helpers: &mut impl Helpers,
        places: &Places,
        menu: &Menu,
    ) -> Frame {
        if self.closing {
            return self.finish(memory, places, menu);
        }
        match places.flag(memory, menu.open) {
            // An unreadable frame is not a close: keep the list and its cursor.
            None => return Frame::Idle,
            Some(false) => {
                self.list = None;
                return Frame::Idle;
            }
            Some(true) => {}
        }
        let Some(list) = &mut self.list else {
            // The press that opened the list may still be in the input
            // bytes: the opening frame only draws.
            self.list = Some(List::new(self.applied.len()));
            return Frame::Draw;
        };
        let mut gate = [0];
        let mut bytes = [0; 16];
        let readable = memory.read(places.gate, &mut gate) && memory.read(places.input, &mut bytes);
        let pressed = if readable {
            press(gate[0], &bytes)
        } else {
            Press::None
        };
        // The Settings screen's order (RVA 0x80752..0x809b5, 0x813bd): the
        // pointer's row, then up or down, then the press on the cursor's row.
        // The helpers are asked only while the gate is open, and only when
        // the input bytes hold no flip, confirm or cancel of their own.
        let helped = readable && gate[0] >= 2;
        let from = list.cursor;
        if helped && let Some(row) = list.hovered(helpers) {
            list.cursor = row;
        }
        list.travel(pressed);
        let all = rows_area(u16::try_from(list.rows()).unwrap_or(0));
        // Enter's state is known only on a frame the helpers are asked; a
        // frame that sees it up re-arms the latch before its own confirm.
        if helped && helpers.enter_down() == Some(false) {
            list.enter_spent = false;
        }
        let action = match pressed {
            Press::Flip | Press::Confirm | Press::Cancel => pressed,
            _ if !helped => Press::None,
            _ if helpers.backed() => Press::Cancel,
            // One Enter press acts once: a second report of it, before Enter
            // has been seen up, is not a second press.
            _ if helpers.clicked(all) || helpers.entered() => {
                if list.enter_spent {
                    Press::None
                } else {
                    list.enter_spent = true;
                    Press::Confirm
                }
            }
            _ => Press::None,
        };
        let outcome = list.act(action);
        // Sound 3 when the cursor changed, as Settings (RVA 0x808e0): a
        // hover and a direction that cancel out are silent.
        let moved = list.cursor != from;
        self.sounds = [
            moved.then_some(Sound::Move),
            match outcome {
                Outcome::Back => Some(Sound::Leave),
                Outcome::Flip(_) => Some(Sound::Change),
                Outcome::Open => None,
            },
        ];
        match outcome {
            Outcome::Open => Frame::Draw,
            Outcome::Flip(row) => {
                if let (Some(applied), Some(option)) =
                    (self.applied.get_mut(row), menu.options.get(row))
                {
                    *applied = !*applied;
                    // A write that does not verify is tried again when this
                    // frame, and each later one, puts the flags back.
                    places.set_flag(memory, option.flag, *applied);
                    self.changed = true;
                }
                Frame::Draw
            }
            Outcome::Back => self.finish(memory, places, menu),
        }
    }

    /// Close an open list as Back does, for a frame that could not be drawn.
    pub(crate) fn abandon(
        &mut self,
        memory: &mut impl Memory,
        places: &Places,
        menu: &Menu,
    ) -> Frame {
        // The list was not drawn: the close is silent. A row the frame's
        // press flipped stays flipped, and is still to be saved.
        self.sounds = [None; 2];
        self.finish(memory, places, menu)
    }

    /// Close the open list. First every option's flag at its applied state:
    /// the dialogue the close releases picks its rows by them. Then, as the
    /// game's own menus do on closing, the input bytes; then the open flag,
    /// and last the done flag the opening script waits for. Nothing later is
    /// written until everything before it has verified, and the list is
    /// forgotten only when all of it has. The first frame that cannot finish
    /// is reported; later ones retry quietly.
    fn finish(&mut self, memory: &mut impl Memory, places: &Places, menu: &Menu) -> Frame {
        if self.list.is_none() {
            self.closing = false;
            return Frame::Idle;
        }
        let mut options = menu.options.iter().zip(&self.applied);
        let closed = options.all(|(option, &on)| {
            places.flag(memory, option.flag) == Some(on) || places.set_flag(memory, option.flag, on)
        }) && memory.write(places.input, &[0; 16])
            && places.set_flag(memory, menu.open, false)
            && places.set_flag(memory, menu.done, true);
        if closed {
            self.list = None;
            self.closing = false;
            Frame::Idle
        } else if self.closing {
            Frame::Idle
        } else {
            self.closing = true;
            Frame::Unwritten
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Area, Choice, FIRST_ROW, Frame, Helpers, LEFT, List, Memory, Menu, Outcome, Places, Press,
        ROW_HEIGHT, Session, Sound, TOP, parse, press, row_area, rows_area, saved,
    };
    use std::fmt::Write as _;

    const FILE: &str = "disgaea1-mod-menu 2\nopen 3600\ndone 3601\n\
        option 3590 sample/sample-mode off Sample mode\nkeep other/unused on\n";

    #[test]
    fn a_menu_file_gives_its_flags_states_keys_and_full_width_labels() {
        let label = [
            0x82, 0x72, 0x82, 0x81, 0x82, 0x8d, 0x82, 0x90, 0x82, 0x8c, 0x82, 0x85, 0x81, 0x40,
            0x82, 0x8d, 0x82, 0x8f, 0x82, 0x84, 0x82, 0x85, 0,
        ];
        assert_eq!(
            parse(FILE),
            Ok(Menu {
                open: 3600,
                done: 3601,
                options: vec![Choice {
                    flag: 3590,
                    key: "sample/sample-mode".into(),
                    on: false,
                    label: label.to_vec(),
                }],
                kept: vec![("other/unused".into(), true)],
            }),
            "each character is its full-width CP932 pair (S 0x8272, small letters from \
             0x8281, space 0x8140), then a NUL"
        );
        let digits = parse(&FILE.replace("Sample mode", "A0 z9")).unwrap();
        assert_eq!(
            digits.options[0].label,
            [
                0x82, 0x60, 0x82, 0x4f, 0x81, 0x40, 0x82, 0x9a, 0x82, 0x58, 0
            ]
        );
        let on = parse(&FILE.replace("mode off", "mode on")).unwrap();
        assert!(on.options[0].on);
        let alone = parse(&FILE.replace("keep other/unused on\n", "")).unwrap();
        assert_eq!(alone.kept, []);
    }

    #[test]
    fn an_older_loaders_menu_file_is_refused_by_name() {
        let old =
            "disgaea1-mod-menu 1\nopen 3600\ndone 3601\nchanged 3599\noption 3590 Sample mode\n";
        assert_eq!(
            parse(old),
            Err("\"disgaea1-mod-menu 1\" is an older loader's menu file; \
                 this DLL reads \"disgaea1-mod-menu 2\""
                .into())
        );
        assert_eq!(
            parse(&FILE.replace("menu 2", "menu 3")),
            Err("expected \"disgaea1-mod-menu 2\" on line 1".into())
        );
    }

    #[test]
    fn a_malformed_menu_file_is_refused() {
        let row = "option 3590 sample/sample-mode off Sample mode";
        for (change, with) in [
            ("open 3600", "open 99"),
            ("open 3600", "open 4096"),
            ("open 3600", "open +3600"),
            ("open 3600", "open 03600"),
            ("done 3601\n", ""),
            ("done 3601", "done 3600"),
            ("done 3601", "changed 3599\ndone 3601"),
            ("3590 sample", "3600 sample"),
            ("Sample mode", ""),
            ("Sample mode", "Sample-mode"),
            ("Sample mode", "A label of twenty one"),
            (" off ", " On "),
            (" off ", " "),
            ("sample/sample-mode", "sample"),
            ("sample/sample-mode", "Sample/sample-mode"),
            ("sample/sample-mode", "sample/-mode"),
            ("sample/sample-mode", "sample/sample/mode"),
            ("sample/sample-mode", &format!("sample/{}", "a".repeat(33))),
            ("sample/sample-mode", "/sample-mode"),
            ("other/unused", "sample/sample-mode"),
            ("other/unused on", "other/unused"),
            ("other/unused on", "other/unused yes"),
            ("keep other", "kept other"),
            (row, ""),
            ("option 3590", "choice 3590"),
        ] {
            assert!(parse(&FILE.replace(change, with)).is_err(), "{with:?}");
        }
        assert!(
            parse(&FILE.replace("sample/sample-mode", &format!("{0}/{0}", "a".repeat(32)))).is_ok()
        );
        let mut eight = String::new();
        for flag in 200..208 {
            writeln!(eight, "option {flag} p/o{flag} off Row").unwrap();
        }
        assert!(parse(&FILE.replace(&format!("{row}\n"), &eight)).is_ok());
        eight.push_str("option 208 p/o208 off Row\n");
        assert!(parse(&FILE.replace(&format!("{row}\n"), &eight)).is_err());
        let size =
            |text: &str| parse(text).is_err_and(|error| error.contains("at most 4096 bytes"));
        let padded = format!("{FILE}{}", "\n".repeat(4096 - FILE.len()));
        assert!(!size(&padded), "4096 bytes pass the size check");
        assert!(size(&format!("{padded}\n")), "4097 bytes do not");
    }

    #[test]
    fn the_saved_options_are_every_key_by_name_with_its_applied_state() {
        let menu = parse(&FILE.replace(
            "keep other/unused on\n",
            "option 200 alpha/first on First\nkeep other/unused on\nkeep beta/x off\n",
        ))
        .unwrap();
        assert_eq!(
            saved(&menu, &[true, false]),
            "disgaea1-mod-options 1\nalpha/first off\nbeta/x off\nother/unused on\n\
             sample/sample-mode on\n"
        );
    }

    #[test]
    fn input_bytes_map_to_one_press_while_the_gate_is_open() {
        let at = |gate, pairs: &[(usize, u8)]| {
            let mut bytes = [0; 16];
            for &(index, value) in pairs {
                bytes[index] = value;
            }
            press(gate, &bytes)
        };
        assert_eq!(at(2, &[]), Press::None);
        assert_eq!(at(2, &[(4, 1)]), Press::Up, "a held direction repeats");
        assert_eq!(at(2, &[(6, 2)]), Press::Down);
        assert_eq!(at(2, &[(5, 2)]), Press::Flip);
        assert_eq!(at(2, &[(7, 2)]), Press::Flip);
        assert_eq!(at(2, &[(14, 2)]), Press::Confirm);
        assert_eq!(at(3, &[(13, 2)]), Press::Cancel);
        for held in [5, 7, 13, 14] {
            assert_eq!(at(2, &[(held, 1)]), Press::None, "index {held}");
        }
        assert_eq!(at(2, &[(13, 2), (4, 2), (14, 2)]), Press::Cancel);
        assert_eq!(at(2, &[(6, 1), (5, 2), (14, 2)]), Press::Down);
        assert_eq!(at(2, &[(5, 2), (14, 2)]), Press::Flip);
        for closed in [0, 1] {
            assert_eq!(at(closed, &[(13, 2), (4, 2), (14, 2)]), Press::None);
        }
    }

    #[test]
    fn the_cursor_wraps_and_only_an_option_row_flips() {
        let mut list = List::new(2);
        assert_eq!(list.rows(), 3, "two options, then Back and nothing else");
        assert_eq!(list.step(Press::None), Outcome::Open);
        assert_eq!(list.step(Press::Flip), Outcome::Flip(0));
        assert_eq!(list.step(Press::Up), Outcome::Open);
        assert_eq!(list.cursor, 2, "up from the first row wraps to Back");
        assert_eq!(
            list.step(Press::Flip),
            Outcome::Open,
            "left and right do nothing on Back"
        );
        assert_eq!(list.step(Press::Confirm), Outcome::Back);
        assert_eq!(list.step(Press::Down), Outcome::Open);
        assert_eq!(list.cursor, 0, "down from Back wraps to the first row");
        assert_eq!(list.step(Press::Down), Outcome::Open);
        assert_eq!(
            list.step(Press::Confirm),
            Outcome::Flip(1),
            "confirm flips an option row"
        );
        assert_eq!(list.step(Press::Cancel), Outcome::Back);
    }

    /// 0x400 bytes of game memory: the flag bitmap at 0, the input bytes at
    /// 0x300, the gate at 0x320 and a decoy gate 0x100 below it.
    struct Game {
        bytes: Vec<u8>,
        unreadable: Option<usize>,
        unwritable: Option<usize>,
        writes: Vec<usize>,
    }

    const PLACES: Places = Places {
        flags: 0,
        input: 0x300,
        gate: 0x320,
    };
    const DECOY_GATE: usize = 0x220;
    const UP: usize = 4;
    const RIGHT: usize = 5;
    const DOWN: usize = 6;
    const CANCEL: usize = 13;
    const CONFIRM: usize = 14;

    impl Game {
        fn new() -> Self {
            let mut game = Self {
                bytes: vec![0; 0x400],
                unreadable: None,
                unwritable: None,
                writes: Vec::new(),
            };
            game.bytes[PLACES.gate] = 2;
            game
        }

        fn flag(&self, id: u16) -> bool {
            self.bytes[usize::from(id >> 3)] & (1 << (id & 7)) != 0
        }

        fn set(&mut self, id: u16) {
            self.bytes[usize::from(id >> 3)] |= 1 << (id & 7);
        }

        /// One new press, or none for index 0.
        fn input(&mut self, index: usize) {
            self.bytes[PLACES.input..PLACES.input + 16].fill(0);
            if index != 0 {
                self.bytes[PLACES.input + index] = 2;
            }
        }
    }

    impl Memory for Game {
        fn read(&mut self, address: usize, bytes: &mut [u8]) -> bool {
            if self.unreadable == Some(address) {
                return false;
            }
            bytes.copy_from_slice(&self.bytes[address..address + bytes.len()]);
            true
        }

        fn write(&mut self, address: usize, bytes: &[u8]) -> bool {
            if self.unwritable == Some(address) {
                return false;
            }
            self.writes.push(address);
            self.bytes[address..address + bytes.len()].copy_from_slice(bytes);
            true
        }
    }

    /// Flag 3590 applied off, flag 200 applied on.
    fn two_options() -> Menu {
        let file = FILE.replace(
            "Sample mode\n",
            "First\noption 200 sample/second on Second\n",
        );
        parse(&file).unwrap()
    }

    /// A session one frame in: open and drawn, the first row OFF and the
    /// second ON, the flags already as applied.
    fn opened(game: &mut Game, menu: &Menu) -> Session {
        game.set(200);
        game.set(menu.open);
        let mut session = Session::new(menu);
        assert_eq!(
            session.frame(game, &mut Mouse::default(), &PLACES, menu),
            Frame::Draw
        );
        assert_eq!(session.applied(), [false, true]);
        assert_eq!(session.list().unwrap().cursor, 0);
        session
    }

    #[test]
    fn a_flag_is_one_bit_of_the_bitmap() {
        let mut game = Game::new();
        assert!(PLACES.set_flag(&mut game, 3590, true));
        assert_eq!(game.bytes[448], 0x40, "flag 3590 is bit 6 of byte 448");
        assert_eq!(PLACES.flag(&mut game, 3590), Some(true));
        assert_eq!(PLACES.flag(&mut game, 3591), Some(false));
        game.bytes[448] = 0xff;
        assert!(PLACES.set_flag(&mut game, 3590, false));
        assert_eq!(game.bytes[448], 0xbf);
        game.unreadable = Some(448);
        assert_eq!(PLACES.flag(&mut game, 3590), None);
        assert!(!PLACES.set_flag(&mut game, 3590, true));
    }

    #[test]
    fn nothing_happens_until_a_script_sets_the_open_flag() {
        let menu = two_options();
        let mut game = Game::new();
        game.set(200);
        game.input(CONFIRM);
        let mut session = Session::new(&menu);
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Idle
        );
        assert!(session.list().is_none());
        assert_eq!(game.writes, []);
    }

    #[test]
    fn the_opening_frame_only_draws() {
        let menu = two_options();
        let mut game = Game::new();
        game.input(CONFIRM);
        let mut session = opened(&mut game, &menu);
        assert!(!game.flag(3590) && !session.changed());
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Draw
        );
        assert_eq!(session.applied(), [true, true], "the frame after it acts");
    }

    #[test]
    fn only_the_gate_byte_at_its_own_address_holds_input_back() {
        let menu = two_options();
        let mut game = Game::new();
        let mut session = opened(&mut game, &menu);
        game.input(DOWN);
        game.bytes[PLACES.gate] = 1;
        game.bytes[DECOY_GATE] = 2;
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Draw
        );
        assert_eq!(session.list().unwrap().cursor, 0, "a closed gate holds");
        game.bytes[PLACES.gate] = 2;
        game.bytes[DECOY_GATE] = 0;
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Draw
        );
        assert_eq!(session.list().unwrap().cursor, 1);
        game.unreadable = Some(PLACES.gate);
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Draw
        );
        assert_eq!(
            session.list().unwrap().cursor,
            1,
            "an unreadable gate holds"
        );
    }

    #[test]
    fn a_flipped_row_takes_effect_at_once_and_back_closes_in_order() {
        let menu = two_options();
        let mut game = Game::new();
        let mut session = opened(&mut game, &menu);
        assert!(!session.changed(), "opening saves nothing");
        game.input(RIGHT);
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Draw
        );
        assert!(game.flag(3590), "the flag moves with its row");
        assert_eq!(session.applied(), [true, true]);
        assert!(session.changed(), "and the options are to be saved");
        assert_eq!(
            session.restored(),
            0,
            "a flipped row is not a flag put back"
        );
        game.input(0);
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Draw
        );
        assert!(!session.changed(), "one save for one flip");
        game.input(DOWN);
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Draw
        );
        assert!(!session.changed(), "a cursor move saves nothing");
        game.input(CONFIRM);
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Draw
        );
        assert!(!game.flag(200) && session.changed(), "confirm flips too");
        assert_eq!(session.applied(), [true, false]);
        assert_eq!(game.writes, [448, 25], "one write for each flipped row");
        game.input(DOWN);
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Draw
        );
        assert_eq!(session.list().unwrap().cursor, 2, "on Back");
        game.input(CONFIRM);
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Idle
        );
        assert!(!session.changed(), "Back saves nothing");
        assert!(!game.flag(menu.open) && game.flag(menu.done));
        assert_eq!(game.bytes[PLACES.input..PLACES.input + 16], [0; 16]);
        assert_eq!(
            game.writes,
            [448, 25, PLACES.input, 450, 450],
            "then input, open, done"
        );
        assert!(game.flag(3590) && !game.flag(200));
        assert_eq!(session.applied(), [true, false]);
        assert!(session.list().is_none());
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Idle
        );
        assert_eq!(game.writes.len(), 5, "the applied flags stay put");
    }

    #[test]
    fn back_and_cancel_close_and_keep_what_was_flipped() {
        for (moves, close) in [(&[RIGHT, UP][..], CONFIRM), (&[RIGHT][..], CANCEL)] {
            let menu = two_options();
            let mut game = Game::new();
            let mut session = opened(&mut game, &menu);
            for &key in moves {
                game.input(key);
                assert_eq!(
                    session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
                    Frame::Draw
                );
            }
            game.input(close);
            assert_eq!(
                session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
                Frame::Idle
            );
            assert!(!session.changed());
            assert!(game.flag(3590) && game.flag(200));
            assert_eq!(session.applied(), [true, true]);
            assert!(!game.flag(menu.open) && game.flag(menu.done));
            assert_eq!(game.writes, [448, PLACES.input, 450, 450]);
            assert!(session.list().is_none());
        }
    }

    #[test]
    fn a_flag_that_cannot_be_written_follows_its_flipped_row_later() {
        let menu = two_options();
        let mut game = Game::new();
        let mut session = opened(&mut game, &menu);
        game.input(RIGHT);
        game.unwritable = Some(448);
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Draw
        );
        assert_eq!(session.applied(), [true, true], "the row flips");
        assert!(session.changed(), "and is saved");
        assert_eq!(session.sound(), Some(Sound::Change));
        assert!(!game.flag(3590) && session.restored() == 0);
        game.input(0);
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Draw
        );
        assert!(!game.flag(3590) && session.restored() == 0);
        game.unwritable = None;
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Draw
        );
        assert!(game.flag(3590), "the flag lands on a later frame");
        assert_eq!(session.restored(), 1);
        assert!(!session.changed(), "nothing more to save");
        assert_eq!(session.sound(), None, "and no second sound");
    }

    #[test]
    fn back_waits_for_a_flipped_rows_flag_before_it_releases_the_script() {
        let menu = two_options();
        let mut game = Game::new();
        let mut session = opened(&mut game, &menu);
        game.unwritable = Some(448);
        game.input(RIGHT);
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Draw
        );
        game.input(CANCEL);
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Unwritten
        );
        assert!(
            game.flag(menu.open) && !game.flag(menu.done) && session.list().is_some(),
            "the script still waits"
        );
        assert_eq!(game.bytes[PLACES.input + CANCEL], 2, "the input stays");
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Idle,
            "reported once, retried quietly"
        );
        game.unwritable = None;
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Idle
        );
        assert!(!game.flag(menu.open) && game.flag(menu.done) && session.list().is_none());
        assert_eq!(
            game.writes,
            [448, PLACES.input, 450, 450],
            "the flag is in before the script goes on"
        );
    }

    #[test]
    fn a_close_that_cannot_finish_is_retried_before_the_list_is_forgotten() {
        let menu = two_options();
        let mut game = Game::new();
        let mut session = opened(&mut game, &menu);
        game.input(CANCEL);
        game.unwritable = Some(450);
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Unwritten
        );
        assert!(game.flag(menu.open) && !game.flag(menu.done) && session.list().is_some());
        assert_eq!(game.writes, [PLACES.input]);
        game.input(RIGHT);
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Idle,
            "reported once, retried quietly"
        );
        assert_eq!(
            session.applied(),
            [false, true],
            "a closing list takes no press"
        );
        assert_eq!(game.writes, [PLACES.input, PLACES.input]);
        game.unwritable = None;
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Idle
        );
        assert!(!game.flag(menu.open) && game.flag(menu.done) && session.list().is_none());
    }

    #[test]
    fn an_unreadable_open_flag_keeps_the_list_and_a_cleared_one_drops_it() {
        let menu = two_options();
        let mut game = Game::new();
        let mut session = opened(&mut game, &menu);
        game.input(DOWN);
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        game.input(0);
        game.unreadable = Some(450);
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Idle
        );
        game.unreadable = None;
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Draw
        );
        assert_eq!(session.list().unwrap().cursor, 1, "the cursor is kept");
        game.bytes[450] = 0;
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Idle
        );
        assert!(session.list().is_none());
        assert_eq!(game.writes, []);
    }

    #[test]
    fn each_press_that_does_something_has_the_games_menu_sound() {
        let menu = two_options();
        let mut game = Game::new();
        let mut session = opened(&mut game, &menu);
        assert_eq!(session.sound(), None, "opening is silent");
        let mut heard = Vec::new();
        assert_eq!(
            [Sound::Move.id(), Sound::Change.id(), Sound::Leave.id()],
            [3, 1, 7],
            "the Settings screen's own numbers"
        );
        for key in [0, DOWN, RIGHT, CONFIRM, DOWN, RIGHT, 0, UP, CONFIRM] {
            game.input(key);
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
            heard.push(session.sound());
        }
        game.bytes[PLACES.input + UP] = 1;
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        assert_eq!(
            session.sound(),
            Some(Sound::Move),
            "a held direction repeats its sound"
        );
        assert_eq!(session.list().unwrap().cursor, 0);
        let (moved, changed) = (Some(Sound::Move), Some(Sound::Change));
        assert_eq!(
            heard,
            [
                None, moved, changed, changed, moved, None, None, moved, changed
            ],
            "idle, to row 2, flip, flip by confirm, to Back, right on Back, idle, back up, flip"
        );
        game.input(CANCEL);
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Idle
        );
        assert_eq!(
            session.sound(),
            Some(Sound::Leave),
            "kept through the close"
        );
        assert!(session.list().is_none());
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Idle
        );
        assert_eq!(session.sound(), None, "one frame only");

        let mut game = Game::new();
        let mut session = opened(&mut game, &menu);
        game.input(UP);
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        game.input(RIGHT);
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        assert_eq!(session.sound(), None, "right on Back does nothing");
        game.input(CONFIRM);
        game.unwritable = Some(450);
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Unwritten
        );
        assert_eq!(session.sound(), Some(Sound::Leave), "confirm on Back");
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Idle
        );
        assert_eq!(session.sound(), None, "a retried close is silent");
        game.unwritable = None;
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Idle
        );
        assert_eq!(session.sound(), None, "and so is the one that closes");
        assert!(session.list().is_none());
        let mut game = Game::new();
        let mut session = opened(&mut game, &menu);
        game.bytes[PLACES.gate] = 1;
        game.input(DOWN);
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        assert_eq!(session.sound(), None, "a closed gate is silent");
    }

    #[test]
    fn every_frame_puts_back_an_option_flag_the_game_changed() {
        let menu = two_options();
        let mut game = Game::new();
        game.set(3590);
        let mut session = Session::new(&menu);
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Idle
        );
        assert!(
            !game.flag(3590) && game.flag(200),
            "the first frame sets the saved states"
        );
        assert_eq!(session.restored(), 2);
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Idle
        );
        assert_eq!(session.restored(), 0, "a flag as applied is not written");
        let writes = game.writes.len();
        game.bytes[25] = 0;
        game.bytes[448] = 0xff;
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        assert!(
            !game.flag(3590) && game.flag(200),
            "Start cleared the flags"
        );
        assert_eq!(game.bytes[448], 0xbf, "only the option's own bit moves");
        assert_eq!(session.restored(), 2);
        assert_eq!(game.writes[writes..], [448, 25]);
        game.bytes[25] = 0;
        game.unreadable = Some(25);
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        assert_eq!(session.restored(), 0, "an unreadable flag waits");
        game.unreadable = None;
        game.unwritable = Some(25);
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        assert_eq!(session.restored(), 0, "an unwritable flag waits");
        game.unwritable = None;
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        assert_eq!(session.restored(), 1);
        assert!(game.flag(200));
    }

    #[test]
    fn a_flipped_row_holds_through_a_reset_and_the_list_reopens_on_it() {
        let menu = two_options();
        let mut game = Game::new();
        let mut session = opened(&mut game, &menu);
        game.input(RIGHT);
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        game.input(0);
        game.bytes[448] = 0;
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        assert!(
            game.flag(3590) && session.restored() == 1,
            "a flag the game clears goes back to its flipped row"
        );
        game.input(CANCEL);
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        assert_eq!(session.applied(), [true, true]);
        game.bytes[..0x200].fill(0);
        game.input(0);
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        assert!(
            game.flag(3590) && game.flag(200),
            "a return to the title keeps what was flipped"
        );
        game.set(menu.open);
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Draw
        );
        assert_eq!(session.list().unwrap().cursor, 0);
        assert_eq!(
            session.applied(),
            [true, true],
            "the list reopens on the applied state"
        );
        game.input(RIGHT);
        assert_eq!(
            session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu),
            Frame::Draw
        );
        assert!(session.changed(), "a flip in a second visit is saved too");
        assert_eq!(session.applied(), [false, true]);
        assert!(!game.flag(3590) && game.flag(200));
    }

    #[test]
    fn a_list_that_cannot_be_drawn_is_closed_as_back() {
        let menu = two_options();
        let mut game = Game::new();
        let mut session = opened(&mut game, &menu);
        game.input(RIGHT);
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        assert_eq!(session.sound(), Some(Sound::Change));
        assert_eq!(session.abandon(&mut game, &PLACES, &menu), Frame::Idle);
        assert_eq!(
            session.sound(),
            None,
            "a list that was not drawn closes silently"
        );
        assert!(game.flag(3590) && game.flag(200));
        assert_eq!(session.applied(), [true, true], "the flip stays");
        assert!(session.changed(), "and is still to be saved");
        assert!(!game.flag(menu.open) && game.flag(menu.done) && session.list().is_none());
        let writes = game.writes.len();
        assert_eq!(session.abandon(&mut game, &PLACES, &menu), Frame::Idle);
        assert_eq!(game.writes.len(), writes, "nothing to close twice");
    }

    /// One button or key the helpers see newly pressed or finished.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Input {
        /// A left click finished.
        Left,
        /// A right click finished.
        Right,
        /// Enter newly pressed (and down).
        Enter,
        /// Enter newly reported before the key state shows it down.
        EnterEarly,
        /// Enter down from an earlier frame, not newly pressed.
        EnterHeld,
        /// Esc or Backspace.
        Escape,
    }

    /// The game's input helpers as measured (RE index § 8): the hover test
    /// takes the point only on a frame it moved, the click test the current
    /// point and a left click or Enter, both with the pointer strictly
    /// inside and the player's Settings > Mouse on; Enter, and Esc or
    /// Backspace, count with the Mouse setting off too, the right button
    /// only with it on.
    #[derive(Default)]
    struct Mouse {
        /// Settings > Mouse is OFF.
        off: bool,
        /// Where the pointer moved to this frame.
        moved: Option<(u16, u16)>,
        /// Where the pointer is.
        at: (u16, u16),
        /// This frame's button or key.
        input: Option<Input>,
        /// Helper calls so far.
        calls: usize,
        /// The key state cannot be read: `enter_down` answers `None`.
        unread: bool,
    }

    impl Mouse {
        /// The pointer moved to `at` this frame.
        fn to(at: (u16, u16)) -> Self {
            Self {
                moved: Some(at),
                at,
                ..Self::default()
            }
        }

        /// A left click finished at `at`, the pointer still.
        fn click(at: (u16, u16)) -> Self {
            Self::with(Input::Left, at)
        }

        /// `input` with the pointer still at `at`.
        fn with(input: Input, at: (u16, u16)) -> Self {
            Self {
                at,
                input: Some(input),
                ..Self::default()
            }
        }

        fn is(&self, input: Input) -> bool {
            self.input == Some(input)
        }
    }

    fn inside(area: Area, (x, y): (u16, u16)) -> bool {
        area.left < x && x < area.right && area.top < y && y < area.bottom
    }

    impl Helpers for Mouse {
        fn hovered(&mut self, area: Area) -> bool {
            self.calls += 1;
            !self.off && self.moved.is_some_and(|at| inside(area, at))
        }

        fn clicked(&mut self, area: Area) -> bool {
            self.calls += 1;
            !self.off
                && inside(area, self.at)
                && (self.is(Input::Left) || self.is(Input::Enter) || self.is(Input::EnterEarly))
        }

        fn entered(&mut self) -> bool {
            self.calls += 1;
            self.is(Input::Enter) || self.is(Input::EnterEarly)
        }

        fn backed(&mut self) -> bool {
            self.calls += 1;
            self.is(Input::Escape) || (!self.off && self.is(Input::Right))
        }

        fn enter_down(&mut self) -> Option<bool> {
            self.calls += 1;
            (!self.unread).then(|| self.is(Input::Enter) || self.is(Input::EnterHeld))
        }
    }

    /// The middle of row `row`.
    fn on_row(row: u16) -> (u16, u16) {
        (LEFT + 40, TOP + row * ROW_HEIGHT + ROW_HEIGHT / 2)
    }

    fn sounds(session: &Session) -> Vec<Sound> {
        session.sounds().collect()
    }

    #[test]
    fn the_hit_areas_are_the_drawn_rows_and_the_settings_screens_box() {
        for row in 0..12 {
            let area = row_area(row);
            assert!(
                area.top < FIRST_ROW + row * ROW_HEIGHT
                    && FIRST_ROW + row * ROW_HEIGHT < area.bottom,
                "row {row}'s text is drawn inside its area"
            );
            assert_eq!(area.bottom, row_area(row + 1).top, "rows tile");
            assert_eq!((area.left, area.right), (LEFT, super::RIGHT));
        }
        assert_eq!(
            rows_area(11),
            Area {
                left: 0x1c0 - 0xb4,
                top: 0xc,
                right: 0x1c0,
                bottom: 0xbc
            },
            "eleven rows span the Settings screen's click box"
        );
        assert_eq!(rows_area(3).bottom, row_area(2).bottom);
    }

    #[test]
    fn the_pointer_moves_the_cursor_and_a_click_acts_on_its_row() {
        let menu = two_options();
        let mut game = Game::new();
        let mut session = opened(&mut game, &menu);
        let mut mouse = Mouse::to(on_row(1));
        assert_eq!(
            session.frame(&mut game, &mut mouse, &PLACES, &menu),
            Frame::Draw
        );
        assert_eq!(session.list().unwrap().cursor, 1, "the cursor follows");
        assert_eq!(sounds(&session), [Sound::Move]);
        assert!(!session.changed() && game.writes.is_empty());
        let mut mouse = Mouse::to((on_row(1).0 + 30, on_row(1).1 + 3));
        session.frame(&mut game, &mut mouse, &PLACES, &menu);
        assert_eq!(sounds(&session), [], "a move within the row is silent");
        session.frame(&mut game, &mut Mouse::click(on_row(1)), &PLACES, &menu);
        assert_eq!(session.applied(), [false, false], "a click flips the row");
        assert!(session.changed() && !game.flag(200));
        assert_eq!(sounds(&session), [Sound::Change]);
        let mut mouse = Mouse::click(on_row(1));
        mouse.moved = Some(on_row(0));
        session.frame(&mut game, &mut mouse, &PLACES, &menu);
        assert_eq!(
            session.applied(),
            [true, false],
            "a click acts on the row the pointer moved to"
        );
        assert_eq!(sounds(&session), [Sound::Move, Sound::Change]);
        let mut mouse = Mouse::click(on_row(2));
        mouse.moved = Some(on_row(2));
        assert_eq!(
            session.frame(&mut game, &mut mouse, &PLACES, &menu),
            Frame::Idle
        );
        assert_eq!(sounds(&session), [Sound::Move, Sound::Leave], "Back closes");
        assert!(!session.changed());
        assert!(!game.flag(menu.open) && game.flag(menu.done) && session.list().is_none());
        assert!(game.flag(3590) && !game.flag(200));
    }

    #[test]
    fn a_click_outside_the_rows_does_nothing() {
        let menu = two_options();
        let below = (LEFT + 40, rows_area(3).bottom + 4);
        let edge = (LEFT, on_row(0).1);
        let left_of = (LEFT - 20, on_row(0).1);
        for at in [below, edge, left_of] {
            let mut game = Game::new();
            let mut session = opened(&mut game, &menu);
            let mut mouse = Mouse::click(at);
            mouse.moved = Some(at);
            assert_eq!(
                session.frame(&mut game, &mut mouse, &PLACES, &menu),
                Frame::Draw
            );
            assert_eq!(session.list().unwrap().cursor, 0, "{at:?}");
            assert_eq!(sounds(&session), [], "{at:?}");
            assert_eq!(session.applied(), [false, true], "{at:?}");
            assert!(game.writes.is_empty() && game.flag(menu.open), "{at:?}");
        }
    }

    #[test]
    fn enter_confirms_and_esc_backspace_or_the_right_button_back_out() {
        let menu = two_options();
        let mut game = Game::new();
        let mut session = opened(&mut game, &menu);
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        let mut enter = Mouse::with(Input::Enter, (0, 0));
        session.frame(&mut game, &mut enter, &PLACES, &menu);
        assert_eq!(
            session.applied(),
            [true, true],
            "Enter flips the cursor's row"
        );
        assert_eq!(sounds(&session), [Sound::Change]);
        let escape = Mouse::with(Input::Escape, (0, 0));
        let right = Mouse::with(Input::Right, on_row(0));
        for mut back in [escape, right] {
            let mut game = Game::new();
            let mut session = opened(&mut game, &menu);
            assert_eq!(
                session.frame(&mut game, &mut back, &PLACES, &menu),
                Frame::Idle
            );
            assert_eq!(sounds(&session), [Sound::Leave]);
            assert_eq!(
                session.applied(),
                [false, true],
                "backing out flips nothing"
            );
            assert!(!game.flag(menu.open) && game.flag(menu.done));
        }
        let mut game = Game::new();
        let mut session = opened(&mut game, &menu);
        game.input(UP);
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        game.input(0);
        let mut enter = Mouse::with(Input::Enter, (0, 0));
        assert_eq!(
            session.frame(&mut game, &mut enter, &PLACES, &menu),
            Frame::Idle
        );
        assert_eq!(sounds(&session), [Sound::Leave], "Enter on Back closes");
    }

    #[test]
    fn with_settings_mouse_off_the_list_ignores_the_pointer_but_not_enter_or_esc() {
        let menu = two_options();
        let mut game = Game::new();
        let mut session = opened(&mut game, &menu);
        for input in [Input::Left, Input::Right] {
            let mut mouse = Mouse::with(input, on_row(1));
            mouse.moved = Some(on_row(1));
            mouse.off = true;
            assert_eq!(
                session.frame(&mut game, &mut mouse, &PLACES, &menu),
                Frame::Draw
            );
            assert_eq!(session.list().unwrap().cursor, 0);
            assert_eq!(sounds(&session), []);
            assert_eq!(game.writes, []);
        }
        let mut enter = Mouse::with(Input::Enter, on_row(1));
        enter.off = true;
        session.frame(&mut game, &mut enter, &PLACES, &menu);
        assert_eq!(session.applied(), [true, true], "Enter still confirms");
        let mut escape = Mouse::with(Input::Escape, (0, 0));
        escape.off = true;
        assert_eq!(
            session.frame(&mut game, &mut escape, &PLACES, &menu),
            Frame::Idle
        );
        assert_eq!(sounds(&session), [Sound::Leave], "Esc still backs out");
    }

    #[test]
    fn a_key_press_and_the_pointer_in_one_frame_go_in_the_settings_screens_order() {
        let menu = two_options();
        let mut game = Game::new();
        let mut session = opened(&mut game, &menu);
        game.input(DOWN);
        session.frame(&mut game, &mut Mouse::to(on_row(1)), &PLACES, &menu);
        assert_eq!(
            session.list().unwrap().cursor,
            2,
            "the pointer's row, then down"
        );
        assert_eq!(sounds(&session), [Sound::Move], "one move sound");
        game.input(RIGHT);
        let mut back = Mouse::with(Input::Escape, (0, 0));
        assert_eq!(
            session.frame(&mut game, &mut back, &PLACES, &menu),
            Frame::Draw
        );
        assert_eq!(
            back.calls, 4,
            "hover and Enter's state asked; a key's own action wins"
        );
        assert_eq!(sounds(&session), [], "right on Back does nothing");
    }

    #[test]
    fn the_pointer_is_asked_only_while_an_open_list_takes_input() {
        let menu = two_options();
        let mut game = Game::new();
        game.set(200);
        let mut mouse = Mouse::click(on_row(0));
        mouse.moved = Some(on_row(0));
        let mut session = Session::new(&menu);
        session.frame(&mut game, &mut mouse, &PLACES, &menu);
        assert_eq!(mouse.calls, 0, "no list");
        game.set(menu.open);
        assert_eq!(
            session.frame(&mut game, &mut mouse, &PLACES, &menu),
            Frame::Draw
        );
        assert_eq!(mouse.calls, 0, "the opening frame only draws");
        game.bytes[PLACES.gate] = 1;
        session.frame(&mut game, &mut mouse, &PLACES, &menu);
        assert_eq!(mouse.calls, 0, "a closed gate");
        game.unreadable = Some(PLACES.input);
        game.bytes[PLACES.gate] = 2;
        session.frame(&mut game, &mut mouse, &PLACES, &menu);
        assert_eq!(mouse.calls, 0, "unreadable input");
        game.unreadable = None;
        assert_eq!(session.applied(), [false, true]);
        game.unwritable = Some(450);
        let mut back = Mouse::with(Input::Escape, (0, 0));
        assert_eq!(
            session.frame(&mut game, &mut back, &PLACES, &menu),
            Frame::Unwritten
        );
        let mut late = Mouse::click(on_row(0));
        late.moved = Some(on_row(0));
        assert_eq!(
            session.frame(&mut game, &mut late, &PLACES, &menu),
            Frame::Idle
        );
        assert_eq!(late.calls, 0, "a closing list takes no click");
        assert_eq!(session.applied(), [false, true]);
        game.unwritable = None;
        assert_eq!(
            session.frame(&mut game, &mut late, &PLACES, &menu),
            Frame::Idle
        );
        assert_eq!(late.calls, 0);
        assert!(session.list().is_none());
    }

    #[test]
    fn one_enter_press_acts_once_however_often_the_game_reports_it() {
        let menu = two_options();
        let mut game = Game::new();
        game.set(200);
        game.set(menu.open);
        let mut session = Session::new(&menu);
        let frame = |session: &mut Session, game: &mut Game, input: Option<Input>| {
            let mut mouse = Mouse {
                input,
                ..Mouse::default()
            };
            session.frame(game, &mut mouse, &PLACES, &menu);
            session.applied().to_vec()
        };
        frame(&mut session, &mut game, Some(Input::EnterHeld));
        assert_eq!(
            frame(&mut session, &mut game, Some(Input::Enter)),
            [false, true],
            "the press that opened the list acts only there"
        );
        frame(&mut session, &mut game, None);
        assert_eq!(
            frame(&mut session, &mut game, Some(Input::Enter)),
            [true, true]
        );
        assert_eq!(sounds(&session), [Sound::Change]);
        assert_eq!(
            frame(&mut session, &mut game, Some(Input::Enter)),
            [true, true],
            "reported again while still down: not a second press"
        );
        assert_eq!(sounds(&session), []);
        assert_eq!(
            frame(&mut session, &mut game, Some(Input::EnterHeld)),
            [true, true]
        );
        frame(&mut session, &mut game, None);
        assert_eq!(
            frame(&mut session, &mut game, Some(Input::Enter)),
            [false, true],
            "the next press acts"
        );
        frame(&mut session, &mut game, None);
        session.frame(&mut game, &mut Mouse::click(on_row(0)), &PLACES, &menu);
        session.frame(&mut game, &mut Mouse::click(on_row(0)), &PLACES, &menu);
        assert_eq!(session.applied(), [false, true], "clicks are not held back");
    }

    #[test]
    fn a_frame_that_does_not_read_enter_neither_spends_nor_rearms_it() {
        let menu = two_options();
        let mut game = Game::new();
        let mut session = opened(&mut game, &menu);
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        let enter = |session: &mut Session, game: &mut Game, input| {
            let mut mouse = Mouse::with(input, (0, 0));
            session.frame(game, &mut mouse, &PLACES, &menu);
            session.applied().to_vec()
        };
        assert_eq!(enter(&mut session, &mut game, Input::Enter), [true, true]);
        game.bytes[PLACES.gate] = 1;
        assert_eq!(
            enter(&mut session, &mut game, Input::EnterHeld),
            [true, true]
        );
        game.bytes[PLACES.gate] = 2;
        assert_eq!(
            enter(&mut session, &mut game, Input::Enter),
            [true, true],
            "the same press reported again after a closed-gate frame"
        );
        assert_eq!(sounds(&session), []);
    }

    #[test]
    fn a_first_report_before_enter_shows_down_still_spends_the_press() {
        let menu = two_options();
        let mut game = Game::new();
        let mut session = opened(&mut game, &menu);
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        let enter = |session: &mut Session, game: &mut Game, input| {
            let mut mouse = Mouse::with(input, (0, 0));
            session.frame(game, &mut mouse, &PLACES, &menu);
            session.applied().to_vec()
        };
        assert_eq!(
            enter(&mut session, &mut game, Input::EnterEarly),
            [true, true]
        );
        assert_eq!(
            enter(&mut session, &mut game, Input::Enter),
            [true, true],
            "the second report, Enter now down, is the same press"
        );
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        assert_eq!(
            enter(&mut session, &mut game, Input::EnterEarly),
            [false, true],
            "after Enter was seen up the next press acts"
        );
    }

    #[test]
    fn a_press_armed_before_a_closed_gate_frame_acts_once_after_it() {
        let menu = two_options();
        let mut game = Game::new();
        let mut session = opened(&mut game, &menu);
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        game.bytes[PLACES.gate] = 1;
        let mut closed = Mouse::default();
        session.frame(&mut game, &mut closed, &PLACES, &menu);
        assert_eq!(closed.calls, 0, "a closed-gate frame asks no helper");
        game.bytes[PLACES.gate] = 2;
        let enter = |session: &mut Session, game: &mut Game, input| {
            let mut mouse = Mouse::with(input, (0, 0));
            session.frame(game, &mut mouse, &PLACES, &menu);
            session.applied().to_vec()
        };
        assert_eq!(enter(&mut session, &mut game, Input::Enter), [true, true]);
        assert_eq!(sounds(&session), [Sound::Change]);
        assert_eq!(
            enter(&mut session, &mut game, Input::Enter),
            [true, true],
            "its second report is still the same press"
        );
        assert_eq!(sounds(&session), []);
    }

    #[test]
    fn enter_up_on_a_closed_gate_frame_does_not_rearm_the_press() {
        let menu = two_options();
        let mut game = Game::new();
        let mut session = opened(&mut game, &menu);
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        let enter = |session: &mut Session, game: &mut Game, input| {
            let mut mouse = Mouse::with(input, (0, 0));
            session.frame(game, &mut mouse, &PLACES, &menu);
            session.applied().to_vec()
        };
        assert_eq!(enter(&mut session, &mut game, Input::Enter), [true, true]);
        game.bytes[PLACES.gate] = 1;
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        game.bytes[PLACES.gate] = 2;
        assert_eq!(
            enter(&mut session, &mut game, Input::Enter),
            [true, true],
            "Enter up was not seen while the gate was closed"
        );
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        assert_eq!(enter(&mut session, &mut game, Input::Enter), [false, true]);
    }

    #[test]
    fn an_unreadable_key_state_neither_rearms_nor_blocks_the_spent_rule() {
        let menu = two_options();
        let mut game = Game::new();
        let mut session = opened(&mut game, &menu);
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        let unread = |session: &mut Session, game: &mut Game, input| {
            let mut mouse = Mouse {
                input,
                unread: true,
                ..Mouse::default()
            };
            session.frame(game, &mut mouse, &PLACES, &menu);
            session.applied().to_vec()
        };
        assert_eq!(
            unread(&mut session, &mut game, Some(Input::Enter)),
            [true, true],
            "armed by an earlier frame that saw Enter up"
        );
        assert_eq!(unread(&mut session, &mut game, None), [true, true]);
        assert_eq!(
            unread(&mut session, &mut game, Some(Input::Enter)),
            [true, true],
            "no frame saw Enter up since the confirm"
        );
        assert_eq!(sounds(&session), []);
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        assert_eq!(
            unread(&mut session, &mut game, Some(Input::Enter)),
            [false, true]
        );
    }

    #[test]
    fn a_hover_and_a_direction_that_cancel_out_are_silent() {
        let menu = parse(FILE).unwrap();
        assert_eq!(menu.options.len(), 1);
        let mut game = Game::new();
        game.set(menu.open);
        let mut session = Session::new(&menu);
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        game.input(DOWN);
        session.frame(&mut game, &mut Mouse::to(on_row(1)), &PLACES, &menu);
        assert_eq!(
            session.list().unwrap().cursor,
            0,
            "Back, then down wraps to the option"
        );
        assert_eq!(sounds(&session), [], "the cursor did not change");
        game.input(DOWN);
        session.frame(&mut game, &mut Mouse::default(), &PLACES, &menu);
        assert_eq!(
            sounds(&session),
            [Sound::Move],
            "a direction alone still sounds"
        );
    }
}
