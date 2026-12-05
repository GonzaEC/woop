# Removes the installation this script is in. Only the files the installer
# put there are deleted; settings and remembered sessions stay.
$ErrorActionPreference = 'Stop'
$folder = $PSScriptRoot
$program = Join-Path $folder 'woop.exe'
if (Get-Process woop -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $program }) {
    throw 'Woop is open. Close it and run this again.'
}

# The shortcut and the entry, only if they are of this installation.
$link = Join-Path ([Environment]::GetFolderPath('Programs')) 'Woop.lnk'
if (Test-Path -LiteralPath $link) {
    $shell = New-Object -ComObject WScript.Shell
    if ($shell.CreateShortcut($link).TargetPath -eq $program) {
        Remove-Item -LiteralPath $link -Confirm:$false
    }
}
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Woop'
if ((Test-Path $key) -and (Get-ItemProperty $key).InstallLocation -eq $folder) {
    Remove-Item -Path $key -Recurse -Confirm:$false
}
$identity = 'HKCU:\Software\Classes\AppUserModelId\Woop.Terminal'
if ((Test-Path $identity) -and (Get-ItemProperty $identity).IconUri -eq (Join-Path $folder 'woop.ico')) {
    Remove-Item -Path $identity -Recurse -Confirm:$false
}

foreach ($name in 'woop.exe', 'woop.ico', 'LICENSE.txt', 'Inter-LICENSE.txt', 'JetBrainsMono-LICENSE.txt', 'uninstall.ps1') {
    $file = Join-Path $folder $name
    if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file -Force -Confirm:$false }
}
# Not with anything else in it.
if (-not (Get-ChildItem -LiteralPath $folder -Force)) {
    Set-Location $env:SystemRoot
    Remove-Item -LiteralPath $folder -Confirm:$false
}
Write-Output 'Woop was removed. Your settings were kept.'
