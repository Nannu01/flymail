import { describe, expect, it } from "vitest";

import { isFull, levelsFor, NEW_PROFILE, withGrant } from "./levels";
import { snippets } from "./snippets";

describe("permissions", () => {
  it("replaces a grant and goes back to the default", () => {
    const one = withGrant(NEW_PROFILE, 2, "mail", "read");
    const two = withGrant(one, 2, "mail", "full");
    expect(two.grants).toEqual([{ accountId: 2, area: "mail", level: "full" }]);
    expect(isFull(two)).toBe(true);
    expect(isFull(NEW_PROFILE)).toBe(false);
    expect(withGrant(two, 2, "mail", null).grants).toEqual([]);
  });

  it("offers drafts only for mail", () => {
    expect(levelsFor("mail").some((l) => l.id === "drafts")).toBe(true);
    expect(levelsFor("calendar").some((l) => l.id === "drafts")).toBe(false);
  });
});

describe("snippets", () => {
  it("escapes Windows paths in JSON and quotes spaces in the shell", () => {
    const path = "C:\\Users\\Mario Rossi\\Flymail\\flymail-mcp.exe";
    const all = snippets("fly_x", path, 47833);
    const desktop = JSON.parse(all[0]!.text) as {
      mcpServers: { flymail: { command: string; env: Record<string, string> } };
    };
    expect(desktop.mcpServers.flymail.command).toBe(path);
    expect(desktop.mcpServers.flymail.env).toEqual({ FLYMAIL_MCP_TOKEN: "fly_x" });
    expect(all[1]!.text).toContain("http://127.0.0.1:47833/mcp");
    expect(all[2]!.text).toContain(`-- "${path}"`);
    const mac = "/Applications/Flymail.app/Contents/MacOS/flymail-mcp";
    expect(snippets("fly_x", mac, 1)[2]!.text.endsWith(`-- ${mac}`)).toBe(true);
  });
});
