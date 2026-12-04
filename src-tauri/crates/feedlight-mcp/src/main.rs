//! `feedlight-mcp`: a read-only MCP server over stdio that lets AI assistants
//! (Claude Desktop, Claude Code, …) read the user's Feedlight library.
//!
//! It ships inside Feedlight.app and is started by the assistant, not by the
//! app. It answers only while Settings → Integrations → AI assistants is on.
//!
//! Usage: feedlight-mcp [--profile release|dev] [--data-dir <path>]

mod library;
mod paths;
mod server;
mod text;

use rmcp::{transport::stdio, ServiceExt};

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        // stdout carries the protocol, so diagnostics go to stderr.
        eprintln!("feedlight-mcp: {e}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("Usage: feedlight-mcp [--profile release|dev] [--data-dir <path>]");
        return Ok(());
    }
    let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
    let data = paths::DataDir::from_args(&args, home.as_ref())?;

    let service = server::FeedlightServer::new(data)
        .serve(stdio())
        .await
        .map_err(|e| format!("couldn't start: {e}"))?;
    service
        .waiting()
        .await
        .map_err(|e| format!("stopped: {e}"))?;
    Ok(())
}
