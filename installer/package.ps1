# Makes the two versions of Shile to hand out (Phase 7 task 6), in target\dist:
#   "Shile <version> Setup.exe"     the installer (shile.iss)
#   "Shile <version> Portable.zip"  a folder to put anywhere; its data stays in it
# and "What's new in <version>.md", the text for its GitHub page (from CHANGELOG.md).
#
#   powershell -ExecutionPolicy Bypass -File installer\package.ps1          the real ones (slow)
#   powershell -ExecutionPolicy Bypass -File installer\package.ps1 -Trial   "Shile Trial", from a debug build,
#                                                                           installed beside the real one
#
# Needs Inno Setup 6 (winget install JRSoftware.InnoSetup). The program is built apart from the
# everyday one (target\package) with Windows' C runtime inside it, so it also starts on a PC that
# doesn't have Microsoft's "Visual C++ Redistributable". Both versions carry "Licences.txt"
# (licences.ps1). The program mustn't name this PC's folders, which hold the user's name: Rust writes
# them into programs unless told otherwise, so they're shortened and the result is checked.
param([switch]$Trial)
$ErrorActionPreference = 'Stop'

$root = Split-Path $PSScriptRoot
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$iscc = "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup 6 is missing: winget install JRSoftware.InnoSetup' }
if ((Get-Content "$root\Cargo.toml" -Raw) -notmatch '(?m)^version = "([\d.]+)"') { throw 'No version in Cargo.toml' }
$version = $Matches[1]
# What changed, for the version's GitHub page (a list is required: people should see what's new).
$log = [IO.File]::ReadAllText("$root\CHANGELOG.md")
$part = [regex]::Match($log, "(?ms)^## $([regex]::Escape($version))\s*?`$(.*?)(?=^## |\z)")
if (-not $part.Groups[1].Value.Trim()) { throw "CHANGELOG.md says nothing about $version" }
$name = if ($Trial) { 'Shile Trial' } else { 'Shile' }

$built = "$root\target\package"
$cargo = @('build', '-p', 'shile', '--locked', '--manifest-path', "$root\Cargo.toml", '--target-dir', $built)
if (-not $Trial) { $cargo += '--release' }
# This form takes folders with spaces in them: the flags are parted by character 31.
$flagsBefore = $env:CARGO_ENCODED_RUSTFLAGS
$env:CARGO_ENCODED_RUSTFLAGS = @('-Ctarget-feature=+crt-static', '-Clink-arg=/PDBALTPATH:%_PDB%',
    "--remap-path-prefix=$env:USERPROFILE=home", "--remap-path-prefix=$root=shile") -join [char]31
# Cargo reports its progress as errors, which mustn't stop this script: its exit code decides.
$ErrorActionPreference = 'Continue'
& cargo @cargo
$code = $LASTEXITCODE
$ErrorActionPreference = 'Stop'
$env:CARGO_ENCODED_RUSTFLAGS = $flagsBefore
if ($code -ne 0) { throw 'Shile could not be built' }
$program = if ($Trial) { "$built\debug\shile.exe" } else { "$built\release\shile.exe" }
$text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($program))
if ($text -match '(?i)vcruntime140\.dll') { throw 'This shile.exe needs the Visual C++ Redistributable' }
# As written in programs: one or two bytes a letter (from either side of a pair), either slash.
$bytes = [IO.File]::ReadAllBytes($program)
$wide = [Text.Encoding]::Unicode.GetString($bytes), [Text.Encoding]::Unicode.GetString($bytes, 1, $bytes.Length - 1)
foreach ($folder in $env:USERPROFILE, $root) {
    $pattern = '(?i)' + (($folder -split '\\' | ForEach-Object { [regex]::Escape($_) }) -join '[\\/]+')
    foreach ($t in @([Text.Encoding]::UTF8.GetString($bytes)) + $wide) {
        if ($t -notmatch $pattern) { continue }
        # Two libraries keep their own folder in debug builds, whatever the flags say.
        if (-not $Trial) { throw "This shile.exe names a folder of this PC: $folder" }
        Write-Warning "The trial names a folder of this PC ($folder): don't hand it out"
    }
}

$dist = "$root\target\dist"
New-Item -ItemType Directory -Force $dist | Out-Null
[IO.File]::WriteAllText("$dist\What's new in $version.md", $part.Groups[1].Value.Trim())

$licences = "$dist\Licences.txt"
& "$PSScriptRoot\licences.ps1" -To $licences

$options = @("/DLicences=$licences", "/DProgram=$program", "/DVersion=$version", "/DOutDir=$dist", '/Q')
if ($Trial) { $options += '/DTrial' }
& $iscc @options "$PSScriptRoot\shile.iss"
if ($LASTEXITCODE -ne 0) { throw 'The installer could not be made' }

# The folder as it will be, then zipped whole.
$stage = "$dist\stage"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory "$stage\$name\Shile data" | Out-Null
Copy-Item $program "$stage\$name\shile.exe"
Copy-Item $licences "$stage\$name"
Copy-Item "$PSScriptRoot\About this folder.txt" "$stage\$name\Shile data"
$zip = "$dist\$name $version Portable.zip"
if (Test-Path $zip) { Remove-Item $zip }
Compress-Archive "$stage\$name" $zip
Remove-Item $stage -Recurse -Force

Get-ChildItem $dist -File | Select-Object Name, @{ n = 'MB'; e = { [math]::Round($_.Length / 1MB, 1) } }
