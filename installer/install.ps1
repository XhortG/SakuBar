# SakuBar Per-User Windows Installer (zero external dependencies)
# Installs to %LOCALAPPDATA%\Programs\SakuBar with Start Menu & Desktop shortcuts,
# optional Windows sign-in startup, and proper Windows Installed Apps registration.
param(
    [switch]$NoStartup,
    [switch]$NoDesktopShortcut
)

$ErrorActionPreference = "Stop"

function Get-AppVersion {
    param([string]$Fallback = "1.0.0")
    $candidates = @(
        (Join-Path $PSScriptRoot "..\Cargo.toml"),
        (Join-Path $PSScriptRoot "Cargo.toml")
    )
    foreach ($toml in $candidates) {
        if (-not (Test-Path -LiteralPath $toml)) { continue }
        try {
            $inPackage = $false
            foreach ($line in (Get-Content -LiteralPath $toml -ErrorAction Stop)) {
                $trimmed = $line.Trim()
                if ($trimmed -match '^\[(.+)\]$') {
                    $inPackage = ($Matches[1].Trim() -eq 'package')
                    continue
                }
                if ($inPackage -and $trimmed -match '^version\s*=\s*"([^"]+)"') {
                    return $Matches[1]
                }
            }
        } catch {
            # Ignore unreadable Cargo.toml and fall back cleanly
        }
    }
    return $Fallback
}

function Stop-SakuBarProcess {
    $procs = @(Get-Process -Name "sakubar","living-notch" -ErrorAction SilentlyContinue)
    if ($procs.Count -eq 0) {
        return
    }

    Write-Host "Closing running SakuBar instance..." -ForegroundColor Gray
    foreach ($proc in $procs) {
        try {
            if (-not $proc.HasExited) {
                [void]$proc.CloseMainWindow()
            }
        } catch {
            # Process may already have exited or require elevation
        }
    }

    $deadline = [DateTime]::UtcNow.AddSeconds(5)
    while ([DateTime]::UtcNow -lt $deadline) {
        $remaining = @(Get-Process -Name "sakubar","living-notch" -ErrorAction SilentlyContinue)
        if ($remaining.Count -eq 0) {
            Start-Sleep -Milliseconds 150
            return
        }
        Start-Sleep -Milliseconds 150
    }

    # Graceful close timed out; fall back to Stop-Process -Force
    $remaining = @(Get-Process -Name "sakubar","living-notch" -ErrorAction SilentlyContinue)
    foreach ($proc in $remaining) {
        try {
            Stop-Process -Id $proc.Id -Force -ErrorAction Stop
        } catch {
            # Handled below if process is still alive
        }
    }

    $forceDeadline = [DateTime]::UtcNow.AddSeconds(3)
    while ([DateTime]::UtcNow -lt $forceDeadline) {
        $stillAlive = @(Get-Process -Name "sakubar","living-notch" -ErrorAction SilentlyContinue)
        if ($stillAlive.Count -eq 0) {
            Start-Sleep -Milliseconds 200
            return
        }
        Start-Sleep -Milliseconds 150
    }

    $stillAlive = @(Get-Process -Name "sakubar","living-notch" -ErrorAction SilentlyContinue)
    if ($stillAlive.Count -gt 0) {
        throw "Could not stop running SakuBar process (PID: $($stillAlive[0].Id)). It may be running elevated; please exit SakuBar from the system tray and retry."
    }
}

function Copy-FileWithRetry {
    param(
        [Parameter(Mandatory = $true)][string]$Source,
        [Parameter(Mandatory = $true)][string]$Destination,
        [int]$MaxAttempts = 10,
        [int]$DelayMs = 300
    )
    for ($attempt = 1; $attempt -le $MaxAttempts; $attempt++) {
        try {
            Copy-Item -LiteralPath $Source -Destination $Destination -Force -ErrorAction Stop
            return
        } catch {
            if ($attempt -ge $MaxAttempts) {
                throw "Failed to copy '$Source' to '$Destination' after $MaxAttempts attempts. Ensure SakuBar is closed and no process is locking the file. Error: $($_.Exception.Message)"
            }
            Start-Sleep -Milliseconds $DelayMs
        }
    }
}

$AppName = "SakuBar"
$Publisher = "SakuBar Contributors"
$AppVersion = Get-AppVersion -Fallback "1.0.0"
$ExeName = "sakubar.exe"
$InstallDir = Join-Path $env:LOCALAPPDATA "Programs\SakuBar"
$ExeDest = Join-Path $InstallDir $ExeName
$IconDest = Join-Path $InstallDir "sakubar.ico"
$UninstallDest = Join-Path $InstallDir "uninstall.ps1"
$PowerShellExe = Join-Path $env:SystemRoot "System32\WindowsPowerShell\v1.0\powershell.exe"

# Locate compiled sakubar.exe (sibling for portable installer bundle, or ..\target\release)
$SiblingExe = Join-Path $PSScriptRoot $ExeName
$TargetExe = Join-Path $PSScriptRoot "..\target\release\$ExeName"
if (Test-Path -LiteralPath $SiblingExe) {
    $SourceExe = (Resolve-Path -LiteralPath $SiblingExe).Path
} elseif (Test-Path -LiteralPath $TargetExe) {
    $SourceExe = (Resolve-Path -LiteralPath $TargetExe).Path
} else {
    throw "Could not find $ExeName next to install.ps1 or in ..\target\release\. Build with 'cargo build --release' first."
}

# Require uninstall.ps1 alongside install.ps1 so Installed Apps registration is never broken
$SourceUninstall = Join-Path $PSScriptRoot "uninstall.ps1"
if (-not (Test-Path -LiteralPath $SourceUninstall)) {
    throw "Required uninstaller script not found at '$SourceUninstall'. Ensure uninstall.ps1 is placed next to install.ps1."
}

Write-Host "Installing $AppName $AppVersion..." -ForegroundColor Cyan

# Stop any running instance gracefully before replacing the binary
Stop-SakuBarProcess

# Copy app binary, icon, and uninstaller to per-user Programs folder
[void][System.IO.Directory]::CreateDirectory($InstallDir)
Copy-FileWithRetry -Source $SourceExe -Destination $ExeDest

$SourceIcon = Join-Path $PSScriptRoot "sakubar.ico"
if (Test-Path -LiteralPath $SourceIcon) {
    Copy-FileWithRetry -Source $SourceIcon -Destination $IconDest
}

Copy-FileWithRetry -Source $SourceUninstall -Destination $UninstallDest

$IconLocation = if (Test-Path -LiteralPath $IconDest) { "$IconDest,0" } else { "$ExeDest,0" }

# Create Start Menu & Desktop shortcuts using native Windows Script Host
$StartMenuDir = [Environment]::GetFolderPath("Programs")
if ([string]::IsNullOrWhiteSpace($StartMenuDir)) {
    $StartMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
}
[void][System.IO.Directory]::CreateDirectory($StartMenuDir)
$StartMenuLnk = Join-Path $StartMenuDir "$AppName.lnk"

$DesktopDir = [Environment]::GetFolderPath("Desktop")
$DesktopLnk = if (-not [string]::IsNullOrWhiteSpace($DesktopDir)) { Join-Path $DesktopDir "$AppName.lnk" } else { $null }

$WshShell = New-Object -ComObject WScript.Shell
try {
    $Shortcut = $WshShell.CreateShortcut($StartMenuLnk)
    try {
        $Shortcut.TargetPath = $ExeDest
        $Shortcut.WorkingDirectory = $InstallDir
        $Shortcut.IconLocation = $IconLocation
        $Shortcut.Description = "SakuBar - Neo-Bento Desktop Companion"
        $Shortcut.Save()
    } finally {
        [void][System.Runtime.InteropServices.Marshal]::ReleaseComObject($Shortcut)
    }

    if (-not $NoDesktopShortcut) {
        if ($DesktopDir -and (Test-Path -LiteralPath $DesktopDir)) {
            $DShortcut = $WshShell.CreateShortcut($DesktopLnk)
            try {
                $DShortcut.TargetPath = $ExeDest
                $DShortcut.WorkingDirectory = $InstallDir
                $DShortcut.IconLocation = $IconLocation
                $DShortcut.Description = "SakuBar - Neo-Bento Desktop Companion"
                $DShortcut.Save()
            } finally {
                [void][System.Runtime.InteropServices.Marshal]::ReleaseComObject($DShortcut)
            }
        }
    } else {
        # Remove any stale Desktop shortcut when opting out
        if ($DesktopLnk -and (Test-Path -LiteralPath $DesktopLnk)) {
            Remove-Item -LiteralPath $DesktopLnk -Force -ErrorAction SilentlyContinue
        }
    }
} finally {
    [void][System.Runtime.InteropServices.Marshal]::ReleaseComObject($WshShell)
}

# Register or remove Start with Windows (HKCU Run + StartupApproved\Run hygiene)
$RunKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
$StartupApprovedKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
if (-not $NoStartup) {
    if (-not (Test-Path -LiteralPath $RunKey)) {
        New-Item -Path $RunKey -Force | Out-Null
    }
    Set-ItemProperty -LiteralPath $RunKey -Name "SakuBar" -Value "`"$ExeDest`""
    if (Test-Path -LiteralPath $StartupApprovedKey) {
        Remove-ItemProperty -LiteralPath $StartupApprovedKey -Name "SakuBar" -ErrorAction SilentlyContinue
    }
} else {
    # Remove any stale startup entries when opting out
    if (Test-Path -LiteralPath $RunKey) {
        Remove-ItemProperty -LiteralPath $RunKey -Name "SakuBar" -ErrorAction SilentlyContinue
    }
    if (Test-Path -LiteralPath $StartupApprovedKey) {
        Remove-ItemProperty -LiteralPath $StartupApprovedKey -Name "SakuBar" -ErrorAction SilentlyContinue
    }
}

# Register clean Windows Installed Apps / Add or Remove Programs entry
$UninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\SakuBar"
if (-not (Test-Path -LiteralPath $UninstallKey)) {
    New-Item -Path $UninstallKey -Force | Out-Null
}

$TotalBytes = (Get-ChildItem -LiteralPath $InstallDir -Recurse -File -ErrorAction SilentlyContinue | Measure-Object -Property Length -Sum).Sum
if (-not $TotalBytes) { $TotalBytes = 0 }
$SizeKb = [int][Math]::Max(1, [Math]::Ceiling($TotalBytes / 1KB))

$UninstallCmd = "`"$PowerShellExe`" -NoProfile -ExecutionPolicy Bypass -File `"$UninstallDest`""
$QuietUninstallCmd = "`"$PowerShellExe`" -NoProfile -ExecutionPolicy Bypass -File `"$UninstallDest`" -Quiet"
$DisplayIcon = if (Test-Path -LiteralPath $IconDest) { $IconDest } else { "$ExeDest,0" }

Set-ItemProperty -LiteralPath $UninstallKey -Name "DisplayName" -Value $AppName
Set-ItemProperty -LiteralPath $UninstallKey -Name "DisplayVersion" -Value $AppVersion
Set-ItemProperty -LiteralPath $UninstallKey -Name "Publisher" -Value $Publisher
Set-ItemProperty -LiteralPath $UninstallKey -Name "DisplayIcon" -Value $DisplayIcon
Set-ItemProperty -LiteralPath $UninstallKey -Name "InstallLocation" -Value $InstallDir
Set-ItemProperty -LiteralPath $UninstallKey -Name "UninstallString" -Value $UninstallCmd
Set-ItemProperty -LiteralPath $UninstallKey -Name "QuietUninstallString" -Value $QuietUninstallCmd
Set-ItemProperty -LiteralPath $UninstallKey -Name "NoModify" -Value 1 -Type DWord
Set-ItemProperty -LiteralPath $UninstallKey -Name "NoRepair" -Value 1 -Type DWord
Set-ItemProperty -LiteralPath $UninstallKey -Name "EstimatedSize" -Value $SizeKb -Type DWord

Write-Host "Installed $AppName $AppVersion to $InstallDir" -ForegroundColor Green
Write-Host "Launching $AppName..." -ForegroundColor Cyan
Start-Process -FilePath $ExeDest -WorkingDirectory $InstallDir
