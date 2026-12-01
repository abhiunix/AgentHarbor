/**
 * Running Claude Code agents: details, stop one, stop all.
 * Shared by the tray popover (Claude card) and the Claude analytics page.
 *
 * The list comes from the backend's verified session list
 * (`commands/claude_agents.rs`). The UI only ever sends session ids back;
 * the backend re-checks every process right before stopping it.
 */
import { useCallback, useEffect, useId, useRef, useState } from "react";
import {
  getClaudeAgents,
  stopClaudeAgents,
  type ClaudeAgent,
  type StopAgentOutcome,
} from "../../lib/tauri";

const POLL_MS = 5000;
const TOAST_MS = 8000;

const KIND_LABEL: Record<ClaudeAgent["kind"], string> = {
  terminal: "Terminal",
  background: "Background",
  vscode: "VS Code",
  desktop: "Claude Desktop",
};

const STATUS: Record<ClaudeAgent["status"], { label: string; text: string; dot: string }> = {
  working: { label: "Working", text: "text-emerald-400", dot: "bg-emerald-400" },
  waiting: { label: "Waiting for you", text: "text-amber-400", dot: "bg-amber-400" },
  unknown: { label: "Running", text: "text-[#9394a1]", dot: "bg-[#9394a1]" },
};

function formatRunning(startMs: number, now: number): string {
  if (!startMs) return "Running";
  const mins = Math.max(0, Math.floor((now - startMs) / 60000));
  if (mins < 1) return "Just started";
  if (mins < 60) return `Running ${mins}m`;
  const hours = Math.floor(mins / 60);
  if (hours < 24) return `Running ${hours}h ${String(mins % 60).padStart(2, "0")}m`;
  return `Running ${Math.floor(hours / 24)}d ${hours % 24}h`;
}

/** POSIX single-quote a path so a folder name can never inject a command. */
function shellQuote(s: string): string {
  return `'${s.replace(/'/g, `'\\''`)}'`;
}

/** `claude --resume` must run inside the session's project folder. */
function resumeCommand(a: ClaudeAgent): string {
  const resume = `claude --resume ${a.session_id}`;
  return a.cwd ? `cd ${shellQuote(a.cwd)} && ${resume}` : resume;
}

function contextInfo(a: ClaudeAgent): { pct: number; bar: string } | null {
  if (a.context_tokens === null || !a.context_window) return null;
  const pct = Math.min(100, Math.round((a.context_tokens / a.context_window) * 100));
  const bar = pct >= 80 ? "bg-red-400" : pct >= 60 ? "bg-amber-400" : "bg-[#5b8af5]";
  return { pct, bar };
}

const Icon = {
  Folder: () => (
    <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinejoin="round" aria-hidden="true">
      <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
    </svg>
  ),
  Branch: () => (
    <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true">
      <circle cx="6" cy="5" r="2" />
      <circle cx="6" cy="19" r="2" />
      <circle cx="18" cy="7" r="2" />
      <path d="M6 7v10" />
      <path d="M18 9c0 4-4 5-12 8" />
    </svg>
  ),
  Clock: () => (
    <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true">
      <circle cx="12" cy="12" r="9" />
      <path d="M12 7v5l3 2" />
    </svg>
  ),
  Stop: () => (
    <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.6" aria-hidden="true">
      <rect x="6" y="6" width="12" height="12" rx="2" />
    </svg>
  ),
  Close: () => (
    <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.6" strokeLinecap="round" aria-hidden="true">
      <path d="M6 6l12 12M18 6L6 18" />
    </svg>
  ),
};

export function ActiveAgentsPanel({
  variant,
  onChanged,
}: {
  /** "tray": bottom sheet in the popover; "page": centred dialog. */
  variant: "tray" | "page";
  /** Called after any stop so the parent can refresh its counts. */
  onChanged?: () => void;
}) {
  const [agents, setAgents] = useState<ClaudeAgent[] | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [confirmId, setConfirmId] = useState<string | null>(null);
  const [sheetOpen, setSheetOpen] = useState(false);
  const [busy, setBusy] = useState<Record<string, true>>({});
  const [stopped, setStopped] = useState<Record<string, ClaudeAgent>>({});
  const [stillRunning, setStillRunning] = useState<Record<string, string>>({});
  const [toast, setToast] = useState<string | null>(null);
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [now, setNow] = useState(() => Date.now());
  const mounted = useRef(true);
  const titleId = useId();

  const load = useCallback(async () => {
    try {
      const list = await getClaudeAgents();
      if (!mounted.current) return;
      setAgents(list);
      setLoadError(null);
      // A session running again (for example resumed) is no longer "stopped".
      setStopped((prev) => {
        const live = new Set(list.map((a) => a.session_id));
        const next = { ...prev };
        Object.keys(next).forEach((id) => {
          if (live.has(id)) delete next[id];
        });
        return next;
      });
    } catch {
      if (mounted.current) {
        setLoadError("Could not read the running agents. Trying again in a few seconds.");
      }
    }
  }, []);

  useEffect(() => {
    mounted.current = true;
    load();
    const poll = setInterval(load, POLL_MS);
    const tick = setInterval(() => setNow(Date.now()), 30_000);
    return () => {
      mounted.current = false;
      clearInterval(poll);
      clearInterval(tick);
    };
  }, [load]);

  useEffect(() => {
    if (!toast) return;
    const t = setTimeout(() => setToast(null), TOAST_MS);
    return () => clearTimeout(t);
  }, [toast]);

  const live = (agents ?? []).filter((a) => !stopped[a.session_id]);
  const stoppable = live.filter((a) => a.can_stop && !busy[a.session_id]);
  const working = stoppable.filter((a) => a.status === "working");
  const waiting = stoppable.filter((a) => a.status !== "working");
  const stoppedList = Object.values(stopped);

  const summaryParts: string[] = [];
  const workingAll = live.filter((a) => a.status === "working").length;
  const waitingAll = live.length - workingAll;
  if (workingAll) summaryParts.push(`${workingAll} working`);
  if (waitingAll) summaryParts.push(`${waitingAll} waiting for you`);

  const stop = async (targets: ClaudeAgent[], force = false) => {
    if (targets.length === 0) return;
    const ids = targets.map((a) => a.session_id);
    setConfirmId(null);
    setSheetOpen(false);
    setBusy((prev) => ({ ...prev, ...Object.fromEntries(ids.map((id) => [id, true as const])) }));

    let results: StopAgentOutcome[] = [];
    try {
      results = await stopClaudeAgents(ids, force);
    } catch (e) {
      setToast(typeof e === "string" ? e : "Something went wrong. Please try again.");
    }

    const byId = new Map(results.map((r) => [r.session_id, r]));
    const newlyStopped: Record<string, ClaudeAgent> = {};
    const still: Record<string, string> = {};
    const problems: string[] = [];
    for (const a of targets) {
      const r = byId.get(a.session_id);
      if (!r) continue;
      if (r.result === "stopped" || r.result === "not_found") newlyStopped[a.session_id] = a;
      else if (r.result === "still_running") still[a.session_id] = r.message;
      else problems.push(r.message);
    }

    if (!mounted.current) return;
    setStopped((prev) => ({ ...prev, ...newlyStopped }));
    setStillRunning((prev) => {
      const next = { ...prev };
      ids.forEach((id) => delete next[id]);
      return { ...next, ...still };
    });
    setBusy((prev) => {
      const next = { ...prev };
      ids.forEach((id) => delete next[id]);
      return next;
    });

    const stoppedNow = Object.values(newlyStopped);
    if (stoppedNow.length === 1) {
      setToast(`Stopped "${stoppedNow[0].title}". Its conversation is saved.`);
    } else if (stoppedNow.length > 1) {
      setToast(`Stopped ${stoppedNow.length} agents. Their conversations are saved.`);
    } else if (problems.length > 0) {
      setToast(problems[0]);
    }

    await load();
    onChanged?.();
  };

  const copyResume = async (a: ClaudeAgent) => {
    try {
      await navigator.clipboard.writeText(resumeCommand(a));
      setCopiedId(a.session_id);
    } catch {
      setToast("Could not copy. Select the command and copy it yourself.");
    }
  };

  const plural = (n: number) => (n === 1 ? "" : "s");

  return (
    <section
      aria-label="Active Claude Code agents"
      className="rounded-lg border border-[#2a2b36] bg-[#12131a] p-2.5 flex flex-col gap-2"
    >
      {/* Header */}
      <div className="flex items-center gap-2">
        <div className="flex-1 min-w-0">
          <div className="text-[12px] font-semibold text-[#e8e9ed]">
            {live.length} active agent{plural(live.length)}
          </div>
          <div className="text-[10px] text-[#9394a1]">
            {agents === null
              ? "Looking for running agents..."
              : summaryParts.length
                ? summaryParts.join(" · ")
                : "Nothing running right now"}
          </div>
        </div>
        {stoppable.length > 0 && (
          <button
            type="button"
            onClick={() => {
              setConfirmId(null);
              setSheetOpen(true);
            }}
            className="inline-flex items-center gap-1.5 h-7 px-2.5 rounded-md border border-red-400/45 text-red-400 text-[11px] font-medium hover:bg-red-400/10 transition-colors"
          >
            <Icon.Stop />
            Stop all
          </button>
        )}
      </div>

      {loadError && <p className="text-[10px] text-amber-300">{loadError}</p>}

      {/* Live agents */}
      {live.map((a) => {
        const st = STATUS[a.status] ?? STATUS.unknown;
        const ctx = contextInfo(a);
        const isBusy = Boolean(busy[a.session_id]);
        const confirming = confirmId === a.session_id && !isBusy;
        const stillMsg = stillRunning[a.session_id];
        return (
          <div
            key={a.session_id}
            className="rounded-md border border-[#2a2b36] bg-[#1a1b23] p-2.5 flex flex-col gap-1.5"
          >
            <div className="flex items-center gap-2">
              <span className={`w-2 h-2 rounded-full shrink-0 ${st.dot}`} aria-hidden="true" />
              <span className="flex-1 min-w-0 truncate text-[12px] font-semibold text-[#e8e9ed]" title={a.title}>
                {a.title}
              </span>
              {a.cost_usd !== null && (
                <span className="font-mono text-[11px] text-emerald-400" title="Estimated from the tokens this session used">
                  ${a.cost_usd.toFixed(2)}
                </span>
              )}
            </div>

            <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-[10px] text-[#9394a1]">
              <span className="inline-flex items-center gap-1 min-w-0" title={a.cwd}>
                <Icon.Folder />
                <span className="truncate">{a.folder}</span>
              </span>
              {a.branch && (
                <span className="inline-flex items-center gap-1 min-w-0">
                  <Icon.Branch />
                  <span className="truncate">{a.branch}</span>
                </span>
              )}
              {a.model && <span>{a.model}</span>}
            </div>

            <div className="flex items-center gap-2 text-[10px] text-[#9394a1]">
              <span className="inline-flex items-center gap-1 whitespace-nowrap">
                <Icon.Clock />
                {formatRunning(a.started_at_ms, now)}
              </span>
              <span className="px-1.5 py-0.5 rounded bg-[#22232e] text-[#c7c8d1] whitespace-nowrap">
                {KIND_LABEL[a.kind] ?? "Terminal"}
              </span>
              <span className={`${st.text} whitespace-nowrap`}>{st.label}</span>
              <span className="flex-1" />
              {isBusy ? (
                <span className="text-[#9394a1] whitespace-nowrap">Stopping...</span>
              ) : (
                a.can_stop &&
                !confirming && (
                  <button
                    type="button"
                    onClick={() => setConfirmId(a.session_id)}
                    aria-label={`Stop ${a.title}`}
                    className="inline-flex items-center gap-1.5 h-6 px-2.5 rounded-md border border-[#333446] text-[#e8e9ed] text-[11px] hover:bg-[#22232e] transition-colors"
                  >
                    <Icon.Stop />
                    Stop
                  </button>
                )
              )}
            </div>

            {ctx && (
              <div
                className="flex items-center gap-2 text-[10px] text-[#9394a1]"
                title="Estimated from the size of the last reply. Claude Code's own status line shows the exact value."
              >
                <span className="whitespace-nowrap">Context used</span>
                <span className="flex-1 h-1 rounded bg-[#2a2b36] overflow-hidden">
                  <span className={`block h-full rounded ${ctx.bar}`} style={{ width: `${ctx.pct}%` }} />
                </span>
                <span className="font-mono">≈{ctx.pct}%</span>
              </div>
            )}

            {confirming && (
              <div
                role="group"
                aria-label="Confirm stop"
                className="rounded-md border border-red-400/35 bg-red-400/[0.08] p-2 flex flex-col gap-2"
              >
                <span className="text-[11px] leading-relaxed text-[#e8e9ed]">
                  {a.status === "working"
                    ? "Stop this session? It is working right now and will stop mid-task. The conversation is saved, so you can pick it up again later."
                    : "Stop this session? The conversation is saved, so you can pick it up again later."}
                </span>
                <div className="flex justify-end gap-2">
                  <button
                    type="button"
                    autoFocus
                    onClick={() => setConfirmId(null)}
                    className="h-7 px-3 rounded-md border border-[#333446] text-[#e8e9ed] text-[11px] hover:bg-[#22232e]"
                  >
                    Cancel
                  </button>
                  <button
                    type="button"
                    onClick={() => stop([a])}
                    className="h-7 px-3 rounded-md bg-red-400 text-[#0e0f13] text-[11px] font-semibold hover:bg-red-300"
                  >
                    Stop session
                  </button>
                </div>
              </div>
            )}

            {stillMsg && !isBusy && (
              <div className="rounded-md border border-amber-400/35 bg-amber-400/[0.08] p-2 flex items-center gap-2 text-[11px] text-[#e8e9ed]">
                <span className="flex-1">{stillMsg}</span>
                <button
                  type="button"
                  onClick={() => stop([a], true)}
                  className="h-7 px-3 rounded-md bg-amber-400 text-[#0e0f13] text-[11px] font-semibold hover:bg-amber-300 whitespace-nowrap"
                >
                  Force stop
                </button>
              </div>
            )}

            {!a.can_stop && (
              <span className="text-[10px] text-[#9394a1]">
                Stopping from AgentHarbor is not available on this system yet. Close it from its own window.
              </span>
            )}
          </div>
        );
      })}

      {/* Stopped agents (kept until the panel closes, for the resume command) */}
      {stoppedList.map((a) => (
        <div
          key={`stopped-${a.session_id}`}
          className="rounded-md border border-[#2a2b36] bg-[#1a1b23]/60 p-2.5 flex flex-col gap-1.5"
        >
          <div className="flex items-center gap-2">
            <span className="w-2 h-2 rounded-full shrink-0 bg-[#5f6070]" aria-hidden="true" />
            <span className="flex-1 min-w-0 truncate text-[12px] text-[#9394a1]" title={a.title}>
              {a.title}
            </span>
            <span className="text-[10px] text-[#9394a1]">Stopped</span>
          </div>
          <div className="flex flex-wrap items-center gap-2 text-[10px] text-[#9394a1]">
            <span>Pick it up again with</span>
            <code className="font-mono text-[10px] text-[#c7c8d1] bg-[#0e0f13] px-1.5 py-0.5 rounded" title={resumeCommand(a)}>
              claude --resume {a.session_id.slice(0, 8)}…
            </code>
            <button
              type="button"
              onClick={() => copyResume(a)}
              className="h-6 px-2 rounded-md border border-[#333446] text-[#e8e9ed] text-[10px] hover:bg-[#22232e]"
            >
              {copiedId === a.session_id ? "Copied" : "Copy"}
            </button>
          </div>
        </div>
      ))}

      {agents !== null && live.length === 0 && stoppedList.length === 0 && !loadError && (
        <p className="text-[11px] text-[#9394a1]">No Claude Code agents are running on this computer right now.</p>
      )}

      {toast && (
        <div role="status" className="flex items-center gap-2 rounded-md border border-[#333446] bg-[#22232e] px-2.5 py-1.5 text-[11px] text-[#e8e9ed]">
          <span className="flex-1">{toast}</span>
          <button
            type="button"
            aria-label="Dismiss"
            onClick={() => setToast(null)}
            className="w-6 h-6 inline-flex items-center justify-center rounded text-[#9394a1] hover:text-[#e8e9ed]"
          >
            <Icon.Close />
          </button>
        </div>
      )}

      {/* Stop all confirmation */}
      {sheetOpen && stoppable.length > 0 && (
        <div
          className={`fixed inset-0 z-50 bg-black/70 flex ${
            variant === "tray" ? "items-end" : "items-center justify-center p-4"
          }`}
          onClick={() => setSheetOpen(false)}
        >
          <div
            role="dialog"
            aria-modal="true"
            aria-labelledby={titleId}
            onClick={(e) => e.stopPropagation()}
            onKeyDown={(e) => {
              if (e.key === "Escape") setSheetOpen(false);
            }}
            className={`${
              variant === "tray" ? "w-full rounded-t-2xl" : "w-full max-w-md rounded-xl"
            } bg-[#16171f] border border-[#2a2b36] p-4 flex flex-col gap-3`}
          >
            <h2 id={titleId} className="text-sm font-semibold text-[#e8e9ed]">
              Stop all {stoppable.length} agent{plural(stoppable.length)}?
            </h2>
            <p className="text-[11px] leading-relaxed text-[#c7c8d1]">
              {working.length > 0 &&
                `${working.length === 1 ? "1 is" : `${working.length} are`} working right now and will stop mid-task. `}
              Every conversation is saved, so you can pick any of them up again later. If you are using one of
              these in a terminal right now, it will close too.
            </p>
            <div className="rounded-lg border border-[#2a2b36] bg-[#12131a] p-2.5 flex flex-col gap-1.5 max-h-40 overflow-y-auto">
              {stoppable.map((a) => {
                const st = STATUS[a.status] ?? STATUS.unknown;
                return (
                  <div key={`sheet-${a.session_id}`} className="flex items-center gap-2 text-[11px]">
                    <span className={`w-1.5 h-1.5 rounded-full shrink-0 ${st.dot}`} aria-hidden="true" />
                    <span className="flex-1 min-w-0 truncate text-[#e8e9ed]">{a.title}</span>
                    <span className={st.text}>{st.label}</span>
                  </div>
                );
              })}
            </div>
            <div className="flex flex-col gap-2">
              <button
                type="button"
                onClick={() => stop(stoppable)}
                className="h-10 rounded-lg bg-red-400 text-[#0e0f13] text-[12px] font-semibold hover:bg-red-300"
              >
                {stoppable.length === 1 ? "Stop the agent" : `Stop all ${stoppable.length} agents`}
              </button>
              {working.length > 0 && waiting.length > 0 && (
                <button
                  type="button"
                  onClick={() => stop(waiting)}
                  className="h-10 rounded-lg border border-[#333446] text-[#e8e9ed] text-[12px] hover:bg-[#22232e]"
                >
                  Stop only the waiting one{plural(waiting.length)} ({waiting.length})
                </button>
              )}
              <button
                type="button"
                autoFocus
                onClick={() => setSheetOpen(false)}
                className="h-10 rounded-lg text-[#9394a1] text-[12px] hover:text-[#e8e9ed]"
              >
                Cancel
              </button>
            </div>
          </div>
        </div>
      )}
    </section>
  );
}
