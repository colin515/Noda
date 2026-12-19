//! Native Windows Desktop Automation, App Discovery, UI Automation, Vision & Input Control.
//!
//! Solves real Windows desktop tasks (Roblox Studio, Discord, Blender, Antigravity, VS Code):
//! - `desktop_launch_app`: Discovers installed Windows apps via running windows, known versioned
//!   install layouts (`%LOCALAPPDATA%\Roblox\Versions\*\RobloxStudioBeta.exe`,
//!   `%LOCALAPPDATA%\Discord\Update.exe`), Start Menu `.lnk` shortcuts, Desktop shortcuts,
//!   `Program Files`, and Registry `App Paths`—never failing because an app isn't in `%PATH%`.
//! - `desktop_list_windows` & `desktop_focus_window`: Enumerates and restores/focuses real windows.
//! - `desktop_inspect_ui`: Reads interactive Windows UI Automation elements + center `(x, y)` coords.
//! - `desktop_screenshot`: Captures active window or full screen as base64 JPEG for `qwen3.5:9b` vision.
//! - `desktop_click`, `desktop_type`, `desktop_hotkey`: Real Win32 pointer/keyboard input (`Ctrl+K`, etc.).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopWindowInfo {
    pub title: String,
    pub process_name: String,
    pub pid: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopScreenshotResult {
    pub ok: bool,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub screen_width: u32,
    #[serde(default)]
    pub screen_height: u32,
    pub base64_jpeg: String,
    pub note: String,
}

#[cfg(target_os = "windows")]
fn run_powershell(script: &str) -> anyhow::Result<String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    let wrapped = format!(
        "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; $OutputEncoding = [System.Text.Encoding]::UTF8; {}",
        script
    );
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-STA", "-Command", &wrapped])
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;

    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if !out.status.success() && stdout.is_empty() {
        anyhow::bail!("PowerShell desktop helper failed: {}", stderr);
    }
    Ok(stdout)
}

/// Normalize hotkey syntax like `"Ctrl+K"` or `"Ctrl+Shift+N"` into Windows SendKeys format.
pub fn hotkey_to_sendkeys(combo: &str) -> String {
    let parts: Vec<String> = combo
        .split('+')
        .map(|p| p.trim().to_lowercase())
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return String::new();
    }

    let mut prefix = String::new();
    let mut main_key = String::new();

    for p in &parts {
        match p.as_str() {
            "ctrl" | "control" => prefix.push('^'),
            "alt" => prefix.push('%'),
            "shift" => prefix.push('+'),
            "enter" | "return" => main_key = "{ENTER}".into(),
            "tab" => main_key = "{TAB}".into(),
            "esc" | "escape" => main_key = "{ESC}".into(),
            "backspace" => main_key = "{BACKSPACE}".into(),
            "delete" | "del" => main_key = "{DELETE}".into(),
            "space" => main_key = " ".into(),
            "up" => main_key = "{UP}".into(),
            "down" => main_key = "{DOWN}".into(),
            "left" => main_key = "{LEFT}".into(),
            "right" => main_key = "{RIGHT}".into(),
            "home" => main_key = "{HOME}".into(),
            "end" => main_key = "{END}".into(),
            "pgup" | "pageup" => main_key = "{PGUP}".into(),
            "pgdn" | "pagedown" => main_key = "{PGDN}".into(),
            k if k.starts_with('f') && k.len() <= 3 && k[1..].chars().all(|c| c.is_ascii_digit()) => {
                main_key = format!("{{{}}}", k.to_uppercase());
            }
            k => main_key = k.to_string(),
        }
    }

    format!("{}{}", prefix, main_key)
}

/// Escape raw text for Windows `SendKeys::SendWait` special characters.
pub fn escape_sendkeys_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    for ch in text.chars() {
        match ch {
            '+' | '^' | '%' | '~' | '(' | ')' | '[' | ']' | '{' | '}' => {
                out.push('{');
                out.push(ch);
                out.push('}');
            }
            '\n' => out.push_str("{ENTER}"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

/// Resolve built-in Windows Settings URIs (`ms-settings:...`) and core system apps so
/// `desktop_launch_app("Settings")`, `"ms-settings:powersleep"`, `"Lock screen"`, etc. open instantaneously.
pub fn resolve_builtin_windows_uri(app_name: &str) -> Option<(String, &'static str)> {
    let trimmed = app_name.trim();
    if trimmed.to_lowercase().starts_with("ms-settings:") {
        return Some((trimmed.to_string(), "settings"));
    }
    let norm: String = trimmed
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    match norm.as_str() {
        "settings" | "windowssettings" | "systemsettings" | "einstellungen" => {
            Some(("ms-settings:".to_string(), "settings"))
        }
        "bluetooth" => Some(("ms-settings:bluetooth".to_string(), "settings")),
        "wifi" | "wlan" | "networksettings" => {
            Some(("ms-settings:network-wifi".to_string(), "settings"))
        }
        "soundsettings" | "audiosettings" => Some(("ms-settings:sound".to_string(), "settings")),
        "windowsupdate" => Some(("ms-settings:windowsupdate".to_string(), "settings")),
        "privacysettings" => Some(("ms-settings:privacy".to_string(), "settings")),
        "controlpanel" | "systemsteuerung" => Some(("control.exe".to_string(), "control")),
        "taskmanager" => Some(("taskmgr.exe".to_string(), "task")),
        "notepad" => Some(("notepad.exe".to_string(), "notepad")),
        "calculator" | "rechner" => Some(("calc.exe".to_string(), "calc")),
        "explorer" | "fileexplorer" => Some(("explorer.exe".to_string(), "explorer")),
        _ if norm.contains("powersleep")
            || (norm.contains("power") && norm.contains("sleep"))
            || (norm.contains("screen") && norm.contains("sleep"))
            || norm.contains("energiespar")
            || norm.contains("netzbetrieb") =>
        {
            Some(("ms-settings:powersleep".to_string(), "settings"))
        }
        _ if norm.contains("lockscreen")
            || norm.contains("screenlock")
            || norm.contains("sperrbildschirm") =>
        {
            Some(("ms-settings:lockscreen".to_string(), "settings"))
        }
        _ if norm.contains("signinoption") || norm.contains("anmeldeoption") => {
            Some(("ms-settings:signinoptions".to_string(), "settings"))
        }
        _ if norm.contains("displaysetting") || norm.contains("anzeigeeinstellung") => {
            Some(("ms-settings:display".to_string(), "settings"))
        }
        _ => None,
    }
}

/// Discover and launch any installed Windows app by friendly name (e.g., "Roblox Studio", "Discord", "Blender", "Settings", "ms-settings:powersleep").
/// If the app is already running, restores & focuses its existing window instead of spawning duplicates.
#[cfg(target_os = "windows")]
pub fn launch_app(app_name: &str) -> anyhow::Result<Value> {
    if let Some((uri, focus_hint)) = resolve_builtin_windows_uri(app_name) {
        let uri_json = serde_json::to_string(&uri)?;
        let hint_json = serde_json::to_string(focus_hint)?;
        let script = format!(
            r#"
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class NodaWin32UriFocus {{
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hWnd, int nCmdShow);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hWnd);
}}
"@
$uri = {uri_json}
$hint = {hint_json}
Start-Process -FilePath $uri
$focused = $null
for ($i = 0; $i -lt 8; $i++) {{
    Start-Sleep -Milliseconds 500
    $procs = Get-Process | Where-Object {{ $_.MainWindowHandle -ne 0 -and $_.MainWindowTitle }}
    foreach ($p in $procs) {{
        $pn = ($p.ProcessName -replace '[^a-zA-Z0-9]', '').ToLower()
        $tn = ($p.MainWindowTitle -replace '[^a-zA-Z0-9]', '').ToLower()
        if ($pn.Contains($hint) -or $tn.Contains($hint) -or $tn.Contains('settings') -or $tn.Contains('einstellungen') -or $pn.Contains('systemsettings')) {{
            if ([NodaWin32UriFocus]::IsIconic($p.MainWindowHandle)) {{
                [NodaWin32UriFocus]::ShowWindowAsync($p.MainWindowHandle, 9) | Out-Null
            }} else {{
                [NodaWin32UriFocus]::ShowWindowAsync($p.MainWindowHandle, 5) | Out-Null
            }}
            [NodaWin32UriFocus]::SetForegroundWindow($p.MainWindowHandle) | Out-Null
            $focused = $p
            break
        }}
    }}
    if ($focused) {{ break }}
}}
[PSCustomObject]@{{
    launched = $true
    uri = $uri
    window_title = if ($focused) {{ $focused.MainWindowTitle }} else {{ "" }}
    process_name = if ($focused) {{ $focused.ProcessName }} else {{ "" }}
}} | ConvertTo-Json -Compress
"#
        );
        let out = run_powershell(&script)?;
        return Ok(serde_json::from_str(&out)
            .unwrap_or_else(|_| json!({ "launched": true, "uri": uri, "raw": out })));
    }

    let q_json = serde_json::to_string(app_name.trim())?;
    let script = format!(
        r#"
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class NodaWin32Focus {{
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hWnd, int nCmdShow);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hWnd);
}}
"@

$query = {q_json}
$qNorm = ($query -replace '[^a-zA-Z0-9]', '').ToLower()

function Focus-MatchingProcess([string]$needle) {{
    $procs = Get-Process | Where-Object {{ $_.MainWindowHandle -ne 0 -and $_.MainWindowTitle }}
    foreach ($p in $procs) {{
        $pNorm = ($p.ProcessName -replace '[^a-zA-Z0-9]', '').ToLower()
        $tNorm = ($p.MainWindowTitle -replace '[^a-zA-Z0-9]', '').ToLower()
        if ($pNorm.Contains($needle) -or $tNorm.Contains($needle)) {{
            if ([NodaWin32Focus]::IsIconic($p.MainWindowHandle)) {{
                [NodaWin32Focus]::ShowWindowAsync($p.MainWindowHandle, 9) | Out-Null
            }} else {{
                [NodaWin32Focus]::ShowWindowAsync($p.MainWindowHandle, 5) | Out-Null
            }}
            [NodaWin32Focus]::SetForegroundWindow($p.MainWindowHandle) | Out-Null
            return [PSCustomObject]@{{
                launched = $true
                already_running = $true
                process_name = $p.ProcessName
                window_title = $p.MainWindowTitle
                pid = $p.Id
            }}
        }}
    }}
    return $null
}}

# 1. Focus already-running window if present
$existing = Focus-MatchingProcess $qNorm
if ($existing) {{
    $existing | ConvertTo-Json -Compress
    exit 0
}}

$targetPath = $null
$targetArgs = $null

# 2. Well-known versioned Windows installs (not in PATH!)
if ($qNorm -like "*robloxstudio*" -or ($qNorm -like "*roblox*" -and $qNorm -like "*studio*")) {{
    $found = Get-ChildItem "$env:LOCALAPPDATA\Roblox\Versions" -Recurse -Filter "RobloxStudioBeta.exe" -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if (-not $found) {{
        $found = Get-ChildItem "$env:ProgramFiles(x86)\Roblox\Versions" -Recurse -Filter "RobloxStudioBeta.exe" -ErrorAction SilentlyContinue |
            Sort-Object LastWriteTime -Descending | Select-Object -First 1
    }}
    if ($found) {{ $targetPath = $found.FullName }}
}}
elseif ($qNorm -like "*discord*") {{
    $upd = Join-Path $env:LOCALAPPDATA "Discord\Update.exe"
    if (Test-Path $upd) {{
        $targetPath = $upd
        $targetArgs = "--processStart Discord.exe"
    }} else {{
        $found = Get-ChildItem "$env:LOCALAPPDATA\Discord" -Recurse -Filter "Discord.exe" -ErrorAction SilentlyContinue |
            Sort-Object LastWriteTime -Descending | Select-Object -First 1
        if ($found) {{ $targetPath = $found.FullName }}
    }}
}}
elseif ($qNorm -like "*chrome*") {{
    foreach ($c in @(
        "$env:ProgramFiles\Google\Chrome\Application\chrome.exe",
        "${{env:ProgramFiles(x86)}}\Google\Chrome\Application\chrome.exe",
        "$env:LOCALAPPDATA\Google\Chrome\Application\chrome.exe"
    )) {{
        if (Test-Path $c) {{ $targetPath = $c; break }}
    }}
}}

# 3. Search Start Menu (.lnk) and Desktop (.lnk) shortcuts
if (-not $targetPath) {{
    $shortcutRoots = @(
        "$env:APPDATA\Microsoft\Windows\Start Menu\Programs",
        "$env:ProgramData\Microsoft\Windows\Start Menu\Programs",
        "$env:USERPROFILE\Desktop",
        "$env:PUBLIC\Desktop"
    )
    $lnks = foreach ($root in $shortcutRoots) {{
        if (Test-Path $root) {{
            Get-ChildItem -Path $root -Recurse -Filter "*.lnk" -ErrorAction SilentlyContinue
        }}
    }}
    $matchLnk = $lnks | Where-Object {{
        (($_.BaseName -replace '[^a-zA-Z0-9]', '').ToLower()).Contains($qNorm)
    }} | Select-Object -First 1
    if ($matchLnk) {{
        $targetPath = $matchLnk.FullName
    }}
}}

# 4. Search Registry App Paths
if (-not $targetPath) {{
    foreach ($hive in @("HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths", "HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths")) {{
        $sub = Get-ChildItem $hive -ErrorAction SilentlyContinue | Where-Object {{
            (($_.PSChildName -replace '[^a-zA-Z0-9]', '').ToLower()).Contains($qNorm)
        }} | Select-Object -First 1
        if ($sub) {{
            $val = (Get-ItemProperty $sub.PSPath -ErrorAction SilentlyContinue).'(default)'
            if ($val -and (Test-Path ($val.Trim('"')))) {{
                $targetPath = $val.Trim('"')
                break
            }}
        }}
    }}
}}

# 5. Search Program Files & LocalAppData\Programs executables (depth 3)
if (-not $targetPath) {{
    $roots = @("$env:LOCALAPPDATA\Programs", "$env:ProgramFiles", "${{env:ProgramFiles(x86)}}")
    foreach ($r in $roots) {{
        if (Test-Path $r) {{
            $exe = Get-ChildItem -Path $r -Filter "*.exe" -Depth 3 -ErrorAction SilentlyContinue | Where-Object {{
                (($_.BaseName -replace '[^a-zA-Z0-9]', '').ToLower()).Contains($qNorm) -and ($_.BaseName -notlike "*unins*")
            }} | Select-Object -First 1
            if ($exe) {{
                $targetPath = $exe.FullName
                break
            }}
        }}
    }}
}}

if (-not $targetPath) {{
    [PSCustomObject]@{{
        launched = $false
        error = "Could not find installed Windows application matching '$query' in Start Menu, Desktop, Roblox/Discord AppData, Registry App Paths, or Program Files."
    }} | ConvertTo-Json -Compress
    exit 0
}}

if ($targetArgs) {{
    Start-Process -FilePath $targetPath -ArgumentList $targetArgs
}} else {{
    Start-Process -FilePath $targetPath
}}

# Wait up to 6 seconds for the app window to appear & focus it
$focused = $null
for ($i = 0; $i -lt 12; $i++) {{
    Start-Sleep -Milliseconds 500
    $focused = Focus-MatchingProcess $qNorm
    if ($focused) {{ break }}
}}

[PSCustomObject]@{{
    launched = $true
    already_running = $false
    executable = $targetPath
    window_title = if ($focused) {{ $focused.window_title }} else {{ "" }}
    process_name = if ($focused) {{ $focused.process_name }} else {{ "" }}
}} | ConvertTo-Json -Compress
"#
    );

    let out = run_powershell(&script)?;
    Ok(serde_json::from_str(&out).unwrap_or_else(|_| json!({ "launched": true, "raw": out })))
}

#[cfg(not(target_os = "windows"))]
pub fn launch_app(app_name: &str) -> anyhow::Result<Value> {
    if let Some((uri, _)) = resolve_builtin_windows_uri(app_name) {
        return Ok(json!({
            "launched": true,
            "simulated_non_windows": true,
            "app_name": app_name,
            "uri": uri,
            "window_title": format!("{} (Simulated)", app_name)
        }));
    }
    Ok(json!({
        "launched": true,
        "simulated_non_windows": true,
        "app_name": app_name,
        "window_title": format!("{} (Simulated)", app_name)
    }))
}

#[cfg(target_os = "windows")]
pub fn list_windows() -> anyhow::Result<Value> {
    let script = r#"
$wins = Get-Process | Where-Object { $_.MainWindowHandle -ne 0 -and $_.MainWindowTitle } |
    Select-Object -First 30 @{n='process_name';e={$_.ProcessName}}, @{n='title';e={$_.MainWindowTitle}}, @{n='pid';e={$_.Id}}
@($wins) | ConvertTo-Json -Compress
"#;
    let out = run_powershell(script)?;
    let parsed: Value = serde_json::from_str(&out).unwrap_or_else(|_| json!([]));
    Ok(json!({ "windows": parsed }))
}

#[cfg(not(target_os = "windows"))]
pub fn list_windows() -> anyhow::Result<Value> {
    Ok(json!({ "windows": [] }))
}

#[cfg(target_os = "windows")]
pub fn focus_window(query: &str) -> anyhow::Result<Value> {
    let q_json = serde_json::to_string(query.trim())?;
    let script = format!(
        r#"
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class NodaFocus2 {{
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hWnd, int nCmdShow);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hWnd);
}}
"@
$q = ({q_json} -replace '[^a-zA-Z0-9]', '').ToLower()
$p = Get-Process | Where-Object {{
    $_.MainWindowHandle -ne 0 -and $_.MainWindowTitle -and (
        (($_.ProcessName -replace '[^a-zA-Z0-9]', '').ToLower()).Contains($q) -or
        (($_.MainWindowTitle -replace '[^a-zA-Z0-9]', '').ToLower()).Contains($q)
    )
}} | Select-Object -First 1

if (-not $p) {{
    [PSCustomObject]@{{ focused = $false; error = "No open window matching '$q'" }} | ConvertTo-Json -Compress
    exit 0
}}
if ([NodaFocus2]::IsIconic($p.MainWindowHandle)) {{
    [NodaFocus2]::ShowWindowAsync($p.MainWindowHandle, 9) | Out-Null
}} else {{
    [NodaFocus2]::ShowWindowAsync($p.MainWindowHandle, 5) | Out-Null
}}
[NodaFocus2]::SetForegroundWindow($p.MainWindowHandle) | Out-Null
Start-Sleep -Milliseconds 250
[PSCustomObject]@{{ focused = $true; process_name = $p.ProcessName; title = $p.MainWindowTitle; pid = $p.Id }} | ConvertTo-Json -Compress
"#
    );
    let out = run_powershell(&script)?;
    Ok(serde_json::from_str(&out).unwrap_or_else(|_| json!({ "focused": false, "raw": out })))
}

#[cfg(not(target_os = "windows"))]
pub fn focus_window(query: &str) -> anyhow::Result<Value> {
    Ok(json!({ "focused": true, "title": query, "simulated_non_windows": true }))
}

/// Inspect interactive UI controls of the currently focused Windows application via UI Automation.
#[cfg(target_os = "windows")]
pub fn inspect_focused_ui(max_elements: usize) -> anyhow::Result<Value> {
    let cap = max_elements.clamp(10, 80);
    let script = format!(
        r#"
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class NodaFg {{
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
}}
"@
$hwnd = [NodaFg]::GetForegroundWindow()
if ($hwnd -eq [IntPtr]::Zero) {{
    [PSCustomObject]@{{ ok = $false; error = "No foreground window" }} | ConvertTo-Json -Compress
    exit 0
}}
$root = [System.Windows.Automation.AutomationElement]::FromHandle($hwnd)
$cond = [System.Windows.Automation.Condition]::TrueCondition
$all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, $cond)
$items = New-Object System.Collections.Generic.List[object]
foreach ($el in $all) {{
    try {{
        $name = $el.Current.Name
        $rect = $el.Current.BoundingRectangle
        if ([string]::IsNullOrWhiteSpace($name) -or $rect.IsEmpty -or $rect.Width -lt 4 -or $rect.Height -lt 4) {{ continue }}
        $ctrl = $el.Current.ControlType.ProgrammaticName -replace '^ControlType\.', ''
        if ($ctrl -notin @('Button','Edit','ListItem','MenuItem','TabItem','Hyperlink','Text','ComboBox','CheckBox','Document')) {{ continue }}
        $cx = [int]($rect.X + $rect.Width / 2)
        $cy = [int]($rect.Y + $rect.Height / 2)
        $items.Add([PSCustomObject]@{{
            type = $ctrl
            name = $name.Substring(0, [Math]::Min(100, $name.Length))
            x = $cx
            y = $cy
        }})
        if ($items.Count -ge {cap}) {{ break }}
    }} catch {{}}
}}
[PSCustomObject]@{{
    ok = $true
    window = $root.Current.Name
    elements = @($items)
}} | ConvertTo-Json -Depth 4 -Compress
"#
    );
    let out = run_powershell(&script)?;
    Ok(serde_json::from_str(&out).unwrap_or_else(|_| json!({ "ok": false, "raw": out })))
}

#[cfg(not(target_os = "windows"))]
pub fn inspect_focused_ui(_max_elements: usize) -> anyhow::Result<Value> {
    Ok(json!({ "ok": true, "window": "Simulated", "elements": [] }))
}

/// Capture the primary screen (scaled to max 1280px wide) as base64 JPEG for multimodal vision.
#[cfg(target_os = "windows")]
pub fn capture_desktop_screenshot() -> anyhow::Result<DesktopScreenshotResult> {
    let script = r#"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$bmp = New-Object System.Drawing.Bitmap($bounds.Width, $bounds.Height)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
$g.Dispose()

$maxW = 1280
if ($bmp.Width -gt $maxW) {
    $scale = $maxW / [double]$bmp.Width
    $newW = $maxW
    $newH = [int]($bmp.Height * $scale)
    $resized = New-Object System.Drawing.Bitmap($newW, $newH)
    $rg = [System.Drawing.Graphics]::FromImage($resized)
    $rg.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $rg.DrawImage($bmp, 0, 0, $newW, $newH)
    $rg.Dispose()
    $bmp.Dispose()
    $bmp = $resized
}

$ms = New-Object System.IO.MemoryStream
$bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Jpeg)
$b64 = [Convert]::ToBase64String($ms.ToArray())
$w = $bmp.Width
$h = $bmp.Height
$ms.Dispose()
$bmp.Dispose()
[PSCustomObject]@{ ok = $true; width = $w; height = $h; base64_jpeg = $b64; screen_w = $bounds.Width; screen_h = $bounds.Height } | ConvertTo-Json -Compress
"#;
    let out = run_powershell(script)?;
    let v: Value = serde_json::from_str(&out)?;
    Ok(DesktopScreenshotResult {
        ok: v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false),
        width: v.get("width").and_then(|n| n.as_u64()).unwrap_or(0) as u32,
        height: v.get("height").and_then(|n| n.as_u64()).unwrap_or(0) as u32,
        screen_width: v.get("screen_w").and_then(|n| n.as_u64()).unwrap_or(1280) as u32,
        screen_height: v.get("screen_h").and_then(|n| n.as_u64()).unwrap_or(720) as u32,
        base64_jpeg: v
            .get("base64_jpeg")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .to_string(),
        note: format!(
            "Captured desktop screenshot (screen {}x{}).",
            v.get("screen_w").and_then(|n| n.as_u64()).unwrap_or(0),
            v.get("screen_h").and_then(|n| n.as_u64()).unwrap_or(0)
        ),
    })
}

#[cfg(not(target_os = "windows"))]
pub fn capture_desktop_screenshot() -> anyhow::Result<DesktopScreenshotResult> {
    Ok(DesktopScreenshotResult {
        ok: true,
        width: 1280,
        height: 720,
        screen_width: 1280,
        screen_height: 720,
        base64_jpeg: String::new(),
        note: "Simulated desktop screenshot on non-Windows host.".into(),
    })
}

/// Escape special characters for Windows Toast XML templates.
pub fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// Read the current physical mouse cursor `(x, y)` coordinates on Windows.
#[cfg(target_os = "windows")]
pub fn get_cursor_position() -> anyhow::Result<(i32, i32)> {
    let script = r#"
Add-Type @"
using System;
using System.Runtime.InteropServices;
[StructLayout(LayoutKind.Sequential)]
public struct NodaPoint { public int X; public int Y; }
public class NodaCursorPos {
    [DllImport("user32.dll")] public static extern bool GetCursorPos(out NodaPoint lpPoint);
}
"@
$pt = New-Object NodaPoint
[NodaCursorPos]::GetCursorPos([ref]$pt) | Out-Null
[PSCustomObject]@{ x = $pt.X; y = $pt.Y } | ConvertTo-Json -Compress
"#;
    let out = run_powershell(script)?;
    let v: Value = serde_json::from_str(&out)?;
    let x = v.get("x").and_then(|n| n.as_i64()).unwrap_or(0) as i32;
    let y = v.get("y").and_then(|n| n.as_i64()).unwrap_or(0) as i32;
    Ok((x, y))
}

#[cfg(not(target_os = "windows"))]
pub fn get_cursor_position() -> anyhow::Result<(i32, i32)> {
    Ok((0, 0))
}

/// Fire a native Windows Toast notification (with WinForms balloon tip + chime fallback) non-blockingly.
#[cfg(target_os = "windows")]
pub fn send_windows_notification(title: &str, body: &str) -> anyhow::Result<()> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    let xml_title = escape_xml(&title.chars().take(120).collect::<String>());
    let xml_body = escape_xml(&body.chars().take(240).collect::<String>());
    let plain_title_json = serde_json::to_string(&title.chars().take(120).collect::<String>())?;
    let plain_body_json = serde_json::to_string(&body.chars().take(240).collect::<String>())?;

    let script = format!(
        r#"
$ErrorActionPreference = 'Stop'
try {{
    [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null
    [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null
    $xml = New-Object Windows.Data.Xml.Dom.XmlDocument
    $xml.LoadXml('<toast><visual><binding template="ToastGeneric"><text>{xml_title}</text><text>{xml_body}</text></binding></visual><audio src="ms-winsoundevent:Notification.Default"/></toast>')
    $toast = [Windows.UI.Notifications.ToastNotification]::new($xml)
    $appId = '{{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}}\WindowsPowerShell\v1.0\powershell.exe'
    [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($appId).Show($toast)
}} catch {{
    Add-Type -AssemblyName System.Windows.Forms
    Add-Type -AssemblyName System.Drawing
    [System.Media.SystemSounds]::Asterisk.Play()
    $ni = New-Object System.Windows.Forms.NotifyIcon
    $ni.Icon = [System.Drawing.SystemIcons]::Information
    $ni.Visible = $true
    $ni.ShowBalloonTip(5000, {plain_title_json}, {plain_body_json}, [System.Windows.Forms.ToolTipIcon]::Info)
    Start-Sleep -Milliseconds 5500
    $ni.Dispose()
}}
"#
    );

    let _ = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub fn send_windows_notification(_title: &str, _body: &str) -> anyhow::Result<()> {
    Ok(())
}

/// Click at absolute screen coordinates `(x, y)` on Windows.
/// When `restore_user_cursor` is true, captures the user's current physical mouse position beforehand
/// and restores it immediately after clicking so Noda's virtual agent pointer avoids cursor tug-of-war.
#[cfg(target_os = "windows")]
pub fn desktop_click(
    x: i32,
    y: i32,
    right_click: bool,
    double_click: bool,
    restore_user_cursor: bool,
) -> anyhow::Result<Value> {
    let down_flag = if right_click { "0x0008" } else { "0x0002" };
    let up_flag = if right_click { "0x0010" } else { "0x0004" };
    let clicks = if double_click { 2 } else { 1 };
    let restore_flag = if restore_user_cursor { "$true" } else { "$false" };
    let script = format!(
        r#"
Add-Type @"
using System;
using System.Runtime.InteropServices;
[StructLayout(LayoutKind.Sequential)]
public struct NodaPt {{ public int X; public int Y; }}
public class NodaMouse {{
    [DllImport("user32.dll")] public static extern bool GetCursorPos(out NodaPt lpPoint);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int X, int Y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint dwFlags, uint dx, uint dy, uint dwData, UIntPtr dwExtraInfo);
}}
"@
$orig = New-Object NodaPt
$haveOrig = [NodaMouse]::GetCursorPos([ref]$orig)
[NodaMouse]::SetCursorPos({x}, {y}) | Out-Null
Start-Sleep -Milliseconds 30
for ($i = 0; $i -lt {clicks}; $i++) {{
    [NodaMouse]::mouse_event({down_flag}, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 25
    [NodaMouse]::mouse_event({up_flag}, 0, 0, 0, [UIntPtr]::Zero)
    if ($i -eq 0 -and {clicks} -eq 2) {{ Start-Sleep -Milliseconds 60 }}
}}
Start-Sleep -Milliseconds 25
if ({restore_flag} -and $haveOrig) {{
    [NodaMouse]::SetCursorPos($orig.X, $orig.Y) | Out-Null
}}
Start-Sleep -Milliseconds 220
[PSCustomObject]@{{ clicked = $true; x = {x}; y = {y}; double_click = ${double_click}; restored_user_cursor = {restore_flag} }} | ConvertTo-Json -Compress
"#
    );
    let out = run_powershell(&script)?;
    Ok(serde_json::from_str(&out).unwrap_or_else(|_| {
        json!({ "clicked": true, "x": x, "y": y, "restored_user_cursor": restore_user_cursor })
    }))
}

#[cfg(not(target_os = "windows"))]
pub fn desktop_click(
    x: i32,
    y: i32,
    _right_click: bool,
    double_click: bool,
    restore_user_cursor: bool,
) -> anyhow::Result<Value> {
    Ok(json!({
        "clicked": true,
        "x": x,
        "y": y,
        "double_click": double_click,
        "restored_user_cursor": restore_user_cursor,
        "simulated_non_windows": true
    }))
}

/// Type text into the currently focused Windows control (and optionally press Enter).
#[cfg(target_os = "windows")]
pub fn desktop_type(text: &str, press_enter: bool) -> anyhow::Result<Value> {
    let escaped = escape_sendkeys_text(text);
    let payload = if press_enter {
        format!("{}{{ENTER}}", escaped)
    } else {
        escaped
    };
    let payload_json = serde_json::to_string(&payload)?;
    let script = format!(
        r#"
Add-Type -AssemblyName System.Windows.Forms
[System.Windows.Forms.SendKeys]::SendWait({payload_json})
Start-Sleep -Milliseconds 250
[PSCustomObject]@{{ typed = $true; press_enter = ${press_enter} }} | ConvertTo-Json -Compress
"#
    );
    let out = run_powershell(&script)?;
    Ok(serde_json::from_str(&out).unwrap_or_else(|_| json!({ "typed": true })))
}

#[cfg(not(target_os = "windows"))]
pub fn desktop_type(text: &str, press_enter: bool) -> anyhow::Result<Value> {
    Ok(json!({ "typed": true, "chars": text.len(), "press_enter": press_enter, "simulated_non_windows": true }))
}

/// Send a keyboard shortcut (e.g., `"Ctrl+K"`, `"Ctrl+N"`, `"Enter"`, `"Alt+F4"`).
#[cfg(target_os = "windows")]
pub fn desktop_hotkey(keys: &str) -> anyhow::Result<Value> {
    let sk = hotkey_to_sendkeys(keys);
    let sk_json = serde_json::to_string(&sk)?;
    let script = format!(
        r#"
Add-Type -AssemblyName System.Windows.Forms
[System.Windows.Forms.SendKeys]::SendWait({sk_json})
Start-Sleep -Milliseconds 350
[PSCustomObject]@{{ sent = $true; keys = {sk_json} }} | ConvertTo-Json -Compress
"#
    );
    let out = run_powershell(&script)?;
    Ok(serde_json::from_str(&out).unwrap_or_else(|_| json!({ "sent": true, "keys": keys })))
}

#[cfg(not(target_os = "windows"))]
pub fn desktop_hotkey(keys: &str) -> anyhow::Result<Value> {
    Ok(json!({ "sent": true, "keys": keys, "sendkeys": hotkey_to_sendkeys(keys), "simulated_non_windows": true }))
}

/// Move the physical Windows cursor to `(x, y)` (used for remote `/host` trackpad hover during takeover).
#[cfg(target_os = "windows")]
pub fn desktop_move_mouse(x: i32, y: i32) -> anyhow::Result<Value> {
    let script = format!(
        r#"
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class NodaMove {{
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int X, int Y);
}}
"@
[NodaMove]::SetCursorPos({x}, {y}) | Out-Null
[PSCustomObject]@{{ moved = $true; x = {x}; y = {y} }} | ConvertTo-Json -Compress
"#
    );
    let out = run_powershell(&script)?;
    Ok(serde_json::from_str(&out).unwrap_or_else(|_| json!({ "moved": true, "x": x, "y": y })))
}

#[cfg(not(target_os = "windows"))]
pub fn desktop_move_mouse(x: i32, y: i32) -> anyhow::Result<Value> {
    Ok(json!({ "moved": true, "x": x, "y": y, "simulated_non_windows": true }))
}

/// Scroll vertically using Win32 mouse wheel event (positive = scroll up, negative = scroll down).
#[cfg(target_os = "windows")]
pub fn desktop_scroll(delta_y: i32) -> anyhow::Result<Value> {
    let clamped = delta_y.clamp(-1200, 1200);
    let script = format!(
        r#"
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class NodaScroll {{
    [DllImport("user32.dll")] public static extern void mouse_event(uint dwFlags, uint dx, uint dy, int dwData, UIntPtr dwExtraInfo);
}}
"@
[NodaScroll]::mouse_event(0x0800, 0, 0, {clamped}, [UIntPtr]::Zero)
[PSCustomObject]@{{ scrolled = $true; delta_y = {clamped} }} | ConvertTo-Json -Compress
"#
    );
    let out = run_powershell(&script)?;
    Ok(serde_json::from_str(&out).unwrap_or_else(|_| json!({ "scrolled": true, "delta_y": clamped })))
}

#[cfg(not(target_os = "windows"))]
pub fn desktop_scroll(delta_y: i32) -> anyhow::Result<Value> {
    Ok(json!({ "scrolled": true, "delta_y": delta_y.clamp(-1200, 1200), "simulated_non_windows": true }))
}

/// Read the active tab summary from the user's REAL private Google Chrome window via Windows UI Automation
/// (never touches `Login Data`, `Local State`, or any separate profile!).
#[cfg(target_os = "windows")]
pub fn browser_uia_page_summary() -> anyhow::Result<Value> {
    let _ = focus_window("Chrome");
    let script = r#"
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class NodaChromeFg {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
}
"@
$hwnd = [NodaChromeFg]::GetForegroundWindow()
if ($hwnd -eq [IntPtr]::Zero) {
    [PSCustomObject]@{ ok = $false; url = ""; title = ""; buttons = @(); text_preview = "" } | ConvertTo-Json -Compress
    exit 0
}
$root = [System.Windows.Automation.AutomationElement]::FromHandle($hwnd)
$all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
$url = ""
$buttons = New-Object System.Collections.Generic.List[string]
$texts = New-Object System.Collections.Generic.List[string]
foreach ($el in $all) {
    try {
        $ctrl = $el.Current.ControlType.ProgrammaticName -replace '^ControlType\.', ''
        $name = ($el.Current.Name | Out-String).Trim()
        if ($ctrl -eq 'Edit' -and -not $url) {
            if ($name -match 'Address|Adresse|search|Suche|URL') {
                $vp = $null
                if ($el.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$vp)) {
                    $val = $vp.Current.Value
                    if ($val) { $url = $val }
                }
            }
        }
        if ([string]::IsNullOrWhiteSpace($name)) { continue }
        if ($ctrl -in @('Button','Hyperlink','MenuItem','TabItem') -and $buttons.Count -lt 24) {
            $buttons.Add($name.Substring(0, [Math]::Min(80, $name.Length)))
        }
        if ($ctrl -in @('Text','Document','Hyperlink') -and $texts.Count -lt 45) {
            $texts.Add($name.Substring(0, [Math]::Min(120, $name.Length)))
        }
    } catch {}
}
$title = $root.Current.Name
[PSCustomObject]@{
    ok = $true
    url = if ($url -and -not $url.StartsWith('http')) { "https://$url" } else { $url }
    title = $title
    buttons = @($buttons)
    text_preview = ($texts -join ' | ')
} | ConvertTo-Json -Depth 4 -Compress
"#;
    let out = run_powershell(script)?;
    Ok(serde_json::from_str(&out).unwrap_or_else(|_| json!({ "ok": false, "url": "", "title": "", "buttons": [], "text_preview": "" })))
}

#[cfg(not(target_os = "windows"))]
pub fn browser_uia_page_summary() -> anyhow::Result<Value> {
    Ok(json!({
        "ok": true,
        "url": "",
        "title": "Google Chrome (Simulated Real Profile)",
        "buttons": [],
        "text_preview": "Real private Chrome UIA mode on non-Windows host."
    }))
}

/// Click German/English cookie consent buttons directly inside the user's real private Chrome window via UIA.
#[cfg(target_os = "windows")]
pub fn browser_uia_accept_cookies(restore_user_cursor: bool) -> anyhow::Result<Value> {
    let _ = focus_window("Chrome");
    let script = r#"
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class NodaCookieFg {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
}
"@
$hwnd = [NodaCookieFg]::GetForegroundWindow()
if ($hwnd -eq [IntPtr]::Zero) {
    [PSCustomObject]@{ accepted = $false } | ConvertTo-Json -Compress
    exit 0
}
$acceptTokens = @(
    'alle akzeptieren','accept all','alle cookies akzeptieren','accept all cookies',
    'akzeptieren','zustimmen','einverstanden','allow all','allow all cookies','i agree',
    'alles akzeptieren','ja, ich stimme zu','ich stimme zu','accept & continue','agree & continue'
)
$root = [System.Windows.Automation.AutomationElement]::FromHandle($hwnd)
$all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
foreach ($el in $all) {
    try {
        $ctrl = $el.Current.ControlType.ProgrammaticName -replace '^ControlType\.', ''
        if ($ctrl -notin @('Button','Hyperlink','Text')) { continue }
        $name = ($el.Current.Name | Out-String).Trim()
        if ([string]::IsNullOrWhiteSpace($name) -or $name.Length -gt 55) { continue }
        $lower = $name.ToLower()
        $rect = $el.Current.BoundingRectangle
        if ($rect.IsEmpty -or $rect.Width -lt 10 -or $rect.Height -lt 10) { continue }
        $matched = $false
        foreach ($tok in $acceptTokens) {
            if ($lower -eq $tok -or $lower.Contains('alle akzeptieren') -or $lower.Contains('accept all')) {
                $matched = $true; break
            }
        }
        if ($matched) {
            $cx = [int]($rect.X + $rect.Width / 2)
            $cy = [int]($rect.Y + $rect.Height / 2)
            [PSCustomObject]@{ found = $true; text = $name; x = $cx; y = $cy } | ConvertTo-Json -Compress
            exit 0
        }
    } catch {}
}
[PSCustomObject]@{ found = $false } | ConvertTo-Json -Compress
"#;
    let out = run_powershell(script)?;
    let v: Value = serde_json::from_str(&out).unwrap_or_else(|_| json!({ "found": false }));
    if v.get("found").and_then(|b| b.as_bool()) == Some(true) {
        let x = v.get("x").and_then(|n| n.as_i64()).unwrap_or(0) as i32;
        let y = v.get("y").and_then(|n| n.as_i64()).unwrap_or(0) as i32;
        let _ = desktop_click(x, y, false, false, restore_user_cursor);
        return Ok(json!({ "accepted": true, "matched": "uia", "text": v.get("text").cloned().unwrap_or(Value::Null), "x": x, "y": y }));
    }
    Ok(json!({ "accepted": false, "mode": "real_private_chrome_uia" }))
}

#[cfg(not(target_os = "windows"))]
pub fn browser_uia_accept_cookies(_restore_user_cursor: bool) -> anyhow::Result<Value> {
    Ok(json!({ "accepted": false, "simulated_non_windows": true }))
}

/// Click a link, button, or tab matching `target` text inside the user's real private Chrome window via UIA.
#[cfg(target_os = "windows")]
pub fn browser_uia_click(target: &str, restore_user_cursor: bool) -> anyhow::Result<Value> {
    let _ = focus_window("Chrome");
    let t_json = serde_json::to_string(target.trim())?;
    let script = format!(
        r#"
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class NodaClickFg {{
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
}}
"@
$hwnd = [NodaClickFg]::GetForegroundWindow()
if ($hwnd -eq [IntPtr]::Zero) {{
    [PSCustomObject]@{{ clicked = $false; error = "No active Chrome window" }} | ConvertTo-Json -Compress
    exit 0
}}
$needle = ({t_json}).ToLower()
$root = [System.Windows.Automation.AutomationElement]::FromHandle($hwnd)
$all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
foreach ($el in $all) {{
    try {{
        $ctrl = $el.Current.ControlType.ProgrammaticName -replace '^ControlType\.', ''
        if ($ctrl -notin @('Button','Hyperlink','TabItem','ListItem','MenuItem','Text')) {{ continue }}
        $name = ($el.Current.Name | Out-String).Trim()
        if ([string]::IsNullOrWhiteSpace($name)) {{ continue }}
        $rect = $el.Current.BoundingRectangle
        if ($rect.IsEmpty -or $rect.Width -lt 6 -or $rect.Height -lt 6) {{ continue }}
        if ($name.ToLower().Contains($needle)) {{
            $cx = [int]($rect.X + $rect.Width / 2)
            $cy = [int]($rect.Y + $rect.Height / 2)
            [PSCustomObject]@{{ found = $true; text = $name; x = $cx; y = $cy; type = $ctrl }} | ConvertTo-Json -Compress
            exit 0
        }}
    }} catch {{}}
}}
[PSCustomObject]@{{ found = $false; error = "Element matching '$needle' not found in Chrome UIA tree" }} | ConvertTo-Json -Compress
"#
    );
    let out = run_powershell(&script)?;
    let v: Value = serde_json::from_str(&out).unwrap_or_else(|_| json!({ "found": false }));
    if v.get("found").and_then(|b| b.as_bool()) == Some(true) {
        let x = v.get("x").and_then(|n| n.as_i64()).unwrap_or(0) as i32;
        let y = v.get("y").and_then(|n| n.as_i64()).unwrap_or(0) as i32;
        let _ = desktop_click(x, y, false, false, restore_user_cursor);
        return Ok(json!({ "clicked": true, "mode": "real_private_chrome_uia", "text": v.get("text").cloned().unwrap_or(Value::Null), "x": x, "y": y }));
    }
    Ok(json!({ "clicked": false, "mode": "real_private_chrome_uia", "error": v.get("error").cloned().unwrap_or(json!("Element not found")) }))
}

#[cfg(not(target_os = "windows"))]
pub fn browser_uia_click(target: &str, _restore_user_cursor: bool) -> anyhow::Result<Value> {
    Ok(json!({ "clicked": true, "target": target, "simulated_non_windows": true }))
}

/// Focus an input field matching `selector` inside real private Chrome via UIA and type `text`.
#[cfg(target_os = "windows")]
pub fn browser_uia_type(
    selector: &str,
    text: &str,
    press_enter: bool,
    restore_user_cursor: bool,
) -> anyhow::Result<Value> {
    let _ = focus_window("Chrome");
    let s_json = serde_json::to_string(selector.trim())?;
    let script = format!(
        r#"
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class NodaTypeFg {{
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
}}
"@
$hwnd = [NodaTypeFg]::GetForegroundWindow()
if ($hwnd -eq [IntPtr]::Zero) {{
    [PSCustomObject]@{{ found = $false }} | ConvertTo-Json -Compress
    exit 0
}}
$needle = ({s_json}).ToLower()
$root = [System.Windows.Automation.AutomationElement]::FromHandle($hwnd)
$all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
$fallback = $null
foreach ($el in $all) {{
    try {{
        $ctrl = $el.Current.ControlType.ProgrammaticName -replace '^ControlType\.', ''
        if ($ctrl -notin @('Edit','ComboBox','Document')) {{ continue }}
        $name = ($el.Current.Name | Out-String).Trim()
        $rect = $el.Current.BoundingRectangle
        if ($rect.IsEmpty -or $rect.Width -lt 10 -or $rect.Height -lt 10) {{ continue }}
        $cx = [int]($rect.X + $rect.Width / 2)
        $cy = [int]($rect.Y + $rect.Height / 2)
        if ($needle -and $name.ToLower().Contains($needle)) {{
            [PSCustomObject]@{{ found = $true; x = $cx; y = $cy; name = $name }} | ConvertTo-Json -Compress
            exit 0
        }}
        if (-not $fallback -and $ctrl -eq 'Edit') {{
            $fallback = [PSCustomObject]@{{ found = $true; x = $cx; y = $cy; name = $name }}
        }}
    }} catch {{}}
}}
if ($fallback) {{
    $fallback | ConvertTo-Json -Compress
}} else {{
    [PSCustomObject]@{{ found = $false }} | ConvertTo-Json -Compress
}}
"#
    );
    let out = run_powershell(&script)?;
    let v: Value = serde_json::from_str(&out).unwrap_or_else(|_| json!({ "found": false }));
    if v.get("found").and_then(|b| b.as_bool()) == Some(true) {
        let x = v.get("x").and_then(|n| n.as_i64()).unwrap_or(0) as i32;
        let y = v.get("y").and_then(|n| n.as_i64()).unwrap_or(0) as i32;
        let _ = desktop_click(x, y, false, false, restore_user_cursor);
    }
    desktop_type(text, press_enter)
}

#[cfg(not(target_os = "windows"))]
pub fn browser_uia_type(
    _selector: &str,
    text: &str,
    press_enter: bool,
    _restore_user_cursor: bool,
) -> anyhow::Result<Value> {
    desktop_type(text, press_enter)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_human_hotkeys_to_windows_sendkeys() {
        assert_eq!(hotkey_to_sendkeys("Ctrl+K"), "^k");
        assert_eq!(hotkey_to_sendkeys("Ctrl+Shift+N"), "^+n");
        assert_eq!(hotkey_to_sendkeys("Alt+Tab"), "%{TAB}");
        assert_eq!(hotkey_to_sendkeys("Enter"), "{ENTER}");
        assert_eq!(hotkey_to_sendkeys("F5"), "{F5}");
    }

    #[test]
    fn escapes_sendkeys_special_characters_safely() {
        assert_eq!(
            escape_sendkeys_text("Happy birthday! (100% + fun)"),
            "Happy birthday! {(}100{%} {+} fun{)}"
        );
    }

    #[test]
    fn escapes_toast_xml_entities_safely() {
        assert_eq!(
            escape_xml(r#"Noda <Done> & "OK" '100%'"#),
            "Noda &lt;Done&gt; &amp; &quot;OK&quot; &apos;100%&apos;"
        );
    }

    #[test]
    fn desktop_click_reports_restore_user_cursor_flag() {
        let res = desktop_click(420, 310, false, false, true).unwrap();
        assert_eq!(res["clicked"], true);
        assert_eq!(res["x"], 420);
        assert_eq!(res["y"], 310);
        assert_eq!(res["restored_user_cursor"], true);
    }

    #[test]
    fn resolves_builtin_windows_settings_and_system_uris() {
        assert_eq!(
            resolve_builtin_windows_uri("Settings").map(|x| x.0),
            Some("ms-settings:".to_string())
        );
        assert_eq!(
            resolve_builtin_windows_uri("Einstellungen").map(|x| x.0),
            Some("ms-settings:".to_string())
        );
        assert_eq!(
            resolve_builtin_windows_uri("Power & sleep").map(|x| x.0),
            Some("ms-settings:powersleep".to_string())
        );
        assert_eq!(
            resolve_builtin_windows_uri("Screen and sleep").map(|x| x.0),
            Some("ms-settings:powersleep".to_string())
        );
        assert_eq!(
            resolve_builtin_windows_uri("Lock screen").map(|x| x.0),
            Some("ms-settings:lockscreen".to_string())
        );
        assert_eq!(
            resolve_builtin_windows_uri("ms-settings:signinoptions").map(|x| x.0),
            Some("ms-settings:signinoptions".to_string())
        );
        assert_eq!(
            resolve_builtin_windows_uri("Control Panel").map(|x| x.0),
            Some("control.exe".to_string())
        );
        assert!(resolve_builtin_windows_uri("Roblox Studio").is_none());
    }
}
