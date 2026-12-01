import { create } from "zustand";
import { check } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";

/** "Later" hides the reminder for this long. */
export const REMIND_AFTER_DAYS = 3;
const CHECK_INTERVAL_MS = 4 * 60 * 60 * 1000; // 4 hours
/**
 * Reminder choices, shared by the main window and the tray popover (same
 * origin, same storage) and kept across restarts.
 */
const REMINDER_KEY = "agentharbor.update-reminder.v1";
const RELEASES_URL = "https://github.com/abhiunix/AgentHarbor/releases";
const INSTALL_FAILED =
  "The update could not be installed. Check your internet connection and try again.";

/**
 * Dev-only preview so the update UI can be seen without a newer release:
 * start the dev app with VITE_UPDATE_PREVIEW=1. `import.meta.env.DEV` is false
 * in release builds, so this can never turn on there, and in preview mode
 * nothing is downloaded or installed.
 */
const PREVIEW = import.meta.env.DEV && import.meta.env.VITE_UPDATE_PREVIEW === "1";

export interface UpdateReminder {
  /** Version the snooze below applies to. */
  version: string | null;
  /** ISO time until which "Later" hides the reminder for `version`. */
  snoozedUntil: string | null;
  /** Version the user chose to skip entirely. */
  skippedVersion: string | null;
}

const EMPTY_REMINDER: UpdateReminder = { version: null, snoozedUntil: null, skippedVersion: null };

function readReminder(): UpdateReminder {
  try {
    const raw = localStorage.getItem(REMINDER_KEY);
    if (!raw) return EMPTY_REMINDER;
    const p = JSON.parse(raw) as Record<string, unknown>;
    const str = (v: unknown) => (typeof v === "string" && v ? v : null);
    return { version: str(p.version), snoozedUntil: str(p.snoozedUntil), skippedVersion: str(p.skippedVersion) };
  } catch {
    return EMPTY_REMINDER;
  }
}

function writeReminder(r: UpdateReminder) {
  try {
    localStorage.setItem(REMINDER_KEY, JSON.stringify(r));
  } catch {
    // Storage unavailable: the choice lasts until the app restarts.
  }
}

/**
 * Should the reminder show for `latest`? A snooze or skip only covers the
 * version it was made for, so a newer release shows again right away (it may
 * carry a security fix).
 */
export function isReminderDue(latest: string | null, r: UpdateReminder, now = Date.now()): boolean {
  if (!latest) return false;
  if (r.skippedVersion === latest) return false;
  if (r.version === latest && r.snoozedUntil) {
    const until = Date.parse(r.snoozedUntil);
    if (!Number.isNaN(until) && now < until) return false;
  }
  return true;
}

export type InstallPhase = "idle" | "downloading" | "installing" | "restarting" | "error";

export interface InstallState {
  phase: InstallPhase;
  downloadedBytes: number;
  totalBytes: number;
  error: string | null;
}

const IDLE_INSTALL: InstallState = { phase: "idle", downloadedBytes: 0, totalBytes: 0, error: null };

interface UpdateState {
  latestVersion: string | null;
  /** Release date from the update feed (RFC 3339), when given. */
  releaseDate: string | null;
  isAvailable: boolean;
  notes: string;
  lastChecked: Date | null;
  isChecking: boolean;
  checkError: string | null;
  reminder: UpdateReminder;
  install: InstallState;

  checkForUpdate: () => Promise<void>;
  /** "Later": hide the reminder for this version for REMIND_AFTER_DAYS. */
  snooze: () => void;
  /** "Skip": never remind about this version. */
  skipVersion: () => void;
  /** Show the reminder again (manual "check for updates"). */
  clearSnooze: () => void;
  shouldShowBanner: () => boolean;
  /** Release page, limited to this project's GitHub releases. */
  releaseUrl: () => string;
  /** Download, verify (signature checked by the updater), install, relaunch. */
  installUpdate: () => Promise<void>;
  /** Re-read the reminder after another window changed it. */
  reloadReminder: () => void;
}

export const useUpdateStore = create<UpdateState>((set, get) => ({
  latestVersion: null,
  releaseDate: null,
  isAvailable: false,
  notes: "",
  lastChecked: null,
  isChecking: false,
  checkError: null,
  reminder: readReminder(),
  install: IDLE_INSTALL,

  checkForUpdate: async () => {
    const { isChecking } = get();
    if (isChecking) return;

    if (PREVIEW) {
      set({
        isAvailable: true,
        latestVersion: "9.9.9-preview",
        releaseDate: new Date().toISOString(),
        notes: "Dev preview of the update reminder. Nothing will be installed.",
        lastChecked: new Date(),
        checkError: null,
      });
      return;
    }

    set({ isChecking: true, checkError: null });
    try {
      const update = await check();
      const available = update?.available ?? false;
      set({
        isAvailable: available,
        latestVersion: available ? (update?.version ?? null) : null,
        releaseDate: available ? (update?.date ?? null) : null,
        notes: available ? (update?.body ?? "") : "",
        lastChecked: new Date(),
      });
    } catch {
      set({ checkError: "Could not check for updates", lastChecked: new Date() });
    } finally {
      set({ isChecking: false });
    }
  },

  snooze: () => {
    const { latestVersion, reminder } = get();
    const until = new Date(Date.now() + REMIND_AFTER_DAYS * 24 * 60 * 60 * 1000);
    const next = { ...reminder, version: latestVersion, snoozedUntil: until.toISOString() };
    writeReminder(next);
    set({ reminder: next });
  },

  skipVersion: () => {
    const { latestVersion, reminder } = get();
    const next = { ...reminder, skippedVersion: latestVersion };
    writeReminder(next);
    set({ reminder: next });
  },

  clearSnooze: () => {
    writeReminder(EMPTY_REMINDER);
    set({ reminder: EMPTY_REMINDER });
  },

  shouldShowBanner: () => {
    const { isAvailable, latestVersion, reminder } = get();
    return isAvailable && isReminderDue(latestVersion, reminder);
  },

  releaseUrl: () => {
    const { notes, latestVersion } = get();
    // Only trust a link from the notes if it points at this project's releases.
    const fromNotes = notes.match(/https:\/\/\S+/)?.[0]?.replace(/[.,)]+$/, "");
    if (fromNotes && fromNotes.startsWith(`${RELEASES_URL}/`)) return fromNotes;
    return latestVersion ? `${RELEASES_URL}/tag/v${encodeURIComponent(latestVersion)}` : RELEASES_URL;
  },

  installUpdate: async () => {
    const phase = get().install.phase;
    if (phase === "downloading" || phase === "installing" || phase === "restarting") return;
    set({ install: { ...IDLE_INSTALL, phase: "downloading" } });

    if (PREVIEW) {
      const total = 27_400_000;
      for (let done = 0; done <= total; done += total / 10) {
        set({ install: { phase: "downloading", downloadedBytes: done, totalBytes: total, error: null } });
        await new Promise((r) => setTimeout(r, 200));
      }
      set({ install: { ...IDLE_INSTALL, phase: "error", error: "Preview only: nothing was downloaded or installed." } });
      return;
    }

    if (import.meta.env.DEV) {
      set({
        install: {
          ...IDLE_INSTALL,
          phase: "error",
          error: "Updates install only in the released app, not in a dev build.",
        },
      });
      return;
    }

    try {
      const update = await check();
      if (!update?.available) {
        set({ isAvailable: false, install: IDLE_INSTALL });
        return;
      }
      let downloaded = 0;
      let total = 0;
      await update.downloadAndInstall((event) => {
        if (event.event === "Started") {
          total = event.data.contentLength ?? 0;
          set({ install: { phase: "downloading", downloadedBytes: 0, totalBytes: total, error: null } });
        } else if (event.event === "Progress") {
          downloaded += event.data.chunkLength;
          set({ install: { phase: "downloading", downloadedBytes: downloaded, totalBytes: total, error: null } });
        } else if (event.event === "Finished") {
          set({ install: { phase: "installing", downloadedBytes: downloaded, totalBytes: total, error: null } });
        }
      });
      set({ install: { phase: "restarting", downloadedBytes: downloaded, totalBytes: total, error: null } });
      await relaunch();
    } catch (e) {
      console.error("[updater] download/install failed:", e);
      set({ install: { ...IDLE_INSTALL, phase: "error", error: INSTALL_FAILED } });
    }
  },

  reloadReminder: () => set({ reminder: readReminder() }),
}));

let _intervalId: ReturnType<typeof setInterval> | null = null;

function onStorage(e: StorageEvent) {
  if (e.key === REMINDER_KEY) useUpdateStore.getState().reloadReminder();
}

/** Start checking (now and every 4 hours) in this window. Safe to call twice. */
export function startUpdatePolling() {
  if (_intervalId) return;
  const { checkForUpdate } = useUpdateStore.getState();
  checkForUpdate();
  _intervalId = setInterval(checkForUpdate, CHECK_INTERVAL_MS);
  window.addEventListener("storage", onStorage);
}

export function stopUpdatePolling() {
  if (_intervalId) {
    clearInterval(_intervalId);
    _intervalId = null;
  }
  window.removeEventListener("storage", onStorage);
}
