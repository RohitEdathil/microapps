import { useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";

import Button from "../../../components/Button";
import Popover from "../../../components/Popover";
import { useToast } from "../../../components/Toast";
import { MoreHorizontalIcon } from "../../../icons";
import { PACKAGE_FILTER, importApp } from "../../../services/packages";
import "./MoreMenu.css";

interface MoreMenuProps {
  onImported: () => void;
}

function MoreMenu({ onImported }: MoreMenuProps) {
  const [open, setOpen] = useState(false);
  const { showToast } = useToast();

  async function handleImport() {
    setOpen(false);

    try {
      const selected = await openDialog({
        multiple: false,
        directory: false,
        filters: [PACKAGE_FILTER],
      });

      if (selected === null) {
        return;
      }

      const app = await importApp(selected);
      showToast(`Imported ${app.name}.`);
      onImported();
    } catch (cause) {
      showToast(String(cause), { kind: "error" });
    }
  }

  return (
    <div className="more-menu">
      <Popover
        open={open}
        onOpenChange={setOpen}
        role="menu"
        label="More options"
        align="end"
        className="more-menu-popover"
        trigger={(props) => (
          <Button
            {...props}
            variant="secondary"
            className="more-menu-trigger"
            aria-label="More options"
          >
            <MoreHorizontalIcon />
          </Button>
        )}
      >
        <Button
          role="menuitem"
          className="more-menu-item"
          onClick={() => void handleImport()}
        >
          Import app
        </Button>
      </Popover>
    </div>
  );
}

export default MoreMenu;
