# Authenticode-sign one file with the code-signing certificate in
# WINDOWS_CERT_PFX_FILE (a .pfx path) and WINDOWS_CERT_PASSWORD, with an
# RFC 3161 timestamp. Used by CI for waypoint.exe and by installer.nsi
# (/DSIGN) for the installer and its uninstaller.
param([Parameter(Mandatory)][string]$File)
$ErrorActionPreference = 'Stop'
if (-not $env:WINDOWS_CERT_PFX_FILE) { throw 'WINDOWS_CERT_PFX_FILE is not set' }
$tool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\signtool.exe" -ErrorAction SilentlyContinue |
    Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1
if (-not $tool) { throw 'signtool.exe not found (install the Windows SDK)' }
$ts = if ($env:WINDOWS_TIMESTAMP_URL) { $env:WINDOWS_TIMESTAMP_URL } else { 'http://timestamp.digicert.com' }
& $tool.FullName sign /fd SHA256 /td SHA256 /tr $ts /f $env:WINDOWS_CERT_PFX_FILE /p $env:WINDOWS_CERT_PASSWORD $File
if ($LASTEXITCODE) { throw "signtool failed ($LASTEXITCODE) on $File" }
