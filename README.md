# Disgaea PC – Ultimate Mod Pack

[**Download Setup**](https://github.com/ModBarrage/disgaea-pc-mods/releases/latest/download/disgaea-pc-mods-setup.exe) · [ZIP, release notes and checksums](https://github.com/ModBarrage/disgaea-pc-mods/releases/latest)

Five optional mods for **Disgaea PC on Steam, Windows 11 (64-bit)**.
Linux and Steam Deck are unsupported.
Steam achievements stay enabled. The mods run offline and change the game
in memory, leaving the original files intact.

| Mod | What it does |
| --- | --- |
| **Skip cutscenes** | Skip the rest of a story sequence. Choices and save prompts wait for you. |
| **Skip This Skill** | Skip one attack or skill animation. The next plays normally. |
| **Enemy Turn Speed** | Speed up the entire enemy turn, including counters. |
| **Walk Speed** | Move faster or teleport along a legal route. Movement limits and encounters still apply. |
| **Geo Speed** | Speed up Geo Panel effects and shorten sounds without changing pitch. Press once to skip a whole Geo chain. |

## Install

1. Run the game once through Steam, then close the game and launcher.
   Remove any other mod that supplies `XINPUT9_1_0.dll` or changes `SUBDATA.DAT`.
2. Run `disgaea-pc-mods-setup.exe`. Check the game folder or choose **Browse**.
3. Choose **Install**. Upgrading from 0.10–0.13? Choose **Update or repair** to keep your settings.

Setup and the launcher are unsigned. If Windows warns you, [verify the download](VERIFY.md#checks-you-can-repeat)
before choosing **More info → Run anyway**.

<details>
<summary>Install or update from the ZIP</summary>

Complete step 1, then extract the release ZIP. Copy `disgaea-pc-mods.exe`,
`XINPUT9_1_0.dll` and the `mods` folder beside `dis1_st.exe`. To update,
replace both binaries and merge the folders. Keep your settings files.

</details>

## Play

1. Open **Disgaea PC Mods** or `disgaea-pc-mods.exe` each time.
   For the plain game, start from Steam or uncheck **Mod Menu**.
2. **All mods start off.** Enable your choices under **Advanced** and press
   **Play**, or use **Start → Mods** in the game.
3. Set speeds in **Settings** on the title screen or in Camp.
   Choose **1×**, **2×** (default) or **4×**. For **Teleport**, step right
   past **4×** on Walk Speed. Settings persist. The fastest active speed wins.

For **Skip cutscenes**, tap the button shown beside **Skip** (default **I**
on keyboard, **Y** or **Triangle** on controller). Confirm still advances
dialogue one page at a time. You can start skipping partway through a scene.
The screen fades to black while the story plays out, then returns for gameplay,
a decision or a save prompt. To skip again after a choice, wait for the prompt
and press again. This option starts off even when updating from 0.13.

For **Skip This Skill**, leave battle effects on. Release Confirm after
starting an action. When **Skip** appears, tap **K**, **Enter** or the
controller’s dialogue button. The screen fades through black as the action finishes.

With **Geo Speed** on, tap Confirm when **Skip** appears to skip the rest of
a Geo chain and its Bonus Gauge fill. This works at **1×**, **2×** and **4×**,
even with Skip This Skill off. If you skipped the skill that started the chain,
release Confirm and press it again for the chain.

## Remove

Close the game and launcher. Run Setup, select the game folder and choose
**Remove**. This deletes mod settings too. If files are in use, close the
program holding them and retry.

<details>
<summary>Manual removal and file list</summary>

Delete only these items from the game folder.

- `disgaea-pc-mods.exe`, `XINPUT9_1_0.dll`, `disgaea-pc-mods-LICENSE.txt` and `disgaea1-pc-input.log`.
- Inside `mods`, the `geo-speed`, `walk-speed`, `skip-skill`, `enemy-speed` and `skip-cutscene` folders,
  plus `loader.json`, `loader-options.txt`, `geo-speed.txt`, `walk-speed.txt` and `enemy-speed.txt`.
  Delete `mods` only if empty.
- Any `.setup-new` or `.setup-old` copies of the launcher, DLL, license or these packs’ `mod.json` files.

Delete `%LOCALAPPDATA%\Disgaea PC Mods` and any desktop or Start menu shortcuts to this copy.

</details>

## Help

If Setup or the launcher rejects the game files, verify them in Steam.
For [bug reports](https://github.com/ModBarrage/disgaea-pc-mods/issues), include the relevant logs.
Setup and the launcher write `setup.log` and `launcher.log` in
`%LOCALAPPDATA%\Disgaea PC Mods`. The mod writes `disgaea1-pc-input.log` in the game folder.

[File access and checks](VERIFY.md) · [Build from source](VERIFY.md#build-from-source) · [Test results and limits](VERIFY.md#test-results-and-limits) · [MIT license](LICENSE)
