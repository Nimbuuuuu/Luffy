use crate::image_cmp::{self, ImageCompareReportInput, RgbaImage};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path};

fn compare(a: &RgbaImage, b: &RgbaImage, out: &Path) -> Result<Value> {
    if (a.width, a.height) != (b.width, b.height) {
        return Ok(Value::Null);
    }
    let (w, h) = (b.width, b.height);
    let mut diff = b.clone();
    let mut bounds = [w, h, 0, 0];
    let mut changed = 0u64;
    let mut squared = 0u64;
    let mut rgb = [0i64; 3];
    for (i, (p, q)) in a
        .data
        .chunks_exact(4)
        .zip(diff.data.chunks_exact_mut(4))
        .enumerate()
    {
        for c in 0..3 {
            rgb[c] += i64::from(q[c]) - i64::from(p[c]);
            q[c] = q[c].abs_diff(p[c]);
            squared += u64::from(q[c]).pow(2);
        }
        q[3] = 255;
        if q[..3] != [0, 0, 0] {
            changed += 1;
            let (x, y) = (i as u32 % w, i as u32 / w);
            bounds = [
                bounds[0].min(x),
                bounds[1].min(y),
                bounds[2].max(x + 1),
                bounds[3].max(y + 1),
            ];
        }
    }
    let [x, y, right, bottom] = bounds;
    let region = (changed > 0).then(|| [x, y, right - x, bottom - y]);
    let n = f64::from(w) * f64::from(h);
    let psnr = (squared > 0).then(|| 10.0 * (255.0 * 255.0 * 3.0 * n / squared as f64).log10());
    let ssim = image_cmp::compute_ssim(
        &image_cmp::to_luma(a),
        &image_cmp::to_luma(b),
        w as usize,
        h as usize,
    );
    image_cmp::write_png(out, &diff)?;
    Ok(json!({"ssim":ssim,"psnr_db":psnr,"identical":changed==0,
        "mean_rgb_delta":rgb.map(|s|s as f64/n),"region_xywh":region,
        "changed_fraction":changed as f64/n}))
}

fn read_frame(path: &Path) -> Result<RgbaImage> {
    ensure!(
        path.symlink_metadata()?.is_file() && path.metadata()?.len() <= 128 * 1024 * 1024,
        "invalid frame file"
    );
    let bytes = fs::read(path)?;
    image_cmp::decode_png(&bytes)
}

pub fn analyze(dir: &Path) -> Result<()> {
    let mut frames = Vec::new();
    for entry in fs::read_dir(dir)? {
        let e = entry?;
        let path = e.path();
        if !e.file_type()?.is_file() || e.metadata()?.len() > 1024 * 1024 {
            continue;
        }
        let Some(frame) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_prefix("frame-"))
            .and_then(|s| s.strip_suffix(".json"))
            .and_then(|s| s.parse::<u64>().ok())
        else {
            continue;
        };
        if path.with_extension("png").is_file() {
            frames.push((e.metadata()?.modified()?, frame, path));
        }
    }
    frames.sort_unstable();
    let (_, frame, path) = frames
        .pop()
        .context("No complete Vision captures. Capture a frame first.")?;
    let telemetry: Value = serde_json::from_slice(&fs::read(&path)?)?;
    let current = ImageCompareReportInput {
        path: String::new(),
        image: read_frame(&path.with_extension("png"))?,
    };
    let stats = image_cmp::analyze_single_frame(&current);
    let mut observations = Vec::new();
    if stats.black_frame {
        observations.push("Near-black frame. Check for fades or loading screens.")
    }
    if stats.mean_luma > 253.5 {
        observations.push("Near-white frame. Check exposure and scene transitions.")
    }
    let difference = dir.join("difference.png");
    let mut comparison = Value::Null;
    if let Some((_, prev, p)) = frames.pop() {
        let prior: Value = serde_json::from_slice(&fs::read(&p)?)?;
        if prev < frame
            && prior["session"] == telemetry["session"]
            && let (Some(start), Some(end)) = (
                prior["elapsed_ms"].as_u64(),
                telemetry["elapsed_ms"].as_u64(),
            )
            && start < end
        {
            comparison = compare(
                &read_frame(&p.with_extension("png"))?,
                &current.image,
                &difference,
            )?;
            if !comparison.is_null() {
                comparison["previous_frame"] = json!(prev);
                comparison["frame_gap"] = json!(frame - prev);
                comparison["elapsed_ms"] = json!(end - start);
            }
        }
    }
    if comparison.is_null() && difference.is_file() {
        fs::remove_file(difference)?;
    }
    let report = json!({"frame":frame,"screenshot":path.with_extension("png").file_name().unwrap().to_string_lossy(),
        "width":current.image.width,"height":current.image.height,"telemetry":telemetry,
        "observations":observations,"confidence":"unverified","shadow_latency_ms":null,
        "mean_luma":stats.mean_luma,"vertical_striping":stats.vertical_striping,"horizontal_banding":stats.horizontal_banding,
        "comparison":comparison,"suggestion":"Review motion and camera changes before attributing pixel differences to shadows. Compare against matched reference frames."});
    let data = serde_json::to_string_pretty(&report)?;
    fs::write(dir.join("report.json"), &data)?;
    println!("{data}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sequence_reports_bounds_and_discards_stale_heatmap() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("vision-analysis-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let mut img = RgbaImage {
            width: 8,
            height: 8,
            data: vec![255; 256],
        };
        for n in [9, 10, 11, 12] {
            if n == 10 {
                img.data[40] = 0;
            }
            if n == 12 {
                img.width = 4;
                img.height = 16;
            }
            image_cmp::write_png(&dir.join(format!("frame-{n}.png")), &img)?;
            fs::write(
                dir.join(format!("frame-{n}.json")),
                json!({"frame":n,"elapsed_ms":n*30}).to_string(),
            )?;
            analyze(&dir)?;
            let r: Value = serde_json::from_slice(&fs::read(dir.join("report.json"))?)?;
            assert_eq!(r["frame"], n);
            match n {
                10 => assert_eq!(r["comparison"]["region_xywh"], json!([2, 1, 1, 1])),
                11 => assert_eq!(r["comparison"]["identical"], true),
                _ => assert!(!dir.join("difference.png").exists()),
            }
        }
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
