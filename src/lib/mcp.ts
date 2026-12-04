import { invoke } from "@tauri-apps/api/core";

/** Where the bundled feedlight-mcp server is (see src-tauri/src/commands/mcp.rs). */
export type McpServerInfo = {
  path: string;
  args: string[];
  exists: boolean;
};

export function getMcpServerInfo(): Promise<McpServerInfo> {
  return invoke<McpServerInfo>("mcp_server_info");
}

/** Name the assistant lists the server under. Dev builds get their own. */
export function mcpServerName(info: McpServerInfo): string {
  return info.args.includes("dev") ? "feedlight-dev" : "feedlight";
}

/** Quotes a shell argument only when it needs it. */
function shellQuote(arg: string): string {
  return /^[\w@%+=:,./-]+$/.test(arg) ? arg : `'${arg.replace(/'/g, `'\\''`)}'`;
}

/** The Terminal command that adds Feedlight to Claude Code. */
export function claudeCodeCommand(info: McpServerInfo): string {
  return [
    "claude",
    "mcp",
    "add",
    "--scope",
    "user",
    mcpServerName(info),
    "--",
    info.path,
    ...info.args,
  ]
    .map(shellQuote)
    .join(" ");
}

/**
 * The entry for claude_desktop_config.json (and other assistants that use the
 * same `mcpServers` format, such as Cursor).
 */
export function mcpServersJson(info: McpServerInfo): string {
  const server: { command: string; args?: string[] } = { command: info.path };
  if (info.args.length > 0) server.args = info.args;
  return JSON.stringify(
    { mcpServers: { [mcpServerName(info)]: server } },
    null,
    2,
  );
}
