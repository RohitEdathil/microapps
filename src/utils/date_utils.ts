const MINUTE_MS = 60_000;
const HOUR_MS = 60 * MINUTE_MS;
const DAY_MS = 24 * HOUR_MS;

function pluralize(count: number, unit: string): string {
  return `${count} ${unit}${count === 1 ? "" : "s"}`;
}

/** Relative label for an app's `last_viewed_at` Unix timestamp in milliseconds. */
export function formatLastViewed(lastViewedAt: number | null): string {
  if (lastViewedAt === null) {
    return "Never viewed";
  }

  const elapsed = Math.max(0, Date.now() - lastViewedAt);

  if (elapsed < MINUTE_MS) {
    return "Last viewed just now";
  }

  if (elapsed < HOUR_MS) {
    return `Last viewed ${pluralize(Math.floor(elapsed / MINUTE_MS), "minute")} ago`;
  }

  if (elapsed < DAY_MS) {
    return `Last viewed ${pluralize(Math.floor(elapsed / HOUR_MS), "hour")} ago`;
  }

  return `Last viewed ${pluralize(Math.floor(elapsed / DAY_MS), "day")} ago`;
}
