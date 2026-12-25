/** What to paste in the MCP clients (docs/MCP.md §3). */

export interface Snippet {
  id: string;
  label: string;
  hint: string;
  text: string;
}

const inShell = (path: string) => (/^[\w./:-]+$/.test(path) ? path : `"${path}"`);

export function snippets(token: string, sidecar: string, port: number): Snippet[] {
  const desktop = {
    mcpServers: { flymail: { command: sidecar, env: { FLYMAIL_MCP_TOKEN: token } } },
  };
  return [
    {
      id: "desktop",
      label: "Claude Desktop",
      hint: "In Claude Desktop apri Impostazioni → Sviluppatore → Modifica configurazione, incolla nel file (se c'è già «mcpServers», aggiungi solo la parte «flymail») e riavvia Claude Desktop.",
      text: JSON.stringify(desktop, null, 2),
    },
    {
      id: "code",
      label: "Claude Code",
      hint: "Incolla nel terminale. Flymail deve essere aperta, anche solo nella barra dei menu.",
      text: `claude mcp add --transport http --scope user flymail http://127.0.0.1:${port}/mcp --header "Authorization: Bearer ${token}"`,
    },
    {
      id: "stdio",
      label: "Claude Code (stdio)",
      hint: "Come sopra, ma se Flymail è chiusa viene aperta da sola.",
      text: `claude mcp add --scope user flymail --env FLYMAIL_MCP_TOKEN=${token} -- ${inShell(sidecar)}`,
    },
    {
      id: "other",
      label: "Altri",
      hint: "Per qualsiasi client MCP: indirizzo e intestazione per HTTP, oppure il programma da avviare per stdio.",
      text: `URL: http://127.0.0.1:${port}/mcp\nAuthorization: Bearer ${token}\n\nstdio: ${sidecar}\nFLYMAIL_MCP_TOKEN=${token}`,
    },
  ];
}
