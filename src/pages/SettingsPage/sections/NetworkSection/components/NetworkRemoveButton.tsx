import Button from "../../../../../components/Button";
import { TrashIcon } from "../../../../../icons";
import "./NetworkRemoveButton.css";

interface NetworkRemoveButtonProps {
  label: string;
  title: string;
  disabled?: boolean;
  onClick: () => void;
}

function NetworkRemoveButton({
  label,
  title,
  disabled = false,
  onClick,
}: NetworkRemoveButtonProps) {
  return (
    <Button
      variant="secondary"
      size="compact"
      className="network-remove-button"
      aria-label={label}
      title={title}
      disabled={disabled}
      onClick={onClick}
    >
      <TrashIcon />
    </Button>
  );
}

export default NetworkRemoveButton;
