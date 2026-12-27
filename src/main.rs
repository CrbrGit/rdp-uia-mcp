mod config;
mod keys;
mod mcp;
mod rdp;
mod screen;
mod ui;

use anyhow::{Result, bail};
use rmcp::ServiceExt;

#[tokio::main]
async fn main() -> Result<()> {
    // stdout carries MCP, so logs go to stderr.
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_env("RDP_MCP_LOG").unwrap_or_else(|_| "error".into()))
        .with_writer(std::io::stderr)
        .init();
    let mut path = config::expand("~/.config/rdp-uia-mcp/config.toml");
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match (a.as_str(), args.next()) {
            ("--config", Some(p)) => path = p.into(),
            ("--version", _) => {
                println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => bail!("usage: rdp-uia-mcp [--config FILE] [--version]"),
        }
    }
    let service = mcp::Server::new(config::Config::load(&path)?).serve(rmcp::transport::stdio()).await?;
    service.waiting().await?;
    Ok(())
}
