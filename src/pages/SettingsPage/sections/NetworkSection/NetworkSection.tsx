import { useState } from "react";

import ErrorState from "../../../../components/ErrorState";
import { useToast } from "../../../../components/Toast";
import {
  useAppSettings,
  type NetworkDomain,
  type NetworkSettings,
} from "../../../../services/settings";
import type { SettingsSectionProps } from "../../SettingsPage";
import SettingsPanel from "../../components/SettingsPanel";
import NetworkDomainDialog from "./components/NetworkDomainDialog";
import NetworkDomainTable from "./components/NetworkDomainTable";

/** `"new"` to add a domain, an existing domain to edit it, or null to close. */
type DomainEditor = NetworkDomain | "new" | null;

function NetworkSection({ appId }: SettingsSectionProps) {
  const { showToast } = useToast();
  const [editor, setEditor] = useState<DomainEditor>(null);
  const {
    settings,
    loading: settingsLoading,
    saving: settingsSaving,
    error: settingsError,
    save: saveSettings,
  } = useAppSettings(appId);

  const domains = settings?.network.domains ?? [];
  const disabled = settingsLoading || settingsSaving || settings === null;

  async function updateNetwork(next: NetworkSettings): Promise<boolean> {
    if (!settings || settingsSaving) {
      return false;
    }

    try {
      await saveSettings({ ...settings, network: next });
      return true;
    } catch (cause) {
      showToast(String(cause), { kind: "error" });
      return false;
    }
  }

  async function updateDomains(next: NetworkDomain[]): Promise<boolean> {
    if (!settings) {
      return false;
    }

    return await updateNetwork({ ...settings.network, domains: next });
  }

  async function handleSaveDomain(domain: NetworkDomain): Promise<void> {
    if (editor === null || !settings || settingsSaving) {
      return;
    }

    const next =
      editor === "new"
        ? [...domains, domain]
        : domains.map((item) =>
            item.domain === editor.domain ? domain : item,
          );

    if (await updateDomains(next)) {
      setEditor(null);
    }
  }

  async function handleRemoveDomain(domain: string) {
    if (disabled) {
      return;
    }

    await updateDomains(domains.filter((item) => item.domain !== domain));
  }

  return (
    <>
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
          <NetworkDomainTable
            domains={domains}
            disabled={disabled}
            onAdd={() => setEditor("new")}
            onEdit={(domain) => setEditor(domain)}
            onRemove={(domain) => {
              void handleRemoveDomain(domain);
            }}
          />
        )}
      </SettingsPanel>

      {editor !== null ? (
        <NetworkDomainDialog
          domain={editor === "new" ? null : editor}
          domains={domains}
          saving={settingsSaving}
          onClose={() => setEditor(null)}
          onSave={handleSaveDomain}
        />
      ) : null}
    </>
  );
}

export default NetworkSection;
