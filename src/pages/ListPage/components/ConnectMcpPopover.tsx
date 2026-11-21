import { useEffect, useState } from "react";

import Button from "../../../components/Button";
import Popover from "../../../components/Popover";
import { McpIcon } from "../../../icons";
import { getMcpEndpoint } from "../../../services/core";
import "./ConnectMcpPopover.css";

interface ConnectMcpPopoverProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}

function ConnectMcpPopover({ open, onOpenChange }: ConnectMcpPopoverProps) {
  const [endpoint, setEndpoint] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);

  // Resolve the endpoint each time the popup opens so it reflects the actual
  // listener, including a custom address or a failed bind.
  useEffect(() => {
    if (!open) {
      setEndpoint(null);
      setLoading(true);
      return;
    }

    async function load() {
      try {
        setEndpoint(await getMcpEndpoint());
      } catch (cause) {
        console.error(cause);
        setEndpoint(null);
      } finally {
        setLoading(false);
      }
    }

    setLoading(true);
    void load();
  }, [open]);

  return (
    <Popover
      open={open}
      onOpenChange={onOpenChange}
      role="dialog"
      label="Connect an MCP client"
      align="end"
      className="connect-mcp-popover"
      trigger={(props) => (
        <Button variant="secondary" {...props}>
          <McpIcon />
          Connect
        </Button>
      )}
    >
      <div className="connect-mcp">
        <h2>Connect an MCP client</h2>

        {loading ? (
          <p>Checking the MCP server…</p>
        ) : endpoint === null ? (
          <>
            <p>
              The MCP server isn’t running. It may have failed to start because
              its port is already in use.
            </p>
            <p className="connect-mcp-note">
              Set <code>MICROAPPS_MCP_ADDR</code> before launching microapps to
              choose another address.
            </p>
          </>
        ) : (
          <>
            <p>
              Connect your favorite agent over MCP to start editing microapps.
            </p>

            <p className="connect-mcp-label">Endpoint</p>
            <code className="connect-mcp-endpoint">{endpoint}</code>

            <p className="connect-mcp-label">Example client configuration</p>
            <pre className="connect-mcp-snippet">
              <code>
                {JSON.stringify(
                  {
                    mcpServers: {
                      microapps: { type: "http", url: endpoint },
                    },
                  },
                  null,
                  2,
                )}
              </code>
            </pre>

            <p>
              Refer to your agent’s documentation for more information on
              connecting to MCP servers.
            </p>
          </>
        )}
      </div>
    </Popover>
  );
}

export default ConnectMcpPopover;
