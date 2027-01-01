$ErrorActionPreference = "Stop"

$made = New-SelfSignedCertificate -Type CodeSigningCert -Subject "CN=Graft signing check" -CertStoreLocation Cert:\CurrentUser\My
$pfx = Join-Path $env:RUNNER_TEMP "check.pfx"
$secret = "check-$([guid]::NewGuid())"
$password = New-Object System.Security.SecureString
foreach ($character in $secret.ToCharArray()) { $password.AppendChar($character) }
$null = Export-PfxCertificate -Cert $made -FilePath $pfx -Password $password
Remove-Item "Cert:\CurrentUser\My\$($made.Thumbprint)" -DeleteKey

$copy = Join-Path $env:RUNNER_TEMP "graft-to-sign.exe"
Copy-Item (Join-Path $env:RUNNER_TEMP "a\target\release\graft.exe") $copy
$env:SIGNING_PFX = [System.Convert]::ToBase64String([System.IO.File]::ReadAllBytes($pfx))
$env:SIGNING_PASSWORD = $secret
./scripts/sign-release.ps1 -Files $copy

$signature = Get-AuthenticodeSignature $copy
if ($signature.SignerCertificate.Subject -ne "CN=Graft signing check") { throw "the copy is not signed" }
if (Test-Path "Cert:\CurrentUser\My\$($made.Thumbprint)") { throw "the certificate was left in the store" }
