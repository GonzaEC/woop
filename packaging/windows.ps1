# Makes the package for Windows from a program already built: a zip with
# the program, its installer and its licences.
#
#   pwsh packaging/windows.ps1 -Version 0.1.0 -Program target/release/woop.exe -Out dist
param(
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$Program,
    [Parameter(Mandatory)][string]$Out
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$name = "woop-$Version-windows-x86_64"
$staging = Join-Path ([System.IO.Path]::GetTempPath()) "woop-package-$PID\$name"
New-Item -ItemType Directory -Force $staging | Out-Null
$files = [ordered]@{
    'woop.exe'                  = $Program
    'woop.ico'                  = Join-Path $root 'crates\woop-app\icons\woop.ico'
    'LICENSE.txt'               = Join-Path $root 'LICENSE'
    'Inter-LICENSE.txt'         = Join-Path $root 'crates\woop-app\fonts\Inter-LICENSE.txt'
    'JetBrainsMono-LICENSE.txt' = Join-Path $root 'crates\woop-app\fonts\JetBrainsMono-LICENSE.txt'
    'install.ps1'               = Join-Path $root 'installer\windows\install.ps1'
    'uninstall.ps1'             = Join-Path $root 'installer\windows\uninstall.ps1'
    'README.txt'                = Join-Path $PSScriptRoot 'windows-readme.txt'
}
foreach ($file in $files.Keys) {
    Copy-Item -LiteralPath $files[$file] -Destination (Join-Path $staging $file)
}
Set-Content -LiteralPath (Join-Path $staging 'VERSION.txt') -Value $Version -Encoding ascii
New-Item -ItemType Directory -Force $Out | Out-Null
$zip = Join-Path (Resolve-Path $Out).Path "$name.zip"
if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip }
Compress-Archive -Path $staging -DestinationPath $zip
Remove-Item -LiteralPath (Split-Path $staging) -Recurse -Force
Write-Output $zip
