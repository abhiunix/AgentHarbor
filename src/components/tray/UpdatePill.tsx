/**
 * "Update available" pill for the tray popover. Opens a small card with the
 * version details and Skip / Later / Install and Relaunch.
 *
 * Later hides it for REMIND_AFTER_DAYS (this version only); Skip hides this
 * version for good. Both are shared with the main window's banner.
 */
import { useEffect, useRef, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { openUrl } from "@tauri-apps/plugin-opener";
import { REMIND_AFTER_DAYS, isReminderDue, useUpdateStore } from "../../stores/updateStore";

function formatMb(bytes: number): string {
  return `${(bytes / 1_000_000).toFixed(1)} MB`;
}

function isoDay(iso: string | null): string | null {
  if (!iso) return null;
  const t = Date.parse(iso);
  return Number.isNaN(t) ? null : new Date(t).toISOString().slice(0, 10);
}

function longDay(iso: string | null): string | null {
  if (!iso) return null;
  const t = Date.parse(iso);
  return Number.isNaN(t)
    ? null
    : new Date(t).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });
}

const BoxIcon = () => (
  <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinejoin="round" aria-hidden="true">
    <path d="M12 2l9 5v10l-9 5-9-5V7z" />
    <path d="M3 7l9 5 9-5M12 12v10" />
  </svg>
);

export function UpdatePill() {
  const {
    isAvailable,
    latestVersion,
    releaseDate,
    reminder,
    install,
    snooze,
    skipVersion,
    installUpdate,
    releaseUrl,
  } = useUpdateStore();
  const [open, setOpen] = useState(false);
  const [currentVersion, setCurrentVersion] = useState<string | null>(null);
  const [now, setNow] = useState(() => Date.now());
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    getVersion().then(setCurrentVersion).catch(() => {});
    // Re-check the snooze once a minute so the pill returns on time.
    const t = setInterval(() => setNow(Date.now()), 60_000);
    return () => clearInterval(t);
  }, []);

  // Close the card on a click outside it.
  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", onDown);
    return () => document.removeEventListener("mousedown", onDown);
  }, [open]);

  const busy = install.phase === "downloading" || install.phase === "installing" || install.phase === "restarting";
  const due = isReminderDue(latestVersion, reminder, now);
  if (!isAvailable || !latestVersion || (!due && !busy)) return null;

  const day = isoDay(releaseDate);
  const released = longDay(releaseDate);
  const pct =
    install.totalBytes > 0 ? Math.min(100, Math.round((install.downloadedBytes / install.totalBytes) * 100)) : null;

  const later = () => {
    snooze();
    setOpen(false);
  };
  const skip = () => {
    skipVersion();
    setOpen(false);
  };

  return (
    <div ref={rootRef} className="relative flex justify-end px-3 pb-2">
      {open && (
        <div
          role="dialog"
          aria-label="Update available"
          onKeyDown={(e) => {
            if (e.key === "Escape" && !busy) setOpen(false);
          }}
          className="absolute bottom-full right-3 mb-2 w-[300px] rounded-xl border border-[#2a2b36] bg-[#16171f] shadow-2xl z-40 overflow-hidden"
        >
          <div className="p-3.5 flex flex-col gap-3">
            <h2 className="text-[13px] font-semibold text-[#e8e9ed]">Update available</h2>

            <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-[11px]">
              <dt className="text-right text-[#9394a1]">New version:</dt>
              <dd className="font-mono text-[#e8e9ed]">
                v{latestVersion}
                {day && <span className="text-[#9394a1]"> ({day})</span>}
              </dd>
              {currentVersion && (
                <>
                  <dt className="text-right text-[#9394a1]">You have:</dt>
                  <dd className="font-mono text-[#c7c8d1]">v{currentVersion}</dd>
                </>
              )}
              {released && (
                <>
                  <dt className="text-right text-[#9394a1]">Released:</dt>
                  <dd className="text-[#c7c8d1]">{released}</dd>
                </>
              )}
              {install.totalBytes > 0 && (
                <>
                  <dt className="text-right text-[#9394a1]">Size:</dt>
                  <dd className="text-[#c7c8d1]">{formatMb(install.totalBytes)}</dd>
                </>
              )}
            </dl>

            {busy ? (
              <div className="flex flex-col gap-1.5" role="status">
                <span className="text-[11px] text-[#e8e9ed]">
                  {install.phase === "downloading"
                    ? pct !== null
                      ? `Downloading... ${pct}% (${formatMb(install.downloadedBytes)} of ${formatMb(install.totalBytes)})`
                      : "Starting the download..."
                    : install.phase === "installing"
                      ? "Installing..."
                      : "Restarting AgentHarbor..."}
                </span>
                <span className="h-1.5 rounded-full bg-[#2a2b36] overflow-hidden">
                  <span
                    className="block h-full rounded-full bg-[#2f6feb] transition-[width]"
                    style={{ width: `${install.phase === "downloading" ? (pct ?? 3) : 100}%` }}
                  />
                </span>
              </div>
            ) : (
              <>
                {install.phase === "error" && install.error && (
                  <p className="text-[11px] text-amber-300">{install.error}</p>
                )}
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={skip}
                    title="Don't remind me about this version"
                    className="h-8 px-3 rounded-md bg-[#2a2b36] text-[11px] text-[#e8e9ed] hover:bg-[#333446]"
                  >
                    Skip
                  </button>
                  <button
                    type="button"
                    autoFocus
                    onClick={later}
                    title={`Remind me again in ${REMIND_AFTER_DAYS} days`}
                    className="h-8 px-3 rounded-md bg-[#2a2b36] text-[11px] text-[#e8e9ed] hover:bg-[#333446]"
                  >
                    Later
                  </button>
                  <span className="flex-1" />
                  <button
                    type="button"
                    onClick={() => installUpdate()}
                    className="h-8 px-3 rounded-md bg-[#2f6feb] text-[11px] font-semibold text-white hover:bg-[#3b7bf5]"
                  >
                    {install.phase === "error" ? "Try again" : "Install and Relaunch"}
                  </button>
                </div>
                <p className="text-[10px] leading-relaxed text-[#9394a1]">
                  Later reminds you again in {REMIND_AFTER_DAYS} days. Skip hides this version until a newer one
                  comes out.
                </p>
              </>
            )}
          </div>

          <button
            type="button"
            onClick={() => openUrl(releaseUrl()).catch(() => {})}
            className="w-full flex items-center gap-2 px-3.5 py-2.5 border-t border-[#2a2b36] text-[11px] text-[#e8e9ed] hover:bg-[#1a1b23] transition-colors"
          >
            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinejoin="round" aria-hidden="true">
              <path d="M14 3H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9z" />
              <path d="M14 3v6h6M8 13h8M8 17h5" />
            </svg>
            <span className="flex-1 text-left">What's new in v{latestVersion}</span>
            <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" aria-hidden="true">
              <path d="M7 17L17 7M8 7h9v9" />
            </svg>
          </button>
        </div>
      )}

      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        aria-expanded={open}
        aria-haspopup="dialog"
        className="inline-flex items-center gap-1.5 h-7 px-3 rounded-full bg-[#2f6feb] text-[11px] font-medium text-white shadow-lg hover:bg-[#3b7bf5] transition-colors"
      >
        <BoxIcon />
        {busy ? "Updating..." : `Update available: v${latestVersion}${day ? ` (${day})` : ""}`}
      </button>
    </div>
  );
}
