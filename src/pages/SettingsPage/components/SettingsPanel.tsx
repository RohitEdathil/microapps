import type { ReactNode } from "react";

import "./SettingsPanel.css";

interface SettingsPanelProps {
  titleId: string;
  title: string;
  description: ReactNode;
  children: ReactNode;
}

function SettingsPanel({
  titleId,
  title,
  description,
  children,
}: SettingsPanelProps) {
  return (
    <section className="settings-panel" aria-labelledby={titleId}>
      <header className="settings-panel-header">
        <h2 id={titleId}>{title}</h2>
        <p>{description}</p>
      </header>
      {children}
    </section>
  );
}

export default SettingsPanel;
