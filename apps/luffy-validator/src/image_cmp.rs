use std::fs::File;
use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result, bail};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::core::PCWSTR;
use zlib_rs::{InflateConfig, ReturnCode};

use crate::json::Json;
use crate::model::ImageCompareReport;

#[derive(Debug, Clone)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    /// Packed RGBA8 pixels (`width * height * 4`).
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct CaptureMetadata {
    pub camera: Option<String>,
    pub position: Option<String>,
    pub rotation: Option<String>,
    pub fov: Option<String>,
    pub scene: Option<String>,
    pub time_of_day: Option<String>,
    pub lighting: Option<String>,
    pub weather: Option<String>,
    pub profile: Option<String>,
    pub reconstruction: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[allow(dead_code)]
pub struct ImageCompareReportInput {
    pub path: String,
    pub image: RgbaImage,
}

#[derive(Debug, Clone, Copy)]
pub struct FrameDefects {
    pub mean_luma: f64,
    pub black_frame: bool,
    pub vertical_striping: f64,
    pub horizontal_banding: f64,
}

pub fn load_rgba(path: &Path) -> Result<RgbaImage> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        && let Ok(img) = decode_png(&bytes)
    {
        return Ok(img);
    }
    decode_via_wic(path)
}

fn decode_via_wic(path: &Path) -> Result<RgbaImage> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let wide: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().chain([0]).collect();
        let decoder = factory.CreateDecoderFromFilename(
            PCWSTR(wide.as_ptr()),
            None,
            windows::Win32::Foundation::GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        let frame = decoder.GetFrame(0)?;
        let mut w = 0u32;
        let mut h = 0u32;
        frame.GetSize(&mut w, &mut h)?;
        let conv = factory.CreateFormatConverter()?;
        conv.Initialize(
            &frame,
            &GUID_WICPixelFormat32bppRGBA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let stride = w * 4;
        let mut data = vec![0u8; (stride * h) as usize];
        conv.CopyPixels(std::ptr::null(), stride, &mut data)?;
        Ok(RgbaImage { width: w, height: h, data })
    }
}

pub fn decode_png(bytes: &[u8]) -> Result<RgbaImage> {
    anyhow::ensure!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "not PNG");
    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut bit_depth = 0u8;
    let mut color_type = 0u8;
    let mut interlace = 0u8;
    let mut idat = Vec::new();
    while pos + 12 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[pos..pos + 4].try_into()?) as usize;
        let kind = &bytes[pos + 4..pos + 8];
        let payload = bytes.get(pos + 8..pos + 8 + len).context("truncated PNG chunk")?;
        if kind == b"IHDR" {
            anyhow::ensure!(payload.len() >= 13, "bad IHDR");
            width = u32::from_be_bytes(payload[0..4].try_into()?);
            height = u32::from_be_bytes(payload[4..8].try_into()?);
            bit_depth = payload[8];
            color_type = payload[9];
            interlace = payload[12];
        } else if kind == b"IDAT" {
            idat.extend_from_slice(payload);
        } else if kind == b"IEND" {
            break;
        }
        pos += 12 + len;
    }
    anyhow::ensure!(bit_depth == 8 && interlace == 0, "only non-interlaced 8-bit PNG in fast path");
    let bpp = match color_type {
        0 => 1usize,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => bail!("unsupported PNG color type {color_type}, use WIC"),
    };
    anyhow::ensure!(width > 0 && height > 0 && u64::from(width) * u64::from(height) <= 33_177_600, "invalid or oversized PNG");
    let stride = width as usize * bpp;
    let expected = height as usize * (stride + 1);
    let mut raw_buf = vec![0u8; expected];
    let (raw, rc) = zlib_rs::decompress_slice(&mut raw_buf, &idat, InflateConfig::default());
    anyhow::ensure!(matches!(rc, ReturnCode::StreamEnd | ReturnCode::Ok) && raw.len() == expected, "PNG inflate error");

    let mut unfilt = vec![0u8; height as usize * stride];
    for y in 0..height as usize {
        let src_row = &raw[y * (stride + 1)..(y + 1) * (stride + 1)];
        let ftype = src_row[0];
        let scan = &src_row[1..];
        let dst_off = y * stride;
        for x in 0..stride {
            let a = if x >= bpp { unfilt[dst_off + x - bpp] } else { 0 };
            let b = if y > 0 { unfilt[(y - 1) * stride + x] } else { 0 };
            let c = if y > 0 && x >= bpp { unfilt[(y - 1) * stride + x - bpp] } else { 0 };
            unfilt[dst_off + x] = match ftype {
                0 => scan[x],
                1 => scan[x].wrapping_add(a),
                2 => scan[x].wrapping_add(b),
                3 => scan[x].wrapping_add(((u16::from(a) + u16::from(b)) / 2) as u8),
                4 => scan[x].wrapping_add(paeth(a, b, c)),
                _ => bail!("bad PNG filter {ftype}"),
            };
        }
    }

    let mut rgba = vec![0u8; (width * height * 4) as usize];
    for i in 0..(width * height) as usize {
        match color_type {
            0 => { let g = unfilt[i]; rgba[i * 4..i * 4 + 4].copy_from_slice(&[g, g, g, 255]); }
            2 => { rgba[i * 4..i * 4 + 4].copy_from_slice(&[unfilt[i * 3], unfilt[i * 3 + 1], unfilt[i * 3 + 2], 255]); }
            4 => { let g = unfilt[i * 2]; rgba[i * 4..i * 4 + 4].copy_from_slice(&[g, g, g, unfilt[i * 2 + 1]]); }
            6 => { rgba[i * 4..i * 4 + 4].copy_from_slice(&unfilt[i * 4..i * 4 + 4]); }
            _ => unreachable!(),
        }
    }
    Ok(RgbaImage { width, height, data: rgba })
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = i32::from(a) + i32::from(b) - i32::from(c);
    let pa = (p - i32::from(a)).abs();
    let pb = (p - i32::from(b)).abs();
    let pc = (p - i32::from(c)).abs();
    if pa <= pb && pa <= pc { a } else if pb <= pc { b } else { c }
}

pub fn write_png(path: &Path, img: &RgbaImage) -> Result<()> {
    let stride = img.width as usize * 4;
    let mut raw = Vec::with_capacity(img.height as usize * (stride + 1));
    for y in 0..img.height as usize {
        raw.push(0);
        raw.extend_from_slice(&img.data[y * stride..(y + 1) * stride]);
    }
    let mut compressed = Vec::with_capacity(raw.len());
    let mut comp_buf = vec![0u8; raw.len() + raw.len() / 100 + 1024];
    let (deflated, rc) = zlib_rs::compress_slice(&mut comp_buf, &raw, zlib_rs::DeflateConfig::default());
    anyhow::ensure!(matches!(rc, ReturnCode::StreamEnd | ReturnCode::Ok));
    compressed.extend_from_slice(deflated);

    let mut out = File::create(path)?;
    out.write_all(b"\x89PNG\r\n\x1a\n")?;
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&img.width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&img.height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // RGBA
    write_png_chunk(&mut out, b"IHDR", &ihdr)?;
    write_png_chunk(&mut out, b"IDAT", &compressed)?;
    write_png_chunk(&mut out, b"IEND", &[])?;
    Ok(())
}

fn write_png_chunk(out: &mut impl Write, kind: &[u8; 4], data: &[u8]) -> Result<()> {
    out.write_all(&(data.len() as u32).to_be_bytes())?;
    out.write_all(kind)?;
    out.write_all(data)?;
    let crc = crc32(kind, data);
    out.write_all(&crc.to_be_bytes())?;
    Ok(())
}

fn crc32(kind: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in kind.iter().chain(data.iter()) {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

pub fn load_metadata(sidecar: Option<&Path>, image_path: &Path) -> Option<CaptureMetadata> {
    let auto = Path::new(&format!("{}.meta.json", image_path.display())).to_path_buf();
    let target = sidecar.filter(|p| p.is_file()).unwrap_or(&auto);
    let text = std::fs::read_to_string(target).ok()?;
    let json = Json::parse(&text).ok()?;
    let s = |k: &str| json.get(k).and_then(Json::as_str).map(ToOwned::to_owned);
    Some(CaptureMetadata {
        camera: s("camera"),
        position: s("position"),
        rotation: s("rotation"),
        fov: s("fov"),
        scene: s("scene"),
        time_of_day: s("timeOfDay").or_else(|| s("time_of_day")),
        lighting: s("lighting"),
        weather: s("weather"),
        profile: s("profile"),
        reconstruction: s("reconstruction"),
        width: json.get("width").and_then(Json::as_u64).map(|v| v as u32),
        height: json.get("height").and_then(Json::as_u64).map(|v| v as u32),
    })
}

pub fn write_image_meta_template(out_path: &Path) -> Result<()> {
    let tpl = Json::obj(vec![
        ("_instructions", Json::Str("Save alongside screenshot as <image>.png.meta.json with exact capture coordinates before comparison.".into())),
        ("scene", Json::Str("vice_beach_boardwalk".into())),
        ("profile", Json::Str("series-s | series-x".into())),
        ("reconstruction", Json::Str("title_taau | native".into())),
        ("camera", Json::Str("fixed_benchmark_cam_01".into())),
        ("position", Json::Str("x=0.0,y=0.0,z=0.0".into())),
        ("rotation", Json::Str("pitch=0.0,yaw=0.0,roll=0.0".into())),
        ("fov", Json::Str("default".into())),
        ("timeOfDay", Json::Str("12:00".into())),
        ("lighting", Json::Str("clear_daylight".into())),
        ("weather", Json::Str("clear".into())),
        ("width", Json::Num(1920.0)),
        ("height", Json::Num(1080.0)),
    ]);
    if let Some(parent) = out_path.parent() && !parent.as_os_str().is_empty() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(out_path, tpl.to_pretty())?;
    Ok(())
}

pub fn compare_images(
    ref_path: &Path,
    cap_path: &Path,
    ref_meta: Option<&CaptureMetadata>,
    cap_meta: Option<&CaptureMetadata>,
    heatmap_out: Option<&Path>,
) -> Result<ImageCompareReport> {
    let r = load_rgba(ref_path)?;
    let c = load_rgba(cap_path)?;
    let defects = analyze_single_frame(&ImageCompareReportInput {
        path: cap_path.display().to_string(),
        image: c.clone(),
    });

    let mut mismatches = Vec::new();
    if r.width != c.width || r.height != c.height {
        mismatches.push(format!(
            "Output resolution mismatch: reference is {}x{}, capture is {}x{}",
            r.width, r.height, c.width, c.height
        ));
    }
    if let (Some(rm), Some(cm)) = (ref_meta, cap_meta) {
        for (field, rv, cv) in [
            ("camera", &rm.camera, &cm.camera),
            ("position", &rm.position, &cm.position),
            ("rotation", &rm.rotation, &cm.rotation),
            ("fov", &rm.fov, &cm.fov),
            ("scene", &rm.scene, &cm.scene),
            ("timeOfDay", &rm.time_of_day, &cm.time_of_day),
            ("lighting", &rm.lighting, &cm.lighting),
            ("weather", &rm.weather, &cm.weather),
            ("profile", &rm.profile, &cm.profile),
            ("reconstruction", &rm.reconstruction, &cm.reconstruction),
        ] {
            if let (Some(a), Some(b)) = (rv, cv)
                && a.trim() != b.trim()
            {
                mismatches.push(format!("{field} mismatch: ref='{a}', capture='{b}'"));
            }
        }
    }

    if !mismatches.is_empty() {
        return Ok(ImageCompareReport {
            reference_path: ref_path.display().to_string(),
            capture_path: cap_path.display().to_string(),
            ref_width: r.width,
            ref_height: r.height,
            cap_width: c.width,
            cap_height: c.height,
            condition_mismatch: true,
            mismatch_reasons: mismatches,
            mean_pixel_diff: None,
            max_pixel_diff: None,
            psnr_db: None,
            ssim: None,
            ms_ssim: None,
            lpips: None,
            histogram_similarity: None,
            edge_similarity: None,
            capture_black_frame: defects.black_frame,
            capture_vertical_striping: defects.vertical_striping,
            capture_horizontal_banding: defects.horizontal_banding,
            heatmap_path: None,
        });
    }

    let n_pix = (r.width * r.height) as usize;
    let mut sum_abs = 0u64;
    let mut sum_sq = 0f64;
    let mut max_d = 0u8;
    let mut hm = RgbaImage { width: r.width, height: r.height, data: vec![0; n_pix * 4] };

    for i in 0..n_pix {
        let idx = i * 4;
        let dr = r.data[idx].abs_diff(c.data[idx]);
        let dg = r.data[idx + 1].abs_diff(c.data[idx + 1]);
        let db = r.data[idx + 2].abs_diff(c.data[idx + 2]);
        sum_abs += u64::from(dr) + u64::from(dg) + u64::from(db);
        let d_pix = dr.max(dg).max(db);
        max_d = max_d.max(d_pix);
        sum_sq += f64::from(dr) * f64::from(dr) + f64::from(dg) * f64::from(dg) + f64::from(db) * f64::from(db);

        let heat = ((u16::from(dr) + u16::from(dg) + u16::from(db)) / 3).min(255) as u8;
        let [hr, hg, hb] = inferno_lut(heat.saturating_mul(3).min(255));
        hm.data[idx..idx + 4].copy_from_slice(&[hr, hg, hb, 255]);
    }

    let heatmap_saved = if let Some(out) = heatmap_out {
        if let Some(parent) = out.parent() && !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
        write_png(out, &hm)?;
        Some(out.display().to_string())
    } else {
        None
    };

    let mean_diff = sum_abs as f64 / (n_pix * 3) as f64;
    let mse = sum_sq / (n_pix * 3) as f64;
    let psnr = if mse <= 1e-12 { 99.99 } else { 10.0 * (255.0f64 * 255.0 / mse).log10() };
    let luma_r = to_luma(&r);
    let luma_c = to_luma(&c);
    let ssim_val = compute_ssim(&luma_r, &luma_c, r.width as usize, r.height as usize);
    let ms_ssim_val = compute_ms_ssim(&luma_r, &luma_c, r.width as usize, r.height as usize);
    let hist_sim = histogram_bhattacharyya(&r, &c);
    let edge_sim = sobel_edge_similarity(&luma_r, &luma_c, r.width as usize, r.height as usize);

    Ok(ImageCompareReport {
        reference_path: ref_path.display().to_string(),
        capture_path: cap_path.display().to_string(),
        ref_width: r.width,
        ref_height: r.height,
        cap_width: c.width,
        cap_height: c.height,
        condition_mismatch: false,
        mismatch_reasons: Vec::new(),
        mean_pixel_diff: Some(mean_diff),
        max_pixel_diff: Some(max_d),
        psnr_db: Some(psnr),
        ssim: Some(ssim_val),
        ms_ssim: Some(ms_ssim_val),
        lpips: None, // Optional external neural LPIPS not bundled
        histogram_similarity: Some(hist_sim),
        edge_similarity: Some(edge_sim),
        capture_black_frame: defects.black_frame,
        capture_vertical_striping: defects.vertical_striping,
        capture_horizontal_banding: defects.horizontal_banding,
        heatmap_path: heatmap_saved,
    })
}

pub struct SequenceSummary {
    pub pairs: usize,
    pub mismatched: usize,
    pub mean_psnr_db: Option<f64>,
    pub min_ssim: Option<f64>,
    pub min_ms_ssim: Option<f64>,
    pub max_striping: f64,
    pub max_banding: f64,
    pub black_frames: usize,
    pub frames: Vec<ImageCompareReport>,
}

impl SequenceSummary {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("pairs", Json::Num(self.pairs as f64)),
            ("mismatched", Json::Num(self.mismatched as f64)),
            ("meanPsnrDb", crate::json::opt_f64(self.mean_psnr_db)),
            ("minSsim", crate::json::opt_f64(self.min_ssim)),
            ("minMsSsim", crate::json::opt_f64(self.min_ms_ssim)),
            ("maxStriping", Json::Num(self.max_striping)),
            ("maxBanding", Json::Num(self.max_banding)),
            ("blackFrames", Json::Num(self.black_frames as f64)),
            ("frames", Json::Arr(self.frames.iter().map(ImageCompareReport::to_json).collect())),
        ])
    }
}

pub fn compare_sequences(ref_dir: &Path, cap_dir: &Path, heatmap_dir: Option<&Path>) -> Result<SequenceSummary> {
    let collect = |dir: &Path| -> Result<Vec<std::path::PathBuf>> {
        let mut files: Vec<_> = std::fs::read_dir(dir)?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && matches!(
                p.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "bmp" | "tif" | "tiff"
            ))
            .collect();
        files.sort();
        Ok(files)
    };
    let refs = collect(ref_dir)?;
    let caps = collect(cap_dir)?;
    anyhow::ensure!(!refs.is_empty() && refs.len() == caps.len(),
        "Matched sequences required: ref has {}, capture has {}", refs.len(), caps.len());
    if let Some(hd) = heatmap_dir {
        std::fs::create_dir_all(hd)?;
    }
    let mut frames = Vec::with_capacity(refs.len());
    for (idx, (rp, cp)) in refs.iter().zip(caps.iter()).enumerate() {
        let rm = load_metadata(None, rp);
        let cm = load_metadata(None, cp);
        let hm = heatmap_dir.map(|d| d.join(format!("diff_{idx:04}.png")));
        frames.push(compare_images(rp, cp, rm.as_ref(), cm.as_ref(), hm.as_deref())?);
    }
    let valid: Vec<_> = frames.iter().filter(|f| !f.condition_mismatch).collect();
    let mean_psnr_db = (!valid.is_empty()).then(|| {
        valid.iter().filter_map(|f| f.psnr_db).sum::<f64>() / valid.len() as f64
    });
    let min_ssim = valid.iter().filter_map(|f| f.ssim).reduce(f64::min);
    let min_ms_ssim = valid.iter().filter_map(|f| f.ms_ssim).reduce(f64::min);
    let max_striping = frames.iter().map(|f| f.capture_vertical_striping).fold(0.0f64, f64::max);
    let max_banding = frames.iter().map(|f| f.capture_horizontal_banding).fold(0.0f64, f64::max);
    let black_frames = frames.iter().filter(|f| f.capture_black_frame).count();
    Ok(SequenceSummary {
        pairs: frames.len(),
        mismatched: frames.iter().filter(|f| f.condition_mismatch).count(),
        mean_psnr_db,
        min_ssim,
        min_ms_ssim,
        max_striping,
        max_banding,
        black_frames,
        frames,
    })
}

pub fn analyze_single_frame(input: &ImageCompareReportInput) -> FrameDefects {
    let img = &input.image;
    let w = img.width as usize;
    let h = img.height as usize;
    let luma = to_luma(img);
    let mean_luma = if luma.is_empty() { 0.0 } else { luma.iter().sum::<f64>() / luma.len() as f64 };
    let var_luma = if luma.is_empty() {
        0.0
    } else {
        luma.iter().map(|&v| (v - mean_luma) * (v - mean_luma)).sum::<f64>() / luma.len() as f64
    };
    let black_frame = mean_luma < 1.5 && var_luma < 4.0;

    // Column alternation detector for vertical striping artifacts.
    let mut vert_accum = 0.0;
    if w >= 4 && h >= 2 {
        let mut col_means = vec![0.0; w];
        for y in 0..h {
            for x in 0..w {
                col_means[x] += luma[y * w + x];
            }
        }
        for v in &mut col_means {
            *v /= h as f64;
        }
        let diffs: f64 = col_means.windows(2).map(|p| (p[1] - p[0]).abs()).sum();
        vert_accum = (diffs / (w - 1) as f64) / 255.0;
    }

    // Row jump detector for horizontal banding artifacts.
    let mut horiz_accum = 0.0;
    if h >= 4 && w >= 2 {
        let mut row_means = vec![0.0; h];
        for y in 0..h {
            let row = &luma[y * w..(y + 1) * w];
            row_means[y] = row.iter().sum::<f64>() / w as f64;
        }
        let diffs: f64 = row_means.windows(2).map(|p| (p[1] - p[0]).abs()).sum();
        horiz_accum = (diffs / (h - 1) as f64) / 255.0;
    }

    FrameDefects {
        mean_luma,
        black_frame,
        vertical_striping: vert_accum,
        horizontal_banding: horiz_accum,
    }
}

pub(crate) fn to_luma(img: &RgbaImage) -> Vec<f64> {
    img.data
        .chunks_exact(4)
        .map(|p| 0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2]))
        .collect()
}

pub(crate) fn compute_ssim(a: &[f64], b: &[f64], w: usize, h: usize) -> f64 {
    let win = 8usize.min(w).min(h).max(1);
    let step = (win / 2).max(1);
    let c1 = (0.01 * 255.0) * (0.01 * 255.0);
    let c2 = (0.03 * 255.0) * (0.03 * 255.0);
    let mut sum = 0.0;
    let mut count = 0usize;

    for y0 in (0..=h - win).step_by(step) {
        for x0 in (0..=w - win).step_by(step) {
            let n = (win * win) as f64;
            let (mut ma, mut mb) = (0.0, 0.0);
            for dy in 0..win {
                let row = (y0 + dy) * w + x0;
                for dx in 0..win {
                    ma += a[row + dx];
                    mb += b[row + dx];
                }
            }
            ma /= n;
            mb /= n;
            let (mut va, mut vb, mut cov) = (0.0, 0.0, 0.0);
            for dy in 0..win {
                let row = (y0 + dy) * w + x0;
                for dx in 0..win {
                    let da = a[row + dx] - ma;
                    let db = b[row + dx] - mb;
                    va += da * da;
                    vb += db * db;
                    cov += da * db;
                }
            }
            va /= n;
            vb /= n;
            cov /= n;
            let num = (2.0 * ma * mb + c1) * (2.0 * cov + c2);
            let den = (ma * ma + mb * mb + c1) * (va + vb + c2);
            sum += (num / den).clamp(-1.0, 1.0);
            count += 1;
        }
    }
    if count == 0 { 1.0 } else { sum / count as f64 }
}

fn compute_ms_ssim(a: &[f64], b: &[f64], w: usize, h: usize) -> f64 {
    let weights = [0.0448, 0.2856, 0.3001, 0.2363, 0.1333];
    let mut cur_a = a.to_vec();
    let mut cur_b = b.to_vec();
    let (mut cw, mut ch) = (w, h);
    let mut acc = 0.0;
    let mut wsum = 0.0;
    for wt in weights {
        if cw < 4 || ch < 4 {
            break;
        }
        acc += compute_ssim(&cur_a, &cur_b, cw, ch) * wt;
        wsum += wt;
        cur_a = downsample2x(&cur_a, cw, ch);
        cur_b = downsample2x(&cur_b, cw, ch);
        cw /= 2;
        ch /= 2;
    }
    if wsum <= 0.0 { compute_ssim(a, b, w, h) } else { acc / wsum }
}

fn downsample2x(src: &[f64], w: usize, h: usize) -> Vec<f64> {
    let nw = w / 2;
    let nh = h / 2;
    let mut out = vec![0.0; nw * nh];
    for y in 0..nh {
        for x in 0..nw {
            let p = 0.25 * (src[(y * 2) * w + x * 2]
                + src[(y * 2) * w + x * 2 + 1]
                + src[(y * 2 + 1) * w + x * 2]
                + src[(y * 2 + 1) * w + x * 2 + 1]);
            out[y * nw + x] = p;
        }
    }
    out
}

fn histogram_bhattacharyya(a: &RgbaImage, b: &RgbaImage) -> f64 {
    let mut ha = [[0.0f64; 64]; 3];
    let mut hb = [[0.0f64; 64]; 3];
    let n = (a.width * a.height) as f64;
    for px in a.data.chunks_exact(4) {
        for ch in 0..3 { ha[ch][(px[ch] >> 2) as usize] += 1.0 / n; }
    }
    for px in b.data.chunks_exact(4) {
        for ch in 0..3 { hb[ch][(px[ch] >> 2) as usize] += 1.0 / n; }
    }
    let mut coeff = 0.0;
    for ch in 0..3 {
        for bin in 0..64 {
            coeff += (ha[ch][bin] * hb[ch][bin]).sqrt();
        }
    }
    (coeff / 3.0).clamp(0.0, 1.0)
}

fn sobel_edge_similarity(a: &[f64], b: &[f64], w: usize, h: usize) -> f64 {
    if w < 3 || h < 3 {
        return 1.0;
    }
    let mut ea = Vec::with_capacity((w - 2) * (h - 2));
    let mut eb = Vec::with_capacity((w - 2) * (h - 2));
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            ea.push(sobel_at(a, w, x, y));
            eb.push(sobel_at(b, w, x, y));
        }
    }
    let ma = ea.iter().sum::<f64>() / ea.len() as f64;
    let mb = eb.iter().sum::<f64>() / eb.len() as f64;
    let (mut num, mut da2, mut db2) = (0.0, 0.0, 0.0);
    for (va, vb) in ea.iter().zip(eb.iter()) {
        let da = va - ma;
        let db = vb - mb;
        num += da * db;
        da2 += da * da;
        db2 += db * db;
    }
    if da2 * db2 <= 1e-12 {
        1.0
    } else {
        (num / (da2 * db2).sqrt()).clamp(-1.0, 1.0)
    }
}

fn sobel_at(p: &[f64], w: usize, x: usize, y: usize) -> f64 {
    let at = |xx: usize, yy: usize| p[yy * w + xx];
    let gx = -at(x - 1, y - 1) + at(x + 1, y - 1)
        - 2.0 * at(x - 1, y) + 2.0 * at(x + 1, y)
        - at(x - 1, y + 1) + at(x + 1, y + 1);
    let gy = -at(x - 1, y - 1) - 2.0 * at(x, y - 1) - at(x + 1, y - 1)
        + at(x - 1, y + 1) + 2.0 * at(x, y + 1) + at(x + 1, y + 1);
    (gx * gx + gy * gy).sqrt()
}

fn inferno_lut(v: u8) -> [u8; 3] {
    let t = f32::from(v) / 255.0;
    let r = (255.0 * t.powf(0.55)).min(255.0) as u8;
    let g = (255.0 * (t * 1.4 - 0.35).clamp(0.0, 1.0)).min(255.0) as u8;
    let b = (255.0 * (0.2 + 0.6 * (1.0 - (t - 0.4).abs() * 2.5).max(0.0) - t * 0.3).clamp(0.0, 1.0)) as u8;
    [r, g, b]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_roundtrip_and_image_comparison_metrics_and_mismatch_guard() {
        let dir = std::env::temp_dir().join(format!("luffy_img_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mut img_a = RgbaImage { width: 32, height: 32, data: vec![0; 32 * 32 * 4] };
        let mut img_b = img_a.clone();
        for y in 0..32usize {
            for x in 0..32usize {
                let i = (y * 32 + x) * 4;
                img_a.data[i..i + 4].copy_from_slice(&[((x * 7) & 0xff) as u8, ((y * 7) & 0xff) as u8, 128, 255]);
                img_b.data[i..i + 4].copy_from_slice(&[((x * 7) & 0xff) as u8, ((y * 7) & 0xff) as u8, 128, 255]);
            }
        }
        let pa = dir.join("ref.png");
        let pb = dir.join("cap.png");
        let hm = dir.join("heat.png");
        write_png(&pa, &img_a).unwrap();
        write_png(&pb, &img_b).unwrap();

        let same = compare_images(&pa, &pb, None, None, Some(&hm)).unwrap();
        assert!(!same.condition_mismatch);
        assert!(same.ssim.unwrap() > 0.999);
        assert!(same.ms_ssim.unwrap() > 0.999);
        assert!(same.psnr_db.unwrap() > 90.0);
        assert!(hm.is_file());

        // Metadata mismatch refuses fidelity score cleanly.
        let rm = CaptureMetadata { camera: Some("camA".into()), scene: Some("day".into()), ..Default::default() };
        let cm = CaptureMetadata { camera: Some("camB".into()), scene: Some("night".into()), ..Default::default() };
        let mismatch = compare_images(&pa, &pb, Some(&rm), Some(&cm), None).unwrap();
        assert!(mismatch.condition_mismatch);
        assert!(mismatch.ssim.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
