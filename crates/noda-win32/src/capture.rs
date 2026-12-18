//! Anti-Spam Live-View Pixel Diff Engine (Pure Permissive Rust `image` crate — zero LGPL).
//!
//! Compares consecutive desktop screenshots so Telegram Live-View only calls `editMessageMedia`
//! when the screen meaningfully changes above `threshold_ratio` (default 1.5%).

use image::RgbaImage;

#[derive(Debug, Clone)]
pub struct DiffResult {
    pub changed_ratio: f32,
    pub meaningful_change: bool,
}

/// Compare two RGBA frames using fast strided sampling (every 2nd pixel) and channel delta.
pub fn compute_frame_diff(prev: &RgbaImage, curr: &RgbaImage, threshold_ratio: f32) -> DiffResult {
    if prev.dimensions() != curr.dimensions() {
        return DiffResult {
            changed_ratio: 1.0,
            meaningful_change: true,
        };
    }

    let (w, h) = curr.dimensions();
    if w == 0 || h == 0 {
        return DiffResult {
            changed_ratio: 0.0,
            meaningful_change: false,
        };
    }

    let mut sampled = 0u64;
    let mut changed = 0u64;
    let channel_delta_threshold: i16 = 18;

    for y in (0..h).step_by(2) {
        for x in (0..w).step_by(2) {
            sampled += 1;
            let p1 = prev.get_pixel(x, y).0;
            let p2 = curr.get_pixel(x, y).0;
            let dr = (p1[0] as i16 - p2[0] as i16).abs();
            let dg = (p1[1] as i16 - p2[1] as i16).abs();
            let db = (p1[2] as i16 - p2[2] as i16).abs();
            if dr > channel_delta_threshold
                || dg > channel_delta_threshold
                || db > channel_delta_threshold
            {
                changed += 1;
            }
        }
    }

    let ratio = if sampled == 0 {
        0.0
    } else {
        (changed as f32) / (sampled as f32)
    };

    DiffResult {
        changed_ratio: ratio,
        meaningful_change: ratio >= threshold_ratio,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn suppresses_identical_frames_and_detects_meaningful_ui_changes() {
        let img1 = RgbaImage::from_pixel(100, 100, Rgba([20, 20, 20, 255]));
        let mut img2 = img1.clone();

        let same = compute_frame_diff(&img1, &img2, 0.015);
        assert!(!same.meaningful_change);
        assert_eq!(same.changed_ratio, 0.0);

        // Paint a 30x30 dialog box onto img2 (~9% of pixels)
        for y in 20..50 {
            for x in 20..50 {
                img2.put_pixel(x, y, Rgba([240, 240, 240, 255]));
            }
        }

        let diff = compute_frame_diff(&img1, &img2, 0.015);
        assert!(diff.meaningful_change);
        assert!(diff.changed_ratio > 0.05);
    }
}
