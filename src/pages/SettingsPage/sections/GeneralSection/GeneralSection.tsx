import { useEffect, useState, type SubmitEvent } from "react";

import Button from "../../../../components/Button";
import ErrorState from "../../../../components/ErrorState";
import { useToast } from "../../../../components/Toast";
import { getApp, updateApp, type App } from "../../../../services/apps";
import type { SettingsSectionProps } from "../../SettingsPage";
import { SettingsItem } from "../../components/SettingsHighlight";
import SettingsPanel from "../../components/SettingsPanel";
import "./GeneralSection.css";

type AppDetails = Pick<App, "name" | "description">;

const EMPTY_DETAILS: AppDetails = { name: "", description: "" };

function GeneralSection({ appId, onAppNameChange }: SettingsSectionProps) {
  const { showToast } = useToast();
  const [savedApp, setSavedApp] = useState<App | null>(null);
  const [draft, setDraft] = useState<AppDetails>(EMPTY_DETAILS);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    let cancelled = false;

    async function load() {
      setLoading(true);

      try {
        const app = await getApp(appId);

        if (!cancelled) {
          setSavedApp(app);
          setDraft({ name: app.name, description: app.description });
          setLoadError(null);
        }
      } catch (cause) {
        if (!cancelled) {
          setLoadError(String(cause));
        }
      } finally {
        if (!cancelled) {
          setLoading(false);
        }
      }
    }

    void load();

    return () => {
      cancelled = true;
    };
  }, [appId]);

  const trimmedName = draft.name.trim();
  const trimmedDescription = draft.description.trim();
  const dirty =
    savedApp !== null &&
    (trimmedName !== savedApp.name ||
      trimmedDescription !== savedApp.description);

  async function handleSave(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();

    if (saving || !dirty) {
      return;
    }

    setSaving(true);

    try {
      const app = await updateApp(appId, trimmedName, trimmedDescription);
      setSavedApp(app);
      setDraft({ name: app.name, description: app.description });
      onAppNameChange?.(app.name);
      showToast("Changes saved.");
    } catch (cause) {
      showToast(String(cause), { kind: "error" });
    } finally {
      setSaving(false);
    }
  }

  return (
    <SettingsPanel
      titleId="general-title"
      title="General"
      description="Change how the app appears in your library."
    >
      {loading ? (
        <p className="settings-muted">Loading…</p>
      ) : loadError ? (
        <ErrorState
          variant="card"
          message="Couldn’t load this app’s settings."
        />
      ) : (
        <form className="settings-form" onSubmit={handleSave}>
          <SettingsItem itemId="name" className="settings-field">
            <label htmlFor="settings-app-name">Name</label>
            <input
              id="settings-app-name"
              value={draft.name}
              disabled={saving}
              onChange={(event) => {
                setDraft((current) => ({
                  ...current,
                  name: event.target.value,
                }));
              }}
            />
          </SettingsItem>

          <SettingsItem itemId="description" className="settings-field">
            <label htmlFor="settings-app-description">Description</label>
            <textarea
              id="settings-app-description"
              rows={3}
              value={draft.description}
              disabled={saving}
              onChange={(event) => {
                setDraft((current) => ({
                  ...current,
                  description: event.target.value,
                }));
              }}
            />
          </SettingsItem>

          <div className="settings-form-actions">
            <Button
              type="submit"
              variant="primary"
              size="compact"
              disabled={saving || !dirty}
            >
              {saving ? "Saving…" : "Save"}
            </Button>
          </div>
        </form>
      )}
    </SettingsPanel>
  );
}

export default GeneralSection;
