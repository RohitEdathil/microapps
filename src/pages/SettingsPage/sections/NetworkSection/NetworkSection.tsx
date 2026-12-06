import { useState, type SubmitEvent } from "react";

import Button from "../../../../components/Button";
import ErrorState from "../../../../components/ErrorState";
import { useToast } from "../../../../components/Toast";
import { TrashIcon } from "../../../../icons";
import { useAppSettings } from "../../../../services/settings";
import type { SettingsSectionProps } from "../../SettingsPage";
import { SettingsItem } from "../../components/SettingsHighlight";
import SettingsPanel from "../../components/SettingsPanel";
import "./NetworkSection.css";

function NetworkSection({ appId }: SettingsSectionProps) {
  const { showToast } = useToast();
  const [draft, setDraft] = useState("");
  const {
    settings,
    loading: settingsLoading,
    saving: settingsSaving,
    error: settingsError,
    save: saveSettings,
  } = useAppSettings(appId);

  const domains = settings?.network.allowed_domains ?? [];
  const disabled = settingsLoading || settingsSaving || settings === null;

  async function updateDomains(next: string[]) {
    if (!settings || settingsSaving) {
      return;
    }

    try {
      await saveSettings({
        ...settings,
        network: {
          ...settings.network,
          allowed_domains: next,
        },
      });
    } catch (cause) {
      showToast(String(cause), { kind: "error" });
    }
  }

  async function handleAdd(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();

    const domain = draft.trim();

    if (!domain || disabled) {
      return;
    }

    if (domains.includes(domain)) {
      setDraft("");
      return;
    }

    await updateDomains([...domains, domain]);
    setDraft("");
  }

  async function handleRemove(domain: string) {
    if (disabled) {
      return;
    }

    await updateDomains(domains.filter((item) => item !== domain));
  }

  return (
    <SettingsPanel
      titleId="network-title"
      title="Network"
      description="Settings related to the app's network interactions."
    >
      {settingsError ? (
        <ErrorState
          variant="card"
          message="Couldn’t load this app’s settings."
        />
      ) : (
        <SettingsItem itemId="allowed-domains" className="network-settings-item">
          <div className="network-settings-text">
            <h3>Allowed domains</h3>
            <p>
              The hostnames of servers the app is allowed to connect to. For
              example, <code>api.example.com</code> for an exact host, or{" "}
              <code>*.example.com</code> to allow its subdomains.
            </p>
          </div>

          <form className="network-domain-add" onSubmit={handleAdd}>
            <input
              value={draft}
              placeholder="api.example.com"
              aria-label="Domain to allow"
              disabled={disabled}
              onChange={(event) => setDraft(event.target.value)}
            />
            <Button
              type="submit"
              size="compact"
              disabled={disabled || draft.trim() === ""}
            >
              Add
            </Button>
          </form>

          {domains.length === 0 ? (
            <p className="network-domain-empty">No domains are allowed now.</p>
          ) : (
            <ul className="network-domain-list">
              {domains.map((domain) => (
                <li key={domain} className="network-domain-row">
                  <span>{domain}</span>
                  <Button
                    variant="secondary"
                    size="compact"
                    className="network-domain-remove"
                    disabled={disabled}
                    aria-label={`Remove ${domain}`}
                    title={`Remove ${domain}`}
                    onClick={() => {
                      void handleRemove(domain);
                    }}
                  >
                    <TrashIcon />
                  </Button>
                </li>
              ))}
            </ul>
          )}
        </SettingsItem>
      )}
    </SettingsPanel>
  );
}

export default NetworkSection;
