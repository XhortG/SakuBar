# SakuBar Per-User Windows Uninstaller
# Stops SakuBar, removes shortcuts, startup entry, Installed Apps registration,
# and %LOCALAPPDATA%\Programs\SakuBar. Optionally removes saved user data.
param(
    [switch]$RemoveData,
    [switch]$Quiet
)

$ErrorActionPreference = "Stop"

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

$AppName = "SakuBar"
$InstallDir = Join-Path $env:LOCALAPPDATA "Programs\SakuBar"
$DataDir = Join-Path $env:LOCALAPPDATA "SakuBar"
$PowerShellExe = Join-Path $env:SystemRoot "System32\WindowsPowerShell\v1.0\powershell.exe"

Write-Host "Uninstalling $AppName..." -ForegroundColor Cyan

# Stop running app gracefully before removing files
Stop-SakuBarProcess

# Remove Start Menu and Desktop shortcuts
$StartMenuDir = [Environment]::GetFolderPath("Programs")
if ([string]::IsNullOrWhiteSpace($StartMenuDir)) {
    $StartMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
}
$StartMenuLnk = Join-Path $StartMenuDir "$AppName.lnk"
if (Test-Path -LiteralPath $StartMenuLnk) {
    Remove-Item -LiteralPath $StartMenuLnk -Force -ErrorAction SilentlyContinue
}

$DesktopDir = [Environment]::GetFolderPath("Desktop")
if (-not [string]::IsNullOrWhiteSpace($DesktopDir)) {
    $DesktopLnk = Join-Path $DesktopDir "$AppName.lnk"
    if (Test-Path -LiteralPath $DesktopLnk) {
        Remove-Item -LiteralPath $DesktopLnk -Force -ErrorAction SilentlyContinue
    }
}

# Remove Windows Startup entry & StartupApproved override
$RunKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
if (Test-Path -LiteralPath $RunKey) {
    Remove-ItemProperty -LiteralPath $RunKey -Name "SakuBar" -ErrorAction SilentlyContinue
}
$StartupApprovedKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
if (Test-Path -LiteralPath $StartupApprovedKey) {
    Remove-ItemProperty -LiteralPath $StartupApprovedKey -Name "SakuBar" -ErrorAction SilentlyContinue
}

# Remove Windows Installed Apps / Uninstall entry
$UninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\SakuBar"
if (Test-Path -LiteralPath $UninstallKey) {
    Remove-Item -LiteralPath $UninstallKey -Recurse -Force -ErrorAction SilentlyContinue
}

# Remove installed program files with retry + detached PowerShell fallback
if (Test-Path -LiteralPath $InstallDir) {
    $removed = $false
    for ($attempt = 1; $attempt -le 8; $attempt++) {
        try {
            Remove-Item -LiteralPath $InstallDir -Recurse -Force -ErrorAction Stop
            $removed = $true
            break
        } catch {
            Start-Sleep -Milliseconds 300
        }
    }

    if (-not $removed -and (Test-Path -LiteralPath $InstallDir)) {
        $escapedDir = $InstallDir.Replace("'", "''")
        $cleanupCmd = "Start-Sleep -Seconds 2; Remove-Item -LiteralPath '$escapedDir' -Recurse -Force -ErrorAction SilentlyContinue"
        $workDir = if ($env:TEMP -and (Test-Path -LiteralPath $env:TEMP)) { $env:TEMP } else { $env:SystemRoot }
        Start-Process -FilePath $PowerShellExe `
            -ArgumentList @("-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", $cleanupCmd) `
            -WorkingDirectory $workDir `
            -WindowStyle Hidden
    }
}

# Optionally remove saved settings & data in %LOCALAPPDATA%\SakuBar
if (Test-Path -LiteralPath $DataDir) {
    $ShouldDeleteData = $RemoveData.IsPresent
    if (-not $ShouldDeleteData -and -not $Quiet -and [Environment]::UserInteractive) {
        $reply = Read-Host "Also delete saved settings, tasks, and data in $DataDir? [y/N]"
        if ($reply -match '^(y|yes)$') {
            $ShouldDeleteData = $true
        }
    }
    if ($ShouldDeleteData) {
        Remove-Item -LiteralPath $DataDir -Recurse -Force -ErrorAction SilentlyContinue
        Write-Host "Removed saved data in $DataDir." -ForegroundColor Yellow
    } else {
        Write-Host "Kept saved settings and data in $DataDir." -ForegroundColor Gray
    }
}

Write-Host "$AppName has been uninstalled." -ForegroundColor Green
