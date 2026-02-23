use serde::{Deserialize, Serialize};
use std::fs;
use std::process::Command;
use tiny_http::{Header, Method, Request, Response, Server};

const VERSION: &str = "0.1.0";
const DEFAULT_PORT: u16 = 9101;
const CONFIG_PATH: &str = "/etc/yantra-agent/config";

// --- Config ---

struct Config {
    auth_key: String,
    port: u16,
}

fn load_config() -> Config {
    let mut auth_key = std::env::var("YANTRA_KEY").unwrap_or_default();
    let mut port = std::env::var("YANTRA_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(DEFAULT_PORT);

    // Override with config file values if env vars are not set
    if let Ok(contents) = fs::read_to_string(CONFIG_PATH) {
        for line in contents.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                let key = key.trim();
                let value = value.trim();
                match key {
                    "AUTH_KEY" => {
                        if auth_key.is_empty() {
                            auth_key = value.to_string();
                        }
                    }
                    "PORT" => {
                        if std::env::var("YANTRA_PORT").is_err() {
                            if let Ok(p) = value.parse() {
                                port = p;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    if auth_key.is_empty() {
        eprintln!("FATAL: No auth key configured. Set YANTRA_KEY env var or AUTH_KEY in {CONFIG_PATH}");
        std::process::exit(1);
    }

    Config { auth_key, port }
}

// --- JSON helpers ---

fn json_response<T: Serialize>(status: u16, body: &T) -> Response<std::io::Cursor<Vec<u8>>> {
    let json = serde_json::to_string(body).unwrap_or_else(|_| r#"{"error":"serialize failed"}"#.to_string());
    let header = Header::from_bytes("Content-Type", "application/json").unwrap();
    Response::from_string(json)
        .with_status_code(status)
        .with_header(header)
}

fn error_response(status: u16, msg: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    #[derive(Serialize)]
    struct ErrorBody<'a> {
        error: &'a str,
    }
    json_response(status, &ErrorBody { error: msg })
}

// --- Auth ---

fn check_auth(request: &Request, auth_key: &str) -> bool {
    request
        .headers()
        .iter()
        .any(|h| h.field.as_str().as_str().eq_ignore_ascii_case("x-auth-key") && h.value.as_str() == auth_key)
}

// --- Sysinfo ---

#[derive(Serialize)]
struct CpuInfo {
    model: String,
    cores: usize,
}

#[derive(Serialize)]
struct MemoryInfo {
    total_mb: u64,
    available_mb: u64,
}

#[derive(Serialize)]
struct DiskInfo {
    total_gb: f64,
    used_gb: f64,
    available_gb: f64,
}

#[derive(Serialize)]
struct SysInfo {
    hostname: String,
    os: String,
    kernel: String,
    cpu: CpuInfo,
    memory: MemoryInfo,
    disk: DiskInfo,
    uptime_seconds: f64,
    load: [f64; 3],
}

fn read_file_trimmed(path: &str) -> String {
    fs::read_to_string(path)
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn get_hostname() -> String {
    read_file_trimmed("/etc/hostname")
}

fn get_os() -> String {
    let content = fs::read_to_string("/etc/os-release").unwrap_or_default();
    for line in content.lines() {
        if let Some(name) = line.strip_prefix("PRETTY_NAME=") {
            return name.trim_matches('"').to_string();
        }
    }
    "Unknown".to_string()
}

fn get_kernel() -> String {
    Command::new("uname")
        .arg("-r")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|_| "unknown".to_string())
}

fn get_cpu() -> CpuInfo {
    let content = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let mut model = String::from("unknown");
    let mut cores: usize = 0;

    for line in content.lines() {
        if line.starts_with("model name") {
            if let Some((_, val)) = line.split_once(':') {
                model = val.trim().to_string();
            }
        }
        if line.starts_with("processor") {
            cores += 1;
        }
    }

    CpuInfo { model, cores }
}

fn get_memory() -> MemoryInfo {
    let content = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let mut total_kb: u64 = 0;
    let mut available_kb: u64 = 0;

    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest.trim().split_whitespace().next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            available_kb = rest.trim().split_whitespace().next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        }
    }

    MemoryInfo {
        total_mb: total_kb / 1024,
        available_mb: available_kb / 1024,
    }
}

fn get_disk() -> DiskInfo {
    // Use statvfs via the df command for simplicity in a single-file agent
    let output = Command::new("df")
        .args(["--output=size,used,avail", "-B1", "/"])
        .output();

    if let Ok(out) = output {
        let text = String::from_utf8_lossy(&out.stdout);
        let lines: Vec<&str> = text.lines().collect();
        if lines.len() >= 2 {
            let parts: Vec<&str> = lines[1].split_whitespace().collect();
            if parts.len() >= 3 {
                let total: f64 = parts[0].parse().unwrap_or(0.0);
                let used: f64 = parts[1].parse().unwrap_or(0.0);
                let avail: f64 = parts[2].parse().unwrap_or(0.0);
                let gb = 1024.0 * 1024.0 * 1024.0;
                return DiskInfo {
                    total_gb: (total / gb * 100.0).round() / 100.0,
                    used_gb: (used / gb * 100.0).round() / 100.0,
                    available_gb: (avail / gb * 100.0).round() / 100.0,
                };
            }
        }
    }

    DiskInfo {
        total_gb: 0.0,
        used_gb: 0.0,
        available_gb: 0.0,
    }
}

fn get_uptime() -> f64 {
    let content = read_file_trimmed("/proc/uptime");
    content
        .split_whitespace()
        .next()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.0)
}

fn get_load() -> [f64; 3] {
    let content = read_file_trimmed("/proc/loadavg");
    let parts: Vec<f64> = content
        .split_whitespace()
        .take(3)
        .filter_map(|v| v.parse().ok())
        .collect();

    [
        parts.first().copied().unwrap_or(0.0),
        parts.get(1).copied().unwrap_or(0.0),
        parts.get(2).copied().unwrap_or(0.0),
    ]
}

fn collect_sysinfo() -> SysInfo {
    SysInfo {
        hostname: get_hostname(),
        os: get_os(),
        kernel: get_kernel(),
        cpu: get_cpu(),
        memory: get_memory(),
        disk: get_disk(),
        uptime_seconds: get_uptime(),
        load: get_load(),
    }
}

// --- Exec ---

#[derive(Deserialize)]
struct ExecRequest {
    command: String,
}

#[derive(Serialize)]
struct ExecResponse {
    stdout: String,
    stderr: String,
    exit_code: i32,
}

fn handle_exec(body: &str) -> (u16, ExecResponse) {
    let req: ExecRequest = match serde_json::from_str(body) {
        Ok(r) => r,
        Err(_) => {
            return (
                400,
                ExecResponse {
                    stdout: String::new(),
                    stderr: "Invalid JSON body. Expected: {\"command\": \"...\"}".to_string(),
                    exit_code: -1,
                },
            );
        }
    };

    let result = Command::new("sh")
        .arg("-c")
        .arg(&req.command)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn();

    match result {
        Ok(child) => {
            // Wait with timeout
            let output = child.wait_with_output();
            match output {
                Ok(out) => (
                    200,
                    ExecResponse {
                        stdout: String::from_utf8_lossy(&out.stdout).to_string(),
                        stderr: String::from_utf8_lossy(&out.stderr).to_string(),
                        exit_code: out.status.code().unwrap_or(-1),
                    },
                ),
                Err(e) => (
                    500,
                    ExecResponse {
                        stdout: String::new(),
                        stderr: format!("Failed to wait for process: {e}"),
                        exit_code: -1,
                    },
                ),
            }
        }
        Err(e) => (
            500,
            ExecResponse {
                stdout: String::new(),
                stderr: format!("Failed to spawn process: {e}"),
                exit_code: -1,
            },
        ),
    }
}

// --- Main ---

fn main() {
    let config = load_config();

    let bind = format!("0.0.0.0:{}", config.port);
    let server = Server::http(&bind).unwrap_or_else(|e| {
        eprintln!("Failed to bind to {bind}: {e}");
        std::process::exit(1);
    });

    println!("yantra-agent v{VERSION} listening on {bind}");

    for mut request in server.incoming_requests() {
        // Auth check
        if !check_auth(&request, &config.auth_key) {
            let _ = request.respond(error_response(401, "Unauthorized"));
            continue;
        }

        let url = request.url().to_string();
        let path = url.split('?').next().unwrap_or(&url);
        let method = request.method().clone();

        match (method, path) {
            (Method::Get, "/health") => {
                #[derive(Serialize)]
                struct Health {
                    status: &'static str,
                    version: &'static str,
                }
                let _ = request.respond(json_response(200, &Health {
                    status: "ok",
                    version: VERSION,
                }));
            }

            (Method::Get, "/sysinfo") => {
                let info = collect_sysinfo();
                let _ = request.respond(json_response(200, &info));
            }

            (Method::Post, "/exec") => {
                let mut body = String::new();
                let _ = std::io::Read::read_to_string(&mut request.as_reader(), &mut body);
                let (status, resp) = handle_exec(&body);
                let _ = request.respond(json_response(status, &resp));
            }

            _ => {
                let _ = request.respond(error_response(404, "Not found"));
            }
        }
    }
}
