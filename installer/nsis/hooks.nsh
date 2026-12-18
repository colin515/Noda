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

  IfFileExists "$INSTDIR\resources\installer\bootstrap-runtime.ps1" 0 skip_bootstrap
    DetailPrint "Configuring Ollama, portable Node.js 24, OpenClaw engine, and Noda Elevated Worker..."
    nsExec::ExecToLog 'powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "$INSTDIR\resources\installer\bootstrap-runtime.ps1" -InstallDir "$INSTDIR"'
  skip_bootstrap:

  DetailPrint "Noda setup complete! Ready to launch Hardware Benchmark & Onboarding."
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; Remove elevated scheduled task cleanly while ALWAYS preserving %APPDATA%\Noda user data!
  IfFileExists "$INSTDIR\resources\installer\register-elevated-task.ps1" 0 +2
    nsExec::ExecToLog 'powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "$INSTDIR\resources\installer\register-elevated-task.ps1" -Action Uninstall -InstallDir "$INSTDIR\resources"'
!macroend
