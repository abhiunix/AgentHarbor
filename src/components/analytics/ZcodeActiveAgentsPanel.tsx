import { useCallback, useEffect, useMemo, useState } from "react";
import {
  getZcodeAgents,
  stopAllZcodeAgents,
  stopZcodeAgents,
  type ZcodeAgent,
  type ZcodeStopOutcome,
} from "../../lib/zcode";

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function runningFor(startedAtMs: number): string {
  const elapsed = Math.max(0, Date.now() - startedAtMs);
  const minutes = Math.floor(elapsed / 60_000);
  if (minutes < 1) return "under 1m";
  if (minutes < 60) return `${minutes}m`;
  const hours = Math.floor(minutes / 60);
  const remainder = minutes % 60;
  if (hours < 24) return `${hours}h ${remainder}m`;
  return `${Math.floor(hours / 24)}d ${hours % 24}h`;
}

function outcomeMessage(outcomes: ZcodeStopOutcome[]): string {
  const stopped = outcomes.filter((item) => item.result === "stopped").length;
  const failed = outcomes.length - stopped;
  if (stopped > 0 && failed === 0) {
    return `Stopped ${stopped} Zcode ${stopped === 1 ? "agent" : "agents"}.`;
  }
  if (stopped > 0) return `Stopped ${stopped}. ${failed} could not be stopped.`;
  return outcomes[0]?.message ?? "No Zcode agent was stopped.";
}

export function ZcodeActiveAgentsPanel({
  variant = "page",
  onChanged,
}: {
  variant?: "page" | "tray";
  onChanged?: () => void;
}) {
  const [agents, setAgents] = useState<ZcodeAgent[]>([]);
  const [loading, setLoading] = useState(true);
  const [busyIds, setBusyIds] = useState<Set<string>>(new Set());
  const [stoppingAll, setStoppingAll] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const load = useCallback(async (quiet = false) => {
    if (!quiet) setLoading(true);
    try {
      setAgents(await getZcodeAgents());
      setError(null);
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      if (!quiet) setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
    const timer = window.setInterval(() => void load(true), 5_000);
    return () => window.clearInterval(timer);
  }, [load]);

  const stoppable = useMemo(() => agents.filter((agent) => agent.can_stop), [agents]);

  async function stopOne(agent: ZcodeAgent) {
    if (!agent.can_stop || busyIds.has(agent.session_id)) return;
    setBusyIds((current) => new Set(current).add(agent.session_id));
    setError(null);
    setNotice(null);
    try {
      const outcomes = await stopZcodeAgents([agent.session_id]);
      setNotice(outcomeMessage(outcomes));
      await load(true);
      onChanged?.();
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusyIds((current) => {
        const next = new Set(current);
        next.delete(agent.session_id);
        return next;
      });
    }
  }

  async function stopAll() {
    if (stoppingAll || stoppable.length === 0) return;
    if (!window.confirm(`Stop ${stoppable.length} verified Zcode agents?`)) return;
    setStoppingAll(true);
    setError(null);
    setNotice(null);
    try {
      const outcomes = await stopAllZcodeAgents();
      setNotice(outcomeMessage(outcomes));
      await load(true);
      onChanged?.();
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setStoppingAll(false);
    }
  }

  const compact = variant === "tray";

  return (
    <section
      className={`rounded-xl border border-[#30313d] bg-[#111218] ${compact ? "p-2.5" : "p-4"}`}
      aria-label="Zcode active agents"
      data-testid="zcode-active-agents"
    >
      <div className="flex items-start justify-between gap-3 mb-3">
        <div>
          <h2 className={`${compact ? "text-xs" : "text-sm"} font-semibold text-[#ececf1]`}>
            {agents.length} active {agents.length === 1 ? "agent" : "agents"}
          </h2>
          <p className="text-[11px] text-[#8d8e9a] mt-0.5">
            {stoppable.length} verified for safe process control
          </p>
        </div>
        {stoppable.length > 0 && (
          <button
            type="button"
            data-testid="zcode-stop-all"
            onClick={() => void stopAll()}
            disabled={stoppingAll}
            className="shrink-0 rounded-lg border border-red-400/50 px-3 py-1.5 text-xs font-medium text-red-300 hover:bg-red-500/10 disabled:opacity-50"
          >
            {stoppingAll ? "Stopping..." : "Stop all"}
          </button>
        )}
      </div>

      {error && (
        <div className="mb-3 rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-300">
          {error}
        </div>
      )}
      {notice && (
        <div className="mb-3 rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-300">
          {notice}
        </div>
      )}

      {loading ? (
        <div className="py-6 text-center text-xs text-[#8d8e9a]">Checking Zcode processes...</div>
      ) : agents.length === 0 ? (
        <div className="rounded-lg border border-dashed border-[#30313d] px-4 py-6 text-center">
          <p className="text-sm text-[#c9cad2]">No live Zcode agents found</p>
          <p className="text-xs text-[#7d7e89] mt-1">AgentHarbor checks Zcode's runtime ownership table and the operating system process tree.</p>
        </div>
      ) : (
        <div className="space-y-2">
          {agents.map((agent) => {
            const busy = busyIds.has(agent.session_id);
            return (
              <article key={`${agent.session_id}:${agent.pid}`} className="rounded-lg border border-[#30313d] bg-[#1a1b23] p-3">
                <div className="flex items-start gap-3">
                  <span
                    className="mt-1.5 h-2 w-2 shrink-0 rounded-full"
                    style={{ backgroundColor: agent.status === "working" ? "#65d6a4" : "#f4c34f" }}
                  />
                  <div className="min-w-0 flex-1">
                    <div className="flex items-start justify-between gap-3">
                      <div className="min-w-0">
                        <h3 className="truncate text-sm font-semibold text-[#ececf1]">{agent.title}</h3>
                        <p className="mt-1 truncate text-[11px] text-[#9495a1]">{agent.project_name} · {agent.model ?? "Unknown model"}</p>
                      </div>
                      {agent.can_stop && (
                        <button
                          type="button"
                          data-testid={`zcode-stop-${agent.pid}`}
                          onClick={() => void stopOne(agent)}
                          disabled={busy || stoppingAll}
                          className="shrink-0 rounded-lg border border-[#3a3b48] px-3 py-1.5 text-xs text-[#e2e3e9] hover:border-red-400/50 hover:text-red-300 disabled:opacity-50"
                        >
                          {busy ? "Stopping..." : "Stop"}
                        </button>
                      )}
                    </div>
                    <div className="mt-2 flex flex-wrap items-center gap-2 text-[11px] text-[#8d8e9a]">
                      <span>Running {runningFor(agent.started_at_ms)}</span>
                      <span className="rounded bg-[#252631] px-1.5 py-0.5">PID {agent.pid}</span>
                      <span style={{ color: agent.status === "working" ? "#65d6a4" : "#f4c34f" }}>
                        {agent.status === "working" ? "Working" : "Waiting for you"}
                      </span>
                    </div>
                    {!agent.can_stop && (
                      <p className="mt-2 text-[11px] leading-relaxed text-[#8d8e9a]">
                        Stop unavailable: {agent.stop_reason ?? "process ownership could not be verified"}
                      </p>
                    )}
                  </div>
                </div>
              </article>
            );
          })}
        </div>
      )}

      {!compact && (
        <p className="mt-3 text-[11px] leading-relaxed text-[#777884]">
          Stop is enabled only when Zcode's database session, live PID, executable, working directory, and Zcode parent process all agree.
          This protects unrelated terminal processes from being stopped.
        </p>
      )}
    </section>
  );
}
