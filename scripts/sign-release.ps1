param(
    [Parameter(Mandatory = $true)][string[]]$Files,
    [string]$Timestamp = "http://timestamp.digicert.com"
)
$ErrorActionPreference = "Stop"

if (-not $env:SIGNING_PFX) { throw "SIGNING_PFX is empty" }
$signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" |
    Sort-Object { [version]$_.Directory.Parent.Name } |
    Select-Object -Last 1
if (-not $signtool) { throw "signtool not found" }

$pfx = Join-Path ([System.IO.Path]::GetTempPath()) "graft-$([guid]::NewGuid()).pfx"
$certificate = $null
try {
    [System.IO.File]::WriteAllBytes($pfx, [System.Convert]::FromBase64String($env:SIGNING_PFX))
    $password = New-Object System.Security.SecureString
    foreach ($character in "$env:SIGNING_PASSWORD".ToCharArray()) { $password.AppendChar($character) }
    $certificate = Import-PfxCertificate -FilePath $pfx -CertStoreLocation Cert:\CurrentUser\My -Password $password |
        Where-Object HasPrivateKey |
        Select-Object -First 1
    if (-not $certificate) { throw "the file holds no certificate with a private key" }

    & $signtool.FullName sign /sha1 $certificate.Thumbprint /fd sha256 /tr $Timestamp /td sha256 /d Graft @Files
    if ($LASTEXITCODE -ne 0) { throw "signtool failed" }

    foreach ($file in $Files) {
        $signature = Get-AuthenticodeSignature $file
        if ($signature.SignerCertificate.Thumbprint -ne $certificate.Thumbprint) { throw "$file is not signed by the stored certificate" }
        if ($signature.Status -in "NotSigned", "HashMismatch") { throw "$file has signature status $($signature.Status)" }
        if (-not $signature.TimeStamperCertificate) { throw "$file has no timestamp" }
        "$file signed by $($certificate.Subject), status $($signature.Status)"
    }
}
finally {
    if ($certificate) { Remove-Item "Cert:\CurrentUser\My\$($certificate.Thumbprint)" -DeleteKey }
    if (Test-Path $pfx) { Remove-Item $pfx }
}
