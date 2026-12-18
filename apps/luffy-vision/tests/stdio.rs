use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

fn roundtrip(dir: &Path, opts: &[&str], requests: &[Value]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_luffy-vision"))
        .arg("--dir")
        .arg(dir)
        .args(opts)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut pipe = child.stdin.take().unwrap();
    let hello = json!({
        "jsonrpc":"2.0","id":"hi","method":"initialize",
        "params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"test","version":"1"},"capabilities":{}}
    });
    writeln!(pipe, "{hello}").unwrap();
    writeln!(
        pipe,
        "{}",
        json!({"jsonrpc":"2.0","method":"notifications/initialized"})
    )
    .unwrap();
    for request in requests {
        writeln!(pipe, "{request}").unwrap();
    }
    drop(pipe);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let mut responses: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(responses.len(), requests.len() + 1);
    let hello = responses.remove(0);
    assert_eq!(hello["id"], "hi");
    assert_eq!(hello["result"]["protocolVersion"], "2025-06-18");
    responses
}
fn call(name: &str, arguments: Value) -> Value {
    json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":name,"arguments":arguments}})
}

#[test]
fn all_tools_work_on_local_fixtures_without_writes() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let fixture = json!({
        "frame":3,"ts_ms":9,"marked":true,
        "telemetry":{"rendered_fps":30,"scene_marker":"PRIVATE","auth_token":"PRIVATE"},
        "rt":{"rt_workload_executed":false,"rt_output_consumed":null,
              "programs_since_report":[{"shader_hash":"aabbccdd","walks":19}]},
        "gpu_passes":{"passes":[{"name":"Shadow pass","avg_ms":0.5},{"name":"Color pass"}]},
        "effective_settings":{"upscaler":"Original/OWN","game_path":"PRIVATE","password":"PRIVATE"}
    });
    fs::write(dir.join("frame-3.json"), fixture.to_string()).unwrap();
    fs::write(
        dir.join("report.json"),
        json!({"frame":3,"comparison":{"ssim":0.91}}).to_string(),
    )
    .unwrap();
    fs::write(dir.join("runtime-log-tail.txt"), "PRIVATE").unwrap();
    let list = roundtrip(
        dir,
        &[],
        &[json!({"jsonrpc":"2.0","id":1,"method":"tools/list"})],
    );
    let tools = list[0]["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 17);
    let calls: Vec<_> = tools
        .iter()
        .map(|tool| {
            assert_eq!(tool["annotations"]["readOnlyHint"], true);
            call(tool["name"].as_str().unwrap(), json!({}))
        })
        .collect();
    let responses = roundtrip(dir, &[], &calls);
    for (tool, response) in tools.iter().zip(responses) {
        assert!(!response.to_string().contains("PRIVATE"));
        let result = &response["result"];
        if tool["name"] == "get_current_frame" {
            assert_eq!(result["isError"], true);
            assert!(
                result["content"][0]["text"]
                    .as_str()
                    .unwrap()
                    .contains("allow-images")
            );
        } else {
            assert_eq!(result["isError"], false, "{tool}: {result}");
            assert!(result["structuredContent"].is_object());
            let data = &result["structuredContent"];
            match tool["name"].as_str().unwrap() {
                "get_rt_diagnostics" => {
                    assert_eq!(data["rt"]["rt_workload_executed"], false);
                    assert_eq!(data["rt"].get("rt_output_consumed"), Some(&Value::Null));
                }
                "get_shader_metadata" => assert_eq!(data["programs_since_report"][0]["walks"], 19),
                "get_shadow_diagnostics" => {
                    assert_eq!(data["shadow_passes"].as_array().unwrap().len(), 1)
                }
                "get_effective_settings" => {
                    assert_eq!(data["settings"]["upscaler"], "Original/OWN")
                }
                "compare_captured_frames" => assert_eq!(data["comparison"]["ssim"], 0.91),
                _ => {}
            }
            assert_eq!(
                result["content"][0]["text"],
                result["structuredContent"].to_string()
            );
        }
    }
    assert_eq!(fs::read_dir(dir).unwrap().count(), 3);
}

#[test]
fn bounded_image_access_and_chronological_order_across_sessions() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    for (n, ts) in [(300, 1), (2, 5), (3, 5)] {
        fs::write(
            dir.join(format!("frame-{n:03}.json")),
            json!({"frame":n,"ts_ms":ts}).to_string(),
        )
        .unwrap();
    }
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    fs::write(dir.join("frame-003.png"), STANDARD.decode(png).unwrap()).unwrap();
    fs::File::create(dir.join("frame-002.png"))
        .unwrap()
        .set_len(1024 * 1024 + 1)
        .unwrap();
    fs::write(dir.join("frame-4.json"), "{").unwrap();
    fs::write(dir.join("frame-5.json"), r#"{"frame":6,"ts_ms":10}"#).unwrap();
    let image = call("get_current_frame", json!({}));
    let responses = roundtrip(
        dir,
        &["--allow-images", "--max-image-mib", "1"],
        &[
            call("get_recent_frames", json!({"limit":2})),
            image.clone(),
            call("get_current_frame", json!({"frame":2})),
            call("get_current_frame", json!({"path":"../secret"})),
            call("get_recent_frames", json!({"limit":31})),
            call("write_options", json!({})),
        ],
    );
    let frames = responses[0]["result"]["structuredContent"]["frames"]
        .as_array()
        .unwrap();
    assert_eq!(frames.len(), 2);
    assert_eq!(frames[0]["frame"], 3);
    assert_eq!(frames[1]["frame"], 2);
    assert_eq!(responses[1]["result"]["content"][1]["data"], png);
    assert_eq!(responses[2]["result"]["isError"], true);
    for invalid in &responses[3..] {
        assert_eq!(invalid["error"]["code"], -32602);
    }
    assert!(!roundtrip(dir, &[], &[image])[0].to_string().contains(png));
}

#[test]
fn empty_runtime_is_not_claimed_live() {
    let root = tempfile::tempdir().unwrap();
    let responses = roundtrip(
        root.path(),
        &[],
        &[
            call("get_runtime_status", json!({})),
            call("get_rt_diagnostics", json!({})),
        ],
    );
    assert_eq!(responses[0]["result"]["structuredContent"]["available"], 0);
    assert_eq!(responses[1]["result"]["isError"], true);
}
