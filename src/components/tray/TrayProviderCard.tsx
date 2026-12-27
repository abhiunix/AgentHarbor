import { useState } from "react";
import { getAdapterIconImg } from "../../lib/adapterPlugins";
import { emitTo } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { openUrl } from "@tauri-apps/plugin-opener";
import { LimitStateBanner, type LimitState } from "../analytics/LimitStateBanner";
import { ActiveAgentsToggle } from "./ActiveAgentsToggle";
import { CodexActivityBadge } from "./CodexActivityBadge";
import { ActiveAgentsPanel } from "../analytics/ActiveAgentsPanel";
import { ZcodeActiveAgentsPanel } from "../analytics/ZcodeActiveAgentsPanel";

// ── Types ────────────────────────────────────────────────────────────────────

export interface RateLimitWindow {
  provider_id: string;
  label: string;
  used_percent: number;
  remaining_percent: number;
  resets_at: string | null;
  resets_in_seconds: number | null;
  window_seconds: number | null;
}

export interface CreditUsage {
  provider_id: string;
  used: number;
  limit: number | null;
  remaining: number;
  currency: string;
  billing_cycle_end: string | null;
  plan_name: string | null;
}

export interface TrayProviderSummary {
  provider_id: string;
  provider_name: string;
  connected: boolean;
  connection_method: string;
  email: string | null;
  plan: string | null;
  rate_limits: RateLimitWindow[];
  credit_usage: CreditUsage | null;
  error: string | null;
  extra: Record<string, unknown>;
  fetched_at: string;
  limit_state?: LimitState | null;
}

// ── Helpers ──────────────────────────────────────────────────────────────────

const PROVIDER_ROUTES: Record<string, string> = {
  "claude-code": "/adapters/claude-code/analytics-v2",
  cursor: "/adapters/cursor/analytics-v2",
  codex: "/adapters/codex/analytics",
  zcode: "/adapters/zcode/analytics",
  gemini: "/adapters/gemini/analytics",
  kimi: "/adapters/kimi/analytics-v2",
  deepseek: "/adapters/deepseek/analytics-v2",
  opencode: "/adapters/opencode/analytics",
};

function barColor(percent: number): string {
  if (percent > 30) return "bg-green-500";
  if (percent > 10) return "bg-yellow-500";
  return "bg-red-500";
}

function isSessionWindow(label: string): boolean {
  const lower = label.toLowerCase();
  return lower.includes("session") || lower.includes("5h");
}

function resolveResetDate(rl: RateLimitWindow): Date | null {
  if (rl.resets_at) {
    const d = new Date(rl.resets_at);
    if (!isNaN(d.getTime())) return d;
  }

  if (rl.resets_in_seconds != null && rl.resets_in_seconds > 0) {
    return new Date(Date.now() + rl.resets_in_seconds * 1000);
  }

  if (rl.window_seconds != null && rl.window_seconds > 0) {
    return new Date(Date.now() + rl.window_seconds * 1000);
  }

  return null;
}

function formatAbsoluteResetDate(d: Date): string {
  const datePart = d.toLocaleDateString("en-US", {
    month: "short",
    day: "numeric",
  });
  const timePart = d
    .toLocaleTimeString("en-US", {
      hour: "numeric",
      minute: "2-digit",
      hour12: true,
    })
    .toLowerCase();
  return `${datePart} at ${timePart}`;
}

function formatResetLabel(rl: RateLimitWindow): string {
  const resetDate = resolveResetDate(rl);

  if (resetDate) {
    if (isSessionWindow(rl.label)) {
      const diffMs = resetDate.getTime() - Date.now();
      if (diffMs > 0 && diffMs < 24 * 3600 * 1000) {
        const h = Math.floor(diffMs / 3600000);
        const m = Math.floor((diffMs % 3600000) / 60000);
        return h > 0 ? `Resets in ${h}h ${m}m` : `Resets in ${m}m`;
      }
    }

    return `Resets ${formatAbsoluteResetDate(resetDate)}`;
  }

  // Final fallback to duration format when date resolution isn't possible.
  if (rl.resets_in_seconds != null && rl.resets_in_seconds > 0) {
    const s = rl.resets_in_seconds;
    if (s < 3600) return `Resets in ${Math.round(s / 60)}m`;
    const h = Math.floor(s / 3600);
    const m = Math.round((s % 3600) / 60);
    return `Resets in ${h}h ${m}m`;
  }
  return "";
}

function formatCurrency(amount: number, currency: string): string {
  const unit = currency.trim();
  if (unit === "USD") return `$${amount.toFixed(2)}`;
  if (unit.toLowerCase() === "credits") return `${amount.toFixed(2)} credits`;
  return unit ? `${unit} ${amount.toFixed(2)}` : amount.toFixed(2);
}

function formatTimeAgo(iso: string): string {
  const diff = Date.now() - new Date(iso).getTime();
  const sec = Math.floor(diff / 1000);
  if (sec < 60) return "just now";
  const min = Math.floor(sec / 60);
  if (min < 60) return `${min}m ago`;
  const hrs = Math.floor(min / 60);
  if (hrs < 24) return `${hrs}h ago`;
  return `${Math.floor(hrs / 24)}d ago`;
}

// ── Today Stats Row ─────────────────────────────────────────────────────────

function formatCost(n: number): string {
  if (n >= 1) return `$${n.toFixed(2)}`;
  if (n >= 0.01) return `$${n.toFixed(2)}`;
  if (n > 0) return `$${n.toFixed(4)}`;
  return "$0.00";
}

function TodayStats({ extra, providerId }: { extra: Record<string, unknown>; providerId: string }) {
  const todaySessions = extra.start_today_sessions as number | undefined;
  const todayTokens = extra.start_today_tokens as number | undefined;
  const todayMessages = extra.start_today_messages as number | undefined;
  const todayCost = extra.start_today_cost as number | undefined;
  const todayCommits = extra.start_today_commits as number | undefined;
  const todayAiLines = extra.start_today_ai_lines as number | undefined;

  const parts: string[] = [];

  if (providerId === "claude-code") {
    // Claude: calendar-day sessions, messages, cost
    if (todaySessions != null && todaySessions > 0)
      parts.push(`${todaySessions} session${todaySessions !== 1 ? "s" : ""}`);
    if (todayMessages != null && todayMessages > 0)
      parts.push(`${todayMessages} msg${todayMessages !== 1 ? "s" : ""}`);
    if (todayCost != null && todayCost > 0)
      parts.push(formatCost(todayCost));
  } else if (providerId === "cursor") {
    // Cursor: today commits, AI lines
    if (todayCommits != null && todayCommits > 0)
      parts.push(`${todayCommits} commit${todayCommits !== 1 ? "s" : ""}`);
    if (todayAiLines != null && todayAiLines > 0)
      parts.push(`${todayAiLines} AI lines`);
  } else if (providerId === "codex") {
    // Codex: today sessions, tokens, cost
    if (todaySessions != null && todaySessions > 0)
      parts.push(`${todaySessions} session${todaySessions !== 1 ? "s" : ""}`);
    if (todayTokens != null && todayTokens > 0) {
      const formatted = todayTokens >= 1_000_000
        ? `${(todayTokens / 1_000_000).toFixed(1)}M`
        : todayTokens >= 1_000
        ? `${(todayTokens / 1_000).toFixed(1)}K`
        : `${todayTokens}`;
      parts.push(`${formatted} tokens`);
    }
    if (todayCost != null && todayCost > 0)
      parts.push(formatCost(todayCost));
  } else {
    // Generic fallback
    if (todaySessions != null && todaySessions > 0)
      parts.push(`${todaySessions} session${todaySessions !== 1 ? "s" : ""}`);
    if (todayMessages != null && todayMessages > 0)
      parts.push(`${todayMessages} msg${todayMessages !== 1 ? "s" : ""}`);
    if (todayTokens != null && todayTokens > 0) {
      const formatted = todayTokens >= 1_000_000
        ? `${(todayTokens / 1_000_000).toFixed(1)}M`
        : todayTokens >= 1_000
        ? `${(todayTokens / 1_000).toFixed(1)}K`
        : `${todayTokens}`;
      parts.push(`${formatted} tokens`);
    }
  }

  if (parts.length === 0) return null;

  return (
    <div className="mt-2 pt-2 border-t border-[#2a2b36]">
      <div className="flex items-center justify-between text-[11px]">
        <span className="text-[#9394a1]">Today</span>
        <span className="text-[#e8e9ed]">{parts.join(" · ")}</span>
      </div>
    </div>
  );
}

function ZcodeCard({ provider }: { provider: TrayProviderSummary }) {
  const sessions = (provider.extra.total_sessions as number | undefined) ?? 0;
  const messages = (provider.extra.total_messages as number | undefined) ?? 0;
  const turns = (provider.extra.total_turns as number | undefined) ?? 0;
  const tokens = (provider.extra.total_tokens as number | undefined) ?? 0;
  const tools = (provider.extra.total_tool_calls as number | undefined) ?? 0;
  const projects = (provider.extra.total_projects as number | undefined) ?? 0;
  const todaySessions = (provider.extra.today_sessions as number | undefined) ?? 0;
  const todayTurns = (provider.extra.today_turns as number | undefined) ?? 0;
  const todayTokens = (provider.extra.today_tokens as number | undefined) ?? 0;
  const todayTools = (provider.extra.today_tool_calls as number | undefined) ?? 0;
  const quotaSource = provider.extra.quota_source as string | undefined;
  const quotaLiveError = provider.extra.quota_live_error as string | undefined;
  const quotaCacheStatus = provider.extra.quota_cache_status as string | undefined;
  const quotaCachedAt = provider.extra.quota_cached_at as string | undefined;
  const lastReportedPlanName = provider.extra.last_reported_plan_name as string | undefined;
  const lastReportedRateLimits = (provider.extra.last_reported_rate_limits as
    | RateLimitWindow[]
    | undefined) ?? [];
  const models = (provider.extra.models as Array<{
    model_id: string;
    provider_id: string;
    requests: number;
    tokens: number;
  }> | undefined) ?? [];
  const toolUsage = (provider.extra.tools as Array<{
    tool_name: string;
    calls: number;
    errors: number;
  }> | undefined) ?? [];
  const quotaDetails = (provider.extra.quota_details as Array<{
    label: string;
    total: number | null;
    remaining: number | null;
    used_percent: number | null;
  }> | undefined) ?? [];
  const lastReportedQuotaDetails = (provider.extra.last_reported_quota_details as Array<{
    label: string;
    total: number | null;
    remaining: number | null;
    used_percent: number | null;
  }> | undefined) ?? [];
  const showingLastReportedLimits =
    provider.rate_limits.length === 0 && lastReportedRateLimits.length > 0;
  const showingLocalCacheFallback =
    provider.rate_limits.length > 0 && quotaSource === "local_cache_fallback";
  const showingLiveLimits =
    provider.rate_limits.length > 0 && quotaSource === "live_api";
  const displayedRateLimits = showingLastReportedLimits
    ? lastReportedRateLimits
    : provider.rate_limits;
  const displayedQuotaDetails = showingLastReportedLimits
    ? lastReportedQuotaDetails
    : quotaDetails;
  const topModel = models[0];
  const topTool = toolUsage[0];
  const todayParts = [
    `${todaySessions.toLocaleString()} sessions`,
    `${todayTurns.toLocaleString()} turns`,
    `${formatTokenCount(todayTokens)} tokens`,
    `${todayTools.toLocaleString()} tools`,
  ];
  const allTimeParts = [
    `${sessions.toLocaleString()} sessions`,
    `${messages.toLocaleString()} messages`,
    `${formatTokenCount(tokens)} tokens`,
    `${projects.toLocaleString()} projects`,
  ];

  return (
    <div className="space-y-2.5">
      {displayedRateLimits.length > 0 ? (
        <>
          {showingLocalCacheFallback && (
            <div className="rounded-lg border border-amber-400/20 bg-amber-400/5 px-2.5 py-2 text-[10px] leading-relaxed text-amber-200/80">
              Live Zcode limits are temporarily unavailable. This is Zcode&apos;s latest local cache
              {quotaCachedAt ? ` from ${formatTimeAgo(quotaCachedAt)}` : ""}.
            </div>
          )}
          {showingLastReportedLimits && (
            <div className="rounded-lg border border-amber-400/20 bg-amber-400/5 px-2.5 py-2 text-[10px] leading-relaxed text-amber-200/80">
              {quotaCachedAt
                ? `Last reported ${formatTimeAgo(quotaCachedAt)}. `
                : "An older quota snapshot is shown. "}
              Usage may have increased since then. Open Zcode Settings &gt; Usage and press refresh for current limits.
            </div>
          )}
          <section aria-label={showingLastReportedLimits ? "Zcode last reported plan limits" : "Zcode plan limits"}>
            <div className="mb-1.5 flex items-center justify-between gap-2">
              <span className="text-[10px] uppercase tracking-wider text-[#9394a1]">
                {showingLastReportedLimits
                  ? "Last reported limits"
                  : showingLiveLimits
                    ? "Live plan limits"
                    : "Plan limits"}
              </span>
              <span className="min-w-0 truncate text-right text-[9px] text-[#6f7080]">
                {showingLastReportedLimits && lastReportedPlanName
                  ? `${lastReportedPlanName} · `
                  : ""}
                {quotaCachedAt ? `Updated ${formatTimeAgo(quotaCachedAt)}` : ""}
              </span>
            </div>
            <div className="space-y-2">
              {displayedRateLimits.map((limit) => {
                const detail = displayedQuotaDetails.find((item) => item.label === limit.label);
                return (
                  <div key={limit.label}>
                    <RateLimitBar rl={limit} />
                    {detail?.total != null && detail.remaining != null && (
                      <div className="-mt-1 text-right font-mono text-[9px] text-[#777884]">
                        {detail.remaining.toLocaleString()} of {detail.total.toLocaleString()} remaining
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          </section>
        </>
      ) : (
        <div className="rounded-lg border border-amber-400/20 bg-amber-400/5 px-2.5 py-2 text-[10px] leading-relaxed text-amber-200/80">
          {quotaLiveError
            ? `Live Zcode limits are unavailable: ${quotaLiveError}`
            : quotaCacheStatus === "stale" || quotaCacheStatus === "expired"
              ? "The last Zcode limit window has expired. Open Zcode once, then refresh AgentHarbor."
              : "No verified Zcode plan limits are available. Sign in to Zcode, then refresh AgentHarbor."}
        </div>
      )}

      <section className="overflow-hidden rounded-lg border border-[#2a2b36] bg-[#0e0f13]" aria-label="Zcode local usage">
        <div className="flex items-start justify-between gap-3 px-2.5 py-2">
          <div>
            <div className="text-[9px] uppercase tracking-wider text-[#9394a1]">Today</div>
            <div className="mt-0.5 text-[10px] text-[#c9cad2]">{todayParts.join(" · ")}</div>
          </div>
          <span className="shrink-0 font-mono text-xs font-semibold text-[#b9afff]">
            {formatTokenCount(todayTokens)}
          </span>
        </div>
        <div className="border-t border-[#24252e] px-2.5 py-2">
          <div className="flex items-center justify-between gap-3">
            <span className="text-[9px] uppercase tracking-wider text-[#9394a1]">All time</span>
            <span className="font-mono text-[10px] text-[#e8e9ed]">{turns.toLocaleString()} turns · {tools.toLocaleString()} tools</span>
          </div>
          <div className="mt-0.5 text-[10px] text-[#8d8e9a]">{allTimeParts.join(" · ")}</div>
        </div>
      </section>

      {(topModel || topTool) && (
        <section className="space-y-1 border-t border-[#2a2b36] pt-2" aria-label="Zcode usage leaders">
          {topModel && (
            <div className="flex items-center justify-between gap-3 text-[10px]">
              <span className="text-[#9394a1]">Top model</span>
              <span className="min-w-0 truncate text-right text-[#d8d2ff]">
                {topModel.model_id} · {formatTokenCount(topModel.tokens)} tokens
              </span>
            </div>
          )}
          {topTool && (
            <div className="flex items-center justify-between gap-3 text-[10px]">
              <span className="text-[#9394a1]">Top tool</span>
              <span className="min-w-0 truncate text-right text-[#d8d2ff]">
                {topTool.tool_name} · {topTool.calls.toLocaleString()} calls
              </span>
            </div>
          )}
        </section>
      )}

      <div className="flex items-start gap-1.5 border-t border-[#2a2b36] pt-2 text-[9px] leading-relaxed text-[#6f7080]">
        <span className="mt-1 h-1.5 w-1.5 shrink-0 rounded-full bg-[#8b7cff]" />
        <p>
          {showingLiveLimits
            ? "Verified live Zcode API limits plus local session data. Dollar cost is not inferred."
            : showingLocalCacheFallback
              ? "Verified local session data plus Zcode's latest local limit cache."
              : provider.rate_limits.length > 0
                ? "Verified Zcode plan limits plus local session data. Dollar cost is not inferred."
            : showingLastReportedLimits
              ? "Verified local session data plus an older Zcode plan snapshot. Last reported limits do not trigger alerts."
              : "Verified local session data. Dollar cost and unavailable plan limits are not inferred."}
        </p>
      </div>
    </div>
  );
}

// ── Rate Limit Bar ───────────────────────────────────────────────────────────

function RateLimitBar({ rl }: { rl: RateLimitWindow }) {
  const used = Math.max(0, Math.min(100, rl.used_percent));
  const remaining = Math.max(0, 100 - used);
  const resetLabel = formatResetLabel(rl);

  return (
    <div className="mb-2 last:mb-0">
      <div className="flex items-center justify-between text-[11px] mb-0.5">
        <span className="text-[#e8e9ed]">
          {rl.label}
          {resetLabel && (
            <span className="text-[9px] text-[#9394a1] ml-2">{resetLabel}</span>
          )}
        </span>
      </div>
      <div className="flex items-center gap-2">
        <div className="flex-1 h-1.5 rounded-full bg-[#0e0f13] overflow-hidden flex">
          <div
            className="h-full rounded-l-full transition-all duration-300 bg-red-500"
            style={{ width: `${used}%` }}
          />
          <div
            className="h-full rounded-r-full transition-all duration-300 bg-emerald-500"
            style={{ width: `${remaining}%` }}
          />
        </div>
        <span className="text-red-400 font-mono font-semibold text-[11px] whitespace-nowrap">
          {used.toFixed(0)}% Used
        </span>
      </div>
    </div>
  );
}

// ── Disconnected Card ────────────────────────────────────────────────────────

function DisconnectedCard({
  provider,
  onReconnect,
}: {
  provider: TrayProviderSummary;
  onReconnect?: () => void;
}) {
  const iconImg = getAdapterIconImg(provider.provider_id);

  const handleConnect = async () => {
    if (onReconnect) {
      onReconnect();
      return;
    }
    const route = PROVIDER_ROUTES[provider.provider_id];
    if (route) {
      try {
        await invoke("show_main_window");
      } catch { /* ignore */ }
      await emitTo("main", "navigate-to", route);
    }
    try {
      await getCurrentWindow().hide();
    } catch { /* ignore */ }
  };

  return (
    <div className="rounded-lg border border-[#2a2b36] bg-[#1a1b23]/60 p-3">
      <div className="flex items-center gap-2 mb-2">
        {iconImg ? (
          <img src={iconImg} alt="" className="w-5 h-5 rounded opacity-40" />
        ) : (
          <div className="w-5 h-5 rounded bg-[#2a2b36]" />
        )}
        <span className="text-[#9394a1] text-sm font-medium">
          {provider.provider_name}
        </span>
      </div>
      {provider.provider_id === "codex" && <div className="mb-2"><CodexActivityBadge /></div>}
      <p className="text-[#9394a1] text-xs mb-2">
        {provider.provider_id === "claude-code" || provider.provider_id === "claude-desktop"
          ? "Sign in to see your Claude usage. Already use Claude Code in the terminal? Send it any message and this connects on its own."
          : provider.provider_id === "cursor"
            ? (provider.error ?? "Not connected")
            : "Not connected"}
      </p>
      <button
        onClick={handleConnect}
        className="text-xs px-3 py-1 rounded bg-[#2a2b36] text-[#e8e9ed] hover:bg-[#333440] transition-colors"
      >
        Connect
      </button>
      {provider.provider_id === "cursor" && <CursorAttribution ex={provider.extra ?? {}} />}
    </div>
  );
}

// ── Claude Card ──────────────────────────────────────────────────────────────

function formatTokenCount(n: number): string {
  if (n >= 1_000_000_000) return `${(n / 1_000_000_000).toFixed(1)}B`;
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
  return `${n}`;
}

// Helper to extract a time-window's stats from extra using a prefix
function getWindowStats(ex: Record<string, unknown>, prefix: string) {
  return {
    sessions: ex[`${prefix}_sessions`] as number | undefined,
    messages: ex[`${prefix}_messages`] as number | undefined,
    tokens: ex[`${prefix}_tokens`] as number | undefined,
    cost: ex[`${prefix}_cost`] as number | undefined,
    inputTokens: ex[`${prefix}_input_tokens`] as number | undefined,
    outputTokens: ex[`${prefix}_output_tokens`] as number | undefined,
    cacheRead: ex[`${prefix}_cache_read`] as number | undefined,
    cacheWrite: ex[`${prefix}_cache_write`] as number | undefined,
    inputCost: ex[`${prefix}_input_cost`] as number | undefined,
    outputCost: ex[`${prefix}_output_cost`] as number | undefined,
    cacheReadCost: ex[`${prefix}_cache_read_cost`] as number | undefined,
    cacheWriteCost: ex[`${prefix}_cache_write_cost`] as number | undefined,
  };
}

// Build a window-stats object for a provider that only reports totals (no
// per-window input/output/cache split), e.g. Codex's all-time counters.
function totalsOnlyStats(
  sessions: number | undefined,
  tokens: number | undefined,
  cost: number | undefined
): ReturnType<typeof getWindowStats> {
  return {
    sessions,
    messages: undefined,
    tokens,
    cost,
    inputTokens: undefined,
    outputTokens: undefined,
    cacheRead: undefined,
    cacheWrite: undefined,
    inputCost: undefined,
    outputCost: undefined,
    cacheReadCost: undefined,
    cacheWriteCost: undefined,
  };
}

function TokenWindowRow({ label, stats }: {
  label: string;
  stats: ReturnType<typeof getWindowStats>;
}) {
  const hasData = (stats.tokens ?? 0) > 0 || (stats.sessions ?? 0) > 0;
  if (!hasData) return null;

  // Providers without a per-window input/output/cache split (e.g. Codex) never
  // populate these extra keys, so hide the split grid rather than show zeros.
  const hasSplit =
    stats.inputTokens !== undefined ||
    stats.outputTokens !== undefined ||
    stats.cacheRead !== undefined ||
    stats.cacheWrite !== undefined;

  return (
    <div className="bg-[#0e0f13] rounded px-2.5 py-2 mb-1.5 last:mb-0">
      <div className="flex items-center justify-between mb-1">
        <span className="text-[10px] text-[#9394a1] font-medium uppercase tracking-wider">{label}</span>
        <span className="text-emerald-400 font-mono text-[11px] font-semibold">
          {formatCost(stats.cost ?? 0)}
        </span>
      </div>
      {hasSplit && (
        <div className="grid grid-cols-4 gap-1 text-[9px] mb-1">
          <div>
            <div className="text-[#9394a1]">Input</div>
            <div className="text-[#e8e9ed] font-mono">{formatCost(stats.inputCost ?? 0)}</div>
            <div className="text-[#9394a1] font-mono">{formatTokenCount(stats.inputTokens ?? 0)}</div>
          </div>
          <div>
            <div className="text-[#9394a1]">Output</div>
            <div className="text-[#e8e9ed] font-mono">{formatCost(stats.outputCost ?? 0)}</div>
            <div className="text-[#9394a1] font-mono">{formatTokenCount(stats.outputTokens ?? 0)}</div>
          </div>
          <div>
            <div className="text-[#9394a1]">Cache R</div>
            <div className="text-emerald-400 font-mono">{formatCost(stats.cacheReadCost ?? 0)}</div>
            <div className="text-[#9394a1] font-mono">{formatTokenCount(stats.cacheRead ?? 0)}</div>
          </div>
          <div>
            <div className="text-[#9394a1]">Cache W</div>
            <div className="text-amber-400 font-mono">{formatCost(stats.cacheWriteCost ?? 0)}</div>
            <div className="text-[#9394a1] font-mono">{formatTokenCount(stats.cacheWrite ?? 0)}</div>
          </div>
        </div>
      )}
      <div className="flex gap-3 text-[9px] text-[#9394a1]">
        <span>{stats.sessions ?? 0} sessions</span>
        {stats.messages !== undefined && <span>{stats.messages} msgs</span>}
        <span>{formatTokenCount(stats.tokens ?? 0)} total</span>
      </div>
    </div>
  );
}

function EnterpriseSpendBar({
  used,
  limit,
  currency,
}: {
  used: number;
  limit: number | null;
  currency: string;
}) {
  const cur = currency || "USD";
  const hasCap = limit != null && limit > 0;
  const pct = hasCap ? Math.min(100, Math.max(0, (used / (limit as number)) * 100)) : 0;
  // Render small percentages with one decimal so they don't all collapse to "0%"
  // (e.g. $10 of $3000 = 0.33%, not 0%).
  const pctLabel = pct >= 10 ? `${pct.toFixed(0)}%` : `${pct.toFixed(1)}%`;

  return (
    <div className="mb-2">
      <div className="flex items-center justify-between text-[11px] mb-0.5">
        <span className="text-[#e8e9ed]">
          Monthly spend
          <span className="text-[9px] text-[#9394a1] ml-2">Enterprise · usage-based</span>
        </span>
        <span className="text-[#e8e9ed] font-mono">
          {formatCurrency(used, cur)}
          {hasCap ? (
            <>
              <span className="text-[#9394a1]"> / {formatCurrency(limit as number, cur)}</span>
              <span className="text-[#9394a1] ml-1.5">· {pctLabel}</span>
            </>
          ) : (
            <span className="text-[#9394a1]"> · no cap</span>
          )}
        </span>
      </div>
      {hasCap ? (
        <div className="h-1.5 rounded-full bg-[#0e0f13] overflow-hidden">
          <div
            className={`h-full rounded-full transition-all duration-300 ${barColor(100 - pct)}`}
            style={{ width: `${pct}%` }}
          />
        </div>
      ) : (
        <div className="h-1.5 rounded-full bg-purple-500/40 overflow-hidden">
          <div className="h-full rounded-full bg-purple-500/80 w-full" />
        </div>
      )}
    </div>
  );
}

function ClaudeCard({ provider }: { provider: TrayProviderSummary }) {
  const ex = provider.extra;
  const statsToday = getWindowStats(ex, "start_today");
  const statsWeek = getWindowStats(ex, "this_week");
  const statsAll = getWindowStats(ex, "all_time");

  const hasAnyData = (statsToday.tokens ?? 0) > 0 || (statsWeek.tokens ?? 0) > 0 || (statsAll.tokens ?? 0) > 0;
  const isEnterprise = (ex.is_enterprise as boolean | undefined) === true;
  const cu = provider.credit_usage;

  return (
    <div>
      {/* Enterprise plans have no 5h/7d windows, so show $-spend instead. */}
      {isEnterprise && cu && (
        <EnterpriseSpendBar
          used={cu.used}
          limit={cu.limit}
          currency={cu.currency}
        />
      )}

      {/* Pro/Max session + weekly bars */}
      {!isEnterprise && provider.rate_limits.map((rl, i) => (
        <RateLimitBar key={i} rl={rl} />
      ))}

      {/* Pro/Max overage meter (only when extra_usage explicitly enabled) */}
      {!isEnterprise && cu && (
        <div className="mt-2 pt-2 border-t border-[#2a2b36]">
          <div className="flex items-center justify-between text-[11px]">
            <span className="text-[#9394a1]">Credits</span>
            <span className="text-[#e8e9ed] font-mono">
              {formatCurrency(cu.used, cu.currency)}
              {cu.limit != null && (
                <span className="text-[#9394a1]">
                  {" "}/ {formatCurrency(cu.limit, cu.currency)}
                </span>
              )}
            </span>
          </div>
        </div>
      )}

      {/* Row-based usage breakdown: Today (IST), This Week, All Time */}
      {hasAnyData && (
        <div className="mt-2 pt-2 border-t border-[#2a2b36]">
          <TokenWindowRow label="Today" stats={statsToday} />
          <TokenWindowRow label="This Week" stats={statsWeek} />
          <TokenWindowRow label="All Time" stats={statsAll} />
        </div>
      )}

      {!hasAnyData && <TodayStats extra={provider.extra} providerId={provider.provider_id} />}
    </div>
  );
}

// ── Cursor Card ──────────────────────────────────────────────────────────────

/** All-time AI vs human lines from Cursor's local tracking DB. Needs no login,
 *  so it also renders on the disconnected Cursor card. */
function CursorAttribution({ ex }: { ex: Record<string, unknown> }) {
  const totalCommits = ex.ai_total_commits as number | undefined;
  const aiLines = ex.ai_total_ai_lines as number | undefined;
  const humanLines = ex.ai_total_human_lines as number | undefined;
  if (!totalCommits && !aiLines) return null;
  const total = (aiLines ?? 0) + (humanLines ?? 0);
  const aiPct = total > 0 ? ((aiLines ?? 0) / total) * 100 : 0;
  return (
    <div className="mt-2 pt-2 border-t border-[#2a2b36]">
      <div className="text-[10px] text-[#9394a1] uppercase tracking-wider mb-1.5">AI Code Attribution</div>
      <div className="grid grid-cols-4 gap-1">
        <div className="bg-[#0e0f13] rounded p-1.5">
          <div className="text-[8px] text-[#9394a1] uppercase">Commits</div>
          <div className="text-[11px] text-[#e8e9ed] font-mono">{(totalCommits ?? 0).toLocaleString()}</div>
        </div>
        <div className="bg-[#0e0f13] rounded p-1.5">
          <div className="text-[8px] text-[#9394a1] uppercase">AI %</div>
          <div className="text-[11px] text-purple-400 font-mono">{aiPct.toFixed(1)}%</div>
        </div>
        <div className="bg-[#0e0f13] rounded p-1.5">
          <div className="text-[8px] text-[#9394a1] uppercase">AI Lines</div>
          <div className="text-[11px] text-purple-400 font-mono">{formatTokenCount(aiLines ?? 0)}</div>
        </div>
        <div className="bg-[#0e0f13] rounded p-1.5">
          <div className="text-[8px] text-[#9394a1] uppercase">Human</div>
          <div className="text-[11px] text-[#e8e9ed] font-mono">{formatTokenCount(humanLines ?? 0)}</div>
        </div>
      </div>
    </div>
  );
}

function CursorCard({ provider }: { provider: TrayProviderSummary }) {
  const cu = provider.credit_usage;
  const ex = provider.extra;
  const onDemand = (ex.on_demand_used_usd as number) ?? 0;
  const included = ex.plan_included_usd as number | undefined;
  const bonus = ex.plan_bonus_usd as number | undefined;
  const totalBudget = ex.plan_total_budget_usd as number | undefined;
  const billingStart = ex.billing_cycle_start as string | undefined;
  const teamOdEnabled = ex.team_od_enabled as boolean | undefined;
  const teamOdUsed = ex.team_od_used_usd as number | undefined;
  const teamOdLimit = ex.team_od_limit_usd as number | undefined;
  const teamHardLimit = ex.team_hard_limit_usd as number | undefined;
  const teamHardLimitDynamic = ex.team_hard_limit_dynamic as boolean | undefined;

  const includedVal = included ?? 0;
  const bonusVal = bonus ?? 0;
  const onDemandVal = onDemand ?? 0;
  const totalSpent = includedVal + bonusVal + onDemandVal;

  return (
    <div>
      {cu && (
        <>
          {/* Usage breakdown bar */}
          <div className="mb-1.5">
            <div className="flex items-center justify-between text-[11px] mb-0.5">
              <span className="text-[#9394a1]">Usage Breakdown</span>
              <span className="text-[#e8e9ed] font-mono">
                {formatCurrency(totalSpent > 0 ? totalSpent : (totalBudget ?? cu.used), cu.currency)} <span className="text-[#9394a1]">total spent</span>
              </span>
            </div>
            {totalSpent > 0 && (
              <div className="h-1.5 rounded-full bg-[#2a2b36] overflow-hidden flex">
                {includedVal > 0 && (
                  <div
                    className="h-full bg-blue-500 transition-all duration-300"
                    style={{ width: `${(includedVal / totalSpent) * 100}%` }}
                  />
                )}
                {bonusVal > 0 && (
                  <div
                    className="h-full bg-amber-500 transition-all duration-300"
                    style={{ width: `${(bonusVal / totalSpent) * 100}%` }}
                  />
                )}
                {onDemandVal > 0 && (
                  <div
                    className="h-full bg-orange-500 transition-all duration-300"
                    style={{ width: `${(onDemandVal / totalSpent) * 100}%` }}
                  />
                )}
              </div>
            )}
            {(included != null || bonus != null || onDemandVal > 0) && (
              <div className="flex flex-wrap gap-x-3 gap-y-0.5 mt-0.5 text-[9px]">
                {included != null && (
                  <span className="flex items-center gap-1">
                    <span className="inline-block w-1.5 h-1.5 rounded-full bg-blue-500" />
                    <span className="text-[#9394a1]">{formatCurrency(includedVal, "USD")} included</span>
                  </span>
                )}
                {bonus != null && bonusVal > 0 && (
                  <span className="flex items-center gap-1">
                    <span className="inline-block w-1.5 h-1.5 rounded-full bg-amber-500" />
                    <span className="text-[#9394a1]">{formatCurrency(bonusVal, "USD")} bonus</span>
                  </span>
                )}
                {onDemandVal > 0 && (
                  <span className="flex items-center gap-1">
                    <span className="inline-block w-1.5 h-1.5 rounded-full bg-orange-500" />
                    <span className="text-[#9394a1]">{formatCurrency(onDemandVal, "USD")} on-demand</span>
                  </span>
                )}
              </div>
            )}
            {(billingStart || cu.billing_cycle_end) && (
              <div className="flex items-center justify-between mt-0.5">
                <span className="text-[9px] text-[#9394a1]">
                  Billing cycle: {billingStart ? new Date(billingStart).toLocaleDateString() : "?"} – {cu.billing_cycle_end ? new Date(cu.billing_cycle_end).toLocaleDateString() : "?"}
                </span>
                <button
                  onClick={() => openUrl("https://cursor.com/dashboard/usage")}
                  className="text-[9px] text-blue-400 hover:text-blue-300 hover:underline"
                  title="Open cursor.com/dashboard/usage"
                >
                  View on Cursor ↗
                </button>
              </div>
            )}
            {!billingStart && !cu.billing_cycle_end && (
              <div className="flex justify-end mt-0.5">
                <button
                  onClick={() => openUrl("https://cursor.com/dashboard/usage")}
                  className="text-[9px] text-blue-400 hover:text-blue-300 hover:underline"
                  title="Open cursor.com/dashboard/usage"
                >
                  View on Cursor ↗
                </button>
              </div>
            )}
          </div>

          {/* Stat cards row */}
          <div className="grid grid-cols-3 gap-1 mb-1.5">
            {included != null && (
              <div className="bg-[#0e0f13] rounded p-1.5">
                <div className="text-[8px] text-[#9394a1] uppercase">Included</div>
                <div className="text-[11px] text-blue-400 font-mono">{formatCurrency(included, "USD")}</div>
                <div className="text-[8px] text-[#9394a1]">Plan allowance</div>
              </div>
            )}
            {bonus != null && (
              <div className="bg-[#0e0f13] rounded p-1.5">
                <div className="text-[8px] text-[#9394a1] uppercase">Bonus</div>
                <div className="text-[11px] text-amber-400 font-mono">{formatCurrency(bonus, "USD")}</div>
                <div className="text-[8px] text-[#9394a1]">Extra credits</div>
              </div>
            )}
            {totalBudget != null && (
              <div className="bg-[#0e0f13] rounded p-1.5">
                <div className="text-[8px] text-[#9394a1] uppercase">Your Usage</div>
                <div className="text-[11px] text-emerald-400 font-mono">{formatCurrency(totalBudget, "USD")}</div>
                <div className="text-[8px] text-[#9394a1]">Included + Bonus</div>
              </div>
            )}
          </div>

          {/* Individual on-demand */}
          {onDemand > 0 && (
            <div className="flex items-center justify-between text-[11px] text-[#9394a1] mb-1">
              <span>Individual On-demand</span>
              <span className="text-[#e8e9ed] font-mono">{formatCurrency(onDemand, cu.currency)}</span>
            </div>
          )}
        </>
      )}

      {/* Team On-Demand section */}
      {teamOdEnabled && (
        <div className="mt-2 pt-2 border-t border-[#2a2b36]">
          <div className="flex items-center justify-between text-[11px] mb-1">
            <span className="text-[#9394a1] flex items-center gap-1.5">
              Team On-Demand
              <span className="text-[8px] px-1 py-0.5 rounded bg-emerald-500/20 text-emerald-400 uppercase">Enabled</span>
            </span>
            <span className="text-[#e8e9ed] font-mono">
              {formatCurrency(teamOdUsed ?? 0, "USD")}
              {teamOdLimit != null && (
                <>
                  <span className="text-[#9394a1]"> / {formatCurrency(teamOdLimit, "USD")}</span>
                  {teamOdLimit > 0 && (
                    <span className="text-[#9394a1] ml-1.5">
                      ·{" "}
                      {(() => {
                        const p = ((teamOdUsed ?? 0) / teamOdLimit) * 100;
                        return p >= 10 ? `${p.toFixed(0)}%` : `${p.toFixed(1)}%`;
                      })()}
                    </span>
                  )}
                </>
              )}
            </span>
          </div>
          {teamOdLimit != null && teamOdLimit > 0 && (
            <div className="h-1.5 rounded-full bg-[#2a2b36] overflow-hidden mb-0.5">
              <div
                className={`h-full rounded-full transition-all duration-300 ${barColor(((teamOdLimit - (teamOdUsed ?? 0)) / teamOdLimit) * 100)}`}
                style={{ width: `${Math.min(100, ((teamOdUsed ?? 0) / teamOdLimit) * 100)}%` }}
              />
            </div>
          )}
          {teamHardLimit != null && (
            <div className="text-[9px] text-[#9394a1]">
              Hard limit: {formatCurrency(teamHardLimit, "USD")}
              {teamHardLimitDynamic && <span className="ml-1 text-[8px] px-1 py-0.5 rounded bg-yellow-500/20 text-yellow-400 uppercase">Dynamic</span>}
            </div>
          )}
        </div>
      )}

      <CursorAttribution ex={ex} />

      {provider.rate_limits.length > 0 && (
        <div className="mt-2 pt-2 border-t border-[#2a2b36]">
          {provider.rate_limits.slice(0, 3).map((rl, i) => (
            <RateLimitBar key={i} rl={rl} />
          ))}
        </div>
      )}
    </div>
  );
}

// ── Codex Card ───────────────────────────────────────────────────────────────

function CodexCard({ provider }: { provider: TrayProviderSummary }) {
  const unlimitedCredits = provider.extra.unlimited_credits as boolean | undefined;
  const ex = provider.extra;
  const totalSessions = ex.total_sessions as number | undefined;
  const totalTokens = ex.total_tokens_used as number | undefined;
  const totalCost = ex.estimated_total_cost as number | undefined;
  const tokensByModel = ex.tokens_by_model as Record<string, number> | undefined;
  const projectCount = ex.sessions_by_project ? Object.keys(ex.sessions_by_project as Record<string, unknown>).length : 0;
  const modelCount = tokensByModel ? Object.keys(tokensByModel).length : 0;

  const statsToday = getWindowStats(ex, "start_today");
  const statsWeek = getWindowStats(ex, "this_week");
  const statsAllTime = totalsOnlyStats(totalSessions, totalTokens, totalCost);
  const hasAnyWindowData =
    (statsToday.sessions ?? 0) > 0 ||
    (statsWeek.sessions ?? 0) > 0 ||
    (statsAllTime.sessions ?? 0) > 0;

  return (
    <div>
      {/* Rate limits */}
      {provider.rate_limits.map((rl, i) => (
        <RateLimitBar key={i} rl={rl} />
      ))}

      {/* Optional additional credits */}
      {provider.credit_usage && (
        <div className={`${provider.rate_limits.length > 0 ? "mt-2 pt-2 border-t border-[#2a2b36]" : ""}`}>
          <div className="flex items-center justify-between text-[11px]">
            <span className="text-[#9394a1]">Additional credits</span>
            {unlimitedCredits ? (
              <span className="text-xs px-1.5 py-0.5 rounded bg-green-500/20 text-green-400 font-medium">
                Unlimited
              </span>
            ) : (
              <span className="text-[#e8e9ed] font-mono">
                {formatCurrency(provider.credit_usage.remaining, provider.credit_usage.currency)} remaining
              </span>
            )}
          </div>
        </div>
      )}

      {/* Session stats (all time) */}
      {(totalSessions != null || totalTokens != null) && (
        <div className="mt-2 pt-2 border-t border-[#2a2b36]">
          <div className="text-[10px] text-[#9394a1] uppercase tracking-wider mb-1.5">Session Stats</div>
          <div className="grid grid-cols-4 gap-1 mb-1.5">
            <div className="bg-[#0e0f13] rounded p-1.5">
              <div className="text-[8px] text-[#9394a1] uppercase">Sessions</div>
              <div className="text-[11px] text-[#e8e9ed] font-mono">{(totalSessions ?? 0).toLocaleString()}</div>
              <div className="text-[8px] text-[#9394a1]">All time</div>
            </div>
            <div className="bg-[#0e0f13] rounded p-1.5">
              <div className="text-[8px] text-[#9394a1] uppercase">Tokens</div>
              <div className="text-[11px] text-[#e8e9ed] font-mono">{formatTokenCount(totalTokens ?? 0)}</div>
            </div>
            <div className="bg-[#0e0f13] rounded p-1.5">
              <div className="text-[8px] text-[#9394a1] uppercase">Models</div>
              <div className="text-[11px] text-[#e8e9ed] font-mono">{modelCount}</div>
            </div>
            <div className="bg-[#0e0f13] rounded p-1.5">
              <div className="text-[8px] text-[#9394a1] uppercase">Projects</div>
              <div className="text-[11px] text-[#e8e9ed] font-mono">{projectCount}</div>
            </div>
          </div>
        </div>
      )}

      {/* Time windows: Today / This Week / All Time */}
      {hasAnyWindowData && (
        <div className="mt-2 pt-2 border-t border-[#2a2b36]">
          <TokenWindowRow label="Today" stats={statsToday} />
          <TokenWindowRow label="This Week" stats={statsWeek} />
          <TokenWindowRow label="All Time" stats={statsAllTime} />
          {(() => {
            // Disclose usage excluded from the cost figures, so the tray does
            // not silently understate what the plan actually covered.
            const unpriced = (ex.unpriced_models as string[] | undefined) ?? [];
            const approx = (ex.approximate_sessions as number | undefined) ?? 0;
            if (unpriced.length === 0 && approx === 0) return null;
            const parts: string[] = [];
            if (unpriced.length > 0) parts.push(`${unpriced.length} model${unpriced.length !== 1 ? "s" : ""} unpriced`);
            if (approx > 0) parts.push(`${approx} approximate`);
            return (
              <div className="text-[9px] text-text-muted mt-1">{parts.join(" · ")}</div>
            );
          })()}
        </div>
      )}
    </div>
  );
}

// ── Gemini Card ──────────────────────────────────────────────────────────

function GeminiCard({ provider }: { provider: TrayProviderSummary }) {
  const ex = provider.extra;
  const totalSessions = ex.gemini_total_sessions as number | undefined;
  const totalMessages = ex.gemini_total_messages as number | undefined;
  const upgradeUri = ex.upgrade_uri as string | undefined;
  const tokenTotals = ex.gemini_token_totals as
    | { input?: number; output?: number; cached?: number; thoughts?: number }
    | undefined;
  const weekSessions = ex.this_week_sessions as number | undefined;
  const weekMessages = ex.this_week_messages as number | undefined;
  const weekTokens = ex.this_week_tokens as number | undefined;

  return (
    <div>
      {/* Rate limits (Pro / Flash / Flash Lite) */}
      {provider.rate_limits.length > 0 && (
        <div className="mb-2">
          {provider.rate_limits.map((rl, i) => (
            <RateLimitBar key={i} rl={rl} />
          ))}
        </div>
      )}

      {/* Session stats */}
      {(totalSessions != null || totalMessages != null) && (
        <div className={`${provider.rate_limits.length > 0 ? "mt-2 pt-2 border-t border-[#2a2b36]" : ""}`}>
          <div className="text-[10px] text-[#9394a1] uppercase tracking-wider mb-1.5">Session Stats</div>
          <div className="grid grid-cols-2 gap-1">
            <div className="bg-[#0e0f13] rounded p-1.5">
              <div className="text-[8px] text-[#9394a1] uppercase">Sessions</div>
              <div className="text-[11px] text-[#e8e9ed] font-mono">{(totalSessions ?? 0).toLocaleString()}</div>
              <div className="text-[8px] text-[#9394a1]">All time</div>
            </div>
            <div className="bg-[#0e0f13] rounded p-1.5">
              <div className="text-[8px] text-[#9394a1] uppercase">Messages</div>
              <div className="text-[11px] text-[#e8e9ed] font-mono">{(totalMessages ?? 0).toLocaleString()}</div>
              <div className="text-[8px] text-[#9394a1]">All time</div>
            </div>
          </div>
        </div>
      )}

      {/* Upgrade link */}
      {upgradeUri && (
        <div className="mt-2 pt-2 border-t border-[#2a2b36]">
          <div className="text-[10px] text-[#9394a1]">
            Need higher limits?{" "}
            <a
              href={upgradeUri}
              target="_blank"
              rel="noopener noreferrer"
              className="text-[#4285f4] hover:underline"
            >
              Upgrade your plan
            </a>
          </div>
        </div>
      )}

      {/* Token totals from auto-recorded sessions */}
      {tokenTotals && (
        <div className="mt-2 pt-2 border-t border-[#2a2b36]">
          <div className="text-[10px] text-[#9394a1] uppercase tracking-wider mb-1.5">Tokens</div>
          <div className="grid grid-cols-4 gap-1">
            {([
              ["Input", tokenTotals.input],
              ["Output", tokenTotals.output],
              ["Cached", tokenTotals.cached],
              ["Thoughts", tokenTotals.thoughts],
            ] as const).map(([label, v]) => (
              <div key={label} className="bg-[#0e0f13] rounded p-1.5">
                <div className="text-[8px] text-[#9394a1] uppercase">{label}</div>
                <div className="text-[11px] text-[#e8e9ed] font-mono">{formatTokenCount(v ?? 0)}</div>
              </div>
            ))}
          </div>
        </div>
      )}

      <TodayStats extra={provider.extra} providerId={provider.provider_id} />

      {/* This week (auto-recorded chats) */}
      {((weekSessions ?? 0) > 0 || (weekTokens ?? 0) > 0) && (
        <div className="mt-2 pt-2 border-t border-[#2a2b36]">
          <div className="flex items-center justify-between text-[11px]">
            <span className="text-[#9394a1]">This Week</span>
            <span className="text-[#e8e9ed]">
              {[
                weekSessions ? `${weekSessions} session${weekSessions !== 1 ? "s" : ""}` : null,
                weekMessages ? `${weekMessages} msg${weekMessages !== 1 ? "s" : ""}` : null,
                weekTokens ? `${formatTokenCount(weekTokens)} tokens` : null,
              ]
                .filter(Boolean)
                .join(" · ")}
            </span>
          </div>
        </div>
      )}
    </div>
  );
}

// ── Kimi Card ────────────────────────────────────────────────────────────────

function KimiCard({ provider }: { provider: TrayProviderSummary }) {
  const ex = provider.extra;
  const cu = provider.credit_usage;
  const voucher = ex.voucher_balance as number | undefined;
  const cash = ex.cash_balance as number | undefined;
  const totalSessions = ex.total_sessions as number | undefined;
  const totalMessages = ex.total_messages as number | undefined;
  const totalTurns = ex.total_turns as number | undefined;
  const activeNow = ex.active_now as number | undefined;
  const currentStreak = ex.current_streak as number | undefined;
  const hasUsageSnapshot = totalSessions != null || totalMessages != null || totalTurns != null;

  const available = cu?.remaining ?? 0;
  const balanceColor =
    cu?.currency === "USD" && available < 1
      ? "text-red-400"
      : cu?.currency === "USD" && available < 5
        ? "text-amber-400"
        : "text-emerald-400";

  return (
    <div>
      {/* Moonshot balance: the thing that runs out and needs timely attention */}
      {cu && (
        <div>
          <div className="text-[10px] text-[#9394a1] uppercase tracking-wider mb-1.5">
            Available Balance
          </div>
          <div className="bg-[#0e0f13] rounded px-2.5 py-2">
            <div className="flex items-center justify-between">
              <span className="text-[11px] text-[#9394a1]">{cu.currency}</span>
              <span className={`font-mono text-[13px] font-semibold ${balanceColor}`}>
                {formatCurrency(available, cu.currency)}
              </span>
            </div>
            {(voucher != null || cash != null) && (
              <div className="flex gap-3 text-[9px] text-[#9394a1] mt-0.5">
                <span>{formatCurrency(voucher ?? 0, cu.currency)} voucher</span>
                <span>{formatCurrency(cash ?? 0, cu.currency)} cash</span>
              </div>
            )}
          </div>
        </div>
      )}

      {/* Local usage snapshot (kimi session data) */}
      {hasUsageSnapshot && (
        <div className={`${cu ? "mt-2 pt-2 border-t border-[#2a2b36]" : ""}`}>
          <div className="flex items-center justify-between mb-1.5">
            <span className="text-[10px] text-[#9394a1] uppercase tracking-wider">Usage</span>
            {(activeNow ?? 0) > 0 && (
              <span className="inline-flex items-center gap-1 text-[10px] px-1.5 py-0.5 rounded bg-emerald-500/20 text-emerald-400">
                <span className="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400 animate-pulse" />
                Active now
              </span>
            )}
          </div>
          <div className="grid grid-cols-3 gap-1">
            <div className="bg-[#0e0f13] rounded p-1.5">
              <div className="text-[8px] text-[#9394a1] uppercase">Sessions</div>
              <div className="text-[11px] text-[#e8e9ed] font-mono">{(totalSessions ?? 0).toLocaleString()}</div>
            </div>
            <div className="bg-[#0e0f13] rounded p-1.5">
              <div className="text-[8px] text-[#9394a1] uppercase">Messages</div>
              <div className="text-[11px] text-[#e8e9ed] font-mono">{(totalMessages ?? 0).toLocaleString()}</div>
            </div>
            <div className="bg-[#0e0f13] rounded p-1.5">
              <div className="text-[8px] text-[#9394a1] uppercase">Turns</div>
              <div className="text-[11px] text-[#e8e9ed] font-mono">{(totalTurns ?? 0).toLocaleString()}</div>
            </div>
          </div>
          {(currentStreak ?? 0) > 0 && (
            <div className="text-[9px] text-[#9394a1] mt-1">{currentStreak} day streak</div>
          )}
        </div>
      )}
    </div>
  );
}

// ── DeepSeek Card ────────────────────────────────────────────────────────────

interface DeepSeekBalanceExtra {
  currency: string;
  total_balance: number;
  granted_balance: number;
  topped_up_balance: number;
}

function DeepSeekCard({ provider }: { provider: TrayProviderSummary }) {
  const ex = provider.extra;
  const balances = Object.entries(ex)
    .filter(([key]) => key.startsWith("balance_"))
    .map(([, v]) => v as DeepSeekBalanceExtra);

  const totalSessions = ex.total_sessions as number | undefined;
  const totalTurns = ex.total_turns as number | undefined;
  const totalTokens = ex.total_tokens as number | undefined;
  const activeNow = ex.active_now as number | undefined;
  const currentStreak = ex.current_streak as number | undefined;
  const hasUsageSnapshot = totalSessions != null || totalTurns != null || totalTokens != null;

  return (
    <div>
      {/* Available balance: the thing that runs out and needs timely attention */}
      {balances.length > 0 && (
        <div>
          <div className="text-[10px] text-[#9394a1] uppercase tracking-wider mb-1.5">
            Available Balance
          </div>
          <div className="space-y-1.5">
            {balances.map((b) => {
              const total = b.total_balance ?? 0;
              const colorClass =
                b.currency === "USD" && total < 1
                  ? "text-red-400"
                  : b.currency === "USD" && total < 5
                    ? "text-amber-400"
                    : "text-emerald-400";
              return (
                <div key={b.currency} className="bg-[#0e0f13] rounded px-2.5 py-2">
                  <div className="flex items-center justify-between">
                    <span className="text-[11px] text-[#9394a1]">{b.currency}</span>
                    <span className={`font-mono text-[13px] font-semibold ${colorClass}`}>
                      {formatCurrency(total, b.currency)}
                    </span>
                  </div>
                  <div className="flex gap-3 text-[9px] text-[#9394a1] mt-0.5">
                    <span>{formatCurrency(b.granted_balance ?? 0, b.currency)} granted</span>
                    <span>{formatCurrency(b.topped_up_balance ?? 0, b.currency)} topped up</span>
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      )}

      {/* Local usage snapshot (dsh session data) */}
      {hasUsageSnapshot && (
        <div className={`${balances.length > 0 ? "mt-2 pt-2 border-t border-[#2a2b36]" : ""}`}>
          <div className="flex items-center justify-between mb-1.5">
            <span className="text-[10px] text-[#9394a1] uppercase tracking-wider">Usage</span>
            {(activeNow ?? 0) > 0 && (
              <span className="inline-flex items-center gap-1 text-[10px] px-1.5 py-0.5 rounded bg-emerald-500/20 text-emerald-400">
                <span className="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400 animate-pulse" />
                Active now
              </span>
            )}
          </div>
          <div className="grid grid-cols-3 gap-1">
            <div className="bg-[#0e0f13] rounded p-1.5">
              <div className="text-[8px] text-[#9394a1] uppercase">Sessions</div>
              <div className="text-[11px] text-[#e8e9ed] font-mono">{(totalSessions ?? 0).toLocaleString()}</div>
            </div>
            <div className="bg-[#0e0f13] rounded p-1.5">
              <div className="text-[8px] text-[#9394a1] uppercase">Turns</div>
              <div className="text-[11px] text-[#e8e9ed] font-mono">{(totalTurns ?? 0).toLocaleString()}</div>
            </div>
            <div className="bg-[#0e0f13] rounded p-1.5">
              <div className="text-[8px] text-[#9394a1] uppercase">Tokens</div>
              <div className="text-[11px] text-[#e8e9ed] font-mono">{formatTokenCount(totalTokens ?? 0)}</div>
            </div>
          </div>
          {(currentStreak ?? 0) > 0 && (
            <div className="text-[9px] text-[#9394a1] mt-1">{currentStreak} day streak</div>
          )}
        </div>
      )}
    </div>
  );
}

// ── Main Export ───────────────────────────────────────────────────────────────

export function TrayProviderCard({
  provider,
  onReconnect,
}: {
  provider: TrayProviderSummary;
  onReconnect?: () => void;
}) {
  // Hooks stay above the early return below.
  const [agentsOpen, setAgentsOpen] = useState(false);

  if (!provider.connected) {
    return <DisconnectedCard provider={provider} onReconnect={onReconnect} />;
  }

  const iconImg = getAdapterIconImg(provider.provider_id);
  const activeAgentCount = (provider.extra?.active_agent_count as number) ?? 0;
  const showAgentsBadge =
    provider.provider_id === "claude-code" && (activeAgentCount > 0 || agentsOpen);
  const showZcodeAgentsBadge =
    provider.provider_id === "zcode" && (activeAgentCount > 0 || agentsOpen);

  const renderContent = () => {
    switch (provider.provider_id) {
      case "claude-code":
        return <ClaudeCard provider={provider} />;
      case "cursor":
        return <CursorCard provider={provider} />;
      case "codex":
        return <CodexCard provider={provider} />;
      case "zcode":
        return <ZcodeCard provider={provider} />;
      case "gemini":
        return <GeminiCard provider={provider} />;
      case "kimi":
        return <KimiCard provider={provider} />;
      case "deepseek":
        return <DeepSeekCard provider={provider} />;
      default:
        // Generic: show rate limits and credits
        return (
          <div>
            {provider.rate_limits.slice(0, 3).map((rl, i) => (
              <RateLimitBar key={i} rl={rl} />
            ))}
            {provider.credit_usage && (
              <div className="mt-2 text-[11px] text-[#9394a1]">
                Balance: {formatCurrency(provider.credit_usage.used, provider.credit_usage.currency)}
              </div>
            )}
          </div>
        );
    }
  };

  return (
    <div className="rounded-lg border border-[#2a2b36] bg-[#1a1b23] p-3">
      {/* Header */}
      <div className="flex items-center gap-2 mb-2.5">
        {iconImg ? (
          <img src={iconImg} alt="" className="w-5 h-5 rounded" />
        ) : (
          <div className="w-5 h-5 rounded bg-[#2a2b36]" />
        )}
        <div className="flex-1 min-w-0">
          <div className="flex items-center gap-2">
            <span className="text-[#e8e9ed] text-sm font-medium truncate">
              {provider.provider_name}
            </span>
            {provider.plan && (
              <span className={`text-[10px] px-1.5 py-0.5 rounded whitespace-nowrap ${
                provider.plan.toLowerCase().includes("enterprise")
                  ? "bg-amber-500/20 text-amber-400"
                  : provider.plan.toLowerCase().includes("max")
                    ? "bg-purple-500/20 text-purple-400"
                    : "bg-[#2a2b36] text-[#9394a1]"
              }`}>
                {provider.plan}
              </span>
            )}
            {showAgentsBadge && (
              <ActiveAgentsToggle
                count={activeAgentCount}
                expanded={agentsOpen}
                onToggle={() => setAgentsOpen((open) => !open)}
                providerName="Claude Code"
              />
            )}
            {showZcodeAgentsBadge && (
              <ActiveAgentsToggle
                count={activeAgentCount}
                expanded={agentsOpen}
                onToggle={() => setAgentsOpen((open) => !open)}
                providerName="Zcode"
              />
            )}
          </div>
          {provider.email && (
            <div className="text-[10px] text-[#9394a1] truncate">
              {provider.email}
            </div>
          )}
          {provider.provider_id === "codex" && <CodexActivityBadge />}
        </div>
        {/* Last refreshed timestamp */}
        {provider.fetched_at && (
          <span className="text-[9px] text-[#5f6070] whitespace-nowrap shrink-0" title={provider.fetched_at}>
            {formatTimeAgo(provider.fetched_at)}
          </span>
        )}
      </div>

      {agentsOpen && provider.provider_id === "claude-code" && (
        <div className="mb-2.5">
          <ActiveAgentsPanel
            variant="tray"
            // Refresh the tray so the badge count follows a stop right away.
            onChanged={() => {
              invoke("refresh_tray_data").catch(() => {});
            }}
          />
        </div>
      )}

      {agentsOpen && provider.provider_id === "zcode" && (
        <div className="mb-2.5">
          <ZcodeActiveAgentsPanel
            variant="tray"
            onChanged={() => {
              invoke("refresh_tray_data").catch(() => {});
            }}
          />
        </div>
      )}

      {provider.limit_state ? (
        <div className="mb-2">
          <LimitStateBanner
            limitState={provider.limit_state}
            variant="compact"
            onReconnect={onReconnect}
            // Manual "Check now" only: the automatic re-check at zero comes
            // from the tray's own 60 s loop, so we don't double-fetch every
            // provider each minute.
            onCheckNow={
              provider.limit_state?.kind === "unauthenticated"
                ? () => { invoke("refresh_tray_data").catch(() => {}); }
                : undefined
            }
            autoCheckOnZero={false}
          />
        </div>
      ) : null}

      {/* Provider-specific content */}
      {renderContent()}

      {/* Error banner */}
      {provider.error && (
        <div className="mt-2 p-2 rounded bg-red-500/10 border border-red-500/20 text-[11px] text-red-400">
          {provider.error}
        </div>
      )}
    </div>
  );
}
