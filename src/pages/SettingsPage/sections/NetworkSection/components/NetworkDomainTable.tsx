import Button from "../../../../../components/Button";
import type { NetworkDomain } from "../../../../../services/settings";
import { SettingsItem } from "../../../components/SettingsHighlight";
import NetworkRemoveButton from "./NetworkRemoveButton";
import "./NetworkDomainTable.css";

interface NetworkDomainTableProps {
  domains: NetworkDomain[];
  disabled: boolean;
  onAdd: () => void;
  onEdit: (domain: NetworkDomain) => void;
  onRemove: (domain: string) => void;
}

function NetworkDomainTable({
  domains,
  disabled,
  onAdd,
  onEdit,
  onRemove,
}: NetworkDomainTableProps) {
  return (
    <SettingsItem itemId="allowed-domains" className="network-settings-item">
      <div className="network-settings-header">
        <div className="network-settings-text">
          <h3>Allowed domains</h3>
          <p>
            Hosts the app can connect to, and the secrets it can send to each.
            Add or edit a domain to manage its secrets.
          </p>
        </div>

        <Button
          size="compact"
          aria-label="Add domain"
          disabled={disabled}
          onClick={onAdd}
        >
          + Add
        </Button>
      </div>

      {domains.length === 0 ? (
        <p className="network-domain-empty">No domains are allowed now.</p>
      ) : (
        <div className="network-table-wrap">
          <table className="network-table">
            <thead>
              <tr>
                <th scope="col">Domain</th>
                <th scope="col">Secrets</th>
              </tr>
            </thead>

            <tbody>
              {domains.map((item) => (
                <tr key={item.domain}>
                  <td>
                    <span className="network-table-domain">{item.domain}</span>
                  </td>

                  <td>
                    <div className="network-table-secrets">
                      {item.secrets.length === 0 ? (
                        <span className="network-table-empty">No secrets</span>
                      ) : (
                        <div className="network-secret-chips">
                          {item.secrets.map((secret) => (
                            <span
                              key={secret.name}
                              className="network-secret-chip"
                            >
                              {secret.name}
                            </span>
                          ))}
                        </div>
                      )}

                      <div className="network-table-actions">
                        <Button
                          size="compact"
                          disabled={disabled}
                          aria-label={`Edit ${item.domain}`}
                          title={`Edit ${item.domain}`}
                          onClick={() => onEdit(item)}
                        >
                          Edit
                        </Button>
                        <NetworkRemoveButton
                          label={`Delete ${item.domain}`}
                          title={`Delete ${item.domain}`}
                          disabled={disabled}
                          onClick={() => onRemove(item.domain)}
                        />
                      </div>
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </SettingsItem>
  );
}

export default NetworkDomainTable;
