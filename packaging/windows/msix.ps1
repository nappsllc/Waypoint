# Build dist\waypoint-<version>-x64.msix for the Microsoft Store (unsigned:
# the Store signs it). Identity (Partner Center > Product identity) from env:
#   MSIX_IDENTITY_NAME, MSIX_PUBLISHER (CN=...), MSIX_PUBLISHER_DISPLAY
# Optional sideload copy: MSIX_SIGN_PFX (base64 .pfx whose subject equals
# MSIX_PUBLISHER) + MSIX_SIGN_PASSWORD -> dist\waypoint-<version>-x64-sideload.msix
$ErrorActionPreference = 'Stop'
Set-Location (Resolve-Path (Join-Path $PSScriptRoot '..\..'))

$v = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
if ($v -notmatch '^\d+\.\d+\.\d+$') { throw "MSIX needs a plain x.y.z version, got '$v'" }
New-Item -ItemType Directory -Force dist | Out-Null
$out = "dist\waypoint-$v-x64.msix"
$signed = "dist\waypoint-$v-x64-sideload.msix"
foreach ($f in $out, $signed) { if (Test-Path $f) { Remove-Item $f -Force } }
$exe = 'target\release\waypoint.exe'
if (-not (Test-Path $exe)) { throw "$exe missing (cargo build --release first)" }

function Or($a, $b) { if ($a) { $a } else { $b } }
$name = Or $env:MSIX_IDENTITY_NAME 'nappsllc.waypoint.dev'
$pub = Or $env:MSIX_PUBLISHER 'CN=nappsllc-dev'
$disp = Or $env:MSIX_PUBLISHER_DISPLAY 'PowerNapps'
$esc = { param($s) [System.Security.SecurityElement]::Escape($s) }

$stage = 'dist\stage-msix'
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force "$stage\Assets" | Out-Null
Copy-Item $exe $stage
Copy-Item LICENSE "$stage\LICENSE.txt"
Copy-Item NOTICE "$stage\NOTICE.txt"
Copy-Item THIRD_PARTY_NOTICES.md $stage
Copy-Item packaging\windows\msix-assets\*.png "$stage\Assets"
$manifest = (Get-Content packaging\windows\AppxManifest.xml.in -Raw).
    Replace('@IDENTITY_NAME@', (& $esc $name)).
    Replace('@PUBLISHER@', (& $esc $pub)).
    Replace('@PUBLISHER_DISPLAY@', (& $esc $disp)).
    Replace('@VERSION@', "$v.0")
Set-Content -Path "$stage\AppxManifest.xml" -Value $manifest -Encoding utf8

$bin = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" -ErrorAction SilentlyContinue |
    Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1
if (-not $bin) { throw 'makeappx.exe not found (install the Windows 10/11 SDK)' }
$sdk = $bin.DirectoryName

# The images have qualified names (scale-200, targetsize-24_altform-unplated,
# ...), which Windows only finds through resources.pri; without it the
# taskbar falls back to the plain logo on a plated square.
$pricfg = 'dist\priconfig.xml'
& "$sdk\makepri.exe" createconfig /cf $pricfg /dq lang-en-US /pv 10.0.0 /o
if ($LASTEXITCODE) { throw "makepri createconfig failed ($LASTEXITCODE)" }
# One resources.pri: per-scale and per-language packs are for bundles.
$x = [xml](Get-Content $pricfg -Raw)
$x.SelectNodes('//packaging') | ForEach-Object { [void]$_.ParentNode.RemoveChild($_) }
$x.Save((Resolve-Path $pricfg).Path)
& "$sdk\makepri.exe" new /pr $stage /cf $pricfg /mn "$stage\AppxManifest.xml" /of "$stage\resources.pri" /o
if ($LASTEXITCODE) { throw "makepri new failed ($LASTEXITCODE)" }
Remove-Item $pricfg -Force

& "$sdk\makeappx.exe" pack /o /d $stage /p $out
if ($LASTEXITCODE) { throw "makeappx failed ($LASTEXITCODE)" }
Write-Host "wrote $out"

if ($env:MSIX_SIGN_PFX) {
    $pfx = Join-Path ([System.IO.Path]::GetTempPath()) 'waypoint-sideload.pfx'
    try {
        [System.IO.File]::WriteAllBytes($pfx, [Convert]::FromBase64String($env:MSIX_SIGN_PFX))
        Copy-Item $out $signed -Force
        & "$sdk\signtool.exe" sign /fd SHA256 /f $pfx /p $env:MSIX_SIGN_PASSWORD $signed
        if ($LASTEXITCODE) { throw "signtool failed ($LASTEXITCODE)" }
    } finally {
        Remove-Item $pfx -Force -ErrorAction SilentlyContinue
    }
    Write-Host "wrote $signed"
}
