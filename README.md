# Disgaea PC Mods

Four optional battle mods for the Steam release of Disgaea PC.

| Mod | What it does |
| --- | --- |
| **Skip This Skill** | Press Confirm when **Skip** appears to finish just the current attack or skill. The screen fades through black. The next animation plays normally. |
| **Enemy Turn Speed** | Choose **1x**, **2x** or **4x** for the whole enemy turn, including counterattacks. Normal timing returns when you get control back. |
| **Walk Speed** | Choose **1x**, **2x**, **4x** or **Teleport** for battle movement. Teleport follows a legal route and keeps movement limits and encounter checks. |
| **Geo Speed** | Choose **1x**, **2x** or **4x** for Geo Panel effects. Long sounds are shortened to fit at their original pitch. |

During an enemy turn, the faster applicable speed wins. For example, 2x
enemy turns with 4x walking give 4x movement. Teleport remains instant.
The mods leave the original game files and Steam achievements alone.

## What you need

- Windows 11, 64-bit.
- Disgaea PC from Steam, with its original files. Setup and the launcher
  check `dis1_st.exe` and `SUBDATA.DAT` and stop if either has been changed;
  Steam's file verification puts the originals back.

This release cannot be used beside a mod that replaces `SUBDATA.DAT` or
brings its own `XINPUT9_1_0.dll`.

## Install

1. Start the game once from Steam, then close it. Its first start installs
   two things the game needs; answer **Yes** if Windows asks.
2. Download `disgaea-pc-mods-setup.exe` from
   [Releases](https://github.com/ModBarrage/disgaea-pc-mods/releases) and
   run it. Setup is not signed, so Windows may show **Windows protected your
   PC**: choose **More info**, then **Run anyway**.
3. Setup finds the game in Steam and shows its folder. Choose **Browse** if
   the game is somewhere else, then press **Install**.

Setup checks the game folder first. If something is wrong, it says what to do
and changes nothing. It adds a **Disgaea PC Mods** shortcut on the desktop and
in the Start menu.

Upgrading from 0.10, 0.11 or 0.12? Close the game and launcher, run Setup and
choose **Update or repair**. Your settings are kept.

Setup does not ask for administrator rights, has no code that writes the
registry and has no network code. Its log is
`%LOCALAPPDATA%\Disgaea PC Mods\setup.log`.

### Without Setup

1. Start the game once from Steam, then close it, as in step 1 above.
2. Download the zip from Releases and unpack it.
3. Open the game folder, the one that holds `dis1_st.exe`. If an
   `XINPUT9_1_0.dll` is already there and is not from an earlier version of
   this release, it belongs to another mod: remove that mod first.
4. Copy `disgaea-pc-mods.exe`, `XINPUT9_1_0.dll` and the `mods` folder into
   the game folder.

To upgrade by hand, close the game and launcher, replace both programs and
merge the new `mods` folder into the old one. Keep your settings files.

## Play

1. Start the **Disgaea PC Mods** shortcut, or `disgaea-pc-mods.exe` in the
   game folder, and press **Play**. Use it every time: started from Steam,
   the game runs without the mods.

   The first time, Windows may show **Windows protected your PC**, because
   the launcher is not signed: choose **More info**, then **Run anyway**.
2. **All four mods start off on a fresh install.** Turn on the ones you
   want in **Advanced** in the launcher or **Start → Mods** in the game.
3. Open **Settings** from the title or Camp. The enabled speed rows sit
   above **Next Page**. Each
   starts at 2x. Left steps down, right or confirm steps up, and the
   values wrap. Step right from **4x** on **Walk Speed** for **Teleport**.
   The game remembers each speed.
4. For **Skip This Skill**, leave battle effects on. Release Confirm after
   starting an action, then tap **K**, **Enter** or the controller button
   you use to advance dialogue when **Skip** appears. Holding the button
   through the next action will let that animation play. Skip has no
   speed setting.

To play the plain game, untick **Mod Menu** in the launcher before Play.

## Remove

Close the game, run Setup, choose the game folder and press **Remove**. It
removes exactly the files below, and the two shortcuts if they open this copy.
If a file cannot be removed, Setup says so and keeps the launcher, so you can
close what holds the file and press **Remove** again.

Without Setup, close the game, then delete from the game folder:

- `disgaea-pc-mods.exe`, `XINPUT9_1_0.dll`, `disgaea-pc-mods-LICENSE.txt`
  and `disgaea1-pc-input.log`;
- in `mods`, the `geo-speed`, `walk-speed`, `skip-skill` and `enemy-speed`
  folders, `loader.json`, `loader-options.txt`, `geo-speed.txt`,
  `walk-speed.txt` and `enemy-speed.txt`. Remove
  `mods` itself if it is empty;
- `disgaea-pc-mods.exe`, `XINPUT9_1_0.dll`, `disgaea-pc-mods-LICENSE.txt`
  or a pack's `mod.json` with `.setup-new` or `.setup-old` added to its name
  (`XINPUT9_1_0.dll.setup-old`, for example). Setup leaves these only if it
  was stopped part way.

Then delete `%LOCALAPPDATA%\Disgaea PC Mods`. The game runs as it did before.

## If something goes wrong

The launcher says what stopped it in a message. Its log is
`%LOCALAPPDATA%\Disgaea PC Mods\launcher.log`; the mod's is
`disgaea1-pc-input.log` in the game folder. Please include both when you
[open an issue](https://github.com/ModBarrage/disgaea-pc-mods/issues).

## What it does on your PC

- **Setup** checks the game's files and puts the release's files in the
  game folder, or removes them. It writes only to the game folder, to
  `%LOCALAPPDATA%\Disgaea PC Mods` and to its two shortcuts.
- **The launcher** checks the game's files, saves your choices, and starts
  the game. It writes only to the game's `mods` folder and to
  `%LOCALAPPDATA%\Disgaea PC Mods`.
- **The mod** is `XINPUT9_1_0.dll`. The game loads it in place of Windows'
  controller library; it passes controller input on to the real one and
  changes the game's code in memory while the game runs. It keeps its log
  and your settings in the game folder.
- None of the three programs has any network code.

All of the source is here, and the release is built from it by one script.
[VERIFY.md](VERIFY.md) lists every file each program reads and writes, the
checks you can run yourself, and how to build the same files.

## Tested

On an isolated Windows 11 copy, a development build ran Blazing Knuckle
in 7.36 seconds and finished it in 2.56 seconds with Skip. Both runs
spent 15 SP and awarded 9 EXP. With Walk Speed and Geo Speed at 1x,
one enemy turn took 11.34, 5.35 and 2.82 seconds at 1x, 2x and 4x.
Times vary with the action, when you press Skip and your PC.

In testing, some recordings had brief audio gaps under heavy CPU load,
including with all four mods off. The source of those gaps is unknown.

Before Teleport
was added, the combined package was installed, scanned with Defender,
launched with both options off and on, and removed with the stock files
restored. Development builds exercised
both Settings layouts, the four mod selections and fresh-launch persistence.
On the same eight-tile battle path, Walk Speed took 119, 60 and 30 frames
of movement at 1x, 2x and 4x and reached the same tile facing the same way.
The playtests also covered slopes, jumps, flight, Hyperdrive, undo, Item
World movement and the tutorial's scripted waits. The separate movement
caller in mode 5 ran on a prepared board. Earlier Geo Speed tests measured
the same chain and its sounds frame by frame at all three speeds.

The tested battle refused Move while a unit was carrying another.
Physical controllers, the original Steam installation, non-English game
text, exclusive full screen, a standard Windows account, display scaling
above 100% and Smart App Control remain untested for this combined ZIP.
On a separate four-tile path in a development build, Teleport took one
movement frame and matched the destination and facing at 4x. Encounter
interruptions with Teleport were tested in a model only.

Setup was tested on Windows 11 at 100% display scaling, on a copy of the
game: install, update with settings and another pack present, each of its
checks, a forced failure that put every file back, and Remove back to the
original files.

## Versions

Setup 0.1.0 installs launcher and Mod Menu 0.12.0 with Geo Speed and Walk
Speed 0.10.0, Skip This Skill 0.1.0 and Enemy Turn Speed 0.1.0.

## Licence

MIT; see [LICENSE](LICENSE).
