<#
.SYNOPSIS
Gate G7.3 (plans/04-quality.md): install, upgrade over itself and uninstall, all silent. Files only under the
program folder; file-type registration added, then removed to the exact prior state; %APPDATA%\MediaForm untouched
by the uninstall.

.DESCRIPTION
Uses dist\MediaForm-Setup.exe (scripts\build.ps1 -Installer; built here unless -SkipBuild). Installs into the
installer's own per-user folder, %LOCALAPPDATA%\Programs\MediaForm, with its default tasks (file types on, desktop
shortcut off) and /NOLAUNCH, so no window opens. Refuses to run when MediaForm is already installed there: an owner's
copy is never touched. Always uninstalls at the end. Writes scoreboard\local\installer.txt.
#>
[CmdletBinding()]
param([switch]$SkipBuild)
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
$setup = Join-Path $root "dist\MediaForm-Setup.exe"
$appDir = Join-Path $env:LOCALAPPDATA "Programs\MediaForm"
$uninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{7C526CFF-4677-4054-BDC4-4DCDFF987AC8}_is1"
$shortcut = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\MediaForm.lnk"
$data = Join-Path $env:APPDATA "MediaForm"
if ((Test-Path $appDir) -or (Test-Path $uninstallKey)) { throw "MediaForm is installed on this PC; the installer test never touches an installed copy." }
if (-not $SkipBuild) {
    & (Join-Path $PSScriptRoot "build.ps1") -Installer
    if ($LASTEXITCODE -ne 0) { throw "build.ps1 -Installer failed" }
}
if (-not (Test-Path $setup)) { throw "dist\MediaForm-Setup.exe is missing (scripts\build.ps1 -Installer)." }

# The registry keys registration can touch (as scripts\test-filetypes.ps1, G4.3).
$src = Get-Content (Join-Path $root "crates\mf-core\src\filetypes.rs") -Raw
function Get-List([string]$name) { ([regex]::Match($src, "pub const $name`: &\[&str\] = &\[(.*?)\];", "Singleline").Groups[1].Value -split ',' | ForEach-Object { $_.Trim().Trim('"') } | Where-Object { $_ }) }
$exts = @(Get-List "VIDEO") + @(Get-List "AUDIO") + @(Get-List "IMAGE")
# Explorer's thumbnails are registered for these, some of which MediaForm does not register to open (DEC-072).
$exts = @($exts + @(Get-List "BY_ENGINE") | Select-Object -Unique)
$thumbsClass = "Software\Classes\CLSID\{6B0E6C52-7D0B-4C0E-9A57-3F1D8E24B9C6}"
$keys = @("Software\Classes\MediaForm.Video", "Software\Classes\MediaForm.Audio", "Software\Classes\MediaForm.Image", "Software\Classes\Applications\MediaForm.exe",
    "Software\MediaForm", "Software\RegisteredApplications", "Software\Microsoft\Windows\CurrentVersion\App Paths\MediaForm.exe",
    "Software\Classes\AppUserModelId\MediaForm.App", $thumbsClass) + @($exts | ForEach-Object { "Software\Classes\.$_" })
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
function Get-Folder([string]$dir) { if (Test-Path $dir) { @(Get-ChildItem $dir -Recurse -File | ForEach-Object { "$($_.FullName.Substring($dir.Length))=$((Get-FileHash $_.FullName).Hash)" }) } else { @() } }

$results = [System.Collections.Generic.List[string]]::new()
function Report([string]$Name, [bool]$Ok, [string]$Detail) {
    $line = "{0} {1}: {2}" -f $(if ($Ok) { "PASS" } else { "FAIL" }), $Name, $Detail
    $results.Add($line)
    Write-Host $line -ForegroundColor $(if ($Ok) { "Green" } else { "Red" })
}
function Invoke-Setup([string[]]$Arguments) {
    # WaitForExit on the installer itself (Start-Process -Wait would also wait for anything it starts).
    $p = Start-Process $setup -ArgumentList $Arguments -PassThru
    $p.WaitForExit()
    return $p.ExitCode
}
# Every file the build put in dist\win-x64's top level (the program, the engine, notices, build-info.json), plus the
# uninstaller; at least the program and the engine.
$expected = @(Get-ChildItem (Join-Path $root "dist\win-x64") -File | ForEach-Object Name) + @("unins000.dat", "unins000.exe") | Sort-Object
foreach ($must in "MediaForm.exe", "libmpv-2.dll", "mf_jxl.dll", "mf_thumbs.dll", "LICENSE.txt", "THIRD-PARTY-NOTICES.md") { if ($expected -notcontains $must) { throw "dist\win-x64 has no $($must): run scripts\build.ps1 -Installer first." } }

# The owner's data folder is compared before and after; if it does not exist, a marker stands in for it.
$createdData = -not (Test-Path $data)
if ($createdData) { New-Item -ItemType Directory -Force $data | Out-Null; Set-Content (Join-Path $data "installer-test.marker") "kept by uninstall" }
$dataBefore = Get-Folder $data
$regBefore = Get-Snapshot $keys
$choiceBefore = Get-Snapshot $userChoice
$saved = @{}; foreach ($n in "MEDIAFORM_DEV", "MEDIAFORM_DEV_OFFSCREEN") { $saved[$n] = [Environment]::GetEnvironmentVariable($n); [Environment]::SetEnvironmentVariable($n, $null) }
try {
    $code = Invoke-Setup @("/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/NOLAUNCH")
    $files = @(Get-ChildItem $appDir -File -ErrorAction SilentlyContinue | ForEach-Object Name | Sort-Object)
    # The only folder is the shipped shader cache (DEC-035).
    $extra = @(Get-ChildItem $appDir -Recurse -Directory -ErrorAction SilentlyContinue | Where-Object Name -ne "shader-cache").Count
    $owp = Get-ItemProperty -LiteralPath "Registry::HKEY_CURRENT_USER\Software\Classes\.mkv\OpenWithProgids" -ErrorAction SilentlyContinue
    $registered = $owp -and ($owp.PSObject.Properties.Name -contains "MediaForm.Video")
    $running = @(Get-Process MediaForm -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$appDir*" }).Count
    # The shader cache installed is the one the build ships (DEC-035, DEC-045).
    $seedShipped = @(Get-ChildItem (Join-Path $root "dist\win-x64\shader-cache") -File -ErrorAction SilentlyContinue).Count
    $seedInstalled = @(Get-ChildItem (Join-Path $appDir "shader-cache") -File -ErrorAction SilentlyContinue).Count
    Report "install" ($code -eq 0 -and (Compare-Object $files $expected) -eq $null -and $extra -eq 0 -and $seedInstalled -eq $seedShipped -and $seedShipped -gt 0 -and $registered -and (Test-Path $shortcut) -and $running -eq 0) "exit $code; files: $($files -join ', '); shader cache: $seedInstalled of $seedShipped entries; registered for .mkv: $registered; Start menu entry: $(Test-Path $shortcut); started: $running"

    $firstExe = (Get-FileHash (Join-Path $appDir "MediaForm.exe")).Hash
    $code = Invoke-Setup @("/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/NOLAUNCH")
    $files2 = @(Get-ChildItem $appDir -File -ErrorAction SilentlyContinue | ForEach-Object Name | Sort-Object)
    $same = (Get-FileHash (Join-Path $appDir "MediaForm.exe")).Hash -eq $firstExe
    Report "upgrade over itself" ($code -eq 0 -and (Compare-Object $files2 $expected) -eq $null -and $same) "exit $code; files unchanged: $((Compare-Object $files2 $expected) -eq $null); program the same: $same"

    $u = Start-Process (Join-Path $appDir "unins000.exe") -ArgumentList "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART" -PassThru
    $u.WaitForExit()
    $deadline = (Get-Date).AddSeconds(20)
    while ((Test-Path $appDir) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 250 }
    $regAfter = Get-Snapshot $keys
    $choiceAfter = Get-Snapshot $userChoice
    $notRestored = @($keys | Where-Object { $regBefore[$_] -ne $regAfter[$_] })
    $choiceChanged = @($userChoice | Where-Object { $choiceBefore[$_] -ne $choiceAfter[$_] })
    $dataAfter = Get-Folder $data
    $dataKept = (Compare-Object $dataBefore $dataAfter) -eq $null
    Report "uninstall" ((-not (Test-Path $appDir)) -and -not (Test-Path $uninstallKey) -and -not (Test-Path $shortcut) -and $notRestored.Count -eq 0 -and $choiceChanged.Count -eq 0 -and $dataKept) "program folder removed: $(-not (Test-Path $appDir)); uninstall entry removed: $(-not (Test-Path $uninstallKey)); Start menu entry removed: $(-not (Test-Path $shortcut)); keys not restored: $($notRestored.Count) of $($keys.Count); UserChoice changed: $($choiceChanged.Count); %APPDATA%\MediaForm unchanged: $dataKept"
}
finally {
    if (Test-Path (Join-Path $appDir "unins000.exe")) { $u = Start-Process (Join-Path $appDir "unins000.exe") -ArgumentList "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART" -PassThru; $u.WaitForExit() }
    foreach ($n in $saved.Keys) { [Environment]::SetEnvironmentVariable($n, $saved[$n]) }
    if ($createdData) { Remove-Item $data -Recurse -Force -ErrorAction SilentlyContinue }
}
$out = Join-Path $root "scoreboard\local\installer.txt"
$results | Set-Content $out -Encoding utf8NoBOM
$failed = @($results | Where-Object { $_ -like "FAIL*" }).Count
Write-Host "installer: $($results.Count - $failed) passed, $failed failed"
if ($failed -gt 0) { exit 1 }
