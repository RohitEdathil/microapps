import { useState, type KeyboardEvent } from "react";

import Button from "../../../components/Button";
import Popover from "../../../components/Popover";
import {
  ArrowUpDownIcon,
  CheckIcon,
  CloseIcon,
  SearchIcon,
} from "../../../icons";
import type { AppSortColumn } from "../../../services/apps";
import "./AppToolbar.css";

interface SortOption {
  column: AppSortColumn;
  descending: boolean;
  label: string;
}

const SORT_OPTIONS: SortOption[] = [
  { column: "name", descending: false, label: "Name (A–Z)" },
  { column: "name", descending: true, label: "Name (Z–A)" },
  { column: "last-viewed", descending: true, label: "Last viewed (newest)" },
  { column: "last-viewed", descending: false, label: "Last viewed (oldest)" },
];

function isCurrentSort(
  option: SortOption,
  column: AppSortColumn,
  descending: boolean,
): boolean {
  return option.column === column && option.descending === descending;
}

interface AppToolbarProps {
  query: string;
  onQueryChange: (query: string) => void;
  sortColumn: AppSortColumn;
  sortDescending: boolean;
  onSortChange: (column: AppSortColumn, descending: boolean) => void;
}

/** Search field and sort menu shown above the app grid. */
function AppToolbar({
  query,
  onQueryChange,
  sortColumn,
  sortDescending,
  onSortChange,
}: AppToolbarProps) {
  const [sortOpen, setSortOpen] = useState(false);
  const currentSort =
    SORT_OPTIONS.find((option) =>
      isCurrentSort(option, sortColumn, sortDescending),
    ) ?? SORT_OPTIONS[0];

  function handleSearchKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    if (event.key === "Escape" && query !== "") {
      event.preventDefault();
      onQueryChange("");
    }
  }

  return (
    <div className="app-toolbar" role="search">
      <div className="app-toolbar-search">
        <span className="app-toolbar-search-icon">
          <SearchIcon />
        </span>

        <input
          type="search"
          value={query}
          onChange={(event) => onQueryChange(event.target.value)}
          onKeyDown={handleSearchKeyDown}
          placeholder="Search apps"
          aria-label="Search apps"
          autoComplete="off"
          spellCheck={false}
        />

        {query !== "" && (
          <Button
            variant="secondary"
            className="app-toolbar-clear"
            aria-label="Clear search"
            onClick={() => onQueryChange("")}
          >
            <CloseIcon />
          </Button>
        )}
      </div>

      <Popover
        open={sortOpen}
        onOpenChange={setSortOpen}
        role="menu"
        label="Sort apps"
        align="end"
        className="app-toolbar-sort-menu"
        trigger={(props) => (
          <Button
            {...props}
            variant="secondary"
            className="app-toolbar-sort-trigger"
            aria-label={`Sort apps, currently ${currentSort.label}`}
          >
            <ArrowUpDownIcon />
            {currentSort.label}
          </Button>
        )}
      >
        {SORT_OPTIONS.map((option) => {
          const checked = isCurrentSort(option, sortColumn, sortDescending);

          return (
            <Button
              key={`${option.column}-${option.descending}`}
              role="menuitemradio"
              aria-checked={checked}
              className="app-toolbar-sort-option"
              onClick={() => {
                setSortOpen(false);
                onSortChange(option.column, option.descending);
              }}
            >
              <span className="app-toolbar-sort-option-check">
                {checked && <CheckIcon />}
              </span>
              {option.label}
            </Button>
          );
        })}
      </Popover>
    </div>
  );
}

export default AppToolbar;
