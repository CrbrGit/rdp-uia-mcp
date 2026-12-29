//! Configuration file and password lookup.
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub target: Target,
    #[serde(default)]
    pub server: Server,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub host: String,
    #[serde(default = "port")]
    pub port: u16,
    pub user: String,
    #[serde(default)]
    pub domain: String,
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    password_file: Option<String>,
    #[serde(default)]
    pub cert_sha256: String,
    #[serde(default = "width")]
    pub width: u16,
    #[serde(default = "height")]
    pub height: u16,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Server {
    pub access: Access,
    pub images: bool,
    pub audit_log: String,
    /// Transfer folder; the file tool exists only when this is set.
    pub files: String,
}

impl Default for Server {
    fn default() -> Self {
        Self { access: Access::Full, images: false, audit_log: String::new(), files: String::new() }
    }
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    Full,
    Desktop,
}

fn port() -> u16 { 3389 }
fn width() -> u16 { 1280 }
fn height() -> u16 { 800 }

pub fn expand(p: &str) -> PathBuf {
    match (p.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => Path::new(&home).join(rest),
        _ => PathBuf::from(p),
    }
}

/// Refuses secrets that other local users could read.
fn check_private(p: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(p).with_context(|| format!("cannot read {}", p.display()))?.permissions().mode();
    if mode & 0o077 != 0 {
        bail!("{} holds a password but is readable by others; run: chmod 600 {}", p.display(), p.display());
    }
    Ok(())
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
        // The parser's error can quote the offending line, which may hold the password.
        let mut c: Config = toml::from_str(&text).map_err(|e| anyhow::anyhow!("{}: {}", path.display(), e.message()))?;
        if c.target.password.is_some() {
            check_private(path)?;
        }
        c.target.cert_sha256 = c.target.cert_sha256.chars().filter(char::is_ascii_hexdigit).collect::<String>().to_lowercase();
        Ok(c)
    }
}

impl Target {
    pub fn password(&self) -> Result<String> {
        if let Ok(p) = std::env::var("RDP_MCP_PASSWORD") {
            return Ok(p);
        }
        if let Some(f) = &self.password_file {
            let f = expand(f);
            check_private(&f)?;
            return Ok(std::fs::read_to_string(&f)?.trim_end_matches(['\r', '\n']).to_owned());
        }
        self.password.clone().context("no password: set RDP_MCP_PASSWORD, target.password_file or target.password")
    }
}
