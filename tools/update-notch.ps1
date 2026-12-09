<#
.SYNOPSIS
Update the experimental notch executables and, when included, WacOS Calendar.
Run from a checkout of fix/flow-live-fancyzones-workarea, feature/boring-notch-completion or feature/google-calendar. No changes to Explorer or registry.
By default compile first. -Artifacts accepts a directory containing extracted CI binaries.
-Restore accepts the backup directory printed by a previous run.
#>
param(
    [string]$Artifacts,
    [string]$Restore,
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'Programs\WacOS\bin')
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$names = @('WacOSShell.exe','WacOSSettings.exe','WacOSReminders.exe')
if ($Artifacts -and $Restore) { throw 'Choose Artifacts or Restore, not both.' }
$InstallDir = (Resolve-Path -LiteralPath $InstallDir).Path
if ($Restore) {
    $source = (Resolve-Path -LiteralPath $Restore).Path
} elseif ($Artifacts) {
    $source = (Resolve-Path -LiteralPath $Artifacts).Path
} else {
    $branch = (git -C $root branch --show-current).Trim()
    if ($LASTEXITCODE -ne 0 -or $branch -notin @('fix/flow-live-fancyzones-workarea', 'feature/boring-notch-completion', 'feature/google-calendar')) {
        throw "Unexpected source branch: $branch"
    }
    # Do not silently discard or overwrite local source modifications.
    $env:WACOS_EDICAO_UNICA = '1'
    $env:RUSTFLAGS = '-C target-feature=+crt-static'
    $env:CARGO_TARGET_DIR = Join-Path $root 'rust-teste\target'
    $packages = @('-p','wacos-shell','-p','wacos-ajustes','-p','wacos-lembretes')
    if ($branch -eq 'feature/google-calendar') {
        $names += 'WacOSCalendar.exe'
        $packages += @('-p','wacos-calendario')
    }
    & cargo build --manifest-path (Join-Path $root 'rust-teste\Cargo.toml') --release --target x86_64-pc-windows-msvc @packages
    if ($LASTEXITCODE -ne 0) { throw 'Compilation failed; installed files are unchanged.' }
    $source = Join-Path $env:CARGO_TARGET_DIR 'x86_64-pc-windows-msvc\release'
}
if (($Restore -or $Artifacts) -and (Test-Path -LiteralPath (Join-Path $source 'WacOSCalendar.exe') -PathType Leaf)) {
    $names += 'WacOSCalendar.exe'
}
foreach ($name in $names) {
    if (!(Test-Path -LiteralPath (Join-Path $InstallDir $name) -PathType Leaf)) {
        throw "Existing executable not found: $name in $InstallDir"
    }
    if (!(Test-Path -LiteralPath (Join-Path $source $name) -PathType Leaf)) {
        throw "Source executable not found: $name in $source"
    }
}
function InstalledProcesses([string]$name) {
    $stem = [IO.Path]::GetFileNameWithoutExtension($name)
    @(Get-Process -Name $stem -ErrorAction SilentlyContinue | Where-Object {
        $_.Path -and $_.Path -ieq (Join-Path $InstallDir $name)
    })
}
# The reminders and settings windows may have unfinished edits. Never force-close them.
foreach ($name in ($names | Where-Object { $_ -ne 'WacOSShell.exe' })) {
    if (@(InstalledProcesses $name).Count -gt 0) {
        throw "Close $name normally before updating, to preserve your work."
    }
}
$backup = Join-Path $env:USERPROFILE ("WacOS-backup-" + (Get-Date -Format 'yyyyMMdd-HHmmss-fff'))
New-Item -ItemType Directory -Path $backup | Out-Null
foreach ($name in $names) {
    Copy-Item -LiteralPath (Join-Path $InstallDir $name) -Destination $backup
}
$config = Join-Path $env:APPDATA 'Shell'
if (Test-Path -LiteralPath $config) {
    Copy-Item -LiteralPath $config -Destination (Join-Path $backup 'Shell') -Recurse
}
Write-Host "Backup: $backup"
$shellExe = Join-Path $InstallDir 'WacOSShell.exe'
if (@(InstalledProcesses 'WacOSShell.exe').Count -gt 0) {
    $exitRequest = Start-Process -FilePath $shellExe -ArgumentList '--sair' -PassThru
    if (!$exitRequest.WaitForExit(15000)) { throw 'Shutdown request timed out; no executable was replaced.' }
    $deadline = (Get-Date).AddSeconds(15)
    while (@(InstalledProcesses 'WacOSShell.exe').Count -gt 0 -and (Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 250
    }
    if (@(InstalledProcesses 'WacOSShell.exe').Count -gt 0) {
        throw 'WacOS is still running; no executable was replaced.'
    }
}
try {
    foreach ($name in $names) {
        Copy-Item -LiteralPath (Join-Path $source $name) -Destination (Join-Path $InstallDir $name) -Force
    }
} catch {
    foreach ($name in $names) {
        Copy-Item -LiteralPath (Join-Path $backup $name) -Destination (Join-Path $InstallDir $name) -Force
    }
    Start-Process -FilePath $shellExe -WorkingDirectory $InstallDir
    throw
}
Start-Process -FilePath $shellExe -WorkingDirectory $InstallDir
Write-Host 'Experimental binaries installed. Runtime behavior still needs visual testing.'
Write-Host "Rollback: powershell -ExecutionPolicy Bypass -File tools/update-notch.ps1 -Restore `"$backup`""
