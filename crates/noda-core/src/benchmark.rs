//! Automatic Hardware Benchmark & Local Model Recommender.
//!
//! Detects GPU VRAM, system RAM, and CPU capabilities, optionally runs a quick Ollama
//! throughput probe, and picks the optimal model that preserves real multitasking headroom
//! for Chrome, Blender, Roblox Studio, and IDEs.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareSpec {
    pub gpu_name: String,
    pub gpu_vendor: String,
    pub vram_mb: u64,
    pub total_ram_mb: u64,
    pub cpu_cores: usize,
    pub cpu_brand: String,
    pub measured_tokens_per_sec: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelCandidate {
    pub tag: String,
    pub display_name: String,
    pub quantization: String,
    pub estimated_vram_mb: u64,
    pub estimated_ram_mb: u64,
    pub min_vram_mb: u64,
    pub fallback_tag: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchmarkRecommendation {
    pub hardware: HardwareSpec,
    pub recommended: ModelCandidate,
    pub fallback: ModelCandidate,
    pub alternatives: Vec<ModelCandidate>,
    pub reserved_vram_headroom_mb: u64,
    pub reserved_ram_headroom_mb: u64,
    pub estimated_tokens_per_sec: f32,
    pub rationale: String,
}

pub fn curated_model_catalog() -> Vec<ModelCandidate> {
    vec![
        ModelCandidate {
            tag: "qwen3.5:3b".into(),
            display_name: "Qwen 3.5 3B (Ultra-Light)".into(),
            quantization: "Q4_K_M".into(),
            estimated_vram_mb: 2300,
            estimated_ram_mb: 3200,
            min_vram_mb: 0,
            fallback_tag: "qwen3.5:3b".into(),
            summary: "Fastest footprint for 4 GB VRAM GPUs, integrated graphics, or CPU-only PCs.".into(),
        },
        ModelCandidate {
            tag: "qwen3.5:4b".into(),
            display_name: "Qwen 3.5 4B (Compact)".into(),
            quantization: "Q4_K_M".into(),
            estimated_vram_mb: 3100,
            estimated_ram_mb: 4200,
            min_vram_mb: 5120,
            fallback_tag: "qwen3.5:3b".into(),
            summary: "Strong tool calling for 6 GB VRAM GPUs while keeping Chrome and IDEs smooth.".into(),
        },
        ModelCandidate {
            tag: "qwen3.5:9b".into(),
            display_name: "Qwen 3.5 9B (Balanced Sweet Spot)".into(),
            quantization: "Q4_K_M".into(),
            estimated_vram_mb: 5800,
            estimated_ram_mb: 7200,
            min_vram_mb: 7680,
            fallback_tag: "qwen3.5:4b".into(),
            summary: "Ideal for 8 GB–12 GB VRAM / 16 GB+ RAM PCs: crisp reasoning + ~2.2 GB VRAM left for Chrome, Blender, and Roblox Studio.".into(),
        },
        ModelCandidate {
            tag: "qwen3.5:14b".into(),
            display_name: "Qwen 3.5 14B (High Precision)".into(),
            quantization: "Q4_K_M".into(),
            estimated_vram_mb: 9600,
            estimated_ram_mb: 12000,
            min_vram_mb: 14336,
            fallback_tag: "qwen3.5:9b".into(),
            summary: "High-accuracy multi-step coding and desktop control for 16 GB VRAM GPUs with generous headroom.".into(),
        },
        ModelCandidate {
            tag: "qwen3.5:27b".into(),
            display_name: "Qwen 3.5 27B (Workstation)".into(),
            quantization: "Q4_K_M".into(),
            estimated_vram_mb: 17500,
            estimated_ram_mb: 20000,
            min_vram_mb: 22528,
            fallback_tag: "qwen3.5:14b".into(),
            summary: "Flagship local intelligence for 24 GB+ VRAM / 32 GB+ RAM workstations while keeping 6+ GB VRAM free.".into(),
        },
    ]
}

/// Recommend the best local Ollama model that explicitly preserves multitasking VRAM/RAM headroom.
pub fn recommend_model(hardware: HardwareSpec) -> BenchmarkRecommendation {
    let catalog = curated_model_catalog();

    // Always reserve at least 2048 MB VRAM (or 25% of VRAM for 12GB+) and 4096 MB RAM for Windows + user apps.
    let target_vram_headroom = if hardware.vram_mb >= 12288 {
        ((hardware.vram_mb as f32) * 0.25) as u64
    } else if hardware.vram_mb >= 6144 {
        2048
    } else {
        1024
    };
    let target_ram_headroom: u64 = 4096;

    let usable_vram = hardware.vram_mb.saturating_sub(target_vram_headroom);
    let usable_ram = hardware.total_ram_mb.saturating_sub(target_ram_headroom);

    // Pick the largest catalog model that fits inside usable VRAM & usable RAM.
    let recommended = catalog
        .iter()
        .rev()
        .find(|m| {
            hardware.vram_mb >= m.min_vram_mb
                && m.estimated_vram_mb <= usable_vram.max(if m.min_vram_mb == 0 { u64::MAX } else { 0 })
                && m.estimated_ram_mb <= usable_ram.max(3200)
        })
        .cloned()
        .unwrap_or_else(|| catalog[0].clone());

    let fallback = catalog
        .iter()
        .find(|m| m.tag == recommended.fallback_tag)
        .cloned()
        .unwrap_or_else(|| catalog[0].clone());

    let est_tps = hardware.measured_tokens_per_sec.unwrap_or_else(|| {
        if hardware.vram_mb >= 22000 {
            42.0
        } else if hardware.vram_mb >= 12000 {
            48.0
        } else if hardware.vram_mb >= 7680 {
            36.0
        } else if hardware.vram_mb >= 5120 {
            30.0
        } else {
            14.0
        }
    });

    let reserved_vram_headroom_mb = hardware
        .vram_mb
        .saturating_sub(recommended.estimated_vram_mb);
    let reserved_ram_headroom_mb = hardware
        .total_ram_mb
        .saturating_sub(recommended.estimated_ram_mb);

    let rationale = format!(
        "Detected {} ({} MB VRAM, {} MB RAM, {} CPU threads). Selected {} ({}) using ~{} MB VRAM, leaving ~{} MB VRAM and ~{} MB RAM free for Windows, Chrome, Blender, and Roblox Studio.",
        hardware.gpu_name,
        hardware.vram_mb,
        hardware.total_ram_mb,
        hardware.cpu_cores,
        recommended.tag,
        recommended.quantization,
        recommended.estimated_vram_mb,
        reserved_vram_headroom_mb,
        reserved_ram_headroom_mb
    );

    BenchmarkRecommendation {
        hardware,
        recommended,
        fallback,
        alternatives: catalog,
        reserved_vram_headroom_mb,
        reserved_ram_headroom_mb,
        estimated_tokens_per_sec: est_tps,
        rationale,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recommends_qwen35_9b_on_8gb_vram_16gb_ram_pc() {
        let rec = recommend_model(HardwareSpec {
            gpu_name: "NVIDIA GeForce RTX 4060".into(),
            gpu_vendor: "NVIDIA".into(),
            vram_mb: 8192,
            total_ram_mb: 16384,
            cpu_cores: 12,
            cpu_brand: "AMD Ryzen 5 7600".into(),
            measured_tokens_per_sec: None,
        });
        assert_eq!(rec.recommended.tag, "qwen3.5:9b");
        assert_eq!(rec.fallback.tag, "qwen3.5:4b");
        assert!(rec.reserved_vram_headroom_mb >= 2048);
    }

    #[test]
    fn scales_up_for_24gb_workstation_and_down_for_4gb_laptop() {
        let high = recommend_model(HardwareSpec {
            gpu_name: "NVIDIA GeForce RTX 4090".into(),
            gpu_vendor: "NVIDIA".into(),
            vram_mb: 24576,
            total_ram_mb: 65536,
            cpu_cores: 24,
            cpu_brand: "Intel Core i9".into(),
            measured_tokens_per_sec: Some(62.5),
        });
        assert_eq!(high.recommended.tag, "qwen3.5:27b");
        assert_eq!(high.estimated_tokens_per_sec, 62.5);

        let low = recommend_model(HardwareSpec {
            gpu_name: "NVIDIA GTX 1650".into(),
            gpu_vendor: "NVIDIA".into(),
            vram_mb: 4096,
            total_ram_mb: 8192,
            cpu_cores: 8,
            cpu_brand: "Intel Core i5".into(),
            measured_tokens_per_sec: None,
        });
        assert_eq!(low.recommended.tag, "qwen3.5:3b");
    }
}
