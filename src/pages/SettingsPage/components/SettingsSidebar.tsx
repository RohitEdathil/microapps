import Button from "../../../components/Button";
import type { SectionId } from "../SettingsPage";
import "./SettingsSidebar.css";

interface SettingsSidebarProps {
  sections: readonly { id: SectionId; label: string }[];
  activeSection: SectionId;
  onSelect: (section: SectionId) => void;
}

function SettingsSidebar({
  sections,
  activeSection,
  onSelect,
}: SettingsSidebarProps) {
  return (
    <nav className="settings-sidebar" aria-label="Settings sections">
      {sections.map((section) => {
        const active = section.id === activeSection;

        return (
          <Button
            key={section.id}
            variant="secondary"
            className={`settings-nav-item${active ? " settings-nav-item-active" : ""}`}
            aria-current={active ? "page" : undefined}
            onClick={() => onSelect(section.id)}
          >
            {section.label}
          </Button>
        );
      })}
    </nav>
  );
}

export default SettingsSidebar;
