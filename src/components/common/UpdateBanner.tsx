import { openUrl } from "@tauri-apps/plugin-opener";
import { REMIND_AFTER_DAYS, useUpdateStore } from "../../stores/updateStore";

/**
 * Main-window update banner. Shares the reminder (Later = REMIND_AFTER_DAYS,
 * Skip = this version) and the install routine with the tray's update pill.
 */
export function UpdateBanner() {
  const { latestVersion, notes, install, snooze, skipVersion, installUpdate, releaseUrl, shouldShowBanner } =
    useUpdateStore();

  const busy = install.phase === "downloading" || install.phase === "installing" || install.phase === "restarting";
  if (!shouldShowBanner() && !busy) return null;

  const url = releaseUrl();
  const pct =
    install.totalBytes > 0 ? Math.min(100, Math.round((install.downloadedBytes / install.totalBytes) * 100)) : null;

  return (
    <div className="shrink-0 bg-accent-blue/10 border-b border-accent-blue/30 px-4 py-2 flex items-center justify-between gap-3">
      <div className="flex items-center gap-2 text-sm min-w-0">
        <span className="w-1.5 h-1.5 rounded-full bg-accent-blue shrink-0" />
        <span className="text-text-primary font-medium whitespace-nowrap">v{latestVersion} available</span>
        <span className="text-text-muted hidden sm:inline">·</span>
        <button
          onClick={() => openUrl(url).catch(() => {})}
          title={notes?.split("\n")[0]}
          className="text-accent-blue hover:underline hidden sm:inline text-left truncate"
        >
          What's new
        </button>
      </div>
      <div className="flex items-center gap-2 shrink-0">
        {install.phase === "error" && install.error && (
          <span className="text-xs text-accent-red">{install.error}</span>
        )}
        {busy ? (
          <span className="text-xs text-text-secondary">
            {install.phase === "downloading"
              ? pct !== null
                ? `Downloading... ${pct}%`
                : "Preparing..."
              : install.phase === "installing"
                ? "Installing..."
                : "Restarting..."}
          </span>
        ) : (
          <>
            <button
              onClick={() => installUpdate()}
              className="px-3 py-1 rounded bg-accent-blue text-white text-xs font-medium hover:bg-accent-blue/90"
            >
              {install.phase === "error" ? "Try again" : "Update Now"}
            </button>
            <button
              onClick={snooze}
              title={`Remind me again in ${REMIND_AFTER_DAYS} days`}
              className="px-2 py-1 text-xs text-text-muted hover:text-text-secondary"
            >
              Later
            </button>
            <button
              onClick={skipVersion}
              title="Don't remind me about this version"
              className="px-2 py-1 text-xs text-text-muted hover:text-text-secondary"
            >
              Skip
            </button>
          </>
        )}
      </div>
    </div>
  );
}
