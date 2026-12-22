# Verify Disgaea PC Mods

[Install and play](README.md) · [File access](#what-each-program-touches) · [Build](#build-from-source) · [Tests](#test-results-and-limits)

## Checks you can repeat

In PowerShell, run the command for your download in its folder.

```powershell
Get-FileHash .\disgaea-pc-mods-setup.exe
Get-FileHash .\disgaea-pc-mods-v0.14.0.zip
```

Compare the SHA-256 value with the one under **SHA-256** on the
[matching release](https://github.com/ModBarrage/disgaea-pc-mods/releases).
If it differs, stop. A match confirms identical bytes. It cannot establish safety.

To check the eight files inside the ZIP, run this from the extracted folder.

```powershell
Get-FileHash disgaea-pc-mods.exe, XINPUT9_1_0.dll, mods\geo-speed\mod.json, mods\walk-speed\mod.json, mods\skip-skill\mod.json, mods\enemy-speed\mod.json, mods\skip-cutscene\mod.json, disgaea-pc-mods-LICENSE.txt
```

To check game compatibility, run `Get-FileHash dis1_st.exe, SUBDATA.DAT` in
the game folder. Compare with `GAME_SHA256` and `SUBDATA_SHA256` in
[the launcher](crates/disgaea1-pc-launcher/src/lib.rs).

## What each program touches

All three run locally without network code. Setup and the launcher run
without elevation. Neither writes to the registry or patches game files.

### [Setup](crates/disgaea1-pc-installer/src)

- Finds Steam through `HKCU\Software\Valve\Steam` (`SteamPath`) and
  `HKLM\SOFTWARE\WOW6432Node\Valve\Steam` (`InstallPath`). Reads
  `steamapps\libraryfolders.vdf` and `steamapps\appmanifest_405900.acf`
  unless given a game folder.
- Checks for running game and launcher processes, tests write access with
  `disgaea-pc-mods-setup.check` and rejects another mod’s DLL. Checks for
  `OpenAL32.dll`, `msvcr120.dll` and `msvcp120.dll` in the game and Windows
  32-bit system folders to detect missing prerequisites.
- For installs and updates, verifies the original game hashes and writes
  the [eight embedded files](crates/disgaea1-pc-installer/src/release-paths.in).
  It checks each `.setup-new` file by SHA-256 and keeps `.setup-old` copies
  for rollback until all replacements succeed. These suffixes are reserved.
  Updates preserve settings and other packs.
- Appends to `%LOCALAPPDATA%\Disgaea PC Mods\setup.log`. Optional actions
  create desktop and Start menu shortcuts and launch the app on **Finish**.
- [Remove](README.md#remove) requires the game executable and launcher.
  The DLL can be missing and the game files can have changed. Setup removes
  only shortcuts pointing to this copy and deletes the launcher last so
  you can retry after a failure.

### [Launcher](crates/disgaea1-pc-launcher/src)

Checks both game hashes, reads tables from `SUBDATA.DAT` and requires valid
`mod.json` files for Geo Speed and Walk Speed even with Mod Menu off.
Skip This Skill, Enemy Turn Speed and Skip cutscenes need valid manifests if present.
An update from 0.13.0 preserves existing choices. Without a saved value for
`skip-cutscene/skip-cutscene`, the new option is off.

**Play** saves changed choices in `mods\loader.json` and `mods\loader-options.txt`
via temporary `.loader-new` files. **Cancel** saves nothing. The launcher
replaces `launcher.log` in `%LOCALAPPDATA%\Disgaea PC Mods`.

With Mod Menu on, it checks that the DLL is readable, writes modified tables
under `tables\` in that same local app folder and starts `dis1_st.exe`.
It reads `disgaea1-pc-input.log` and stops the game it started if the mod
refuses or fails to answer within 30 seconds.

### [Mod DLL](crates/disgaea1-pc-input-core/src/windows.rs)

The game loads `XINPUT9_1_0.dll` even on a Steam launch. It forwards controller
calls to Windows’ own XInput DLL. It checks the running build before changing
code in memory and checks the game executable before applying tables or speeds.
If a failed change cannot be undone, it closes the game.

The DLL reads the launcher’s tables and menu file. It groups movement steps,
runs extra enemy updates and briefly mutes effects during Skip. Skip cutscenes
looks up three functions of the game's loaded `OpenAL32.dll`, sets the
listener volume to zero during a skip and restores it, and runs extra story
updates without showing them. Geo Speed
checks six sounds against their hashes and shortens copies in memory on a
worker thread using the game’s decoder.

It replaces `disgaea1-pc-input.log` in the game folder. Under `mods` it saves
`loader-options.txt`, `geo-speed.txt`, `walk-speed.txt` and `enemy-speed.txt`
via temporary `.new` files.

## Build from source

For v0.14.0, clone the tagged source on Windows with Git, [rustup](https://rustup.rs/),
Visual Studio C++ tools and the Windows SDK installed. Run in PowerShell.

```powershell
git clone --branch v0.14.0 https://github.com/ModBarrage/disgaea-pc-mods.git
cd disgaea-pc-mods
powershell -ExecutionPolicy Bypass -File .\build-release.ps1
```

Compare all three printed hashes with the release. Rust 1.99.0 and both
MSVC targets come from [rust-toolchain.toml](rust-toolchain.toml).
[Cargo.lock](Cargo.lock) pins Arsenal. Cargo fetches it on first build.

The [script](build-release.ps1) checks tool versions and build overrides,
remaps local paths, scans for embedded build paths and builds with `--locked`.
[Cargo configuration](.cargo/config.toml) selects static CRT, Rust LLD,
`/Brepro` and `/DEBUG:NONE`. Local Cargo settings, other SDK versions or
different line endings may change hashes.

| Output under `target` | Release file |
| --- | --- |
| `x86_64-pc-windows-msvc\release\disgaea-pc-mods-setup.exe` | Setup |
| `x86_64-pc-windows-msvc\release\disgaea-pc-mods.exe` | Launcher |
| `i686-pc-windows-msvc\release\disgaea1_pc_input.dll` | `XINPUT9_1_0.dll` |

Setup embeds the launcher, DLL, five pack manifests and renamed license
from `build-release\payload` under the target folder. A plain Cargo build
without `DISGAEA_PC_MODS_PAYLOAD` produces an empty installer.

### Inspect imports and source

In a Visual Studio command prompt, run each command where its file lives.

```text
dumpbin /IMPORTS disgaea-pc-mods-setup.exe
dumpbin /IMPORTS disgaea-pc-mods.exe
dumpbin /IMPORTS XINPUT9_1_0.dll
```

Check for network or dynamic CRT imports (`VCRUNTIME140.dll`, `api-ms-win-crt*`).
The release mod also has no `USER32.dll` or `WINMM.dll` imports.
Import tables miss runtime loads such as the system XInput DLL.

In the clone, inspect the Windows declarations, runtime lookups and standard
library calls. Review matches in context, including tests.

```text
git grep -n -F "link(name" -- crates
git grep -n -e "GetProcAddress" -e "std::net" -e "process::Command" -- crates
cargo test --locked --workspace
```

The installer and launcher tests use simulated file systems. For a live
check, compare the game folder, local app folder and shortcuts before and
after install, update and removal on a disposable copy.

## Test results and limits

Setup 0.1.0 installs launcher and Mod Menu 0.14.0, Geo Speed 0.11.0,
Walk Speed 0.10.0, Skip This Skill, Enemy Turn Speed and Skip cutscenes 0.1.0.

- In tests of Skip cutscenes on a copy of the game, the opening stayed black
  for about 0.4 seconds. Turning its pages by hand took about two minutes.
  Presses in the middle of spoken lines cut the voice cleanly. After battles
  won on three stages, skipping the story that follows gave the same rewards,
  party and progress as watching it, and play resumed at the same spot in
  the castle. A skip that reached a dialogue choice stopped there without
  answering it. Tests did not cover events in the middle of a battle, stories
  from chapter 7 on, endings, credits or long sessions.
- In development builds, skipping a Geo chain at 1×, 2× and 4× left the
  same board and unit states as watching it play out. A 1× cascade took
  about 54 seconds normally and 4 seconds with an early skip. Tests did
  not cover every enemy-turn interaction or long runs of repeated skips.
- The v0.12.1 installer passed install, update, refusal, rollback and removal checks
  on a Windows 11 game copy at 100% scaling.
- Development builds measured Blazing Knuckle at 7.36 seconds normally and
  2.56 with Skip, both costing 15 SP and awarding 9 EXP. One enemy turn took
  11.34, 5.35 and 2.82 seconds at 1×, 2× and 4×. Results vary.
- On one eight-tile route, movement took 119, 60 and 30 frames at those speeds.
  On a separate route, Teleport took one frame and matched the 4× destination
  and facing. Only a model tested encounter interruptions during Teleport.
- Some recordings had audio gaps under heavy load even with all mods off.
  The cause is unknown. Tests did not cover physical controllers, non-English
  text, exclusive fullscreen, a standard Windows account, higher display
  scaling or Smart App Control.

To repeat the earlier gameplay checks, leave Skip cutscenes off, enable the
other four mods, change speeds and restart.
Check that disabling one speed hides only its row. Compare the same path at
each speed and with Teleport, including obstacles and encounters. Skip the
first of two attacks and watch the second. Time a turn with a counterattack
and check that control returns at normal speed.

For Skip cutscenes, start with a 0.13.0 configuration. Check that your four
choices survive the update and that Skip cutscenes starts off. Enable only
Skip cutscenes and restart. Try the displayed button at the start of a scene
and again in a separate run after reading some dialogue. Compare the outcome
with watching the scene. Check that choices and save prompts wait for you,
and that holding the button does not skip the next scene after you take control.
