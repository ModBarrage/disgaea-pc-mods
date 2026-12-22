# Builds the release files of Disgaea PC Mods, as the release was built:
# disgaea-pc-mods.exe (the launcher), disgaea1_pc_input.dll (the mod, shipped
# as XINPUT9_1_0.dll) and disgaea-pc-mods-setup.exe (Setup, which carries the
# zip's files). Run it from a clone of this repository:
#
#   powershell -ExecutionPolicy Bypass -File .\build-release.ps1
#
# It runs the locked release builds with this repository's
# .cargo\config.toml and one more flag. Cargo checks arsenal out under your own
# Cargo folder, and the compiler writes that folder's path into the programs
# (the file name of a panic message). The script asks Cargo where it put
# arsenal (`cargo metadata`) and passes `--remap-path-prefix=<that folder>=arsenal`
# (The rustc book, "Remap source paths"), so the programs hold `arsenal\...`
# instead of your path. Setup is built last, from the zip's eight files exactly
# as the first two builds wrote them, gathered in build-release\payload in the
# target folder (the environment variable DISGAEA_PC_MODS_PAYLOAD names that
# folder to Setup's build script). It then checks that no file holds that
# folder's path, the target folder's path or this clone's path, and prints the
# SHA-256 of each.
#
# Besides what Cargo itself writes (its target folder and its own folder), it
# writes build-release\remap.toml and the files of build-release\payload in the
# target folder.

$ErrorActionPreference = 'Continue'
Set-StrictMode -Version 2

function Fail([string] $message) {
    [Console]::Error.WriteLine("build-release: $message")
    exit 1
}

# Any PowerShell error that ends a statement ends the script with exit 1.
trap { Fail "$_" }

$root = $PSScriptRoot
if (-not $root) { Fail 'run this file with powershell -File, from a clone of the repository' }
Set-Location -LiteralPath $root -ErrorAction Stop
foreach ($name in 'Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', '.cargo\config.toml') {
    if (-not (Test-Path -LiteralPath (Join-Path $root $name) -PathType Leaf)) {
        Fail "$name is missing beside this script; run it from a clone of the repository"
    }
}

# Environment variables that replace or add to the compiler, its flags or the
# release profile (The Cargo Book, "Configuration": build.rustc,
# build.rustc-wrapper, build.rustflags, target.<triple>.rustflags and linker,
# build.incremental, the profile keys). A build with any of them set is not the
# release build.
$overrides = @(
    'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'CARGO_BUILD_RUSTFLAGS',
    'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER', 'CARGO_BUILD_RUSTC_WRAPPER',
    'CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER', 'RUSTC', 'CARGO_BUILD_RUSTC',
    'CARGO_INCREMENTAL', 'CARGO_BUILD_INCREMENTAL'
)
$set = @([Environment]::GetEnvironmentVariables().Keys | Where-Object {
    ($overrides -contains $_) -or ($_ -match '^CARGO_PROFILE_') -or ($_ -match '^CARGO_TARGET_.+_(RUSTFLAGS|LINKER)$')
} | Sort-Object)
if ($set.Count -gt 0) {
    Fail ("these environment variables change the compiler, its flags or the release profile; clear them and run again: " + ($set -join ', '))
}

# The pinned toolchain, as rust-toolchain.toml names it.
$pin = Get-Content -LiteralPath (Join-Path $root 'rust-toolchain.toml') -Raw -ErrorAction Stop
if ($pin -notmatch 'channel\s*=\s*"([^"]+)"') { Fail 'rust-toolchain.toml names no channel' }
$channel = $Matches[1]
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { Fail 'cargo is not on PATH; install rustup (https://rustup.rs/)' }
if (-not (Get-Command rustc -ErrorAction SilentlyContinue)) { Fail 'rustc is not on PATH; install rustup (https://rustup.rs/)' }
$rustcInfo = @(& rustc -vV)
if ($LASTEXITCODE -ne 0) { Fail "rustc -vV failed (exit $LASTEXITCODE); is the $channel toolchain installed?" }
if ($rustcInfo[0] -notmatch ('^rustc ' + [regex]::Escape($channel) + ' ')) {
    Fail "rustc reports '$($rustcInfo[0])', but rust-toolchain.toml pins $channel"
}
$cargoInfo = @(& cargo -V)
if ($LASTEXITCODE -ne 0 -or $cargoInfo[0] -notmatch ('^cargo ' + [regex]::Escape($channel) + ' ')) {
    Fail "cargo reports '$($cargoInfo -join ' ')', but rust-toolchain.toml pins $channel"
}
$hostLine = @($rustcInfo | Where-Object { $_ -match '^host: ' })
if ($hostLine.Count -ne 1) { Fail 'rustc -vV names no host' }
$hostTriple = $hostLine[0].Substring(6).Trim()
$sysrootOut = @(& rustc --print sysroot)
if ($LASTEXITCODE -ne 0 -or $sysrootOut.Count -lt 1) { Fail "rustc --print sysroot failed (exit $LASTEXITCODE)" }
$sysroot = $sysrootOut[0].Trim()
$rustcExe = Join-Path $sysroot 'bin\rustc.exe'
if (-not (Test-Path -LiteralPath $rustcExe -PathType Leaf)) { Fail "the toolchain has no compiler at $rustcExe" }
$lld = Join-Path $sysroot "lib\rustlib\$hostTriple\bin\rust-lld.exe"
if (-not (Test-Path -LiteralPath $lld -PathType Leaf)) { Fail "the toolchain has no linker at $lld" }

# Where Cargo checked arsenal out. `cargo metadata` fetches it first if needed.
# Its JSON is UTF-8; read it as UTF-8 so a folder name outside ASCII survives
# (a misread path fails the folder check below instead of passing).
try { [Console]::OutputEncoding = New-Object Text.UTF8Encoding $false } catch { }
$metaText = (& cargo metadata --format-version 1 --locked) -join "`n"
if ($LASTEXITCODE -ne 0) { Fail "cargo metadata failed (exit $LASTEXITCODE)" }
$meta = $metaText | ConvertFrom-Json -ErrorAction Stop
$gitPackages = @($meta.packages | Where-Object { $_.source -and $_.source.StartsWith('git+') })
if ($gitPackages.Count -eq 0) { Fail 'cargo metadata lists no git package; expected the arsenal crates' }
$checkouts = @($gitPackages | ForEach-Object {
    $crates = Split-Path -Parent (Split-Path -Parent $_.manifest_path)
    if ((Split-Path -Leaf $crates) -ne 'crates') { Fail "unexpected layout of $($_.manifest_path)" }
    Split-Path -Parent $crates
} | Sort-Object -Unique)
if ($checkouts.Count -ne 1) { Fail ("the git packages are not in one checkout: " + ($checkouts -join '; ')) }
$checkout = $checkouts[0]
if (-not (Test-Path -LiteralPath (Join-Path $checkout 'crates') -PathType Container)) { Fail "no crates folder in $checkout" }
$target = $meta.target_directory
if (-not $target) { Fail 'cargo metadata names no target directory' }

# The added settings, in a configuration file Cargo merges with
# .cargo\config.toml: the remap flag, joined to the tracked flags, and the
# compiler checked above, in place of any other a Cargo configuration names.
function Toml([string] $s) { '"' + $s.Replace('\', '\\').Replace('"', '\"') + '"' }
$scratch = Join-Path $target 'build-release'
New-Item -ItemType Directory -Force -Path $scratch -ErrorAction Stop | Out-Null
$flag = '[' + (Toml "--remap-path-prefix=$checkout=arsenal") + ']'
$remap = "[build]`nrustc = $(Toml $rustcExe)`n`n" +
    "[target.x86_64-pc-windows-msvc]`nrustflags = $flag`n`n" +
    "[target.i686-pc-windows-msvc]`nrustflags = $flag`n"
$remapFile = Join-Path $scratch 'remap.toml'
[IO.File]::WriteAllText($remapFile, $remap, (New-Object Text.UTF8Encoding $false))

$builds = @(
    @{ Package = 'disgaea1-pc-launcher'; Triple = 'x86_64-pc-windows-msvc'; File = 'disgaea-pc-mods.exe'; Zip = 'disgaea-pc-mods.exe' },
    @{ Package = 'disgaea1-pc-input'; Triple = 'i686-pc-windows-msvc'; File = 'disgaea1_pc_input.dll'; Zip = 'XINPUT9_1_0.dll' }
)
foreach ($b in $builds) {
    & cargo build --release --locked -p $b.Package --target $b.Triple --config $remapFile
    if ($LASTEXITCODE -ne 0) { Fail "cargo build of $($b.Package) failed (exit $LASTEXITCODE)" }
}

# The zip's eight files, by their names in the zip: the two programs just
# built, the licence and the five packs' mod.json (the list Setup's build script
# and Setup itself check, in its src\release-paths.in). A pack missing from mods,
# or a folder holding anything else, stops the build.
$payload = Join-Path $scratch 'payload'
$files = [ordered]@{
    'disgaea-pc-mods.exe' = Join-Path $target 'x86_64-pc-windows-msvc\release\disgaea-pc-mods.exe'
    'XINPUT9_1_0.dll' = Join-Path $target 'i686-pc-windows-msvc\release\disgaea1_pc_input.dll'
    'disgaea-pc-mods-LICENSE.txt' = Join-Path $root 'LICENSE'
}
$releasePacks = @('geo-speed', 'walk-speed', 'skip-skill', 'enemy-speed', 'skip-cutscene')
foreach ($pack in $releasePacks) {
    $files["mods\$pack\mod.json"] = Join-Path $root "mods\$pack\mod.json"
}
foreach ($name in $files.Keys) {
    if (-not (Test-Path -LiteralPath $files[$name] -PathType Leaf)) { Fail "$($files[$name]) is missing" }
    $to = Join-Path $payload $name
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $to) -ErrorAction Stop | Out-Null
    Copy-Item -LiteralPath $files[$name] -Destination $to -Force -ErrorAction Stop
}
$present = @(Get-ChildItem -LiteralPath $payload -Recurse -File | ForEach-Object { $_.FullName.Substring($payload.Length + 1) } | Sort-Object)
$wanted = @($files.Keys | Sort-Object)
if (($present -join '|') -ne ($wanted -join '|')) {
    Fail "$payload holds files besides the release's; move them out and run again"
}
$packs = @(Get-ChildItem -LiteralPath (Join-Path $root 'mods') -Directory -ErrorAction Stop | ForEach-Object { $_.Name } | Sort-Object)
if (($packs -join '|') -ne (($releasePacks | Sort-Object) -join '|')) {
    Fail ("mods holds the packs " + ($packs -join ', ') + "; the release carries " + ($releasePacks -join ', '))
}
$env:DISGAEA_PC_MODS_PAYLOAD = $payload
& cargo build --release --locked -p disgaea1-pc-installer --target x86_64-pc-windows-msvc --config $remapFile
$built = $LASTEXITCODE
Remove-Item Env:\DISGAEA_PC_MODS_PAYLOAD
if ($built -ne 0) { Fail "cargo build of disgaea1-pc-installer failed (exit $built)" }
$builds += @{ Package = 'disgaea1-pc-installer'; Triple = 'x86_64-pc-windows-msvc'; File = 'disgaea-pc-mods-setup.exe'; Zip = 'disgaea-pc-mods-setup.exe' }

# No file may hold the checkout's path, the target folder's path or this
# clone's path, as UTF-8 or UTF-16LE text, with either slash.
$latin1 = [Text.Encoding]::GetEncoding(28591)
$needles = @()
foreach ($p in $checkout, $target, $root) {
    foreach ($spelling in $p, $p.Replace('\', '/')) {
        foreach ($encoding in [Text.Encoding]::UTF8, [Text.Encoding]::Unicode) {
            $needles += @{ Path = $p; Bytes = $latin1.GetString($encoding.GetBytes($spelling)) }
        }
    }
}
$rows = @()
foreach ($b in $builds) {
    $path = Join-Path $target "$($b.Triple)\release\$($b.File)"
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { Fail "the build wrote no $path" }
    $text = $latin1.GetString([IO.File]::ReadAllBytes($path))
    foreach ($n in $needles) {
        if ($text.IndexOf($n.Bytes, [StringComparison]::OrdinalIgnoreCase) -ge 0) { Fail "$path holds the build path $($n.Path)" }
    }
    $hash = (Get-FileHash -LiteralPath $path -Algorithm SHA256 -ErrorAction Stop).Hash.ToLowerInvariant()
    $rows += "$hash  $($b.Zip)  $path"
}
"Built with $($rustcInfo[0])"
'SHA-256, release file (Setup, or a file in the zip), built file:'
$rows
exit 0
