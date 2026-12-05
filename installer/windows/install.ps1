# Installs Woop for the current user: no administrator. Run it again to
# update.
#
# From a package, it installs the program next to it:
#
#   powershell -ExecutionPolicy Bypass -File install.ps1
#
# From the repository, it builds it first, with no downloads beyond the
# crates the build needs:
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
$Destination = [System.IO.Path]::GetFullPath($Destination)
# A package holds the program next to this script.
$packaged = Test-Path -LiteralPath (Join-Path $PSScriptRoot 'woop.exe')
if ($packaged -and [System.IO.Path]::GetFullPath($PSScriptRoot).TrimEnd('\') -eq $Destination.TrimEnd('\')) {
    throw 'Woop cannot be installed into the folder of its own package.'
}

# Never over a folder that holds something else.
$marker = Join-Path $Destination 'woop.exe'
$own = 'woop.exe', 'woop.ico', 'LICENSE.txt', 'Inter-LICENSE.txt', 'JetBrainsMono-LICENSE.txt', 'uninstall.ps1'
$foreign = if (Test-Path -LiteralPath $Destination) { Get-ChildItem -LiteralPath $Destination -Force } else { @() }
$foreign = $foreign | Where-Object { $_.Name -notin $own }
if ($foreign) {
    throw "$Destination holds files that are not of Woop."
}
$running = Get-Process woop -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $marker }
if ($running) { throw 'Woop is open. Close it and run this again.' }

if ($packaged) {
    $files = [ordered]@{}
    foreach ($name in $own) { $files[$name] = Join-Path $PSScriptRoot $name }
    $versionFile = Join-Path $PSScriptRoot 'VERSION.txt'
    if (-not (Test-Path -LiteralPath $versionFile)) { throw "$versionFile is missing." }
    $version = "$(Get-Content -LiteralPath $versionFile -TotalCount 1)".Trim()
    if ($version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+$') { throw "$versionFile does not hold a version." }
} else {
    $root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
    # cargo by its full path, not by a name looked up in the current directory.
    $cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
    if (-not (Test-Path $cargo)) { throw "Rust is needed to build Woop; cargo was not found at $cargo." }
    # From the repository: cargo and rustup read the configuration of the
    # current folder, which could be anyone's. The result goes where it is
    # copied from, whatever is configured.
    $target = Join-Path $root 'target\installer'
    $built = Join-Path $target 'release\woop.exe'
    # Never an older one, should the build leave its result elsewhere.
    if (Test-Path -LiteralPath $built) { Remove-Item -LiteralPath $built -Confirm:$false }
    Push-Location -LiteralPath $root
    $stack = $env:RUST_MIN_STACK
    $env:RUST_MIN_STACK = '67108864'
    try {
        Write-Output 'Building Woop. The first time takes several minutes.'
        & $cargo build --release --locked -p woop-app --target-dir $target
        if ($LASTEXITCODE -ne 0) { throw 'The build failed.' }
        if (-not (Test-Path -LiteralPath $built)) { throw "The build left nothing in $built." }
    } finally {
        $env:RUST_MIN_STACK = $stack
        Pop-Location
    }
    $files = [ordered]@{
        'woop.exe'                  = $built
        'woop.ico'                  = Join-Path $root 'crates\woop-app\icons\woop.ico'
        'LICENSE.txt'               = Join-Path $root 'LICENSE'
        'Inter-LICENSE.txt'         = Join-Path $root 'crates\woop-app\fonts\Inter-LICENSE.txt'
        'JetBrainsMono-LICENSE.txt' = Join-Path $root 'crates\woop-app\fonts\JetBrainsMono-LICENSE.txt'
        'uninstall.ps1'             = Join-Path $PSScriptRoot 'uninstall.ps1'
    }
    $version = (Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version = "([^"]+)"').Matches[0].Groups[1].Value
}
foreach ($name in $files.Keys) {
    if (-not (Test-Path -LiteralPath $files[$name])) { throw "$($files[$name]) is missing." }
}

[System.IO.Directory]::CreateDirectory($Destination) | Out-Null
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

    # The identity under which the system shows Woop's notifications.
    $identity = 'HKCU:\Software\Classes\AppUserModelId\Woop.Terminal'
    New-Item -Path $identity -Force | Out-Null
    Set-ItemProperty -Path $identity -Name DisplayName -Value 'Woop'
    Set-ItemProperty -Path $identity -Name IconUri -Value (Join-Path $Destination 'woop.ico')
}
Write-Output "Woop is installed in $Destination"
if (-not $NoRegister) { Write-Output 'Find it in the Start menu.' }
