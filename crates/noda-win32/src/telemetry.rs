//! Hardware Telemetry Collector (DXGI VRAM on Windows + sysinfo RAM/CPU/Heavy Apps + AFK idle).

use noda_core::benchmark::HardwareSpec;
use noda_core::slots::HardwareTelemetry;
use sysinfo::{ProcessesToUpdate, System};

const HEAVY_APP_PROCESS_NAMES: &[&str] = &[
    "blender.exe",
    "robloxstudiobeta.exe",
    "robloxplayerbeta.exe",
    "unrealeditor.exe",
    "unity.exe",
    "afterfx.exe",
    "premierepro.exe",
    "davinciresolve.exe",
    "cyberpunk2077.exe",
];

#[derive(Debug, Clone)]
pub struct GpuInfo {
    pub name: String,
    pub vendor: String,
    pub total_vram_mb: u64,
    pub free_vram_mb: u64,
}

#[cfg(target_os = "windows")]
pub fn query_primary_gpu() -> GpuInfo {
    use windows::core::Interface;
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIAdapter3, IDXGIFactory1, DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
        DXGI_QUERY_VIDEO_MEMORY_INFO,
    };

    unsafe {
        if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() {
            let mut best: Option<GpuInfo> = None;
            let mut idx = 0u32;
            while let Ok(adapter1) = factory.EnumAdapters1(idx) {
                idx += 1;
                if let Ok(desc) = adapter1.GetDesc1() {
                    let dedicated_mb = (desc.DedicatedVideoMemory as u64) / (1024 * 1024);
                    if dedicated_mb == 0 {
                        continue;
                    }
                    let name = String::from_utf16_lossy(
                        &desc
                            .Description
                            .iter()
                            .copied()
                            .take_while(|&c| c != 0)
                            .collect::<Vec<_>>(),
                    );
                    let vendor = match desc.VendorId {
                        0x10DE => "NVIDIA",
                        0x1002 => "AMD",
                        0x8086 => "Intel",
                        _ => "Unknown",
                    }
                    .to_string();

                    let mut free_mb = dedicated_mb;
                    if let Ok(adapter3) = adapter1.cast::<IDXGIAdapter3>() {
                        let mut mem_info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                        if adapter3
                            .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut mem_info)
                            .is_ok()
                        {
                            let used_mb = mem_info.CurrentUsage / (1024 * 1024);
                            let budget_mb = (mem_info.Budget / (1024 * 1024)).max(dedicated_mb);
                            free_mb = budget_mb.saturating_sub(used_mb);
                        }
                    }

                    let candidate = GpuInfo {
                        name,
                        vendor,
                        total_vram_mb: dedicated_mb,
                        free_vram_mb: free_mb,
                    };
                    if best
                        .as_ref()
                        .map(|b| candidate.total_vram_mb > b.total_vram_mb)
                        .unwrap_or(true)
                    {
                        best = Some(candidate);
                    }
                }
            }
            if let Some(gpu) = best {
                return gpu;
            }
        }
    }

    GpuInfo {
        name: "Integrated / Software GPU".into(),
        vendor: "Generic".into(),
        total_vram_mb: 0,
        free_vram_mb: 0,
    }
}

#[cfg(not(target_os = "windows"))]
pub fn query_primary_gpu() -> GpuInfo {
    // Non-Windows fallback for local development & Linux CI verification
    GpuInfo {
        name: "Simulated DXGI Adapter (Linux CI)".into(),
        vendor: "Simulated".into(),
        total_vram_mb: 8192,
        free_vram_mb: 6144,
    }
}

#[cfg(target_os = "windows")]
pub fn query_user_idle_seconds() -> u64 {
    use windows::Win32::System::SystemInformation::GetTickCount64;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

    unsafe {
        let mut lii = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        if GetLastInputInfo(&mut lii).as_bool() {
            let now_ms = GetTickCount64();
            let last_ms = lii.dwTime as u64;
            return now_ms.saturating_sub(last_ms) / 1000;
        }
    }
    0
}

#[cfg(not(target_os = "windows"))]
pub fn query_user_idle_seconds() -> u64 {
    0
}

pub fn detect_heavy_apps(sys: &System) -> Vec<String> {
    let mut found = Vec::new();
    for proc_ in sys.processes().values() {
        let name = proc_.name().to_string_lossy().to_lowercase();
        if HEAVY_APP_PROCESS_NAMES.iter().any(|&h| h == name) && !found.contains(&name) {
            found.push(name);
        }
    }
    found
}

pub fn collect_hardware_spec() -> HardwareSpec {
    let mut sys = System::new_all();
    sys.refresh_memory();
    sys.refresh_cpu_all();
    let gpu = query_primary_gpu();
    let cpu_brand = sys
        .cpus()
        .first()
        .map(|c| c.brand().trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Unknown CPU".into());

    HardwareSpec {
        gpu_name: gpu.name,
        gpu_vendor: gpu.vendor,
        vram_mb: gpu.total_vram_mb,
        total_ram_mb: sys.total_memory() / (1024 * 1024),
        cpu_cores: sys.cpus().len().max(1),
        cpu_brand,
        measured_tokens_per_sec: None,
    }
}

pub fn collect_live_telemetry(loaded_ollama_models: Vec<String>) -> HardwareTelemetry {
    let mut sys = System::new();
    sys.refresh_memory();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    let gpu = query_primary_gpu();

    HardwareTelemetry {
        gpu_name: gpu.name,
        total_vram_mb: gpu.total_vram_mb,
        free_vram_mb: gpu.free_vram_mb,
        total_ram_mb: sys.total_memory() / (1024 * 1024),
        free_ram_mb: sys.available_memory() / (1024 * 1024),
        loaded_ollama_models,
        heavy_apps_running: detect_heavy_apps(&sys),
        user_idle_seconds: query_user_idle_seconds(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collects_hardware_spec_and_live_telemetry() {
        let spec = collect_hardware_spec();
        assert!(spec.total_ram_mb > 0);
        assert!(spec.cpu_cores >= 1);

        let tel = collect_live_telemetry(vec!["qwen3.5:9b".into()]);
        assert_eq!(tel.loaded_ollama_models, vec!["qwen3.5:9b"]);
        assert!(tel.total_ram_mb > 0);
    }
}
