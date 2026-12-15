# Disgaea PC Mods

**Geo Speed** and **Walk Speed** for the Steam release of Disgaea PC.
Set Geo Panel effects and battle movement independently to **1x**, **2x**
or **4x**. Walk Speed also offers **Teleport** after **4x**. It skips the
walk animation for moves the unit can already make. The same gaps still
block movement, and encounters can interrupt the move.

- **The same show, faster.** The flashes, camera moves, damage numbers and
  sounds of a Geo sequence all run at the speed you pick. Its long sounds
  are shortened to fit, each at its own pitch.
- **Set inside the game.** The **Mods** list on the title screen switches
  each mod on and off. Enabled mods appear on page 1 of **Settings**.
- **The game's files stay as they are.** Nothing on disk is patched, and
  achievements are left alone.

## What you need

- Windows 11, 64-bit.
- Disgaea PC from Steam, with its original files. The launcher checks
  `dis1_st.exe` and `SUBDATA.DAT` and stops if either has been changed;
  Steam's file verification puts the originals back.

This release cannot be used beside a mod that replaces `SUBDATA.DAT` or
brings its own `XINPUT9_1_0.dll`.

## Install

1. Start the game once from Steam, then close it. Its first start installs
   two things the game needs; answer **Yes** if Windows asks.
2. Download the zip from
   [Releases](https://github.com/ModBarrage/disgaea-pc-mods/releases) and
   unpack it.
3. Open the game folder, the one that holds `dis1_st.exe`. If an
   `XINPUT9_1_0.dll` is already there and is not from an earlier version of
   this release, it belongs to another mod: remove that mod first.
4. Copy `disgaea-pc-mods.exe`, `XINPUT9_1_0.dll` and the `mods` folder into
   the game folder.

Upgrading from 0.10? Close the game and launcher, replace both programs
and merge the new `mods` folder into the old one. Keep your settings files.

There is no installer. Nothing asks for administrator rights or writes to
the registry.

## Play

1. Start `disgaea-pc-mods.exe` and press **Play**. Use it every time: started
   from Steam, the game runs without the mods.

   The first time, Windows may show **Windows protected your PC**, because
   the launcher is not signed: choose **More info**, then **Run anyway**.
2. **Both mods start off on a fresh install.** In the launcher, **Advanced** shows both
   choices. In the game, choose **Start**, then **Mods**, to switch
   **Geo speed** or **Walk speed** on and off.
3. Open **Settings** from the title or Camp. The enabled speed rows sit
   above **Next Page**, with Geo Speed first when both are on. Each
   starts at 2x. Left steps down, right or confirm steps up, and the
   values wrap. Step right from **4x** on **Walk Speed** for **Teleport**.
   The game remembers each speed.

To play the plain game, untick **Mod Menu** in the launcher before Play.

## Remove

Close the game, then delete from the game folder:

- `disgaea-pc-mods.exe`, `XINPUT9_1_0.dll` and `disgaea1-pc-input.log`;
- in `mods`: the `geo-speed` and `walk-speed` folders, `loader.json`,
  `loader-options.txt`, `geo-speed.txt` and `walk-speed.txt`. Remove
  `mods` itself if it is empty.

Then delete `%LOCALAPPDATA%\Disgaea PC Mods`. The game runs as it did before.

## If something goes wrong

The launcher says what stopped it in a message. Its log is
`%LOCALAPPDATA%\Disgaea PC Mods\launcher.log`; the mod's is
`disgaea1-pc-input.log` in the game folder. Please include both when you
[open an issue](https://github.com/ModBarrage/disgaea-pc-mods/issues).

## What it does on your PC

- **The launcher** checks the game's files, saves your choices, and starts
  the game. It writes only to the game's `mods` folder and to
  `%LOCALAPPDATA%\Disgaea PC Mods`.
- **The mod** is `XINPUT9_1_0.dll`. The game loads it in place of Windows'
  controller library; it passes controller input on to the real one and
  changes the game's code in memory while the game runs. It keeps its log
  and your settings in the game folder.
- Neither program has any network code.

All of the source is here, and the release is built from it by one script.
[VERIFY.md](VERIFY.md) lists every file each program reads and writes, the
checks you can run yourself, and how to build the same files.

## Tested

On Windows 11 with an isolated copy of the Steam game. Before Teleport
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

## Versions

Launcher 0.11.0 (`disgaea-pc-mods.exe`), Mod Menu 0.11.0 (`XINPUT9_1_0.dll`),
Geo Speed 0.10.0 and Walk Speed 0.10.0 ship together in one zip.

## Licence

MIT; see [LICENSE](LICENSE).
