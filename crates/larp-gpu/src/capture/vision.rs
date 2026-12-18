//! Opt-in rolling game output. A controller updates atomic requests, while
//! one bounded worker waits for copy completion, analyzes and encodes frames.
use crate::{inspector, validator::now_ms};
use serde_json::json;
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicU8, Ordering::Relaxed},
        mpsc,
    },
    time::{Duration, Instant},
};
use windows::Win32::Graphics::Direct3D12::{D3D12_PLACED_SUBRESOURCE_FOOTPRINT, ID3D12Resource};

const SEQUENCE: u8 = 6;
const MAX_BYTES: u64 = 512 * 1024 * 1024;
static TX: OnceLock<Option<mpsc::SyncSender<Job>>> = OnceLock::new();
static START: OnceLock<Instant> = OnceLock::new();
static HOTKEY: AtomicU8 = AtomicU8::new(0);
static HELD: AtomicBool = AtomicBool::new(false);
static MARKED: AtomicBool = AtomicBool::new(false);
static MANUAL: AtomicBool = AtomicBool::new(false);
static PERIODIC: AtomicBool = AtomicBool::new(false);
static BURST: AtomicU8 = AtomicU8::new(0);
static LIMIT: AtomicU8 = AtomicU8::new(30);

#[derive(serde::Deserialize)]
#[serde(default)]
struct Control {
    enabled: bool,
    interval_secs: u64,
    max_frames: u8,
    hotkey: String,
}

impl Default for Control {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_secs: 5,
            max_frames: 30,
            hotkey: "F8".into(),
        }
    }
}

fn read_control(dir: &Path) -> Option<Control> {
    let path = dir.join("control.json");
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > 4096 {
        return None;
    }
    let c: Control = serde_json::from_reader(fs::File::open(path).ok()?.take(4096)).ok()?;
    (c.enabled
        && matches!(c.interval_secs, 0 | 1 | 3 | 5 | 10 | 30)
        && (1..=120).contains(&c.max_frames)
        && key(&c.hotkey).is_some())
    .then_some(c)
}

fn key(name: &str) -> Option<u8> {
    let n: u8 = name.strip_prefix('F')?.parse().ok()?;
    (1..=12).contains(&n).then(|| 0x70 + n - 1)
}

pub(crate) fn active() -> bool {
    HOTKEY.load(Relaxed) != 0
}

pub fn hotkey() -> Option<u8> {
    let vk = HOTKEY.load(Relaxed);
    (vk != 0).then_some(vk)
}

pub fn mark(down: bool) {
    if !HELD.swap(down, Relaxed) && down && active() {
        MARKED.store(true, Relaxed);
    }
}

fn controller(dir: PathBuf) {
    let mut last: Option<Instant> = None;
    loop {
        if let Some(c) = read_control(&dir) {
            LIMIT.store(c.max_frames, Relaxed);
            HOTKEY.store(key(&c.hotkey).unwrap_or(0), Relaxed);
            if fs::remove_file(dir.join("capture")).is_ok() {
                MANUAL.store(true, Relaxed);
            }
            if fs::remove_file(dir.join("sequence")).is_ok() {
                BURST.store(SEQUENCE.min(c.max_frames), Relaxed);
            }
            if c.interval_secs == 0 {
                PERIODIC.store(false, Relaxed);
                last = None;
            } else if last.is_none_or(|t| t.elapsed() >= Duration::from_secs(c.interval_secs)) {
                PERIODIC.store(true, Relaxed);
                last = Some(Instant::now());
            }
        } else {
            HOTKEY.store(0, Relaxed);
            for flag in [&MARKED, &HELD, &MANUAL, &PERIODIC] {
                flag.store(false, Relaxed);
            }
            BURST.store(0, Relaxed);
            last = None;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn start() -> Option<mpsc::SyncSender<Job>> {
    let dir = std::env::var_os("LARP_VISION_DIR")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| Some(std::env::current_exe().ok()?.parent()?.join("vision")))?;
    if !dir.is_absolute() {
        return None;
    }
    START.get_or_init(Instant::now);
    let (tx, rx) = mpsc::sync_channel::<Job>(SEQUENCE as usize);
    let out = dir.clone();
    let session = format!("{}-{}", now_ms(), std::process::id());
    std::thread::Builder::new()
        .name("vision-write".into())
        .spawn(move || {
            let mut prev = None;
            for job in rx {
                while crate::host::finished() < job.flight {
                    std::thread::sleep(Duration::from_millis(2));
                }
                if let Err(error) = save(&out, &session, job, &mut prev) {
                    tracing::warn!(%error, "Vision capture failed");
                }
            }
        })
        .ok()?;
    std::thread::Builder::new()
        .name("vision-control".into())
        .spawn(move || controller(dir))
        .ok()?;
    Some(tx)
}

pub(crate) struct Request {
    frame: u64,
    ts_ms: u64,
    elapsed_ms: u64,
    reason: &'static str,
}

pub(crate) fn request(frame: u64) -> Option<Request> {
    TX.get_or_init(start).as_ref()?;
    if !active() {
        return None;
    }
    let reason = if MARKED.swap(false, Relaxed) {
        "hotkey"
    } else if MANUAL.swap(false, Relaxed) {
        "manual"
    } else if BURST
        .fetch_update(Relaxed, Relaxed, |v| v.checked_sub(1))
        .is_ok()
    {
        "sequence"
    } else if PERIODIC.swap(false, Relaxed) {
        "interval"
    } else {
        return None;
    };
    Some(Request {
        frame,
        ts_ms: now_ms() as u64,
        elapsed_ms: START.get()?.elapsed().as_millis() as u64,
        reason,
    })
}

struct Job {
    request: Request,
    buffer: ID3D12Resource,
    footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    flight: u64,
    telemetry: Option<inspector::TelemetrySample>,
    passes: Option<inspector::GpuPassSummary>,
}

impl Request {
    pub(crate) fn submit(
        self,
        buffer: ID3D12Resource,
        footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
        flight: u64,
    ) {
        let (telemetry, passes) = inspector::vision_sample(self.frame);
        if let Some(Some(tx)) = TX.get()
            && tx
                .try_send(Job {
                    request: self,
                    buffer,
                    footprint,
                    flight,
                    telemetry,
                    passes,
                })
                .is_err()
        {
            tracing::warn!("Vision queue full or disconnected; dropped capture");
        }
    }
}

struct Previous {
    frame: u64,
    size: [u32; 2],
    mean: f32,
}

fn analyze(
    frame: u64,
    w: u32,
    h: u32,
    format: i32,
    raw: &[u8],
    prev: &mut Option<Previous>,
) -> Vec<serde_json::Value> {
    let grid = super::ANOMALY_GRID as usize;
    let samples: [[f32; 3]; super::ANOMALY_SAMPLES] = std::array::from_fn(|i| {
        let x = (2 * (i % grid) + 1) * w as usize / (2 * grid);
        let y = (2 * (i / grid) + 1) * h as usize / (2 * grid);
        let offset = y * (w as usize * 3 + 1) + 1 + x * 3;
        [0, 1, 2].map(|c| raw[offset + c] as f32 / 255.0)
    });
    let mean = samples
        .iter()
        .map(|c| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2])
        .sum::<f32>()
        / samples.len() as f32;
    let old = prev
        .replace(Previous {
            frame,
            size: [w, h],
            mean,
        })
        .filter(|p| p.frame.checked_add(1) == Some(frame) && p.size == [w, h]);
    super::analyze_anomaly_grid(&samples,frame,format,w,h,old.map(|p| p.mean)).into_iter().map(|a| {
        json!({"kind":a.kind.label(),"detail":a.detail,"frame":frame,"status":"suspected","region":[0,0,w,h],"confidence":"low","probe":"8x8"})
    }).collect()
}

fn save(dir: &Path, session: &str, job: Job, prev: &mut Option<Previous>) -> io::Result<()> {
    let mut image = None;
    super::with_pixels(&job.buffer, &job.footprint, |w, h, pitch, bgra, rows| {
        image = Some(super::png_rows(true, w, h, pitch, bgra, rows));
    });
    let (w, h, raw) =
        image.ok_or_else(|| io::Error::other("unsupported or unavailable readback"))?;
    let format = job.footprint.Footprint.Format.0;
    let req = job.request;
    let frame = req.frame;
    let anomalies = analyze(frame, w, h, format, &raw, prev);
    let rt = crate::rt::rt_diagnostics_snapshot();
    let settings = job.telemetry.as_ref().map(|s| {
        json!({
            "upscaler":s.upscaler, "frame_generation":s.fg_backend, "rt_enabled":rt.rt_enabled,
            "internal_res":s.internal_res_known.then_some(s.internal_res),"output_res":s.output_res
        })
    });
    let report = json!({
        "source":"luffy-vision","frame":frame,"session":session,"ts_ms":req.ts_ms,"elapsed_ms":req.elapsed_ms,
        "marked":req.reason=="hotkey","reason":req.reason,"width":w,"height":h,"dxgi_format":format,
        "rt":rt,"rt_sample_ts_ms":now_ms() as u64,"telemetry":job.telemetry,"gpu_passes":job.passes,
        "anomalies":anomalies,"effective_settings":settings,
        "build_id":option_env!("LUFFY_BUILD_ID").or(option_env!("VODKA_BUILD_ID")).unwrap_or("dev"),
    });
    let png = super::encode_png(w, h, &raw)?;
    publish(
        dir,
        frame,
        &png,
        &serde_json::to_vec(&report)?,
        LIMIT.load(Relaxed) as usize,
    )
}

fn publish(dir: &Path, frame: u64, png: &[u8], report: &[u8], limit: usize) -> io::Result<()> {
    let stem = dir.join(format!("frame-{frame}"));
    let write = |ext: &str, data: &[u8]| -> io::Result<()> {
        let tmp = stem.with_extension(format!("{ext}.{}.part", std::process::id()));
        let mut out = fs::File::create_new(&tmp)?;
        let result = out.write_all(data).and_then(|()| {
            drop(out);
            fs::rename(&tmp, stem.with_extension(ext))
        });
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    };
    let mut entries = Vec::new();
    let mut bytes = png.len() as u64 + report.len() as u64;
    for item in fs::read_dir(dir)? {
        let item = item?;
        if !item.file_type()?.is_file() {
            continue;
        }
        let path = item.path();
        let Some(n) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("frame-"))
            .and_then(|s| s.parse::<u64>().ok())
        else {
            continue;
        };
        if path != dir.join(format!("frame-{n}.json")) {
            continue;
        }
        let metadata = item.metadata()?;
        if metadata.len() > 1024 * 1024
            || !serde_json::from_slice::<serde_json::Value>(&fs::read(&path)?)
                .is_ok_and(|v| v["source"] == "luffy-vision" && v["frame"] == n)
        {
            continue;
        }
        let size = metadata.len()
            + fs::symlink_metadata(path.with_extension("png")).map_or(0, |m| m.len());
        bytes = bytes.saturating_add(size);
        entries.push((n != frame, metadata.modified()?, n, path, size));
    }
    let replacing_own = entries.iter().any(|(_, _, n, _, _)| *n == frame);
    if !replacing_own
        && (fs::symlink_metadata(stem.with_extension("png")).is_ok()
            || fs::symlink_metadata(stem.with_extension("json")).is_ok())
    {
        return Err(io::Error::other(
            "Vision frame name occupied by another file",
        ));
    }
    entries.sort_unstable();
    let mut count = entries.len();
    for (other, _, _, path, size) in entries {
        if other && count < limit && bytes <= MAX_BYTES {
            break;
        }
        fs::remove_file(&path)?;
        if let Err(e) = fs::remove_file(path.with_extension("png"))
            && e.kind() != io::ErrorKind::NotFound
        {
            return Err(e);
        }
        bytes = bytes.saturating_sub(size);
        count -= 1;
    }
    if bytes > MAX_BYTES {
        return Err(io::Error::other("Vision storage limit exceeded"));
    }
    if fs::symlink_metadata(stem.with_extension("png")).is_ok()
        || fs::symlink_metadata(stem.with_extension("json")).is_ok()
    {
        return Err(io::Error::other(
            "Vision frame name occupied by another file",
        ));
    }
    write("png", png)?;
    if let Err(e) = write("json", report) {
        let _ = fs::remove_file(stem.with_extension("png"));
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_requires_consent_and_supported_values() {
        let dir = std::env::temp_dir().join(format!(
            "vision-control-{}-{}",
            std::process::id(),
            now_ms()
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("control.json");
        for invalid in [
            r#"{}"#,
            r#"{"enabled":false}"#,
            r#"{"enabled":true,"hotkey":"F13"}"#,
            r#"{"enabled":true,"interval_secs":2}"#,
            r#"{"enabled":true,"max_frames":121}"#,
            r#"{"enabled":true"#,
        ] {
            fs::write(&path, invalid).unwrap();
            assert!(read_control(&dir).is_none());
        }
        fs::write(&path, r#"{"enabled":true}"#).unwrap();
        let c = read_control(&dir).unwrap();
        assert_eq!(
            (c.max_frames, c.interval_secs, key(&c.hotkey)),
            (30, 5, Some(0x77))
        );
        for interval in [0, 1, 3, 5, 10, 30] {
            fs::write(
                &path,
                json!({"enabled":true,"interval_secs":interval}).to_string(),
            )
            .unwrap();
            assert_eq!(read_control(&dir).unwrap().interval_secs, interval);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn publish_retains_pairs_across_restarts_and_preserves_other_files() {
        let dir =
            std::env::temp_dir().join(format!("vision-pairs-{}-{}", std::process::id(), now_ms()));
        fs::create_dir(&dir).unwrap();
        let other = dir.join("frame-4.json");
        fs::write(&other, "unrelated").unwrap();
        let write = |n: u64| {
            publish(
                &dir,
                n,
                b"png",
                json!({"source":"luffy-vision","frame":n})
                    .to_string()
                    .as_bytes(),
                2,
            )
        };
        for n in [1, 2, 3, 3] {
            write(n).unwrap();
        }
        assert!(write(4).is_err());
        assert_eq!(fs::read_to_string(other).unwrap(), "unrelated");
        for ext in ["json", "png"] {
            assert!(!dir.join(format!("frame-1.{ext}")).exists());
            for n in [2, 3] {
                assert!(dir.join(format!("frame-{n}.{ext}")).exists());
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn png_ignores_row_padding_and_black_is_only_a_suspicion() {
        let (_, _, raw) = super::super::png_rows(
            true,
            1,
            2,
            8,
            true,
            &[1, 2, 3, 255, 0, 0, 0, 0, 4, 5, 6, 255],
        );
        assert_eq!(raw, [0, 3, 2, 1, 0, 6, 5, 4]);
        let png = super::super::encode_png(1, 2, &raw).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        let findings = analyze(1, 1, 2, 28, &[0; 8], &mut None);
        assert_eq!(findings[0]["status"], "suspected");
        assert_eq!(findings[0]["kind"], "unexpected_black_frame");
    }
}
