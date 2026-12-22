//! Every sentence and label the player can see, in one place (SPEC `wording`).

/// The window's title.
pub const TITLE: &str = "Disgaea PC Mods Setup";

/// The ready page's heading for a folder without an install.
pub const HEADING_NEW: &str = "Install Disgaea PC Mods";
/// The ready page's heading for a folder that holds an install.
pub const HEADING_INSTALLED: &str = "Disgaea PC Mods is installed in this game folder";
/// The line under the heading, for a folder without an install.
pub const INTRO_NEW: &str =
    "Setup adds the Disgaea PC Mods launcher and the five mods to your Steam copy of Disgaea PC.";
/// The line under the heading, for a folder that holds an install.
pub const INTRO_INSTALLED: &str = "Update or repair puts this version in place and keeps your settings. Remove takes the mods out of the game folder.";
/// The folder field's label.
pub const FOLDER: &str = "Game folder";
/// The Browse button.
pub const BROWSE: &str = "Browse…";
/// The folder dialog's title.
pub const BROWSE_TITLE: &str = "Choose the Disgaea PC game folder";
/// The two shortcut boxes.
pub const DESKTOP: &str = "Create a desktop shortcut";
/// See [`DESKTOP`].
pub const START_MENU: &str = "Create a Start menu shortcut";
/// The buttons.
pub const INSTALL: &str = "Install";
/// See [`INSTALL`].
pub const UPDATE: &str = "Update or repair";
/// See [`INSTALL`].
pub const REMOVE: &str = "Remove";
/// See [`INSTALL`].
pub const CANCEL: &str = "Cancel";
/// See [`INSTALL`].
pub const FINISH: &str = "Finish";
/// See [`INSTALL`].
pub const CLOSE: &str = "Close";

/// No Steam copy was found.
pub const NOT_FOUND: &str =
    "Disgaea PC was not found in Steam. Choose the folder that holds dis1_st.exe.";
/// Check 1: the folder holds no `dis1_st.exe`.
pub const NO_GAME: &str =
    "This folder does not hold dis1_st.exe. Choose the folder that holds dis1_st.exe.";
/// Check 2: `dis1_st.exe` or `SUBDATA.DAT` is not the stock file.
pub const NOT_STOCK: &str = "Some of the game's files have been changed, and these mods need the originals. Steam's \"Verify integrity of game files\" puts them back. Then try again.";
/// Check 3: the game or the launcher is running.
pub const RUNNING: &str = "Disgaea PC or Disgaea PC Mods is running. Close it, then try again.";
/// Check 4: another mod's `XINPUT9_1_0.dll`.
pub const OTHER_DLL: &str = "Another mod is installed in this folder: its XINPUT9_1_0.dll is not from Disgaea PC Mods. Remove that mod first, then try again.";
/// Check 5: the folder cannot be written.
pub const UNWRITABLE: &str =
    "Windows did not let Setup change this folder. Choose a game folder your account can change.";
/// The embedded files are missing or do not match their hashes.
pub const DAMAGED: &str = "This copy of Setup is damaged. Download it again.";
/// Remove on a folder without an install.
pub const NOT_INSTALLED: &str = "Disgaea PC Mods is not installed in this folder.";
/// A file of the folder could not be read; [`windows_said`] follows.
pub const READ_FAILED: &str = "Setup could not read the game folder.";

/// The progress page.
pub const INSTALLING: &str = "Installing Disgaea PC Mods…";
/// See [`INSTALLING`].
pub const REMOVING: &str = "Removing Disgaea PC Mods…";

/// The last page after an install or update.
pub const INSTALLED: &str = "Disgaea PC Mods is installed.";
/// First on the last page when the game's own first start has not run on this PC.
pub const FIRST_START: &str = "Start Disgaea PC once from Steam, then close it. Its first start installs two things the game needs.";
/// How to start the game, with a shortcut made.
pub const USE_SHORTCUT: &str = "Start the game from the Disgaea PC Mods shortcut every time. Started from Steam, it runs without the mods.";
/// How to start the game, without a shortcut.
pub const USE_PROGRAM: &str = "Start the game with disgaea-pc-mods.exe in the game folder every time. Started from Steam, it runs without the mods.";
/// After a first install.
pub const MODS_OFF: &str = "All five mods start off. Turn them on under Advanced.";
/// After an update.
pub const SETTINGS_KEPT: &str = "Your settings were kept. Turn mods on or off under Advanced.";
/// A same-named desktop shortcut that opens something else.
pub const DESKTOP_KEPT: &str = "A desktop shortcut named Disgaea PC Mods already opens something else, so Setup left it as it is.";
/// A same-named Start menu shortcut that opens something else.
pub const START_MENU_KEPT: &str = "A Start menu shortcut named Disgaea PC Mods already opens something else, so Setup left it as it is.";
/// The desktop shortcut could not be written; [`windows_said`] follows.
pub const DESKTOP_FAILED: &str = "Setup could not create the desktop shortcut.";
/// The Start menu shortcut could not be written; [`windows_said`] follows.
pub const START_MENU_FAILED: &str = "Setup could not create the Start menu shortcut.";
/// The last page's box.
pub const START_NOW: &str = "Start Disgaea PC Mods now";
/// Finish could not start the launcher.
pub const START_FAILED: &str =
    "Disgaea PC Mods could not be started. Start it from its shortcut or the game folder.";

/// The last page after a failed install.
pub const NOT_DONE: &str = "Disgaea PC Mods was not installed.";
/// The last page after a failed update or repair.
pub const NOT_UPDATED: &str = "Disgaea PC Mods was not updated.";
/// The game folder is as it was.
pub const UNDONE: &str =
    "Setup put back every file it had changed, so the game folder is as it was.";
/// A written file read back different.
pub const MISMATCH: &str = "A file Setup wrote did not read back as written.";
/// The game folder is not as it was.
pub const NOT_UNDONE: &str = "Setup could not put back every file it had changed. Close the game, run Setup again and choose Update or repair.";

/// The last page after Remove.
pub const REMOVED: &str = "Disgaea PC Mods is removed.";
/// See [`REMOVED`].
pub const AS_BEFORE: &str = "The game runs as it did before.";
/// Remove left some files.
pub const NOT_REMOVED: &str = "Some files could not be removed.";
/// See [`NOT_REMOVED`].
pub const REMOVE_AGAIN: &str =
    "Close Disgaea PC and any program using its folder, then run Setup again and choose Remove.";

/// The one error box, when the window itself cannot open; [`windows_said`] follows.
pub const NO_WINDOW: &str = "Setup could not open its window.";

/// The shortcuts' description, shown when the pointer rests on one.
pub const SHORTCUT_DESCRIPTION: &str = "Start Disgaea PC with mods";

/// The longest reason a sentence shows; a longer one is cut at a word, with "…" (the log keeps
/// it whole).
pub const MAX_REASON: usize = 120;

/// What Windows said, for a failure line: `Windows said: <reason>.`, the reason cut to
/// [`MAX_REASON`] characters; [`NO_REASON`] when Windows gave no words.
#[must_use]
pub fn windows_said(reason: &str) -> String {
    let reason = reason.trim();
    if reason.is_empty() {
        return NO_REASON.to_owned();
    }
    if reason.chars().count() <= MAX_REASON {
        return format!("Windows said: {reason}.");
    }
    let cut: String = reason.chars().take(MAX_REASON).collect();
    let cut = cut.rfind(' ').map_or(cut.as_str(), |at| &cut[..at]);
    format!(
        "Windows said: {}…",
        cut.trim_end_matches([',', ';', ':', '.'])
    )
}

/// A failure Windows gave no words for.
pub const NO_REASON: &str = "Windows did not say why.";

/// A file has the name of a folder Setup adds.
#[must_use]
pub fn not_a_folder(name: &str) -> String {
    format!(
        "Setup needs to add a folder named {name}, and a file in the game folder already has that name. Move that file out of the game folder, then try again."
    )
}

/// The folder dialog could not open; [`windows_said`] follows.
pub const BROWSE_FAILED: &str =
    "The folder chooser could not open. Type the game folder in the field instead.";

/// A reason of [`MAX_REASON`] characters: the longest any sentence shows.
#[must_use]
pub fn longest_reason() -> String {
    let words = "The process cannot access the file because another process has locked a portion of the file";
    let mut reason = String::new();
    while reason.chars().count() < MAX_REASON {
        if !reason.is_empty() {
            reason.push(' ');
        }
        reason.push_str(words);
    }
    reason.chars().take(MAX_REASON).collect()
}
