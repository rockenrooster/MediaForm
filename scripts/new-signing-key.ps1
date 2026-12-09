<#
.SYNOPSIS
Creates MediaForm's update-signing key pair (plans/03-platform-release.md §9, owner action O8). Run once, by the owner.

.DESCRIPTION
- An RSA-3072 key pair. Refuses to run if a key already exists: a private key in keys\, or a real public key already
  committed in crates\mf-core\src\update\public_key.pem.
- The private key (PKCS#8 PEM) goes to keys\mediaform-update-signing.private.pem, which git ignores. Back it up off
  this PC: it is the only copy, and a lost key means installed copies can never update again.
- The public key replaces crates\mf-core\src\update\public_key.pem, to be committed: every build trusts only it.
- With -SetSecret (once the repository exists and `gh` is signed in) the private key is also stored as the Actions
  secret MEDIAFORM_UPDATE_SIGNING_PRIVATE_KEY_PEM, which the release workflow signs with.
Never run it again after a build has been installed anywhere: those copies would reject every later update.
No other script or build creates a key (AGENTS.md).

.EXAMPLE
scripts\new-signing-key.ps1
scripts\new-signing-key.ps1 -SetSecret
#>
[CmdletBinding()]
param([switch]$SetSecret)
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
$keys = Join-Path $root "keys"
$private = Join-Path $keys "mediaform-update-signing.private.pem"
$public = Join-Path $root "crates\mf-core\src\update\public_key.pem"

if (Test-Path $private) { throw "A private key already exists ($private). Refusing to make another." }
if ((Get-Content $public -Raw) -notmatch 'NO KEY YET') { throw "A public key is already committed ($public). Refusing to make another." }
& git -C $root check-ignore -q "keys/mediaform-update-signing.private.pem"
if ($LASTEXITCODE -ne 0) { throw "keys\ is not ignored by git; refusing to write a private key there." }

New-Item -ItemType Directory -Force $keys | Out-Null
$rsa = [System.Security.Cryptography.RSA]::Create(3072)
try {
    [IO.File]::WriteAllText($private, $rsa.ExportPkcs8PrivateKeyPem())
    [IO.File]::WriteAllText($public, $rsa.ExportSubjectPublicKeyInfoPem() + "`n")
    # Round trip: a test manifest signed with the private key verifies with the public key just written.
    $bytes = [Text.Encoding]::UTF8.GetBytes('{"schemaVersion":1}')
    $signature = $rsa.SignData($bytes, [Security.Cryptography.HashAlgorithmName]::SHA256, [Security.Cryptography.RSASignaturePadding]::Pkcs1)
    $check = [System.Security.Cryptography.RSA]::Create()
    try {
        $check.ImportFromPem((Get-Content $public -Raw))
        if (-not $check.VerifyData($bytes, $signature, [Security.Cryptography.HashAlgorithmName]::SHA256, [Security.Cryptography.RSASignaturePadding]::Pkcs1)) {
            throw "The new key pair did not verify its own signature."
        }
    } finally { $check.Dispose() }
} finally { $rsa.Dispose() }

if ($SetSecret) {
    Get-Content $private -Raw | & gh secret set MEDIAFORM_UPDATE_SIGNING_PRIVATE_KEY_PEM --repo rockenrooster/MediaForm
    if ($LASTEXITCODE -ne 0) { throw "gh secret set failed; run it again once the repository exists: Get-Content '$private' -Raw | gh secret set MEDIAFORM_UPDATE_SIGNING_PRIVATE_KEY_PEM --repo rockenrooster/MediaForm" }
    Write-Host "Stored as the Actions secret MEDIAFORM_UPDATE_SIGNING_PRIVATE_KEY_PEM." -ForegroundColor Green
}
Write-Host "Private key: $private" -ForegroundColor Yellow
Write-Host "  Back this file up off this PC now. It is the only copy." -ForegroundColor Yellow
Write-Host "Public key:  $public (commit it; every build from now on trusts only this key)" -ForegroundColor Green
