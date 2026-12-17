<#
.SYNOPSIS
Prepares a release (plans/03-platform-release.md §10): checks, VERSION, changelog, commit and tag; asks before pushing.

.DESCRIPTION
Refuses unless the working tree is clean, the update key has been made (owner action O8), the version is newer than
VERSION, the tag does not exist yet, and `scripts\gate.ps1 release` passes. Then writes VERSION, turns the changelog's
"Unreleased" notes into "## x.y.z.w - <date>", commits, tags vx.y.z.w, and asks before pushing the branch and the tag.
The push starts the release workflow (.github\workflows\release.yml), which builds, signs and publishes.

.EXAMPLE
scripts\release.ps1 -Version 1.0.0.0
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+\.\d+$')][string]$Version
)
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
Push-Location $root
try {
    # Not named "Git": PowerShell finds functions before programs, whatever the case, so `& git` inside it called
    # itself until the call depth overflowed, at the first git call of the script.
    function Invoke-Git { & git @args; if ($LASTEXITCODE -ne 0) { throw "git $($args -join ' ') failed" } }
    $tag = "v$Version"
    if (& git status --porcelain) { throw "The working tree has changes; commit or stash them first." }
    if ((Get-Content "crates\mf-core\src\update\public_key.pem" -Raw) -match 'NO KEY YET') { throw "There is no update key yet: the owner runs scripts\new-signing-key.ps1 once (O8)." }
    $current = [version](Get-Content VERSION -Raw).Trim()
    if ([version]$Version -le $current) { throw "$Version is not newer than VERSION ($current)." }
    & git rev-parse -q --verify "refs/tags/$tag" *> $null
    if ($LASTEXITCODE -eq 0) { throw "The tag $tag already exists." }

    & (Join-Path $PSScriptRoot "gate.ps1") release
    if ($LASTEXITCODE -ne 0) { throw "gate.ps1 release failed; nothing was changed." }
    # The gate writes its scoreboard entry; it is part of the release commit.

    [IO.File]::WriteAllText((Join-Path $root "VERSION"), "$Version`n")
    $changelog = Join-Path $root "CHANGELOG.md"
    $text = Get-Content $changelog -Raw
    $m = [regex]::Match($text, '(?ms)^## Unreleased\s*?\r?\n(.*?)(?=^## |\z)')
    $notes = if ($m.Success) { @(($m.Groups[1].Value -split '\r?\n') | Where-Object { $_.Trim() }) } else { @() }
    if ($notes.Count -eq 0) { throw "CHANGELOG.md has no notes under '## Unreleased'." }
    $block = "## Unreleased`n`n## $Version - $(Get-Date -Format 'yyyy-MM-dd')`n`n" + ($notes -join "`n") + "`n`n"
    Set-Content $changelog -Value ($text.Substring(0, $m.Index) + $block + $text.Substring($m.Index + $m.Length)) -NoNewline -Encoding utf8NoBOM

    Invoke-Git add -A
    Invoke-Git commit -m "Release $tag"
    Invoke-Git tag $tag
    $branch = (& git branch --show-current).Trim()
    Write-Host "Committed and tagged $tag on $branch." -ForegroundColor Green
    $answer = Read-Host "Push $branch and $tag to origin now? This publishes the release. Type yes to push"
    if ($answer -eq "yes") {
        Invoke-Git push origin $branch
        Invoke-Git push origin $tag
        Write-Host "Pushed. The release workflow builds, signs and publishes $tag." -ForegroundColor Green
    } else {
        Write-Host "Not pushed. Later: git push origin $branch; git push origin $tag" -ForegroundColor Yellow
    }
}
finally {
    Pop-Location
}
