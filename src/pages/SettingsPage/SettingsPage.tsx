import { useEffect, useState, type ComponentType } from "react";

import type { PageProps } from "../../router";
import { getApp } from "../../services/apps";
import { SettingsHighlightProvider } from "./components/SettingsHighlight";
import SettingsSidebar from "./components/SettingsSidebar";
import DatabaseSection from "./sections/DatabaseSection/DatabaseSection";
import GeneralSection from "./sections/GeneralSection/GeneralSection";
import NetworkSection from "./sections/NetworkSection/NetworkSection";
import "./SettingsPage.css";

export interface SettingsSectionProps {
  appId: string;
  onAppNameChange?: (name: string) => void;
}

interface SettingsSection {
  id: string;
  label: string;
  Component: ComponentType<SettingsSectionProps>;
}

const SECTIONS = [
  { id: "general", label: "General", Component: GeneralSection },
  { id: "database", label: "Database", Component: DatabaseSection },
  { id: "network", label: "Network", Component: NetworkSection },
] as const satisfies readonly SettingsSection[];

export type SectionId = (typeof SECTIONS)[number]["id"];

const DEFAULT_SECTION: SectionId = "general";

function parseSection(value: string | undefined): SectionId {
  return SECTIONS.some((section) => section.id === value)
    ? (value as SectionId)
    : DEFAULT_SECTION;
}

function SettingsPage({ appId, section, item }: PageProps) {
  const [appName, setAppName] = useState<string | null>(null);
  const [activeSection, setActiveSection] = useState<SectionId>(() =>
    parseSection(section),
  );
  const [visited, setVisited] = useState<ReadonlySet<SectionId>>(
    () => new Set([parseSection(section)]),
  );
  const highlightedItem = item ?? null;

  useEffect(() => {
    let cancelled = false;
    setAppName(null);

    async function loadAppName() {
      try {
        const app = await getApp(appId);

        if (!cancelled) {
          setAppName(app.name);
        }
      } catch {
        // The id is still shown below, so a failed lookup stays visible.
      }
    }

    void loadAppName();

    return () => {
      cancelled = true;
    };
  }, [appId]);

  function selectSection(nextSection: SectionId) {
    setActiveSection(nextSection);
    setVisited((current) =>
      current.has(nextSection) ? current : new Set(current).add(nextSection),
    );
  }

  return (
    <main className="settings-page">
      <header className="settings-header">
        <h1>{appName ?? "Settings"}</h1>
        <p className="settings-app-id">{appId}</p>
      </header>

      <div className="settings-layout">
        <SettingsSidebar
          sections={SECTIONS}
          activeSection={activeSection}
          onSelect={selectSection}
        />

        <div className="settings-content">
          {SECTIONS.filter(({ id }) => visited.has(id)).map(
            ({ id, Component }) => {
              const active = id === activeSection;

              return (
                <div key={id} hidden={!active}>
                  <SettingsHighlightProvider
                    item={active ? highlightedItem : null}
                  >
                    <Component appId={appId} onAppNameChange={setAppName} />
                  </SettingsHighlightProvider>
                </div>
              );
            },
          )}
        </div>
      </div>
    </main>
  );
}

export default SettingsPage;
