import { useRef, useState } from "react";

import Dialog, { type DialogAction } from "../../../../../components/Dialog";
import { useToast } from "../../../../../components/Toast";
import type {
  NetworkDomain,
  NetworkSecret,
} from "../../../../../services/settings";
import NetworkSecretEditor, { type SecretDraft } from "./NetworkSecretEditor";
import "./NetworkDomainDialog.css";

/** The editable domain form. */
interface DomainDraft {
  domain: string;
  secrets: SecretDraft[];
}

interface NetworkDomainDialogProps {
  /** Domain to edit, or null when adding a new one. */
  domain: NetworkDomain | null;
  /** All configured domains, used for uniqueness checks. */
  domains: NetworkDomain[];
  saving: boolean;
  onClose: () => void;
  onSave: (domain: NetworkDomain) => Promise<void>;
}

function NetworkDomainDialog({
  domain,
  domains,
  saving,
  onClose,
  onSave,
}: NetworkDomainDialogProps) {
  const { showToast } = useToast();
  const editing = domain?.domain ?? null;
  const nextSecretId = useRef(0);

  function createSecretDraft(secret?: NetworkSecret): SecretDraft {
    nextSecretId.current += 1;

    return {
      id: `secret-${nextSecretId.current}`,
      name: secret?.name ?? "",
      value: secret?.value ?? "",
    };
  }

  const [draft, setDraft] = useState<DomainDraft>(() => ({
    domain: domain?.domain ?? "",
    secrets: (domain?.secrets ?? []).map((secret) =>
      createSecretDraft(secret),
    ),
  }));

  function handleDomainChange(value: string) {
    setDraft((current) => ({ ...current, domain: value }));
  }

  function handleAddSecret() {
    const secret = createSecretDraft();

    setDraft((current) => ({
      ...current,
      secrets: [...current.secrets, secret],
    }));
  }

  function handleSecretChange(id: string, patch: Partial<SecretDraft>) {
    setDraft((current) => ({
      ...current,
      secrets: current.secrets.map((secret) =>
        secret.id === id ? { ...secret, ...patch } : secret,
      ),
    }));
  }

  function handleRemoveSecret(id: string) {
    setDraft((current) => ({
      ...current,
      secrets: current.secrets.filter((secret) => secret.id !== id),
    }));
  }

  async function handleSave() {
    if (saving) {
      return;
    }

    const name = draft.domain.trim();

    if (!name) {
      showToast("Enter a domain.", { kind: "error" });
      return;
    }

    const duplicateDomain = domains.some(
      (item) => item.domain === name && item.domain !== editing,
    );

    if (duplicateDomain) {
      showToast(`The domain “${name}” is already listed.`, { kind: "error" });
      return;
    }

    const secrets: NetworkSecret[] = [];

    for (const secret of draft.secrets) {
      const secretName = secret.name.trim();

      if (!secretName || secret.value === "") {
        showToast("Every secret needs a name and a value.", { kind: "error" });
        return;
      }

      secrets.push({ name: secretName, value: secret.value });
    }

    const duplicateSecret = secrets.find((secret, index) => {
      const repeated =
        secrets.findIndex((other) => other.name === secret.name) !== index;
      const ownedElsewhere = domains.some(
        (item) =>
          item.domain !== editing &&
          item.secrets.some((other) => other.name === secret.name),
      );

      return repeated || ownedElsewhere;
    });

    if (duplicateSecret) {
      showToast(`A secret named “${duplicateSecret.name}” already exists.`, {
        kind: "error",
      });
      return;
    }

    await onSave({ domain: name, secrets });
  }

  const primaryAction: DialogAction = {
    text: "Save",
    callback: handleSave,
  };

  return (
    <Dialog
      open
      title={domain ? "Edit domain" : "Add domain"}
      primaryAction={primaryAction}
      onClose={onClose}
      content={
        <>
          <label className="dialog-field">
            <span>Domain</span>
            <input
              value={draft.domain}
              placeholder="api.example.com"
              autoComplete="off"
              spellCheck={false}
              autoFocus
              disabled={saving}
              onChange={(event) => handleDomainChange(event.target.value)}
            />
          </label>

          <p className="network-dialog-hint">
            An exact host such as <code>api.example.com</code>, or a leading{" "}
            <code>*.</code> such as <code>*.example.com</code> to allow its
            subdomains.
          </p>

          <NetworkSecretEditor
            secrets={draft.secrets}
            disabled={saving}
            onAdd={handleAddSecret}
            onChange={handleSecretChange}
            onRemove={handleRemoveSecret}
          />
        </>
      }
    />
  );
}

export default NetworkDomainDialog;
