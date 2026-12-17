use std::path::Path;

use anyhow::Result;

use crate::json::Json;
use crate::model::{BuildDiffReport, MetricDelta};

pub fn compare_reports(baseline_path: &Path, candidate_path: &Path) -> Result<BuildDiffReport> {
    let base = Json::parse(&std::fs::read_to_string(baseline_path)?)?;
    let cand = Json::parse(&std::fs::read_to_string(candidate_path)?)?;

    let base_commit = str_at(&base, &["host", "gitCommit"]).unwrap_or_else(|| "unknown".into());
    let cand_commit = str_at(&cand, &["host", "gitCommit"]).unwrap_or_else(|| "unknown".into());
    let base_driver = str_at(&base, &["host", "driverVersion"]).unwrap_or_else(|| "unknown".into());
    let cand_driver = str_at(&cand, &["host", "driverVersion"]).unwrap_or_else(|| "unknown".into());

    let mut deltas = Vec::new();
    let mut regressions = 0usize;
    let mut improvements = 0usize;

    let mut push_num = |cat: &str, name: &str, path: &[&str], higher_is_better: bool, unit: &str, tol: f64| {
        let bv = num_at(&base, path);
        let cv = num_at(&cand, path);
        match (bv, cv) {
            (Some(b), Some(c)) => {
                let d = c - b;
                let verdict = if d.abs() <= tol {
                    "unchanged"
                } else if (d > 0.0) == higher_is_better {
                    improvements += 1;
                    "improvement"
                } else {
                    regressions += 1;
                    "regression"
                };
                deltas.push(MetricDelta {
                    category: cat.into(),
                    metric: name.into(),
                    baseline: format!("{b:.2}{unit}"),
                    candidate: format!("{c:.2}{unit}"),
                    delta: format!("{d:+.2}{unit}"),
                    verdict: verdict.into(),
                });
            }
            _ => deltas.push(MetricDelta {
                category: cat.into(),
                metric: name.into(),
                baseline: bv.map_or_else(|| "N/A".into(), |v| format!("{v:.2}{unit}")),
                candidate: cv.map_or_else(|| "N/A".into(), |v| format!("{v:.2}{unit}")),
                delta: "N/A".into(),
                verdict: "unverified".into(),
            }),
        }
    };

    push_num("Graphics", "Graphics Checks Failed", &["graphics", "failed"], false, "", 0.0);
    push_num("Graphics", "Graphics Checks Passed", &["graphics", "passed"], true, "", 0.0);
    push_num("Ray Tracing", "RayQuery Dispatch Time", &["rayTracing", "rayqueryDispatchMs"], false, " ms", 0.25);
    push_num("Ray Tracing", "TLAS Update Time", &["rayTracing", "tlasUpdateMs"], false, " ms", 0.25);
    push_num("Pipelines", "Discovered Pipelines", &["pipelines", "totalDiscovered"], false, "", 0.0);
    push_num("Pipelines", "DXC Shader Compile Time", &["pipelines", "dxcCompileMs"], false, " ms", 50.0);
    push_num("Pipelines", "First-Use Stalls", &["pipelines", "logFirstUseStalls"], false, "", 0.0);
    push_num("Memory", "Dedicated VRAM Used", &["memory", "dedicatedUsedMb"], false, " MiB", 32.0);
    push_num("Memory", "Shared GPU Memory Spill", &["memory", "sharedUsedMb"], false, " MiB", 16.0);
    push_num("Memory", "Private Process Commit", &["memory", "processPrivateCommitMb"], false, " MiB", 32.0);
    push_num("Performance", "Rendered FPS", &["performance", "renderedFps"], true, " fps", 0.5);
    push_num("Performance", "Presented FPS", &["performance", "presentedFps"], true, " fps", 0.5);
    push_num("Performance", "Displayed FPS", &["performance", "displayedFps"], true, " fps", 0.5);
    push_num("Performance", "Average Frame Time", &["performance", "avgFrameMs"], false, " ms", 0.5);
    push_num("Performance", "Live RT Passes", &["performance", "rtPassMs"], false, " ms", 0.25);
    push_num("Performance", "1% Low FPS", &["performance", "low1PctFps"], true, " fps", 0.5);
    push_num("Performance", "P95 Frame Time", &["performance", "p95FrameMs"], false, " ms", 0.5);
    push_num("Performance", "P99 Frame Time", &["performance", "p99FrameMs"], false, " ms", 0.5);

    // Check boolean failure conditions: black screen, RT active regression, memory leak.
    for (cat, name, path, want_true) in [
        ("Ray Tracing", "RT Active", &["rayTracing", "rtActive"][..], true),
        ("Ray Tracing", "RT Output Validated", &["rayTracing", "rtOutputValidated"][..], true),
        ("Memory", "Leak Suspected", &["memory", "leakSuspected"][..], false),
    ] {
        let b = bool_at(&base, path);
        let c = bool_at(&cand, path);
        if let (Some(bv), Some(cv)) = (b, c) {
            let verdict = if bv == cv {
                "unchanged"
            } else if cv == want_true {
                improvements += 1;
                "improvement"
            } else {
                regressions += 1;
                "regression"
            };
            deltas.push(MetricDelta {
                category: cat.into(),
                metric: name.into(),
                baseline: bv.to_string(),
                candidate: cv.to_string(),
                delta: format!("{bv} -> {cv}"),
                verdict: verdict.into(),
            });
        }
    }

    let overall_verdict = if regressions > 0 {
        "REGRESSION"
    } else if improvements > 0 || deltas.iter().any(|d| d.verdict == "unchanged") {
        "PASS"
    } else {
        "NEEDS_REVIEW"
    }
    .to_owned();

    Ok(BuildDiffReport {
        baseline_path: baseline_path.display().to_string(),
        candidate_path: candidate_path.display().to_string(),
        baseline_commit: base_commit,
        candidate_commit: cand_commit,
        baseline_driver: base_driver,
        candidate_driver: cand_driver,
        overall_verdict,
        regressions,
        improvements,
        deltas,
    })
}

fn nav<'a>(mut v: &'a Json, path: &[&str]) -> Option<&'a Json> {
    for p in path {
        v = v.get(p)?;
    }
    Some(v)
}

fn num_at(v: &Json, path: &[&str]) -> Option<f64> {
    nav(v, path).and_then(Json::as_f64)
}

fn str_at(v: &Json, path: &[&str]) -> Option<String> {
    nav(v, path).and_then(Json::as_str).map(ToOwned::to_owned)
}

fn bool_at(v: &Json, path: &[&str]) -> Option<bool> {
    nav(v, path).and_then(Json::as_bool)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_fps_and_graphics_regressions_between_two_builds() {
        let dir = std::env::temp_dir().join(format!("luffy_diff_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("base.json");
        let b = dir.join("cand.json");
        std::fs::write(&a, r#"{"host":{"gitCommit":"aaa","driverVersion":"591"},"graphics":{"passed":10,"failed":0},"rayTracing":{"rtActive":true,"rtOutputValidated":true},"memory":{"dedicatedUsedMb":3000,"leakSuspected":false},"performance":{"renderedFps":32.0}}"#).unwrap();
        std::fs::write(&b, r#"{"host":{"gitCommit":"bbb","driverVersion":"591"},"graphics":{"passed":9,"failed":1},"rayTracing":{"rtActive":true,"rtOutputValidated":true},"memory":{"dedicatedUsedMb":3400,"leakSuspected":false},"performance":{"renderedFps":24.0}}"#).unwrap();
        let diff = compare_reports(&a, &b).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(diff.overall_verdict, "REGRESSION");
        assert!(diff.regressions >= 3);
    }
}
