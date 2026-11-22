import Button from "../../../../components/Button";
import { CheckIcon, McpIcon, SaveIcon } from "../../../../icons";
import "./SessionToolbar.css";

interface SessionToolbarProps {
  saved: boolean;
  saving: boolean;
  saveError: string | null;
  onSave: () => void;
}

/** Top bar of a session window with the draft's save control. */
function SessionToolbar({
  saved,
  saving,
  saveError,
  onSave,
}: SessionToolbarProps) {
  return (
    <header className="session-toolbar">
      <span className="session-toolbar-label">
        <McpIcon />
        Editing via MCP
      </span>

      <Button
        variant="secondary"
        size="compact"
        onClick={onSave}
        disabled={saving || saved}
        title={saveError ?? undefined}
      >
        {saved && !saving ? <CheckIcon /> : <SaveIcon />}
        {saving ? "Saving…" : saved ? "Saved" : "Save"}
      </Button>
    </header>
  );
}

export default SessionToolbar;
