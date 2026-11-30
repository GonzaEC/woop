# Builds Woop and installs it for the current user: no administrator, no
# downloads beyond the crates the build needs. Run it again to update.
#
#   powershell -ExecutionPolicy Bypass -File installer\windows\install.ps1
#
# -Destination installs elsewhere; -NoRegister copies the files only, without
# the Start menu and the list of installed programs.
param(
    [string]$Destination = (Join-Path $env:LOCALAPPDATA 'Programs\Woop'),
    [switch]$NoRegister
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$Destination = [System.IO.Path]::GetFullPath($Destination)

# Never over a folder that holds something else.
$marker = Join-Path $Destination 'woop.exe'
if ((Test-Path $Destination) -and -not (Test-Path $marker) -and (Get-ChildItem $Destination -Force)) {
    throw "$Destination is not empty and is not an installation of Woop."
}
$running = Get-Process woop -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $marker }
if ($running) { throw 'Woop is open. Close it and run this again.' }

# cargo by its full path, not by a name looked up in the current directory.
$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not (Test-Path $cargo)) { throw "Rust is needed to build Woop; cargo was not found at $cargo." }
$stack = $env:RUST_MIN_STACK
$env:RUST_MIN_STACK = '67108864'
try {
    Write-Output 'Building Woop. The first time takes several minutes.'
    & $cargo build --release --locked -p woop-app --manifest-path (Join-Path $root 'Cargo.toml')
    if ($LASTEXITCODE -ne 0) { throw 'The build failed.' }
} finally {
    $env:RUST_MIN_STACK = $stack
}
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }

New-Item -ItemType Directory -Force $Destination | Out-Null
$files = [ordered]@{
    'woop.exe'          = Join-Path $target 'release\woop.exe'
    'woop.ico'          = Join-Path $root 'crates\woop-app\icons\woop.ico'
    'LICENSE.txt'       = Join-Path $root 'LICENSE'
    'Inter-LICENSE.txt' = Join-Path $root 'crates\woop-app\fonts\Inter-LICENSE.txt'
    'uninstall.ps1'     = Join-Path $PSScriptRoot 'uninstall.ps1'
}
foreach ($name in $files.Keys) {
    Copy-Item -LiteralPath $files[$name] -Destination (Join-Path $Destination $name) -Force
}

if (-not $NoRegister) {
    $shell = New-Object -ComObject WScript.Shell
    $programs = [Environment]::GetFolderPath('Programs')
    $link = $shell.CreateShortcut((Join-Path $programs 'Woop.lnk'))
    $link.TargetPath = $marker
    $link.WorkingDirectory = $env:USERPROFILE
    $link.IconLocation = (Join-Path $Destination 'woop.ico') + ',0'
    $link.Description = 'Terminal'
    $link.Save()

    $version = (Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version = "([^"]+)"').Matches[0].Groups[1].Value
    $key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Woop'
    $powershell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    $uninstall = '"{0}" -NoProfile -ExecutionPolicy Bypass -File "{1}"' -f $powershell, (Join-Path $Destination 'uninstall.ps1')
    New-Item -Path $key -Force | Out-Null
    $values = @{
        DisplayName     = 'Woop'
        DisplayVersion  = $version
        DisplayIcon     = Join-Path $Destination 'woop.ico'
        InstallLocation = $Destination
        UninstallString = $uninstall
        NoModify        = 1
        NoRepair        = 1
    }
    foreach ($name in $values.Keys) { Set-ItemProperty -Path $key -Name $name -Value $values[$name] }
}
Write-Output "Woop is installed in $Destination"
if (-not $NoRegister) { Write-Output 'Find it in the Start menu.' }
