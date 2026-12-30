<#
.SYNOPSIS
Installs Sager for the current Windows user and adds "Sager" to the Start menu.

.DESCRIPTION
Copies sager.exe (tray engine) and sager-glass.exe (Liquid Glass window) into
%LOCALAPPDATA%\Programs\Sager and adds a Start menu entry named "Sager", so
typing "sager" in the Windows search bar and pressing Enter opens the window.
A Desktop shortcut is added too, because Windows Search indexes the Desktop
even when the Start menu is excluded from indexing. It also registers "sager"
for Win+R. No administrator rights are needed.

.PARAMETER SourceDir
Folder holding sager.exe and sager-glass.exe. Defaults to target\release of
this repository, then the script's own folder.

.PARAMETER NoLaunch
Do not open the Sager window after installing.

.PARAMETER NoDesktopShortcut
Only add the Start menu entry and skip the Desktop shortcut.

.PARAMETER Uninstall
Remove the installed files, the Start menu entry and the Win+R registration.
Settings in %APPDATA%\Sager and your backups are kept.

.EXAMPLE
cargo build --release --bin sager
cargo build --release --features glass --bin sager-glass
.\install.ps1
#>
[CmdletBinding()]
param(
    [string]$SourceDir = "",
    [switch]$NoLaunch,
    [switch]$NoDesktopShortcut,
    [switch]$Uninstall
)

$ErrorActionPreference = 'Stop'

$installDir = Join-Path $env:LOCALAPPDATA 'Programs\Sager'
$startMenu = [Environment]::GetFolderPath('Programs')
$shortcutPath = Join-Path $startMenu 'Sager.lnk'
$desktopShortcut = Join-Path ([Environment]::GetFolderPath('Desktop')) 'Sager.lnk'
$iconPath = Join-Path $installDir 'sager.ico'
$appPaths = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\App Paths\sager.exe'

if ($Uninstall) {
    if (Test-Path -LiteralPath $shortcutPath) { Remove-Item -LiteralPath $shortcutPath -Force }
    if (Test-Path -LiteralPath $desktopShortcut) { Remove-Item -LiteralPath $desktopShortcut -Force }
    if (Test-Path -LiteralPath $appPaths) { Remove-Item -LiteralPath $appPaths -Recurse -Force }
    if (Test-Path -LiteralPath $installDir) { Remove-Item -LiteralPath $installDir -Recurse -Force }
    Write-Host 'Sager was removed from the Start menu, Desktop and Programs folder.'
    Write-Host 'Your settings and backups were kept.'
    return
}

if (-not $SourceDir) {
    $built = Join-Path $PSScriptRoot 'target\release'
    if (Test-Path -LiteralPath (Join-Path $built 'sager.exe') -PathType Leaf) {
        $SourceDir = $built
    } else {
        $SourceDir = $PSScriptRoot
    }
}
if (-not (Test-Path -LiteralPath $SourceDir -PathType Container)) {
    throw "Source folder not found: $SourceDir"
}
$SourceDir = (Resolve-Path -LiteralPath $SourceDir).Path

$trayExe = Join-Path $SourceDir 'sager.exe'
$glassExe = Join-Path $SourceDir 'sager-glass.exe'
foreach ($exe in @($trayExe, $glassExe)) {
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
        throw "Missing $exe. Build both first:`n  cargo build --release --bin sager`n  cargo build --release --features glass --bin sager-glass`nThen run .\install.ps1 again."
    }
}

New-Item -ItemType Directory -Path $installDir -Force | Out-Null
Copy-Item -LiteralPath $trayExe -Destination (Join-Path $installDir 'sager.exe') -Force
Copy-Item -LiteralPath $glassExe -Destination (Join-Path $installDir 'sager-glass.exe') -Force
Write-Host "Installed Sager in $installDir"

$installedTray = Join-Path $installDir 'sager.exe'
$installedGlass = Join-Path $installDir 'sager-glass.exe'

# The icon is the same mark the window draws, so shortcut and app match.
$sourceIcon = Join-Path $SourceDir 'sager.ico'
if (-not (Test-Path -LiteralPath $sourceIcon -PathType Leaf)) {
    $sourceIcon = Join-Path $PSScriptRoot 'assets\sager.ico'
}
if (Test-Path -LiteralPath $sourceIcon -PathType Leaf) {
    Copy-Item -LiteralPath $sourceIcon -Destination $iconPath -Force
} else {
    $proc = Start-Process -FilePath $installedGlass -ArgumentList '--icon', $iconPath -Wait -PassThru -WindowStyle Hidden
    if ($proc.ExitCode -ne 0 -or -not (Test-Path -LiteralPath $iconPath -PathType Leaf)) {
        throw "Could not create the app icon at $iconPath."
    }
}

function New-SagerShortcut([string]$Path, [string]$Target, [string]$WorkDir, [string]$Icon) {
    $parent = Split-Path -Parent $Path
    if (-not (Test-Path -LiteralPath $parent)) { New-Item -ItemType Directory -Path $parent -Force | Out-Null }
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut($Path)
    $shortcut.TargetPath = $Target
    $shortcut.WorkingDirectory = $WorkDir
    $shortcut.Description = 'Sager: Steam-style achievements and automatic game save backups'
    if ($Icon -and (Test-Path -LiteralPath $Icon -PathType Leaf)) { $shortcut.IconLocation = "$Icon,0" }
    $shortcut.Save()
}

# Start menu entry: the Start menu lists apps by the names in this folder.
New-SagerShortcut $shortcutPath $installedGlass $installDir $iconPath
Write-Host 'Start menu entry added: search for "Sager" and press Enter.'

# Desktop shortcut: Windows Search indexes the Desktop even when the Start
# menu folder is left out of the index.
if (-not $NoDesktopShortcut) {
    New-SagerShortcut $desktopShortcut $installedGlass $installDir $iconPath
    Write-Host 'Desktop shortcut added, so Windows Search finds Sager.'
}

# Win+R "sager" starts the tray app, which keeps backups running in the background.
New-Item -Path $appPaths -Force | Out-Null
Set-Item -Path $appPaths -Value $installedTray
New-ItemProperty -Path $appPaths -Name 'Path' -Value $installDir -PropertyType String -Force | Out-Null

if (-not $NoLaunch) {
    Start-Process -FilePath $installedGlass -WorkingDirectory $installDir
    Write-Host 'Sager is open. Closing the window stops it; the tray app keeps running in the background.'
}
