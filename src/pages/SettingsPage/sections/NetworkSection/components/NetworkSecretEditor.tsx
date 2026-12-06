import Button from "../../../../../components/Button";
import NetworkRemoveButton from "./NetworkRemoveButton";
import "./NetworkSecretEditor.css";

/** One secret while a domain is being edited. */
export interface SecretDraft {
  id: string;
  name: string;
  value: string;
}

interface NetworkSecretEditorProps {
  secrets: SecretDraft[];
  disabled: boolean;
  onAdd: () => void;
  onChange: (id: string, patch: Partial<SecretDraft>) => void;
  onRemove: (id: string) => void;
}

function NetworkSecretEditor({
  secrets,
  disabled,
  onAdd,
  onChange,
  onRemove,
}: NetworkSecretEditorProps) {
  return (
    <div className="network-dialog-secrets">
      <div className="network-dialog-secrets-header">
        <span className="network-dialog-label">Secrets</span>
        <Button
          size="compact"
          aria-label="Add secret"
          disabled={disabled}
          onClick={onAdd}
        >
          + Add
        </Button>
      </div>

      {secrets.length === 0 ? (
        <p className="network-dialog-empty">No secrets for this domain.</p>
      ) : (
        <div className="network-secret-editor">
          {secrets.map((secret) => (
            <div className="network-secret-editor-row" key={secret.id}>
              <div className="network-secret-editor-fields">
                <input
                  value={secret.name}
                  placeholder="Name, such as api-token"
                  aria-label="Secret name"
                  autoComplete="off"
                  spellCheck={false}
                  disabled={disabled}
                  onChange={(event) =>
                    onChange(secret.id, { name: event.target.value })
                  }
                />
                <input
                  type="password"
                  value={secret.value}
                  placeholder="Value"
                  aria-label="Secret value"
                  autoComplete="off"
                  spellCheck={false}
                  disabled={disabled}
                  onChange={(event) =>
                    onChange(secret.id, { value: event.target.value })
                  }
                />
              </div>

              <NetworkRemoveButton
                label={`Remove secret ${secret.name || "entry"}`}
                title="Remove secret"
                disabled={disabled}
                onClick={() => onRemove(secret.id)}
              />
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

export default NetworkSecretEditor;
