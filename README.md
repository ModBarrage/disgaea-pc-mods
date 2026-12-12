# Disgaea PC Mods

**Geo Speed** for the Steam release of Disgaea PC: Geo Panel chains, the
Clear-All explosion and the Bonus Gauge fill play at **1x**, **2x** or
**4x**.

- **The same show, faster.** The flashes, camera moves, damage numbers and
  sounds of a Geo sequence all run at the speed you pick. Its long sounds
  are shortened to fit, each at its own pitch.
- **Set inside the game.** The speed is a row in the game's Settings screen,
  and a **Mods** list on the title screen switches the mod on and off.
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

There is no installer. Nothing asks for administrator rights or writes to
the registry.

## Play

1. Start `disgaea-pc-mods.exe` and press **Play**. Use it every time: started
   from Steam, the game runs without the mods.

   The first time, Windows may show **Windows protected your PC**, because
   the launcher is not signed: choose **More info**, then **Run anyway**.
2. **Geo speed starts off.** On the title screen choose **Start**, then
   **Mods**, and switch **Geo speed** to ON.
3. Open the game's **Settings**. **Geo Speed** is on page 1, set to 2x; left
   and right change it.

To play the plain game, untick **Mod Menu** in the launcher before Play.

## Remove

Close the game, then delete from the game folder:

- `disgaea-pc-mods.exe`, `XINPUT9_1_0.dll` and `disgaea1-pc-input.log`;
- in `mods`: the `geo-speed` folder, `loader.json`, `loader-options.txt` and
  `geo-speed.txt`, then `mods` itself if it is empty.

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

On Windows 11 with the Steam release. Automated playtests of the release zip
cover install, the launcher, Play, the Mods list and removal; the launcher,
Play and the Mods list were also played by hand. Geo Speed in battle was
measured frame by frame at 1x, 2x and 4x with development builds that
scripts can drive.

Not tried: the game's text in a language other than English, exclusive full
screen, a standard (non-administrator) Windows account, display scaling
above 100%, and a PC with Smart App Control switched on, which blocks
unsigned programs Windows does not yet know.

## Versions

Launcher 0.10 (`disgaea-pc-mods.exe`), Mod Menu 0.10 (`XINPUT9_1_0.dll`) and
Geo Speed 0.10 (`mods\geo-speed\mod.json`) ship together in one zip.

## Licence

MIT; see [LICENSE](LICENSE).
