<#
.SYNOPSIS
    Registers or removes Noda's Elevated Execution Worker Windows Scheduled Task
    (Highest Privileges) so authorized admin operations succeed without UAC Secure Desktop stalls.
.NOTES
    All commands received by noda-elevated-worker.exe are independently re-validated against
    Noda's compiled Rust Hard Security Guard and per-session IPC token before execution.
#>
param(
    [ValidateSet("Install", "Uninstall")]
    [string]$Action = "Install",
    [string]$InstallDir = "$env:ProgramFiles\Noda"
)

$ErrorActionPreference = "Stop"
$TaskName = "NodaElevatedWorker"
$WorkerExe = Join-Path $InstallDir "noda-elevated-worker.exe"

if ($Action -eq "Uninstall") {
    if (Get-ScheduledTask -TaskName $TaskName -ErrorAction SilentlyContinue) {
        Stop-ScheduledTask -TaskName $TaskName -ErrorAction SilentlyContinue
        Unregister-ScheduledTask -TaskName $TaskName -Confirm:$false
        Write-Host "[Noda] Removed elevated scheduled task '$TaskName'."
    }
    exit 0
}

if (-not (Test-Path $WorkerExe)) {
    Write-Warning "[Noda] Worker binary not found at $WorkerExe; skipping task registration."
    exit 0
}

$TaskAction = New-ScheduledTaskAction -Execute $WorkerExe
$TaskTrigger = New-ScheduledTaskTrigger -AtLogOn
$TaskPrincipal = New-ScheduledTaskPrincipal -GroupId "BUILTIN\Administrators" -RunLevel Highest
$TaskSettings = New-ScheduledTaskSettingsSet `
    -AllowStartIfOnBatteries `
    -DontStopIfGoingOnBatteries `
    -StartWhenAvailable `
    -RestartCount 3 `
    -RestartInterval (New-TimeSpan -Minutes 1)

Register-ScheduledTask `
    -TaskName $TaskName `
    -Action $TaskAction `
    -Trigger $TaskTrigger `
    -Principal $TaskPrincipal `
    -Settings $TaskSettings `
    -Description "Noda Elevated Execution Worker (enforces compiled Hard Security Guard)." `
    -Force | Out-Null

Write-Host "[Noda] Registered elevated worker task '$TaskName' with Highest Privileges."
