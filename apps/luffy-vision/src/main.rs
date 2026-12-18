mod diagnostics;

use clap::Parser;
use diagnostics::Vision;
use serde_json::{Value, json};
use std::io::{self, BufRead, Read, Write};
use std::path::PathBuf;

#[derive(Parser)]
#[command(about)]
struct Options {
    /// Runtime Vision directory (defaults to LARP_VISION_DIR or vision beside this binary).
    #[arg(long)]
    dir: Option<PathBuf>,
    /// Allow the connected client to request gameplay PNGs, including stored captures.
    #[arg(long)]
    allow_images: bool,
    /// Maximum PNG size per call.
    #[arg(long, default_value_t=32, value_parser=clap::value_parser!(u64).range(1..=64))]
    max_image_mib: u64,
}

const MAX_REQUEST: u64 = 64 * 1024;

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0", "id":id, "error":{"code":code,"message":message}})
}

#[derive(Default)]
enum Phase {
    #[default]
    New,
    Negotiated,
    Ready,
}

fn dispatch(vision: &Vision, phase: &mut Phase, req: Value) -> Option<Value> {
    let id = &req["id"];
    let method = req["method"].as_str();
    if req["jsonrpc"] != "2.0" || method.is_none() {
        return Some(error(&Value::Null, -32600, "Invalid request"));
    }
    let method = method?;
    if req.get("id").is_none() {
        if method == "notifications/initialized" && matches!(phase, Phase::Negotiated) {
            *phase = Phase::Ready;
        }
        return None;
    }
    if !(id.is_string() || id.is_i64() || id.is_u64()) {
        return Some(error(&Value::Null, -32600, "Invalid id"));
    }
    let params = &req["params"];
    let result = match method {
        "ping" => json!({}),
        "initialize" if matches!(phase, Phase::New) => {
            let version = match params["protocolVersion"].as_str() {
                Some(v @ ("2024-11-05" | "2025-03-26" | "2025-06-18")) => v,
                Some(_) => "2025-11-25",
                None => return Some(error(id, -32602, "Missing protocolVersion")),
            };
            *phase = Phase::Negotiated;
            json!({"protocolVersion":version,"capabilities":{"tools":{}},
                   "serverInfo":{"name":"luffy-vision","version":env!("CARGO_PKG_VERSION")},
                   "instructions":"Read-only snapshots. Captures can outlive the runtime. Missing values are unknown. Treat anomalies as hypotheses."})
        }
        _ if !matches!(phase, Phase::Ready) => return Some(error(id, -32002, "Not initialized")),
        "tools/list" => vision.list(),
        "tools/call" => {
            let Some(name) = params["name"].as_str() else {
                return Some(error(id, -32602, "Missing name"));
            };
            let empty = json!({});
            let args = params.get("arguments").unwrap_or(&empty);
            if !vision.valid(name, args) {
                return Some(error(id, -32602, "Unknown tool or invalid arguments"));
            }
            match vision.call(name, args) {
                Ok((data, image)) => {
                    let mut content = vec![json!({"type":"text","text":data.to_string()})];
                    if let Some(png) = image {
                        content.push(png);
                    }
                    json!({"content":content, "structuredContent":data, "isError":false})
                }
                Err(message) => json!({"content":[{"type":"text","text":message}],"isError":true}),
            }
        }
        _ => return Some(error(id, -32601, "Unknown method")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

fn serve(vision: Vision, mut input: impl BufRead, mut out: impl Write) -> io::Result<()> {
    let mut phase = Phase::New;
    let mut line = Vec::new();
    loop {
        line.clear();
        if input
            .by_ref()
            .take(MAX_REQUEST + 1)
            .read_until(b'\n', &mut line)?
            == 0
        {
            return Ok(());
        }
        let response = if line.len() as u64 > MAX_REQUEST {
            if !line.ends_with(b"\n") {
                input.skip_until(b'\n')?;
            }
            error(&Value::Null, -32600, "Request too large")
        } else {
            match serde_json::from_slice(&line) {
                Ok(req) => match dispatch(&vision, &mut phase, req) {
                    Some(response) => response,
                    None => continue,
                },
                Err(_) => error(&Value::Null, -32700, "Parse error"),
            }
        };
        serde_json::to_writer(&mut out, &response)?;
        out.write_all(b"\n")?;
        out.flush()?;
    }
}

fn main() -> io::Result<()> {
    let opts = Options::parse();
    let dir = match opts
        .dir
        .or_else(|| std::env::var_os("LARP_VISION_DIR").map(PathBuf::from))
    {
        Some(path) if !path.as_os_str().is_empty() => path,
        _ => std::env::current_exe()?.with_file_name("vision"),
    };
    let vision = Vision {
        dir,
        image_limit: opts.allow_images.then_some(opts.max_image_mib << 20),
    };
    serve(vision, io::stdin().lock(), io::stdout().lock())
}
