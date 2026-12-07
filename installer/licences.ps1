# Writes the licences of everything inside shile.exe into one text file (Phase 7 task 8). Nearly all
# of them ask for their text to travel with the program, so package.ps1 puts the file beside it.
#
#   powershell -ExecutionPolicy Bypass -File installer\licences.ps1 -To <file>
#
# The list comes from Cargo, the texts from each library's own files. A library without one gets
# the usual text of its licence; if that can't be done, this stops rather than leave it out.
param([Parameter(Mandatory)][string]$To)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
[Console]::OutputEncoding = [Text.Encoding]::UTF8

# Cargo writes its progress as errors, which mustn't stop this script: its exit code decides.
function Invoke-Cargo([string[]]$arguments) {
    $ErrorActionPreference = 'Continue'
    $lines = & cargo @arguments --manifest-path "$root\Cargo.toml"
    if ($LASTEXITCODE -ne 0) { throw "cargo $($arguments[0]) failed" }
    $lines
}
function Read-Text([string]$path) { [IO.File]::ReadAllText($path).Replace("`r`n", "`n").Trim() }

$windows = 'x86_64-pc-windows-msvc'
$known = @{}
$all = (Invoke-Cargo metadata, --format-version, 1, --locked, --filter-platform, $windows) -join '' | ConvertFrom-Json
foreach ($p in $all.packages) { $known["$($p.name) $($p.version)"] = $p }
$used = Invoke-Cargo tree, -p, shile, -e, normal, --locked, --target, $windows, --prefix, none, -f, '{p}' |
    ForEach-Object { if ($_ -match '^(\S+) v(\S+)') { "$($Matches[1]) $($Matches[2])" } } |
    Sort-Object -Unique | Where-Object { $known[$_].source }

$texts = [ordered]@{}   # the text, spacing aside -> the text and who uses it
function Add-Text([string]$text, [string]$user) {
    $key = ($text -replace '\s+', ' ').ToLowerInvariant()
    if (-not $texts.Contains($key)) { $texts[$key] = @{ Text = $text; Users = New-Object Collections.Generic.List[string] } }
    if (-not $texts[$key].Users.Contains($user)) { $texts[$key].Users.Add($user) }
}

$mit = Read-Text "$root\LICENSE"
$mit = $mit.Substring($mit.IndexOf('Permission is hereby granted'))
# Libraries whose licence is only in another library of the same project.
$sisters = @{ 'alloc-stdlib' = 'alloc-no-stdlib' }
$list = New-Object Collections.Generic.List[string]
$apache = New-Object Collections.Generic.List[string]
foreach ($id in $used) {
    $p = $known[$id]
    if (-not $p.license -and -not $p.license_file) { throw "$id names no licence" }
    $list.Add("$id  ($($p.license))  https://crates.io/crates/$($p.name)/$($p.version)")
    $from = $p
    if ($sisters[$p.name]) { $from = $all.packages | Where-Object name -eq $sisters[$p.name] | Select-Object -First 1 }
    $found = @(Get-ChildItem (Split-Path $from.manifest_path) -Recurse -File | Where-Object {
            $_.Name -match '^(LICEN[CS]E|COPYING|NOTICE|UNLICENSE|COPYRIGHT)([-_.].*)?$' -and $_.Extension -notin '.rs', '.html', '.json'
        })
    foreach ($file in $found) { Add-Text (Read-Text $file.FullName) $id }
    if ($found) { continue }
    $by = if ($p.authors) { $p.authors -replace '\s*<[^>]*>' -join ', ' } else { "the $($p.name) authors" }
    if ($p.license -match '\bMIT\b') { Add-Text "MIT License`n`nCopyright (c) $by`n`n$mit" $id }
    elseif ($p.license -match 'Apache-2\.0') { $apache.Add($id) }
    else { throw "$id ($($p.license)) comes without its licence's text: add it here" }
}
if ($apache.Count) {
    $full = $texts.Values | Where-Object { $_.Text -match '^\s*Apache License\s+Version 2\.0' -and $_.Text -match 'END OF TERMS' } |
        Select-Object -First 1
    if (-not $full) { throw "No full text of the Apache licence for $($apache -join ', ')" }
    foreach ($id in $apache) { $full.Users.Add($id) }
}

# What isn't a library: fonts, icons, and the code colouring's grammars (by many people).
$assets = "$root\crates\ui\assets"
Add-Text (Read-Text "$assets\fonts\Inter-OFL.txt") 'Inter (font)'
Add-Text (Read-Text "$assets\fonts\JetBrainsMono-OFL.txt") 'JetBrains Mono (font)'
Add-Text (Read-Text "$assets\icons\LICENSE-LUCIDE.txt") 'Lucide (icons)'
$grammars = (Invoke-Cargo run, -q, --locked, -p, shile-formats, --example, grammar_licences) -join "`n"
if ($grammars.Length -lt 1000) { throw "The grammars' licences are missing" }

$line = '=' * 80
$out = New-Object Text.StringBuilder
[void]$out.Append("Shile`n`n$(Read-Text "$root\LICENSE")`n`n$line`n`n")
[void]$out.Append("Shile is built from the work of many others. Thank you to all of them.`n")
[void]$out.Append("Their names come first (the links lead to their source code), then their licences.`n`n")
[void]$out.Append(($list -join "`n") + "`n")
foreach ($t in $texts.Values) { [void]$out.Append("`n$line`nFor: $($t.Users -join ', ')`n$line`n`n$($t.Text)`n") }
[void]$out.Append("`n$line`nFor: the grammars that colour code in previews`n$line`n`n$grammars`n")
[IO.File]::WriteAllText($To, $out.ToString().Replace("`r`n", "`n").Replace("`n", "`r`n"), (New-Object Text.UTF8Encoding $true))
"$($used.Count) libraries, $($texts.Count) licence texts"
