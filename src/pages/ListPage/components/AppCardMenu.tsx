import { useState } from "react";

import Button from "../../../components/Button";
import Popover from "../../../components/Popover";
import { MoreHorizontalIcon } from "../../../icons";
import "./AppCardMenu.css";

interface AppCardMenuProps {
  appName: string;
  onSettings: () => void;
  onRename: () => void;
  onExport: () => void;
  onDelete: () => void;
}

function AppCardMenu({
  appName,
  onSettings,
  onRename,
  onExport,
  onDelete,
}: AppCardMenuProps) {
  const [open, setOpen] = useState(false);

  return (
    <div className="app-card-menu">
      <Popover
        open={open}
        onOpenChange={setOpen}
        role="menu"
        label={`Options for ${appName}`}
        align="end"
        className="app-card-menu-popover"
        trigger={(props) => (
          <Button
            {...props}
            variant="secondary"
            className="app-card-menu-trigger"
            aria-label={`More options for ${appName}`}
          >
            <MoreHorizontalIcon />
          </Button>
        )}
      >
        <Button
          role="menuitem"
          className="app-card-menu-item"
          onClick={() => {
            setOpen(false);
            onSettings();
          }}
        >
          Settings
        </Button>
        <Button
          role="menuitem"
          className="app-card-menu-item"
          onClick={() => {
            setOpen(false);
            onRename();
          }}
        >
          Rename
        </Button>
        <Button
          role="menuitem"
          className="app-card-menu-item"
          onClick={() => {
            setOpen(false);
            onExport();
          }}
        >
          Export
        </Button>
        <Button
          role="menuitem"
          className="app-card-menu-item app-card-menu-item-danger"
          onClick={() => {
            setOpen(false);
            onDelete();
          }}
        >
          Delete
        </Button>
      </Popover>
    </div>
  );
}

export default AppCardMenu;
