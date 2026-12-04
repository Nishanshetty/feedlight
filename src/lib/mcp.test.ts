import { describe, expect, it } from "vitest";
import { claudeCodeCommand, mcpServerName, mcpServersJson } from "./mcp";

const release = {
  path: "/Applications/Feedlight.app/Contents/MacOS/feedlight-mcp",
  args: [],
  exists: true,
};
const dev = {
  path: "/Users/me/My Code/focal/src-tauri/target/debug/feedlight-mcp",
  args: ["--profile", "dev"],
  exists: true,
};

describe("mcpServerName", () => {
  it("keeps dev builds separate from the installed app", () => {
    expect(mcpServerName(release)).toBe("feedlight");
    expect(mcpServerName(dev)).toBe("feedlight-dev");
  });
});

describe("claudeCodeCommand", () => {
  it("adds the server for every project", () => {
    expect(claudeCodeCommand(release)).toBe(
      "claude mcp add --scope user feedlight -- /Applications/Feedlight.app/Contents/MacOS/feedlight-mcp",
    );
  });

  it("quotes paths with spaces and passes the dev profile", () => {
    expect(claudeCodeCommand(dev)).toBe(
      "claude mcp add --scope user feedlight-dev -- '/Users/me/My Code/focal/src-tauri/target/debug/feedlight-mcp' --profile dev",
    );
  });

  it("escapes single quotes", () => {
    expect(
      claudeCodeCommand({ ...release, path: "/Users/o'neil/feedlight-mcp" }),
    ).toContain(`'/Users/o'\\''neil/feedlight-mcp'`);
  });
});

describe("mcpServersJson", () => {
  it("is valid config with args only when needed", () => {
    expect(JSON.parse(mcpServersJson(release))).toEqual({
      mcpServers: { feedlight: { command: release.path } },
    });
    expect(JSON.parse(mcpServersJson(dev))).toEqual({
      mcpServers: {
        "feedlight-dev": { command: dev.path, args: ["--profile", "dev"] },
      },
    });
  });
});
