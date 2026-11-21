import { invoke } from "@tauri-apps/api/core";

/**
 * Resolves the running MCP server's endpoint.
 *
 * Returns `null` when the server is not listening, such as when its port was
 * already in use at startup.
 */
export async function getMcpEndpoint(): Promise<string | null> {
  return await invoke<string | null>("get_mcp_endpoint");
}
