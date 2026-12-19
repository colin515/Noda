<#
.SYNOPSIS
    Noda 1-Click Silent Runtime Bootstrapper (invoked automatically by Noda-Setup.exe).
    Installs & configures Ollama, private portable Node.js 24 LTS, pinned OpenClaw engine,
    @noda/openclaw-plugin, strict %APPDATA%\Noda data separation, and NodaElevatedWorker
    without ever requiring the user to open a terminal.
#>
param(
    [string]$InstallDir = "$env:ProgramFiles\Noda"
)

$ErrorActionPreference = "Continue"
$ProgressPreference = "SilentlyContinue"

$UserDataDir = Join-Path $env:APPDATA "Noda"
$RuntimeDir = Join-Path $env:LOCALAPPDATA "Noda\runtime"
$NodeDir = Join-Path $RuntimeDir "node"
$OpenClawDir = Join-Path $RuntimeDir "openclaw"
$LogFile = Join-Path $RuntimeDir "install-bootstrap.log"

New-Item -ItemType Directory -Force -Path $UserDataDir, `
    (Join-Path $UserDataDir "chats"), `
    (Join-Path $UserDataDir "dots"), `
    (Join-Path $UserDataDir "memory"), `
    (Join-Path $UserDataDir "skills"), `
    (Join-Path $UserDataDir "schedules"), `
    (Join-Path $UserDataDir "backups"), `
    $RuntimeDir, $NodeDir, $OpenClawDir | Out-Null

function Write-Log([string]$Msg) {
    $line = "[$(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')] $Msg"
    Add-Content -Path $LogFile -Value $line
    Write-Host $line
}

Write-Log "Starting Noda 1-click Windows runtime bootstrap (InstallDir=$InstallDir)"

# 1. Read pinned OpenClaw version from bundled compat.json
$CompatPath = Join-Path $InstallDir "resources\compat.json"
$PinnedOpenClaw = "2026.12.15"
if (Test-Path $CompatPath) {
    try {
        $compat = Get-Content $CompatPath -Raw | ConvertFrom-Json
        if ($compat.recommendedOpenClawVersion) {
            $PinnedOpenClaw = $compat.recommendedOpenClawVersion
        }
    } catch {
        Write-Log "Warning: Could not parse compat.json; defaulting OpenClaw to $PinnedOpenClaw"
    }
}

# 2. Silently install Ollama if not already present
$OllamaExe = Join-Path $env:LOCALAPPDATA "Programs\Ollama\ollama.exe"
if (-not (Test-Path $OllamaExe) -and -not (Get-Command ollama -ErrorAction SilentlyContinue)) {
    $TempOllama = Join-Path $env:TEMP "OllamaSetup.exe"
    Write-Log "Downloading official Ollama Windows installer..."
    try {
        Invoke-WebRequest -Uri "https://ollama.com/download/OllamaSetup.exe" -OutFile $TempOllama -UseBasicParsing
        Write-Log "Running OllamaSetup.exe /SILENT /NORESTART..."
        Start-Process -FilePath $TempOllama -ArgumentList "/SILENT", "/NORESTART" -Wait -NoNewWindow
        Remove-Item -Force $TempOllama -ErrorAction SilentlyContinue
    } catch {
        Write-Log "Ollama download/install deferred (offline or blocked): $($_.Exception.Message)"
    }
} else {
    Write-Log "Ollama already installed."
}

# 3. Configure Ollama shared-weight VRAM defaults (preserves headroom for Blender/Roblox/Chrome)
[Environment]::SetEnvironmentVariable("OLLAMA_FLASH_ATTENTION", "1", "User")
[Environment]::SetEnvironmentVariable("OLLAMA_KV_CACHE_TYPE", "q8_0", "User")
[Environment]::SetEnvironmentVariable("OLLAMA_MAX_LOADED_MODELS", "1", "User")
[Environment]::SetEnvironmentVariable("OLLAMA_NUM_PARALLEL", "3", "User")
Write-Log "Configured Ollama VRAM-sharing environment variables."

# 4. Install private portable Node.js 24 LTS under %LOCALAPPDATA%\Noda\runtime\node
$NodeExe = Join-Path $NodeDir "node.exe"
if (-not (Test-Path $NodeExe)) {
    $NodeVersion = "v24.24.0"
    $NodeZipUrl = "https://nodejs.org/dist/$NodeVersion/node-$NodeVersion-win-x64.zip"
    $TempZip = Join-Path $env:TEMP "noda-node-$NodeVersion.zip"
    $TempExtract = Join-Path $env:TEMP "noda-node-extract"
    Write-Log "Installing private portable Node.js $NodeVersion..."
    try {
        Invoke-WebRequest -Uri $NodeZipUrl -OutFile $TempZip -UseBasicParsing
        if (Test-Path $TempExtract) { Remove-Item -Recurse -Force $TempExtract }
        Expand-Archive -Path $TempZip -DestinationPath $TempExtract -Force
        $InnerDir = Get-ChildItem -Path $TempExtract -Directory | Select-Object -First 1
        if ($InnerDir) {
            Copy-Item -Path (Join-Path $InnerDir.FullName "*") -Destination $NodeDir -Recurse -Force
        }
        Remove-Item -Force $TempZip -ErrorAction SilentlyContinue
        Remove-Item -Recurse -Force $TempExtract -ErrorAction SilentlyContinue
        Write-Log "Portable Node.js installed at $NodeDir"
    } catch {
        Write-Log "Portable Node.js bootstrap warning: $($_.Exception.Message)"
    }
}

# 5. Install pinned OpenClaw engine privately under %LOCALAPPDATA%\Noda\runtime\openclaw
$NpmCmd = Join-Path $NodeDir "npm.cmd"
if (Test-Path $NpmCmd) {
    $env:PATH = "$NodeDir;$env:PATH"
    Write-Log "Installing pinned OpenClaw@$PinnedOpenClaw privately..."
    try {
        $PkgJson = Join-Path $OpenClawDir "package.json"
        if (-not (Test-Path $PkgJson)) {
            '{"name":"noda-openclaw-runtime","private":true}' | Set-Content -Path $PkgJson -Encoding UTF8
        }
        Start-Process -FilePath $NpmCmd -ArgumentList "install", "--no-audit", "--no-fund", "openclaw@$PinnedOpenClaw" `
            -WorkingDirectory $OpenClawDir -Wait -NoNewWindow
        Write-Log "OpenClaw@$PinnedOpenClaw installed."
    } catch {
        Write-Log "OpenClaw npm install warning: $($_.Exception.Message)"
    }
}

# 6. Write clean OpenClaw default config (native Ollama URL without /v1, zero pre-installed bloat skills)
$OpenClawCfg = Join-Path $UserDataDir "openclaw.json"
if (-not (Test-Path $OpenClawCfg)) {
    @'
{
  "models": {
    "default": "ollama/qwen3.5:9b",
    "providers": {
      "ollama": {
        "baseUrl": "http://127.0.0.1:11434",
        "api": "ollama-native"
      }
    }
  },
  "skills": {
    "bundled": [],
    "allowEmptyBase": true
  },
  "compaction": {
    "enabled": true,
    "reserveTokens": 1536
  },
  "loopDetection": {
    "enabled": true
  }
}
'@ | Set-Content -Path $OpenClawCfg -Encoding UTF8
    Write-Log "Initialized %APPDATA%\Noda\openclaw.json (native Ollama endpoint, empty skill base)."
}

# 7. Explicitly verify existing user settings & Telegram setup are strictly preserved across upgrades
$TgSecret = Join-Path $UserDataDir "telegram.secret.json"
if (Test-Path $TgSecret) {
    Write-Log "Preserving existing Telegram Bot configuration (%APPDATA%\Noda\telegram.secret.json) untouched."
}
$SettingsCfg = Join-Path $UserDataDir "settings.json"
if (Test-Path $SettingsCfg) {
    Write-Log "Preserving existing Noda settings (%APPDATA%\Noda\settings.json) untouched."
}

# 8. Register Noda Elevated Worker Scheduled Task (Highest Privileges)
$RegisterScript = Join-Path $InstallDir "resources\installer\register-elevated-task.ps1"
$WorkerDir = Join-Path $InstallDir "resources"
if (Test-Path $RegisterScript) {
    Write-Log "Registering NodaElevatedWorker Scheduled Task..."
    & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $RegisterScript -Action Install -InstallDir $WorkerDir
}

Write-Log "Noda 1-click Windows runtime bootstrap finished."
