; Noda 1-Click All-in-One Windows Installer Hooks (NSIS — zlib/libpng permissive license)
; Zero terminal required: silently installs/configures Ollama, private portable Node.js 24,
; OpenClaw engine + @noda/openclaw-plugin, strict %APPDATA%\Noda data separation, and
; the elevated NodaElevatedWorker Windows Scheduled Task.

!macro NSIS_HOOK_POSTINSTALL
  DetailPrint "Ensuring strict user-data directory %APPDATA%\Noda..."
  CreateDirectory "$APPDATA\Noda"
  CreateDirectory "$APPDATA\Noda\chats"
  CreateDirectory "$APPDATA\Noda\dots"
  CreateDirectory "$APPDATA\Noda\memory"
  CreateDirectory "$APPDATA\Noda\skills"
  CreateDirectory "$APPDATA\Noda\schedules"
  CreateDirectory "$APPDATA\Noda\backups"

  ; 1. Silently install Ollama if not already present on the machine
  IfFileExists "$LOCALAPPDATA\Programs\Ollama\ollama.exe" ollama_ready 0
    IfFileExists "$INSTDIR\deps\OllamaSetup.exe" 0 ollama_ready
      DetailPrint "Installing Ollama local LLM runtime silently..."
      nsExec::ExecToLog '"$INSTDIR\deps\OllamaSetup.exe" /SILENT /NORESTART'
  ollama_ready:

  ; 2. Configure Ollama shared-weight environment defaults (preserves VRAM across slots)
  DetailPrint "Configuring Ollama VRAM-sharing environment defaults..."
  nsExec::ExecToLog 'powershell.exe -NoProfile -ExecutionPolicy Bypass -Command "[Environment]::SetEnvironmentVariable(\"OLLAMA_FLASH_ATTENTION\",\"1\",\"User\"); [Environment]::SetEnvironmentVariable(\"OLLAMA_KV_CACHE_TYPE\",\"q8_0\",\"User\"); [Environment]::SetEnvironmentVariable(\"OLLAMA_MAX_LOADED_MODELS\",\"1\",\"User\"); [Environment]::SetEnvironmentVariable(\"OLLAMA_NUM_PARALLEL\",\"3\",\"User\")"'

  ; 3. Register Noda Elevated Worker Scheduled Task (Highest Privileges)
  IfFileExists "$INSTDIR\installer\register-elevated-task.ps1" 0 skip_elevated
    DetailPrint "Registering Noda Elevated Worker (Highest Privileges)..."
    nsExec::ExecToLog 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$INSTDIR\installer\register-elevated-task.ps1" -Action Install -InstallDir "$INSTDIR"'
  skip_elevated:

  DetailPrint "Noda setup complete! Launching post-install Hardware Benchmark & Onboarding..."
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; Remove elevated scheduled task cleanly while ALWAYS preserving %APPDATA%\Noda user data!
  IfFileExists "$INSTDIR\installer\register-elevated-task.ps1" 0 +2
    nsExec::ExecToLog 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$INSTDIR\installer\register-elevated-task.ps1" -Action Uninstall -InstallDir "$INSTDIR"'
!macroend
