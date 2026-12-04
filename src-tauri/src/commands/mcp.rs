//! Where the bundled `feedlight-mcp` server lives, so Settings → Integrations can
//! show the command an AI assistant should run. The server itself is a separate
//! binary (src-tauri/crates/feedlight-mcp); the app never starts it.

use std::path::Path;

use serde::Serialize;
use tauri::AppHandle;

const BINARY: &str = "feedlight-mcp";
const DEV_IDENTIFIER: &str = "app.feedlight.dev";

#[derive(Debug, Serialize, PartialEq)]
pub struct McpServerInfo {
    /// Absolute path to the server binary.
    pub path: String,
    /// Arguments the assistant must pass (`--profile dev` for dev builds, which
    /// keep their library in a separate folder).
    pub args: Vec<String>,
    /// Whether the binary is actually there.
    pub exists: bool,
}

/// Tauri places `bundle.externalBin` binaries next to the app's executable,
/// both in `Feedlight.app/Contents/MacOS/` and in `target/debug/` for dev runs.
fn server_info(exe: &Path, identifier: &str) -> McpServerInfo {
    let path = exe.with_file_name(BINARY);
    let args = if identifier == DEV_IDENTIFIER {
        vec!["--profile".to_string(), "dev".to_string()]
    } else {
        Vec::new()
    };
    McpServerInfo {
        exists: path.is_file(),
        path: path.display().to_string(),
        args,
    }
}

#[tauri::command]
pub fn mcp_server_info(app: AppHandle) -> Result<McpServerInfo, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Can't locate Feedlight: {e}"))?;
    Ok(server_info(&exe, &app.config().identifier))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_build_uses_the_binary_beside_the_app() {
        let info = server_info(
            Path::new("/Applications/Feedlight.app/Contents/MacOS/feedlight"),
            "app.feedlight",
        );
        assert_eq!(
            info.path,
            "/Applications/Feedlight.app/Contents/MacOS/feedlight-mcp"
        );
        assert!(info.args.is_empty());
    }

    #[test]
    fn dev_build_points_the_server_at_the_dev_library() {
        let info = server_info(Path::new("/repo/target/debug/feedlight"), DEV_IDENTIFIER);
        assert_eq!(info.path, "/repo/target/debug/feedlight-mcp");
        assert_eq!(info.args, ["--profile", "dev"]);
        assert!(!info.exists);
    }
}
