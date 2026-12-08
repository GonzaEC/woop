# Makes the setup program for Windows from a program already built, with
# Inno Setup 6 (ADR 0070):
#
#   pwsh packaging/windows-setup.ps1 -Version 0.2.0 -Program target/release/woop.exe -Out dist
#
# The compiler is the one installed in its usual folder (it comes with the
# Windows runners of GitHub), taken by its full path and only when signed by
# its publisher and at least 6.3; -Compiler names another one.
param(
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$Program,
    [Parameter(Mandatory)][string]$Out,
    [string]$Compiler = (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe')
)
$ErrorActionPreference = 'Stop'
if ($Version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+$') { throw "$Version is not a version." }
if (-not (Test-Path -LiteralPath $Compiler)) { throw "Inno Setup 6 was not found at $Compiler." }
$signature = Get-AuthenticodeSignature -LiteralPath $Compiler
if ($signature.Status -ne 'Valid') {
    throw "The signature of $Compiler is not valid: $($signature.Status)."
}
# Signed by the publisher of Inno Setup, not merely by anyone.
$publisher = 'O=Pyrsys B.V.'
if (($signature.SignerCertificate.Subject -split ', ') -notcontains $publisher) {
    throw "$Compiler is not signed by the publisher of Inno Setup ($publisher)."
}
$found = [version](Get-Item -LiteralPath $Compiler).VersionInfo.FileVersion
# 6.3 at least: older setups load libraries from their own folder, where a
# download could have left one, and know no x64compatible.
if ($found -lt [version]'6.3' -or $found -ge [version]'7.0') {
    throw "Inno Setup $found is not 6.3 or a later 6."
}
Write-Output "Inno Setup $found`: $Compiler, signed by $($signature.SignerCertificate.Subject)"

$script = Join-Path $PSScriptRoot 'woop.iss'
$Program = (Resolve-Path -LiteralPath $Program).Path
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path -LiteralPath $Out).Path
& $Compiler /Q "/DVersion=$Version" "/DProgram=$Program" "/DOutputDir=$Out" $script
if ($LASTEXITCODE -ne 0) { throw 'Inno Setup failed.' }
$setup = Join-Path $Out "woop-$Version-windows-x86_64-setup.exe"
if (-not (Test-Path -LiteralPath $setup)) { throw "Inno Setup left nothing at $setup." }
Write-Output $setup
