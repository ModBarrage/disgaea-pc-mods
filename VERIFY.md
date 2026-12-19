# Verify it yourself

What the three programs in the release do on your PC, how to check that, and
how to build them from this source. The short version is in the
[README](README.md).

## What each program touches

**Setup** (`disgaea-pc-mods-setup.exe`), which carries the zip's seven files
and their SHA-256 inside it:

- reads, and never changes, two registry values that name Steam's folder:
  `SteamPath` under `HKEY_CURRENT_USER\Software\Valve\Steam` and
  `InstallPath` under `HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\Valve\Steam`;
  then, in each folder they name, Steam's `steamapps\libraryfolders.vdf` and,
  in each library, `steamapps\appmanifest_405900.acf`, to find the game
  folder. A folder given on its command line is used instead;
- before **Install** or **Update or repair**: checks that the folder holds
  `dis1_st.exe`, reads it and `SUBDATA.DAT` and checks their SHA-256, lists
  the names of the running programs to check that neither the game nor the
  launcher is running, reads any `XINPUT9_1_0.dll` there to check that it is
  one of this release's, and creates and deletes one empty file,
  `disgaea-pc-mods-setup.check`, to check that it may write there;
- before **Remove**: checks that the folder holds `dis1_st.exe` and the
  launcher, with either no `XINPUT9_1_0.dll` or one of this release's (only
  such a folder counts as an install of Disgaea PC Mods: with another mod's
  `XINPUT9_1_0.dll` it offers **Install**, says that another mod is installed
  and offers no **Remove**), that neither the game nor the
  launcher is running, and that it may write there (the same empty file). The
  game's own files need not be the originals. If a check fails, it says why
  and changes nothing;
- looks for `OpenAL32.dll`, `msvcr120.dll` and `msvcp120.dll` in the game
  folder and Windows' 32-bit system folder, to tell you whether the game's
  first start from Steam is still to be done;
- **Install** or **Update or repair**: writes each of the seven files as
  `<name>.setup-new`, reads it back and checks its SHA-256, then renames any
  file it replaces to `<name>.setup-old` and the new one into its place,
  creating `mods` and the pack folders when they are missing. The
  `.setup-old` files are deleted once every file is in place; one that cannot
  be deleted then is noted in `setup.log`, and the next install or Remove
  deletes it. If any step fails, it puts every replaced file back and deletes
  what it added. These `.setup-new` and `.setup-old` names, and
  `disgaea-pc-mods-setup.check`, are Setup's own: a file under one of them
  that a Setup stopped part way left behind is replaced. Settings files and
  other packs are not touched;
- writes `Disgaea PC Mods.lnk` to the desktop and to the Start menu's
  Programs folder, where Windows says those are, when their boxes are ticked,
  unless a shortcut of that name already opens something else;
- adds lines to `%LOCALAPPDATA%\Disgaea PC Mods\setup.log`, and leaves it as it is
  when it cannot read it;
- with **Start Disgaea PC Mods now** ticked, starts `disgaea-pc-mods.exe` in
  the game folder when you press **Finish**;
- **Remove**: deletes exactly the files of the README's Remove list, and each
  of the two shortcuts that opens the launcher in that folder. The launcher
  goes last, and stays when anything else could not be removed or read, so
  Setup offers Remove again.

It has no code that writes the registry, and never writes `dis1_st.exe`, `SUBDATA.DAT` or another game
file, and writes nowhere but the game folder, `%LOCALAPPDATA%\Disgaea PC Mods`
and the two shortcuts. Its manifest asks Windows to run it as the user who
starts it (`asInvoker`), so it never asks for administrator rights.

**The launcher** (`disgaea-pc-mods.exe`):

- reads `dis1_st.exe` and `SUBDATA.DAT` to check them, and reads the game's
  dialogue and script tables out of `SUBDATA.DAT`;
- lists the names of the running programs, to check that the game is not
  already running, and the folders in `mods`;
- reads `mods\geo-speed\mod.json` and `mods\walk-speed\mod.json` when
  it starts, before its window opens, with the Mod Menu box on or off.
  If either file is missing, cannot be read or is not one this release can
  use, it says so in a message, saves and starts nothing, and closes.
  It also reads `mods\skip-skill\mod.json` and `mods\enemy-speed\mod.json`.
  These two folders are optional. If present, each needs a valid manifest.
- with the Mod Menu box on, when you press **Play**: checks that
  `XINPUT9_1_0.dll` is in the game folder and can be read (not what is in
  it), and stops with a message naming the file if it is not;
- reads `mods\loader.json` (the Mod Menu box) and
  `mods\loader-options.txt` (the options), and writes them at **Play**,
  only when that choice changed (**Cancel** saves nothing): each is written
  to a `.loader-new` file first and renamed over the old one, and
  `loader.json` keeps the values of any other keys in it but is written
  again in compact form, so its own layout is not kept;
- once those checks pass, writes its own log to
  `%LOCALAPPDATA%\Disgaea PC Mods\launcher.log`, replacing it at each Play;
- with the Mod Menu box on, writes the game's tables with the Mods menu
  added to `%LOCALAPPDATA%\Disgaea PC Mods\tables\`, replacing them at each
  such Play;
- starts `dis1_st.exe`, and with the Mod Menu box on reads
  `disgaea1-pc-input.log` until the mod answers. If the mod does not answer
  within 30 seconds, or refuses, the launcher ends the game it started and
  says why.

It creates, replaces, renames and deletes files only in
`%LOCALAPPDATA%\Disgaea PC Mods\` and the game's `mods` folder. It never
writes `SUBDATA.DAT`, never opens another program's memory and never asks for
administrator rights.

**The mod** (`XINPUT9_1_0.dll`), loaded by the game in place of Windows' own
XInput library at every start of the game, from the launcher or not:

- passes the game's four XInput calls on to Windows' own `xinput9_1_0.dll`,
  which it loads from the Windows system folder;
- checks that the running game is the build it was written for, from the
  game's code in memory; if not, it changes nothing and the game runs as
  stock;
- before it uses the tables, and when each speed mod is first switched on, reads
  `dis1_st.exe` and checks its SHA-256; if that differs, that part does not
  run;
- changes the game's code in memory while it runs: the Mods list, the
  enabled Settings rows, the selected speeds and the two calls to the game's sound decoder
  that the shortened sounds go through. Nothing on disk is patched. If a change
  to the game's code fails and cannot be undone, it closes the game rather
  than leave it half-changed;
- groups native battle movement steps at 2x or 4x. Teleport runs the
  approved path before drawing, yielding at native encounter checks.
  The walk group is stock at 1x. The shared camera and scene-wait hooks
  remain installed while Walk Speed or Geo Speed is accelerated.
- runs extra game updates during accelerated enemy turns, including
  counterattacks. Skip fades the current action through black and
  temporarily mutes its effects during fast resolution.
- while Geo Speed is on, copies the six long sounds' data out of the game's
  sound banks into its own memory, checks each copy against the stock
  sound's SHA-256, and starts one worker thread (never more than one at a
  time) that makes the shortened versions from those copies with the
  game's own sound decoder and then ends;
- reads the tables and the menu file the launcher names on the game's
  command line, plus `mods\geo-speed.txt`, `mods\walk-speed.txt` and
  `mods\enemy-speed.txt` for the respective speeds.
- writes `disgaea1-pc-input.log` (replaced at each launch),
  `mods\loader-options.txt` (when a row in the Mods list is switched) and
  `mods\geo-speed.txt`, `mods\walk-speed.txt` or `mods\enemy-speed.txt` (when its speed is
  changed) in the game folder. The option and speed files are written
  to a `.new` file first and renamed over the old one.

The development builds of the mod used in testing add what automated test
tools need. That code is not in this repository, none of it is built into the
release, and the DLL imports nothing from `USER32.dll` or `WINMM.dll` (see the
import check below).

## Checks you can repeat

Each check shows only what it says, nothing more.

To check the four options together on Windows 11, use a disposable game
copy. Open Advanced with Mod Menu on and enable all four packs.
Open Settings Page 1 and look for Geo Speed, Walk Speed, Enemy Turn Speed
and Next Page. Change each speed and restart to check its saved
value. Disable one speed mod in Mods to check that only its Settings row
disappears. Compare a single battle path at 1x, 2x and 4x from first motion
to arrival. Choose the same starting tile and path so random enemy choices
do not affect the comparison. Step right from 4x to Teleport on Walk Speed.
Check that the unit skips the walk and arrives at the same tile facing
the same way. A gap the unit could not cross at 1x must still block it.
Compare an encounter route with 1x and check that the same tile interrupts
movement. Restart with Teleport selected and confirm that Geo Speed still
wraps from 4x to 1x.

With battle effects on, queue two attacks. Tap Confirm at the first
Skip prompt and check the fade, damage, sound and return to normal
animation on the second attack. Compare an enemy turn at 1x, 2x and 4x
with the other speeds at 1x. Include a counterattack and check that
the first input after the turn responds at normal speed.

**The files are the released ones.** In PowerShell, in the folder you
unpacked the zip to:

```powershell
Get-FileHash disgaea-pc-mods.exe, XINPUT9_1_0.dll, mods\geo-speed\mod.json, mods\walk-speed\mod.json, mods\skip-skill\mod.json, mods\enemy-speed\mod.json, disgaea-pc-mods-LICENSE.txt
```

`Get-FileHash` uses SHA-256 unless told otherwise. Compare the hashes with the
ones published with the release. This shows that you have the files that
were published, not what they do.

**The released programs come from this source.** Build them yourself with
`build-release.ps1` from a clone at the release's commit (see
[Build from source](#build-from-source)) and compare the three SHA-256 values
it prints with the published `disgaea-pc-mods-setup.exe`, `disgaea-pc-mods.exe`
and `XINPUT9_1_0.dll`.
Equal hashes show that the published programs are what this source builds
with the pinned toolchain; they say nothing more about what the programs do.

**Which libraries each program links.** From a Visual Studio command
prompt, where `dumpbin` runs:

```text
dumpbin /IMPORTS disgaea-pc-mods-setup.exe
dumpbin /IMPORTS disgaea-pc-mods.exe
dumpbin /IMPORTS XINPUT9_1_0.dll
```

This lists every DLL each file imports, and each function it imports from
it, including the ones the Rust standard library itself imports. Look for
three things: no network library; no `USER32.dll` or `WINMM.dll` in the
mod's list; and no `VCRUNTIME140.dll` or `api-ms-win-crt` library in any.
The mod imports `RtlCaptureContext` from `KERNEL32.dll`, as LLD links it;
Microsoft's documentation of that function names `Kernel32.dll` as its DLL
(Microsoft Learn, "RtlCaptureContext function (winnt.h)", Requirements). A
build linked with Microsoft's `link.exe` has imported it from `ntdll.dll` for
some versions of this source and from `KERNEL32.dll` for others, this one
among them.
The build asks for the C runtime to be linked in (see
[Build from source](#build-from-source)), and those last two names are what
a file that needs the Visual C++ runtime installed would import. The mod
also imports `CreateThread` from `KERNEL32.dll`: it starts the one worker
thread that makes the shortened Geo sounds (see
[What each program touches](#what-each-program-touches)). An import
table cannot show a library that a program loads while it runs; the mod
loads one that way, Windows' own `xinput9_1_0.dll`. That is why the source
check below stands beside this one.

**What the source calls directly.** The calls these programs' own code
makes into Windows are declared in `extern` blocks in this repository, each
under a `#[link(name = ...)]` line that names its library; everything else
(files and time, for instance) goes through the Rust standard library, whose own
imports show in the import table above. In a clone of this repository:

```text
git grep -n -F "link(name" -- crates
```

This finds those lines; read the functions declared in the block under
each. The libraries are, in the launcher
(`crates/disgaea1-pc-launcher/src/windows/raw.rs`) `user32`, `gdi32`,
`kernel32`, `comctl32`, `shell32` and `ole32`; in Setup, which also uses the
launcher's window code, `advapi32`, `ole32`, `shell32` and `user32`
(`crates/disgaea1-pc-installer/src/windows/raw.rs`; `user32` for
`PeekMessageW`, which drops keys pressed while Setup works, and for
`GetWindowRect`, `GetClientRect` and `MoveWindow`, which fit the window to
each page); in the mod `kernel32`
(`crates/disgaea1-pc-input-core/src/windows.rs`).
The mod also looks up the four XInput functions in Windows' own
`xinput9_1_0.dll` by name while it runs (`GetProcAddress`, in
`crates/disgaea1-pc-input-core/src/windows.rs`). Among the declared functions is
no network call, and neither the launcher nor Setup declares one that opens
another program's memory, writes the registry or asks for administrator
rights. This covers the
declarations you read; neither this check nor the import table shows a
library that the standard library might load while running.

Two more searches. The standard library's networking and process modules
need no `extern` block, so search for them too:

```text
git grep -n -e "std::net" -e "process::Command" -- crates
```

Here the matches are the source tests of the launcher and Setup
(`crates/disgaea1-pc-launcher/tests/census.rs` and
`crates/disgaea1-pc-installer/tests/census.rs`), which fail if their sources
name `std::net`. And every crate here other than the launcher, Setup and the
mod's two (`disgaea1-pc-input` and `disgaea1-pc-input-core`) forbids `unsafe`
code, which the compiler enforces: an
`extern` block is `unsafe` code, so those crates cannot declare one. The same
holds for every crate in arsenal (run the search in its clone):

```text
git grep -n -F "unsafe_code" -- crates
```

**What the launcher writes.** The launcher's tests run every launch against
a recorded file system and check that each file it creates, replaces or
renames is under its own folder or the game's `mods` folder
(`crates/disgaea1-pc-launcher/tests/play.rs`). Run them with:

```text
cargo test --locked -p disgaea1-pc-launcher
```

This shows what the launcher's logic does, not what the Windows program,
the mod or your own install steps do on a real install. On a real install,
on Windows 11, a playtest listed the game folder and the launcher's folder
before and after each step: only the files named above changed. A standard
(non-administrator) Windows account has not been tried.

**What Setup writes.** Setup's tests run its finding, checks, install,
update, failures and Remove against a recorded file system shaped like a real
Steam install, and check every file it writes, renames and deletes:

```text
cargo test --locked -p disgaea1-pc-installer
```

On Windows 11, Setup was also run on a copy of the game folder: the folder's
files were hashed before and after each step.

**What is in the files.** Before release, every file of the unpacked release
is scanned, byte by byte, for build-machine paths and other names that
should not ship, with a list kept by the maintainer. That scan cannot be
repeated without the list, and it does not see text stored compressed or as
UTF-16.

**What it accepts.** The launcher refuses a `dis1_st.exe` with any other
SHA-256 and says why, and refuses a changed `SUBDATA.DAT`
(`crates/disgaea1-pc-launcher/src/lib.rs`, `GAME_SHA256` and
`SUBDATA_SHA256`; the tests in `crates/disgaea1-pc-launcher/tests/startup.rs`
and `tests/play.rs` cover the refusals). The mod checks the running game's
build before it changes anything, and checks `dis1_st.exe`'s SHA-256 before
the tables, Geo Speed and Walk Speed (`EXE_HASH` in
`crates/disgaea1-pc-input-core/src/windows/lab.rs`); where a check fails, that part
leaves the game stock. Compare your own game's file with
`Get-FileHash dis1_st.exe` in the game folder.

## Build from source

You need Windows with Visual Studio's C++ build tools (the Rust
`*-pc-windows-msvc` targets use them), [rustup](https://rustup.rs/) and git.
`rust-toolchain.toml` pins Rust 1.99.0 and names both Windows targets;
rustup reads it in this repository and installs that toolchain and the two
targets. `Cargo.lock`
pins arsenal to one commit, which cargo fetches from GitHub on the first
build.

In a clone of this repository, in PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -File .\build-release.ps1
```

This is how the release is built, and the only way to get the published
hashes (with the same Visual Studio libraries, below). It runs the locked
release builds,

```text
cargo build --release --locked -p disgaea1-pc-launcher --target x86_64-pc-windows-msvc
cargo build --release --locked -p disgaea1-pc-input --target i686-pc-windows-msvc
cargo build --release --locked -p disgaea1-pc-installer --target x86_64-pc-windows-msvc
```

with one more compiler flag, and ends by printing the compiler's version and
the SHA-256 of each file. Before the last build it copies the zip's seven
files, as the first two builds wrote them, into `build-release\payload` in
the target folder, and sets `DISGAEA_PC_MODS_PAYLOAD` to that folder; Setup's
build script puts those files inside Setup, and stops the build unless the
folder holds exactly those seven. Without that variable Setup is built empty
and says that it is damaged.
The flag is there because cargo keeps its copy of arsenal under your own
Cargo folder (`%USERPROFILE%\.cargo` unless you set `CARGO_HOME`), and the
compiler writes that copy's path into the programs, as the file name in
some of arsenal's error messages. The script asks cargo where that copy is
(`cargo metadata`) and has the compiler write `arsenal\...` in its place
(`--remap-path-prefix`). It then checks that no file holds that folder's
path, the target folder's path or your clone's path, and stops with an error
if one does. It also stops
if `rustc` or `cargo` is not the pinned version, or if one of the environment
variables it lists is set (ones that change the compiler, its flags or the
release profile; it names the variable). Running the first two commands
above yourself also gives a working launcher and mod, but they hold your own
Cargo folder's path, so their hashes are not the published ones. Setup built
by the third command alone is empty; it needs the payload folder the script
stages.

`.cargo\config.toml` sets how both Windows targets are linked. The release
uses LLD, the linker that comes with the pinned Rust toolchain (`rust-lld`),
not Microsoft's `link.exe`, so a builder needs nothing more for the linker
than that toolchain. The Windows libraries the programs link against, the
static C runtime among them, still come from Visual Studio's C++ build tools
and the Windows SDK, which is why you need them, and their code is part of
the files. With LLD the file's timestamp is a hash of its own contents
(`/Brepro`), not the time of the build, and no PDB debug file is written
(`/DEBUG:NONE`), so the files hold no PDB name either. The release's
programs are built this way.

Measured on Windows 11 Pro, version 26H2, with Visual Studio Community 2022
17.14 (MSVC 14.44.35207) and Windows SDK 10.0.22621.0 (the only versions
installed there), at the commits of one release: two builds by the script, in
different clone folders (one with a space and a letter outside ASCII in
it), with different Cargo folders and target folders, gave byte-identical
files, and neither file held a path from the build. Not measured: other
Visual Studio or Windows SDK versions, which may give other hashes; another
Windows user account; rustup installed in another place; a clone with other
line-ending settings, or a GitHub Download ZIP.

The release zip holds:

| In the zip | Built or copied from |
| --- | --- |
| `disgaea-pc-mods.exe` | `target\x86_64-pc-windows-msvc\release\disgaea-pc-mods.exe` |
| `XINPUT9_1_0.dll` | `target\i686-pc-windows-msvc\release\disgaea1_pc_input.dll`, renamed |
| `mods\geo-speed\mod.json` | `mods\geo-speed\mod.json` in this repository |
| `mods\walk-speed\mod.json` | `mods\walk-speed\mod.json` in this repository |
| `mods\skip-skill\mod.json` | `mods\skip-skill\mod.json` in this repository |
| `mods\enemy-speed\mod.json` | `mods\enemy-speed\mod.json` in this repository |
| `disgaea-pc-mods-LICENSE.txt` | `LICENSE` in this repository, renamed |

Setup is published beside the zip, from
`target\x86_64-pc-windows-msvc\release\disgaea-pc-mods-setup.exe`.

The mod is a 32-bit DLL because the game is a 32-bit program; the launcher
and Setup are 64-bit. `.cargo\config.toml` asks for the C runtime to be linked
statically for both Windows targets (the `crt-static` target feature); the
import check above shows whether it was. Cargo reads that file when you run
it inside this repository. A `RUSTFLAGS` or `CARGO_ENCODED_RUSTFLAGS`
environment variable replaces that setting, so build with neither set (the
script refuses to run with either). A Cargo configuration file of your own,
such as `%USERPROFILE%\.cargo\config.toml`, adds its flags to these (The Cargo
Book, "Configuration"), so a build with such a file may not give the
published files.

On another system the launcher and Setup build but only say that they run
on Windows, and the tests run: `cargo test --locked --workspace`.
