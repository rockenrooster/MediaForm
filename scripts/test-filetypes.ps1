<#
.SYNOPSIS
Gate G4.3 (plans/04-quality.md): MediaForm.exe --register, then --unregister, must return every registry key it
touches to its exact prior state; while registered, MediaForm is offered for .mkv and .flac; nothing is ever written
under UserChoice. Per-user (HKCU) only. Development instances never register, so the release build in dist\win-x64
is used.

.DESCRIPTION
Before anything is written, the touched keys are exported to scoreboard\local\filetypes-backup.reg so they can be
restored by hand. Default programs are not changed: only "Open with" lists gain MediaForm while registered.
#>
[CmdletBinding()]
param([string]$Exe = "")
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
if (-not $Exe) { $Exe = Join-Path $root "dist\win-x64\MediaForm.exe" }
if (-not (Test-Path $Exe)) { throw "Build first: scripts\build.ps1 ($Exe is missing)" }
# A copy registered elsewhere (an installed MediaForm) is the owner's: registering and unregistering this one would
# take its registration away.
$registered = (Get-ItemProperty -Path "HKCU:\Software\MediaForm" -Name RegisteredExe -ErrorAction SilentlyContinue).RegisteredExe
if ($registered -and -not $registered.Equals((Resolve-Path $Exe).Path, [StringComparison]::OrdinalIgnoreCase)) {
    throw "Another MediaForm ($registered) is registered on this PC; the file-type test never touches its registration."
}
$out = Join-Path $root "scoreboard\local"
New-Item -ItemType Directory -Force $out | Out-Null

# Every key registration can touch, from the extension lists the program uses (mf-core filetypes.rs).
$src = Get-Content (Join-Path $root "crates\mf-core\src\filetypes.rs") -Raw
function Get-List([string]$name) { ([regex]::Match($src, "pub const $name`: &\[&str\] = &\[(.*?)\];", "Singleline").Groups[1].Value -split ',' | ForEach-Object { $_.Trim().Trim('"') } | Where-Object { $_ }) }
$exts = @(Get-List "VIDEO") + @(Get-List "AUDIO") + @(Get-List "IMAGE")
# Explorer's thumbnails are registered for these, some of which MediaForm does not register to open (DEC-072).
$exts = @($exts + @(Get-List "BY_ENGINE") | Select-Object -Unique)
$thumbsClass = "Software\Classes\CLSID\{6B0E6C52-7D0B-4C0E-9A57-3F1D8E24B9C6}"
$keys = @("Software\Classes\MediaForm.Video", "Software\Classes\MediaForm.Audio", "Software\Classes\MediaForm.Image", "Software\Classes\Applications\MediaForm.exe",
    "Software\MediaForm", "Software\RegisteredApplications", "Software\Microsoft\Windows\CurrentVersion\App Paths\MediaForm.exe",
    "Software\Classes\AppUserModelId\MediaForm.App", $thumbsClass)
$keys += $exts | ForEach-Object { "Software\Classes\.$_" }
$userChoice = $exts | ForEach-Object { "Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.$_" }

function Get-Snapshot([string[]]$list) {
    $snap = [ordered]@{}
    foreach ($k in $list) {
        $path = "Registry::HKEY_CURRENT_USER\$k"
        if (-not (Test-Path -LiteralPath $path)) { $snap[$k] = "<absent>"; continue }
        $lines = @()
        foreach ($item in @(Get-Item -LiteralPath $path) + @(Get-ChildItem -LiteralPath $path -Recurse -ErrorAction SilentlyContinue)) {
            $lines += "[" + $item.Name + "]"
            foreach ($v in $item.GetValueNames() | Sort-Object) { $lines += "  " + $v + "=" + ($item.GetValue($v, $null, 'DoNotExpandEnvironmentNames') -join '|') }
        }
        $snap[$k] = $lines -join "`n"
    }
    return $snap
}

$backup = Join-Path $out "filetypes-backup.reg"
"Windows Registry Editor Version 5.00" | Set-Content $backup -Encoding Unicode
foreach ($k in $keys | Where-Object { Test-Path -LiteralPath "Registry::HKEY_CURRENT_USER\$_" }) {
    $tmp = [IO.Path]::GetTempFileName()
    & reg.exe export "HKCU\$k" $tmp /y | Out-Null
    Get-Content $tmp | Select-Object -Skip 1 | Add-Content $backup -Encoding Unicode
    Remove-Item $tmp
}
"backup of the touched keys: $backup"

$before = Get-Snapshot $keys
$choiceBefore = Get-Snapshot $userChoice
$env:MEDIAFORM_DEV = $null
$p = Start-Process $Exe -ArgumentList "--register" -Wait -PassThru -WindowStyle Hidden
if ($p.ExitCode -ne 0) { throw "--register exited with $($p.ExitCode)" }
$failures = @()
foreach ($e in "mkv", "flac", "jpg") {
    $progid = switch ($e) { "mkv" { "MediaForm.Video" } "flac" { "MediaForm.Audio" } default { "MediaForm.Image" } }
    $owp = Get-ItemProperty -LiteralPath "Registry::HKEY_CURRENT_USER\Software\Classes\.$e\OpenWithProgids" -ErrorAction SilentlyContinue
    if (-not $owp -or -not ($owp.PSObject.Properties.Name -contains $progid)) { $failures += ".$e does not offer $progid" }
}
$cmd = (Get-ItemProperty -LiteralPath "Registry::HKEY_CURRENT_USER\Software\Classes\MediaForm.Video\shell\open\command" -ErrorAction SilentlyContinue).'(default)'
if ($cmd -notlike "*MediaForm.exe*") { $failures += "MediaForm.Video has no open command" }
# Beside mf_thumbs.dll, .jxl has MediaForm's thumbnail handler and .jpg still has Windows'.
if (Test-Path (Join-Path (Split-Path $Exe) "mf_thumbs.dll")) {
    $handler = { param($e) (Get-ItemProperty -LiteralPath "Registry::HKEY_CURRENT_USER\Software\Classes\.$e\ShellEx\{e357fccd-a995-4576-b01f-234630154e96}" -ErrorAction SilentlyContinue).'(default)' }
    $server = (Get-ItemProperty -LiteralPath "Registry::HKEY_CURRENT_USER\$thumbsClass\InprocServer32" -ErrorAction SilentlyContinue).'(default)'
    if ((& $handler "jxl") -ne (Split-Path $thumbsClass -Leaf)) { $failures += ".jxl has no thumbnail handler" }
    if ((& $handler "jpg") -eq (Split-Path $thumbsClass -Leaf)) { $failures += ".jpg lost Windows' thumbnails" }
    if (-not $server -or -not (Test-Path $server)) { $failures += "the thumbnail handler's library is not registered" }
}
$app = (Get-ItemProperty -LiteralPath "Registry::HKEY_CURRENT_USER\Software\RegisteredApplications" -ErrorAction SilentlyContinue).MediaForm
if (-not $app) { $failures += "RegisteredApplications has no MediaForm entry" }
"registered: " + $(if ($failures) { $failures -join '; ' } else { "MediaForm offered for .mkv, .flac and .jpg; capabilities registered" })

$p = Start-Process $Exe -ArgumentList "--unregister" -Wait -PassThru -WindowStyle Hidden
if ($p.ExitCode -ne 0) { $failures += "--unregister exited with $($p.ExitCode)" }
$after = Get-Snapshot $keys
$choiceAfter = Get-Snapshot $userChoice
$diff = @($keys | Where-Object { $before[$_] -ne $after[$_] })
$choiceDiff = @($userChoice | Where-Object { $choiceBefore[$_] -ne $choiceAfter[$_] })
foreach ($k in $diff) { $failures += "not restored: HKCU\$k" }
foreach ($k in $choiceDiff) { $failures += "changed: HKCU\$k (UserChoice must never be written)" }
"keys compared: $($keys.Count); not restored: $($diff.Count); UserChoice keys changed: $($choiceDiff.Count)"
if ($failures) { "FAIL G4.3: " + ($failures -join '; '); exit 1 } else { "PASS G4.3: registration and removal leave the registry as it was" }
