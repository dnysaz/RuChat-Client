use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const DEFAULT_PORT: u16 = 9001;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub server: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub cert_fingerprint: String,
    #[serde(default)]
    pub pin: Option<String>, // 4-digit PIN for subsequent logins
}

pub fn path() -> PathBuf {
    if let Ok(p) = std::env::var("RUCHAT_CONFIG") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("ruchat").join("config.json");
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".config").join("ruchat").join("config.json")
}

pub fn load(path: &Path) -> Result<Config> {
    if !path.exists() {
        return Ok(Config::default());
    }
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read config {}", path.display()))?;
    let cfg = serde_json::from_str(&text)
        .with_context(|| format!("invalid config format: {}", path.display()))?;
    Ok(cfg)
}

pub fn save(path: &Path, cfg: &Config) -> Result<()> {
    if let Some(dir) = path.parent() {
        if !dir.as_os_str().is_empty() {
            std::fs::create_dir_all(dir)?;
        }
    }
    let json = serde_json::to_string_pretty(cfg)?;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(path)
        .with_context(|| format!("failed to write config {}", path.display()))?;
    file.write_all(json.as_bytes())?;
    file.write_all(b"\n")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn normalize_server(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    for prefix in ["ws://", "wss://"] {
        if s.to_lowercase().starts_with(prefix) {
            return s;
        }
    }
    for prefix in ["http://", "https://"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.to_string();
        }
    }
    s = s.trim_end_matches('/').to_string();
    if !s.contains(':') {
        s = format!("{s}:{DEFAULT_PORT}");
    }
    s
}

pub fn ws_url(server: &str, pin: Option<&str>) -> String {
    let lower = server.to_lowercase();
    if lower.starts_with("ws://") || lower.starts_with("wss://") {
        return server.to_string();
    }
    let has_pin = pin.map(|p| !p.trim().is_empty()).unwrap_or(false);
    if has_pin {
        format!("wss://{server}")
    } else {
        format!("ws://{server}")
    }
}

/// Ask for any missing values. Called before the TUI starts.
pub fn prompt(cfg: &mut Config, path: &Path) -> Result<()> {
    println!();
    println!("  ┌────────────────────────────────────────────┐");
    println!("  │          RuChat — initial setup            │");
    println!("  └────────────────────────────────────────────┘");
    println!("  Config: {}", path.display());
    println!();

    let server = ask("  1) Server address (host:port)", &cfg.server)?;
    if server.trim().is_empty() {
        bail!("server address is required");
    }
    cfg.server = normalize_server(&server);

    let key = read_secret("  2) Server API key: ")?;
    if key.trim().is_empty() {
        bail!("API key is required");
    }
    cfg.api_key = key.trim().to_string();

    // Auto-detect username from hostname if not provided
    let default_user = if cfg.username.trim().is_empty() {
        std::env::var("HOSTNAME").unwrap_or_else(|_| "user".to_string())
    } else {
        cfg.username.clone()
    };
    let username = ask("  3) Username", &default_user)?;
    if username.trim().is_empty() {
        bail!("username is required");
    }
    cfg.username = username.trim().to_string();

    // 4) TLS certificate fingerprint (optional)
    let default_pin = cfg.pin.clone().unwrap_or_default();
    let pin = ask_pin("  4) 4‑digit PIN (for future logins, optional)", &default_pin)?;
    cfg.pin = Some(pin.trim().to_string());

    println!();
    Ok(())
}

fn ask(prompt: &str, default: &str) -> Result<String> {
    if default.trim().is_empty() {
        print!("{prompt}: ");
    } else {
        print!("{prompt} [{default}]: ");
    }
    io::stdout().flush()?;
    let line = read_line()?;
    Ok(if line.trim().is_empty() {
        default.trim().to_string()
    } else {
        line.trim().to_string()
    })
}

fn read_line() -> Result<String> {
    let mut buf = String::new();
    io::stdin().read_line(&mut buf)?;
    Ok(buf.trim_end_matches(['\r', '\n']).to_string())
}

/// Read input without echoing it (used for the API key).
fn read_secret(prompt: &str) -> Result<String> {
    print!("{prompt}");
    io::stdout().flush()?;
    let line = read_line()?;
    println!("  🔑 API Key (saved): {}", line);
    Ok(line)
}

/// Validate that the PIN is exactly 4 digits.
fn ask_pin(prompt: &str, default: &str) -> Result<String> {
    let default = if default.trim().is_empty() { "" } else { default };
    loop {
        print!("{prompt} [{default}]: ");
        io::stdout().flush()?;
        let line = read_line()?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return Ok(default.to_string());
        }
        if trimmed.len() == 4 && trimmed.chars().all(|c| c.is_digit(10)) {
            return Ok(trimmed.to_string());
        }
        println!("  ✖ PIN must be exactly 4 digits.");
    }
}