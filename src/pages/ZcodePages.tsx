import { useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import {
  Area,
  AreaChart,
  CartesianGrid,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts";
import {
  getZcodeControlSnapshot,
  getZcodeHooks,
  getZcodeOverview,
  getZcodePlansAndTodos,
  getZcodeProjects,
  getZcodePromptHistory,
  listZcodeSkills,
  listZcodeTranscriptSessions,
  readZcodeConfigSnapshot,
  readZcodeInstructions,
  readZcodeSkillFile,
  readZcodeTranscript,
  writeZcodeConfigSnapshot,
  writeZcodeInstructions,
  type ZcodeAutomation,
  type ZcodeConfigSnapshot,
  type ZcodeControlSnapshot,
  type ZcodeHookSnapshot,
  type ZcodeOverview,
  type ZcodePlansAndTodos,
  type ZcodeProject,
  type ZcodePromptEntry,
  type ZcodePromptPage,
  type ZcodeRange,
  type ZcodeSessionSummary,
  type ZcodeSkill,
  type ZcodeTextFile,
  type ZcodeTodo,
  type ZcodeTranscript,
  type ZcodeTranscriptPage,
} from "../lib/zcode";
import { ZcodeActiveAgentsPanel } from "../components/analytics/ZcodeActiveAgentsPanel";

const ACCENT = "#7c6cff";
const PAGE_SIZE = 100;

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function formatCount(value: number): string {
  if (value >= 1_000_000_000) return `${(value / 1_000_000_000).toFixed(1)}B`;
  if (value >= 1_000_000) return `${(value / 1_000_000).toFixed(1)}M`;
  if (value >= 1_000) return `${(value / 1_000).toFixed(1)}K`;
  return value.toLocaleString();
}

function formatDate(value: number | null, includeTime = true): string {
  if (!value) return "Not available";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "Not available";
  return date.toLocaleString(undefined, includeTime
    ? { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" }
    : { month: "short", day: "numeric", year: "numeric" });
}

function timeAgo(value: number): string {
  const minutes = Math.max(0, Math.floor((Date.now() - value) / 60_000));
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes}m ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours}h ago`;
  return `${Math.floor(hours / 24)}d ago`;
}

function projectName(path: string): string {
  const parts = path.split("/").filter(Boolean);
  return parts[parts.length - 1] ?? "Unknown project";
}

function PageShell({
  title,
  subtitle,
  sourcePath,
  actions,
  children,
}: {
  title: string;
  subtitle: string;
  sourcePath?: string;
  actions?: ReactNode;
  children: ReactNode;
}) {
  return (
    <div className="h-full overflow-y-auto p-6">
      <div className="mx-auto w-full max-w-[1500px]">
        <div className="mb-6 flex items-start justify-between gap-4">
          <div className="min-w-0">
            <h1 className="text-2xl font-semibold text-text-primary">{title}</h1>
            {sourcePath && (
              <p className="mt-1 truncate font-mono text-[11px] text-text-muted" title={sourcePath}>
                {sourcePath}
              </p>
            )}
            <p className="mt-1 text-sm text-text-secondary">{subtitle}</p>
          </div>
          {actions && <div className="shrink-0">{actions}</div>}
        </div>
        {children}
      </div>
    </div>
  );
}

function Button({
  children,
  onClick,
  disabled = false,
  tone = "neutral",
  type = "button",
}: {
  children: ReactNode;
  onClick?: () => void;
  disabled?: boolean;
  tone?: "neutral" | "accent" | "danger";
  type?: "button" | "submit";
}) {
  const toneClass = tone === "accent"
    ? "border-[#7c6cff]/50 bg-[#7c6cff]/15 text-[#b9afff] hover:bg-[#7c6cff]/25"
    : tone === "danger"
      ? "border-red-400/50 text-red-300 hover:bg-red-500/10"
      : "border-border bg-app-card text-text-secondary hover:bg-app-card-hover hover:text-text-primary";
  return (
    <button
      type={type}
      onClick={onClick}
      disabled={disabled}
      className={`rounded-lg border px-3 py-2 text-sm transition-colors disabled:cursor-not-allowed disabled:opacity-50 ${toneClass}`}
    >
      {children}
    </button>
  );
}

function ErrorBanner({ message }: { message: string | null }) {
  if (!message) return null;
  return (
    <div role="alert" className="mb-4 rounded-lg border border-red-500/30 bg-red-500/10 px-4 py-3 text-sm text-red-300">
      {message}
    </div>
  );
}

function NoticeBanner({ message }: { message: string | null }) {
  if (!message) return null;
  return (
    <div role="status" className="mb-4 rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-4 py-3 text-sm text-emerald-300">
      {message}
    </div>
  );
}

function LoadingState({ label }: { label: string }) {
  return <div className="py-24 text-center text-sm text-text-muted">{label}</div>;
}

function EmptyState({ title, detail }: { title: string; detail: string }) {
  return (
    <div className="rounded-xl border border-dashed border-border bg-app-card/30 px-6 py-16 text-center">
      <p className="text-sm font-medium text-text-primary">{title}</p>
      <p className="mx-auto mt-2 max-w-xl text-xs leading-relaxed text-text-muted">{detail}</p>
    </div>
  );
}

function StatCard({ label, value, detail }: { label: string; value: string; detail?: string }) {
  return (
    <div className="rounded-xl border border-border bg-app-card p-4">
      <p className="text-[10px] font-semibold uppercase tracking-wider text-text-muted">{label}</p>
      <p className="mt-1 text-2xl font-semibold text-text-primary">{value}</p>
      {detail && <p className="mt-1 text-[11px] text-text-muted">{detail}</p>}
    </div>
  );
}

function Section({ title, detail, children }: { title: string; detail?: string; children: ReactNode }) {
  return (
    <section className="mb-7">
      <div className="mb-3">
        <h2 className="text-sm font-semibold text-text-primary">{title}</h2>
        {detail && <p className="mt-0.5 text-xs text-text-muted">{detail}</p>}
      </div>
      {children}
    </section>
  );
}

function RangeSwitch({ value, onChange }: { value: ZcodeRange; onChange: (value: ZcodeRange) => void }) {
  return (
    <div className="inline-flex rounded-lg border border-border bg-app-card p-1">
      {(["7d", "30d", "all"] as ZcodeRange[]).map((range) => (
        <button
          key={range}
          type="button"
          onClick={() => onChange(range)}
          className={`rounded-md px-3 py-1.5 text-xs font-medium transition-colors ${
            value === range ? "bg-[#7c6cff]/20 text-[#c3bbff]" : "text-text-muted hover:text-text-primary"
          }`}
        >
          {range === "all" ? "All time" : range}
        </button>
      ))}
    </div>
  );
}

function ProjectSelect({
  projects,
  value,
  onChange,
  includeGlobal = false,
}: {
  projects: ZcodeProject[];
  value: string | null;
  onChange: (value: string | null) => void;
  includeGlobal?: boolean;
}) {
  return (
    <select
      value={value ?? ""}
      onChange={(event) => onChange(event.target.value || null)}
      className="max-w-[320px] rounded-lg border border-border bg-app-card px-3 py-2 text-sm text-text-primary focus:border-[#7c6cff] focus:outline-none"
    >
      <option value="">{includeGlobal ? "Global" : "All projects"}</option>
      {projects.map((project) => (
        <option key={project.path} value={project.path}>{project.name}</option>
      ))}
    </select>
  );
}

function SessionCard({ session }: { session: ZcodeSessionSummary }) {
  return (
    <div className="rounded-xl border border-border bg-app-card p-4">
      <div className="flex items-start justify-between gap-4">
        <div className="min-w-0">
          <h3 className="truncate text-sm font-medium text-text-primary">{session.title}</h3>
          <p className="mt-1 truncate text-xs text-text-muted">{projectName(session.project_path)} · {session.model ?? "Unknown model"}</p>
        </div>
        <span className="shrink-0 text-[11px] text-text-muted">{timeAgo(session.updated_at_ms)}</span>
      </div>
      <div className="mt-3 flex flex-wrap gap-3 text-[11px] text-text-secondary">
        <span>{session.message_count.toLocaleString()} messages</span>
        <span>{formatCount(session.token_count)} tokens</span>
        <span>{session.files_changed.toLocaleString()} files</span>
        {(session.additions > 0 || session.deletions > 0) && (
          <span><span className="text-emerald-400">+{session.additions}</span> <span className="text-red-400">-{session.deletions}</span></span>
        )}
      </div>
    </div>
  );
}

export function ZcodeAnalyticsPage() {
  const [range, setRange] = useState<ZcodeRange>("7d");
  const [overview, setOverview] = useState<ZcodeOverview | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      setOverview(await getZcodeOverview(range));
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setLoading(false);
    }
  }, [range]);

  useEffect(() => { void load(); }, [load]);

  return (
    <PageShell
      title="Zcode Analytics"
      subtitle="Local sessions, tokens, models, tools, and verified live agents from Zcode's own data store."
      sourcePath={overview?.source_path}
      actions={<div className="flex items-center gap-2"><RangeSwitch value={range} onChange={setRange} /><Button onClick={() => void load()} disabled={loading}>Refresh</Button></div>}
    >
      <ErrorBanner message={error} />
      {loading && !overview ? <LoadingState label="Loading Zcode analytics..." /> : overview && (
        <>
          <Section title="Active agents" detail="Live Zcode CLI processes with verified session ownership.">
            <ZcodeActiveAgentsPanel onChanged={() => void load()} />
          </Section>

          <div className="mb-7 grid grid-cols-2 gap-3 md:grid-cols-3 xl:grid-cols-6">
            <StatCard label="Sessions" value={overview.totals.sessions.toLocaleString()} detail={range === "all" ? "All time" : `Last ${range}`} />
            <StatCard label="Tokens" value={formatCount(overview.totals.tokens)} detail={`${formatCount(overview.totals.input_tokens)} input`} />
            <StatCard label="Messages" value={overview.totals.messages.toLocaleString()} detail={`${overview.totals.user_messages.toLocaleString()} user`} />
            <StatCard label="Tool calls" value={overview.totals.tool_calls.toLocaleString()} detail={`${overview.totals.tool_errors.toLocaleString()} errors`} />
            <StatCard label="Projects" value={overview.totals.projects.toLocaleString()} detail={`${overview.totals.models.toLocaleString()} models`} />
            <StatCard label="Cache read" value={formatCount(overview.totals.cache_read_tokens)} detail={`${formatCount(overview.totals.reasoning_tokens)} reasoning`} />
          </div>

          <Section title="Activity over time" detail="Daily local usage. Dollar cost and cloud quota are not shown because Zcode does not expose a verified local source for them.">
            <div className="h-80 rounded-xl border border-border bg-app-card p-4">
              {overview.daily.length === 0 ? (
                <div className="flex h-full items-center justify-center text-sm text-text-muted">No activity in this range.</div>
              ) : (
                <ResponsiveContainer width="100%" height="100%">
                  <AreaChart data={overview.daily} margin={{ top: 10, right: 12, left: 4, bottom: 0 }}>
                    <defs>
                      <linearGradient id="zcodeTokens" x1="0" y1="0" x2="0" y2="1">
                        <stop offset="0%" stopColor={ACCENT} stopOpacity={0.45} />
                        <stop offset="100%" stopColor={ACCENT} stopOpacity={0.02} />
                      </linearGradient>
                    </defs>
                    <CartesianGrid stroke="#2a2b36" vertical={false} />
                    <XAxis dataKey="date" stroke="#777884" tick={{ fontSize: 11 }} tickLine={false} axisLine={false} />
                    <YAxis stroke="#777884" tick={{ fontSize: 11 }} tickFormatter={formatCount} tickLine={false} axisLine={false} width={55} />
                    <Tooltip contentStyle={{ background: "#17181f", border: "1px solid #30313d", borderRadius: 8 }} labelStyle={{ color: "#ececf1" }} formatter={(value) => formatCount(Number(value ?? 0))} />
                    <Area type="monotone" dataKey="tokens" name="Tokens" stroke={ACCENT} strokeWidth={2} fill="url(#zcodeTokens)" />
                  </AreaChart>
                </ResponsiveContainer>
              )}
            </div>
          </Section>

          <div className="grid gap-6 xl:grid-cols-2">
            <Section title="Models" detail="Requests and token usage grouped by Zcode provider and model.">
              <div className="overflow-hidden rounded-xl border border-border bg-app-card">
                {overview.models.length === 0 ? <p className="p-5 text-sm text-text-muted">No model usage found.</p> : (
                  <table className="w-full text-left text-xs">
                    <thead className="border-b border-border text-text-muted"><tr><th className="px-4 py-3 font-medium">Model</th><th className="px-3 py-3 font-medium">Requests</th><th className="px-3 py-3 font-medium">Tokens</th><th className="px-4 py-3 font-medium">Errors</th></tr></thead>
                    <tbody>{overview.models.slice(0, 12).map((model) => (
                      <tr key={`${model.provider_id}:${model.model_id}:${model.variant ?? ""}`} className="border-b border-border/60 last:border-0">
                        <td className="px-4 py-3"><p className="font-medium text-text-primary">{model.model_id}</p><p className="mt-0.5 text-[10px] text-text-muted">{model.provider_id}{model.variant ? ` · ${model.variant}` : ""}</p></td>
                        <td className="px-3 py-3 text-text-secondary">{model.requests.toLocaleString()}</td>
                        <td className="px-3 py-3 font-mono text-text-secondary">{formatCount(model.tokens)}</td>
                        <td className={`px-4 py-3 ${model.errors ? "text-red-400" : "text-text-muted"}`}>{model.errors.toLocaleString()}</td>
                      </tr>
                    ))}</tbody>
                  </table>
                )}
              </div>
            </Section>

            <Section title="Tool activity" detail="Calls, failures, destructive actions, and average duration.">
              <div className="overflow-hidden rounded-xl border border-border bg-app-card">
                {overview.tools.length === 0 ? <p className="p-5 text-sm text-text-muted">No tool activity found.</p> : (
                  <table className="w-full text-left text-xs">
                    <thead className="border-b border-border text-text-muted"><tr><th className="px-4 py-3 font-medium">Tool</th><th className="px-3 py-3 font-medium">Calls</th><th className="px-3 py-3 font-medium">Errors</th><th className="px-4 py-3 font-medium">Average</th></tr></thead>
                    <tbody>{overview.tools.slice(0, 12).map((tool) => (
                      <tr key={tool.tool_name} className="border-b border-border/60 last:border-0">
                        <td className="px-4 py-3"><span className="font-medium text-text-primary">{tool.tool_name}</span>{tool.destructive_calls > 0 && <span className="ml-2 rounded bg-amber-500/15 px-1.5 py-0.5 text-[9px] text-amber-300">{tool.destructive_calls} destructive</span>}</td>
                        <td className="px-3 py-3 text-text-secondary">{tool.calls.toLocaleString()}</td>
                        <td className={`px-3 py-3 ${tool.errors ? "text-red-400" : "text-text-muted"}`}>{tool.errors.toLocaleString()}</td>
                        <td className="px-4 py-3 font-mono text-text-secondary">{tool.average_duration_ms.toLocaleString()} ms</td>
                      </tr>
                    ))}</tbody>
                  </table>
                )}
              </div>
            </Section>
          </div>

          <Section title="Recent sessions" detail="Latest Zcode sessions from the canonical transcript database.">
            <div className="grid gap-3 lg:grid-cols-2">{overview.recent_sessions.map((session) => <SessionCard key={session.id} session={session} />)}</div>
          </Section>
        </>
      )}
    </PageShell>
  );
}

export function ZcodeProjectsPage() {
  const [projects, setProjects] = useState<ZcodeProject[]>([]);
  const [query, setQuery] = useState("");
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try { setProjects(await getZcodeProjects()); }
    catch (caught) { setError(errorMessage(caught)); }
    finally { setLoading(false); }
  }, []);

  useEffect(() => { void load(); }, [load]);
  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase();
    if (!needle) return projects;
    return projects.filter((project) => `${project.name} ${project.path} ${project.models.join(" ")}`.toLowerCase().includes(needle));
  }, [projects, query]);

  return (
    <PageShell title="Zcode Projects" subtitle={`${projects.length.toLocaleString()} projects discovered from Zcode sessions and tasks.`} actions={<Button onClick={() => void load()} disabled={loading}>Refresh</Button>}>
      <ErrorBanner message={error} />
      <input value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Search projects..." className="mb-5 w-full rounded-xl border border-border bg-app-card px-4 py-3 text-sm text-text-primary placeholder:text-text-muted focus:border-[#7c6cff] focus:outline-none" />
      {loading ? <LoadingState label="Loading Zcode projects..." /> : filtered.length === 0 ? <EmptyState title="No projects found" detail="Open a project in Zcode and start a session. AgentHarbor will read it from Zcode's local data on refresh." /> : (
        <div className="grid gap-4 lg:grid-cols-2 xl:grid-cols-3">
          {filtered.map((project) => (
            <article key={project.path} className="rounded-xl border border-border bg-app-card p-5">
              <div className="flex items-start justify-between gap-3">
                <div className="min-w-0"><h2 className="truncate text-base font-semibold text-text-primary">{project.name}</h2><p className="mt-1 truncate font-mono text-[10px] text-text-muted" title={project.path}>{project.path}</p></div>
                <span className="shrink-0 text-[11px] text-text-muted">{timeAgo(project.last_active_ms)}</span>
              </div>
              <div className="mt-4 grid grid-cols-3 gap-2">
                <div className="rounded-lg bg-app-bg p-2.5"><p className="text-[9px] uppercase text-text-muted">Sessions</p><p className="mt-1 text-sm font-semibold text-text-primary">{project.session_count}</p></div>
                <div className="rounded-lg bg-app-bg p-2.5"><p className="text-[9px] uppercase text-text-muted">Tasks</p><p className="mt-1 text-sm font-semibold text-text-primary">{project.task_count}</p></div>
                <div className="rounded-lg bg-app-bg p-2.5"><p className="text-[9px] uppercase text-text-muted">Tokens</p><p className="mt-1 text-sm font-semibold text-text-primary">{formatCount(project.total_tokens)}</p></div>
              </div>
              <div className="mt-4 flex flex-wrap gap-1.5">{project.models.map((model) => <span key={model} className="rounded bg-[#7c6cff]/15 px-2 py-1 text-[10px] text-[#b9afff]">{model}</span>)}</div>
            </article>
          ))}
        </div>
      )}
    </PageShell>
  );
}

export function ZcodeControlPage() {
  const [snapshot, setSnapshot] = useState<ZcodeControlSnapshot | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try { setSnapshot(await getZcodeControlSnapshot()); }
    catch (caught) { setError(errorMessage(caught)); }
    finally { setLoading(false); }
  }, []);

  useEffect(() => { void load(); }, [load]);

  return (
    <PageShell title="Permissions & Control" subtitle="Inspect Zcode project modes and stop only processes with verified Zcode ownership." sourcePath={snapshot?.source_path} actions={<Button onClick={() => void load()} disabled={loading}>Refresh</Button>}>
      <ErrorBanner message={error} />
      {loading && !snapshot ? <LoadingState label="Checking Zcode permissions and processes..." /> : snapshot && (
        <>
          <Section title="Kill switch" detail="The Stop buttons recheck ownership immediately before sending a termination signal.">
            <ZcodeActiveAgentsPanel onChanged={() => void load()} />
          </Section>
          <Section title="Project permission modes" detail="Latest mode observed in Zcode model usage for each project.">
            {snapshot.permissions.length === 0 ? <EmptyState title="No permission modes found" detail="Zcode has not recorded a project permission mode yet." /> : (
              <div className="overflow-hidden rounded-xl border border-border bg-app-card">
                <table className="w-full text-left text-sm">
                  <thead className="border-b border-border text-xs text-text-muted"><tr><th className="px-4 py-3 font-medium">Project</th><th className="px-4 py-3 font-medium">Mode</th><th className="px-4 py-3 font-medium">Sessions</th><th className="px-4 py-3 font-medium">Last active</th></tr></thead>
                  <tbody>{snapshot.permissions.map((permission) => (
                    <tr key={permission.project_path} className="border-b border-border/60 last:border-0">
                      <td className="px-4 py-3"><p className="font-medium text-text-primary">{projectName(permission.project_path)}</p><p className="mt-0.5 max-w-[620px] truncate font-mono text-[10px] text-text-muted">{permission.project_path}</p></td>
                      <td className="px-4 py-3"><span className="rounded bg-[#7c6cff]/15 px-2 py-1 text-xs text-[#b9afff]">{permission.mode}</span></td>
                      <td className="px-4 py-3 text-text-secondary">{permission.session_count}</td>
                      <td className="px-4 py-3 text-xs text-text-muted">{formatDate(permission.last_active_ms)}</td>
                    </tr>
                  ))}</tbody>
                </table>
              </div>
            )}
          </Section>
        </>
      )}
    </PageShell>
  );
}

function PromptCard({ entry }: { entry: ZcodePromptEntry }) {
  const [expanded, setExpanded] = useState(false);
  const [copied, setCopied] = useState(false);
  const long = entry.text.length > 360 || entry.text.split("\n").length > 6;

  async function copyPrompt() {
    await navigator.clipboard.writeText(entry.text);
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1_500);
  }

  return (
    <article className="rounded-xl border border-border bg-app-card p-4">
      <div className="mb-3 flex flex-wrap items-center gap-2 text-[11px]">
        <span className="text-text-muted">{timeAgo(entry.time_created_ms)}</span>
        <span className="rounded-full bg-[#7c6cff]/15 px-2.5 py-1 text-[#b9afff]">{projectName(entry.project_path)}</span>
        {entry.session_title && <span className="max-w-[380px] truncate rounded-full bg-app-bg px-2.5 py-1 text-text-secondary">{entry.session_title}</span>}
        <span className="rounded-full bg-app-bg px-2.5 py-1 text-text-muted">{entry.kind}</span>
        {entry.attachment_count > 0 && <span className="text-text-muted">{entry.attachment_count} attachments</span>}
        <button type="button" onClick={() => void copyPrompt()} className="ml-auto rounded-lg border border-border px-2.5 py-1 text-text-secondary hover:text-text-primary">{copied ? "Copied" : "Copy prompt"}</button>
      </div>
      <p className={`whitespace-pre-wrap break-words text-sm leading-6 text-text-primary ${!expanded && long ? "line-clamp-4" : ""}`}>{entry.text}</p>
      {long && <button type="button" onClick={() => setExpanded((value) => !value)} className="mt-2 text-xs text-[#9f94ff] hover:text-[#c3bbff]">{expanded ? "Show less" : "Show more"}</button>}
    </article>
  );
}

export function ZcodePromptHistoryPage() {
  const [result, setResult] = useState<ZcodePromptPage | null>(null);
  const [entries, setEntries] = useState<ZcodePromptEntry[]>([]);
  const [projects, setProjects] = useState<ZcodeProject[]>([]);
  const [projectPath, setProjectPath] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [debouncedQuery, setDebouncedQuery] = useState("");
  const [loading, setLoading] = useState(true);
  const [loadingMore, setLoadingMore] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const timer = window.setTimeout(() => setDebouncedQuery(query.trim()), 250);
    return () => window.clearTimeout(timer);
  }, [query]);

  useEffect(() => { getZcodeProjects().then(setProjects).catch(() => setProjects([])); }, []);

  const load = useCallback(async (offset = 0, append = false) => {
    append ? setLoadingMore(true) : setLoading(true);
    setError(null);
    try {
      const next = await getZcodePromptHistory(debouncedQuery, projectPath, offset, PAGE_SIZE);
      setResult(next);
      setEntries((current) => append ? [...current, ...next.entries] : next.entries);
    } catch (caught) {
      setError(errorMessage(caught));
      if (!append) setEntries([]);
    } finally {
      setLoading(false);
      setLoadingMore(false);
    }
  }, [debouncedQuery, projectPath]);

  useEffect(() => { void load(); }, [load]);

  return (
    <PageShell title="Prompt History" subtitle={`Browse and search Zcode prompts${result ? ` · ${result.total.toLocaleString()} matching` : ""}.`} sourcePath={result?.source_path} actions={<Button onClick={() => void load()} disabled={loading}>Refresh</Button>}>
      <div className="mb-5 flex gap-3">
        <input value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Search prompts..." className="min-w-0 flex-1 rounded-xl border border-border bg-app-card px-4 py-3 text-sm text-text-primary placeholder:text-text-muted focus:border-[#7c6cff] focus:outline-none" />
        <ProjectSelect projects={projects} value={projectPath} onChange={setProjectPath} />
      </div>
      <ErrorBanner message={error} />
      {loading ? <LoadingState label="Loading Zcode prompts..." /> : entries.length === 0 ? <EmptyState title="No prompts found" detail="Try a different search or project. Prompt history comes from Zcode's canonical local input history." /> : (
        <div className="space-y-3">
          {entries.map((entry) => <PromptCard key={entry.id} entry={entry} />)}
          {result?.has_more && <div className="pt-2 text-center"><Button onClick={() => void load(entries.length, true)} disabled={loadingMore}>{loadingMore ? "Loading..." : "Load more"}</Button></div>}
        </div>
      )}
    </PageShell>
  );
}

export function ZcodeTranscriptsPage() {
  const [page, setPage] = useState<ZcodeTranscriptPage | null>(null);
  const [sessions, setSessions] = useState<ZcodeSessionSummary[]>([]);
  const [transcript, setTranscript] = useState<ZcodeTranscript | null>(null);
  const [projects, setProjects] = useState<ZcodeProject[]>([]);
  const [query, setQuery] = useState("");
  const [projectPath, setProjectPath] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [detailLoading, setDetailLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => { getZcodeProjects().then(setProjects).catch(() => setProjects([])); }, []);

  const loadSessions = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const next = await listZcodeTranscriptSessions(query.trim(), projectPath, 0, PAGE_SIZE);
      setPage(next);
      setSessions(next.sessions);
      if (transcript && !next.sessions.some((session) => session.id === transcript.session.id)) setTranscript(null);
    } catch (caught) { setError(errorMessage(caught)); }
    finally { setLoading(false); }
  }, [projectPath, query, transcript]);

  useEffect(() => {
    const timer = window.setTimeout(() => void loadSessions(), 250);
    return () => window.clearTimeout(timer);
  }, [loadSessions]);

  async function openTranscript(sessionId: string) {
    setDetailLoading(true);
    setError(null);
    try { setTranscript(await readZcodeTranscript(sessionId)); }
    catch (caught) { setError(errorMessage(caught)); }
    finally { setDetailLoading(false); }
  }

  return (
    <PageShell title="Transcripts" subtitle={`Read Zcode conversations and tool activity${page ? ` · ${page.total.toLocaleString()} sessions` : ""}.`} sourcePath={page?.source_path} actions={<Button onClick={() => void loadSessions()} disabled={loading}>Refresh</Button>}>
      <div className="mb-5 flex gap-3">
        <input value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Search sessions..." className="min-w-0 flex-1 rounded-xl border border-border bg-app-card px-4 py-3 text-sm text-text-primary placeholder:text-text-muted focus:border-[#7c6cff] focus:outline-none" />
        <ProjectSelect projects={projects} value={projectPath} onChange={setProjectPath} />
      </div>
      <ErrorBanner message={error} />
      <div className="grid min-h-[580px] gap-4 xl:grid-cols-[380px_minmax(0,1fr)]">
        <div className="max-h-[calc(100vh-230px)] space-y-2 overflow-y-auto pr-1">
          {loading ? <LoadingState label="Loading sessions..." /> : sessions.length === 0 ? <EmptyState title="No transcripts found" detail="Try a different project or search term." /> : sessions.map((session) => (
            <button key={session.id} type="button" onClick={() => void openTranscript(session.id)} className={`w-full rounded-xl border p-4 text-left transition-colors ${transcript?.session.id === session.id ? "border-[#7c6cff]/60 bg-[#7c6cff]/10" : "border-border bg-app-card hover:bg-app-card-hover"}`}>
              <div className="flex items-start justify-between gap-3"><h2 className="line-clamp-2 text-sm font-medium text-text-primary">{session.title}</h2><span className="shrink-0 text-[10px] text-text-muted">{timeAgo(session.updated_at_ms)}</span></div>
              <p className="mt-2 truncate text-[11px] text-text-muted">{projectName(session.project_path)} · {session.model ?? "Unknown model"}</p>
              <p className="mt-2 text-[10px] text-text-secondary">{session.message_count} messages · {formatCount(session.token_count)} tokens</p>
            </button>
          ))}
        </div>
        <div className="max-h-[calc(100vh-230px)] overflow-y-auto rounded-xl border border-border bg-app-card p-5">
          {detailLoading ? <LoadingState label="Loading transcript..." /> : !transcript ? <div className="flex h-full min-h-[500px] items-center justify-center text-center"><div><p className="text-sm font-medium text-text-primary">Select a Zcode session</p><p className="mt-2 text-xs text-text-muted">Messages and tool output will appear here.</p></div></div> : (
            <div>
              <div className="mb-5 border-b border-border pb-4"><h2 className="text-lg font-semibold text-text-primary">{transcript.session.title}</h2><p className="mt-1 text-xs text-text-muted">{transcript.session.project_path} · {transcript.messages.length} visible messages</p>{transcript.truncated && <p className="mt-2 text-xs text-amber-300">This transcript reached the 1,000 message display limit.</p>}</div>
              <div className="space-y-4">{transcript.messages.map((message) => (
                <article key={message.id} className={`rounded-xl border p-4 ${message.role === "user" ? "border-[#7c6cff]/30 bg-[#7c6cff]/8" : "border-border bg-app-bg/70"}`}>
                  <div className="mb-2 flex items-center gap-2 text-[10px] uppercase tracking-wider"><span className={message.role === "user" ? "text-[#b9afff]" : "text-emerald-400"}>{message.role}</span><span className="text-text-muted">{formatDate(message.time_created_ms)}</span>{message.model && <span className="ml-auto text-text-muted">{message.model}</span>}</div>
                  <p className="whitespace-pre-wrap break-words text-sm leading-6 text-text-primary">{message.text}</p>
                  {(message.input_tokens > 0 || message.output_tokens > 0 || message.tool_names.length > 0) && <div className="mt-3 flex flex-wrap gap-2 text-[10px] text-text-muted"><span>{formatCount(message.input_tokens)} in</span><span>{formatCount(message.output_tokens)} out</span>{message.tool_names.map((tool) => <span key={tool} className="rounded bg-app-card px-1.5 py-0.5">{tool}</span>)}</div>}
                </article>
              ))}</div>
            </div>
          )}
        </div>
      </div>
    </PageShell>
  );
}

function TodoCard({ todo }: { todo: ZcodeTodo }) {
  const statusColor = todo.status === "completed" ? "text-emerald-400" : todo.status === "in_progress" ? "text-amber-300" : "text-text-secondary";
  return (
    <article className="rounded-xl border border-border bg-app-card p-4">
      <div className="flex items-start gap-3"><span className={`mt-0.5 text-sm ${statusColor}`}>{todo.status === "completed" ? "✓" : todo.status === "in_progress" ? "●" : "○"}</span><div className="min-w-0 flex-1"><p className="whitespace-pre-wrap text-sm leading-6 text-text-primary">{todo.content}</p><div className="mt-2 flex flex-wrap gap-2 text-[10px] text-text-muted"><span>{todo.session_title}</span><span>·</span><span>{projectName(todo.project_path)}</span><span className="rounded bg-app-bg px-1.5 py-0.5">{todo.priority}</span><span>{timeAgo(todo.updated_at_ms)}</span></div></div></div>
    </article>
  );
}

function AutomationCard({ automation }: { automation: ZcodeAutomation }) {
  return (
    <article className="rounded-xl border border-border bg-app-card p-4">
      <div className="flex items-start justify-between gap-3"><div><h3 className="text-sm font-semibold text-text-primary">{automation.title}</h3><p className="mt-1 text-[11px] text-text-muted">{projectName(automation.project_path)} · {automation.model ?? "Default model"}</p></div><span className={`rounded-full px-2 py-1 text-[10px] ${automation.enabled ? "bg-emerald-500/15 text-emerald-300" : "bg-app-bg text-text-muted"}`}>{automation.running ? "Running" : automation.enabled ? "Enabled" : "Disabled"}</span></div>
      <p className="mt-3 line-clamp-4 whitespace-pre-wrap text-xs leading-5 text-text-secondary">{automation.prompt}</p>
      <div className="mt-3 flex flex-wrap gap-3 text-[10px] text-text-muted"><span className="font-mono">{automation.cron_expression}</span><span>{automation.run_count} runs</span>{automation.next_run_at_ms && <span>Next {formatDate(automation.next_run_at_ms)}</span>}</div>
      {automation.last_error && <p className="mt-3 rounded-lg bg-red-500/10 px-3 py-2 text-xs text-red-300">{automation.last_error}</p>}
    </article>
  );
}

export function ZcodePlansPage() {
  const [data, setData] = useState<ZcodePlansAndTodos | null>(null);
  const [tab, setTab] = useState<"todos" | "automations">("todos");
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try { setData(await getZcodePlansAndTodos()); }
    catch (caught) { setError(errorMessage(caught)); }
    finally { setLoading(false); }
  }, []);
  useEffect(() => { void load(); }, [load]);

  return (
    <PageShell title="Plans & Todos" subtitle="Todos from active Zcode sessions and scheduled Zcode automations." sourcePath={data?.source_path} actions={<Button onClick={() => void load()} disabled={loading}>Refresh</Button>}>
      <ErrorBanner message={error} />
      <div className="mb-5 inline-flex rounded-lg border border-border bg-app-card p-1">
        <button type="button" onClick={() => setTab("todos")} className={`rounded-md px-4 py-2 text-xs ${tab === "todos" ? "bg-[#7c6cff]/20 text-[#c3bbff]" : "text-text-muted"}`}>Todos {data ? `(${data.todos.length})` : ""}</button>
        <button type="button" onClick={() => setTab("automations")} className={`rounded-md px-4 py-2 text-xs ${tab === "automations" ? "bg-[#7c6cff]/20 text-[#c3bbff]" : "text-text-muted"}`}>Automations {data ? `(${data.automations.length})` : ""}</button>
      </div>
      {loading ? <LoadingState label="Loading Zcode plans..." /> : data && (tab === "todos" ? (
        data.todos.length === 0 ? <EmptyState title="No todos found" detail="Todos created by Zcode sessions will appear here." /> : <div className="space-y-3">{data.todos.map((todo) => <TodoCard key={`${todo.session_id}:${todo.position}`} todo={todo} />)}</div>
      ) : data.automations.length === 0 ? <EmptyState title="No automations found" detail="Scheduled Zcode tasks will appear here when they are configured." /> : <div className="grid gap-3 lg:grid-cols-2">{data.automations.map((automation) => <AutomationCard key={automation.id} automation={automation} />)}</div>)}
    </PageShell>
  );
}

export function ZcodeInstructionsPage() {
  const [projects, setProjects] = useState<ZcodeProject[]>([]);
  const [projectPath, setProjectPath] = useState<string | null>(null);
  const [file, setFile] = useState<ZcodeTextFile | null>(null);
  const [content, setContent] = useState("");
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => { getZcodeProjects().then(setProjects).catch(() => setProjects([])); }, []);
  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    setNotice(null);
    try { const next = await readZcodeInstructions(projectPath); setFile(next); setContent(next.content); }
    catch (caught) { setError(errorMessage(caught)); }
    finally { setLoading(false); }
  }, [projectPath]);
  useEffect(() => { void load(); }, [load]);

  async function save() {
    setSaving(true); setError(null); setNotice(null);
    try { const next = await writeZcodeInstructions(projectPath, content); setFile(next); setContent(next.content); setNotice("Zcode instructions saved."); }
    catch (caught) { setError(errorMessage(caught)); }
    finally { setSaving(false); }
  }

  const dirty = file ? content !== file.content : false;
  return (
    <PageShell title="Zcode Instructions" subtitle="Edit global or project instructions used by Zcode agents." sourcePath={file?.path} actions={<div className="flex gap-2"><ProjectSelect projects={projects} value={projectPath} onChange={setProjectPath} includeGlobal /><Button onClick={() => void load()} disabled={loading || saving}>Refresh</Button><Button tone="accent" onClick={() => void save()} disabled={!dirty || saving}>{saving ? "Saving..." : "Save"}</Button></div>}>
      <ErrorBanner message={error} /><NoticeBanner message={notice} />
      {loading ? <LoadingState label="Loading Zcode instructions..." /> : (
        <div className="rounded-xl border border-border bg-app-card p-4">
          <div className="mb-3 flex items-center justify-between text-xs"><span className="text-text-secondary">{projectPath ? "Project AGENTS.md" : "Global ~/.zcode/AGENTS.md"}</span><span className={file?.exists ? "text-emerald-400" : "text-amber-300"}>{file?.exists ? "Existing file" : "New file"}</span></div>
          <textarea value={content} onChange={(event) => setContent(event.target.value)} spellCheck={false} className="min-h-[560px] w-full resize-y rounded-lg border border-border bg-app-bg p-4 font-mono text-sm leading-6 text-text-primary focus:border-[#7c6cff] focus:outline-none" placeholder="# Zcode instructions" />
        </div>
      )}
    </PageShell>
  );
}

function JsonEditorPage({ title, subtitle, kind }: { title: string; subtitle: string; kind: "config" | "hooks" }) {
  const [config, setConfig] = useState<ZcodeConfigSnapshot | null>(null);
  const [hooks, setHooks] = useState<ZcodeHookSnapshot | null>(null);
  const [raw, setRaw] = useState("");
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true); setError(null); setNotice(null);
    try {
      if (kind === "config") { const next = await readZcodeConfigSnapshot(); setConfig(next); setRaw(next.raw); }
      else { const next = await getZcodeHooks(); setHooks(next); setRaw(next.raw); }
    } catch (caught) { setError(errorMessage(caught)); }
    finally { setLoading(false); }
  }, [kind]);
  useEffect(() => { void load(); }, [load]);

  async function save() {
    if (kind !== "config") return;
    setSaving(true); setError(null); setNotice(null);
    try { const next = await writeZcodeConfigSnapshot(raw); setConfig(next); setRaw(next.raw); setNotice("Zcode configuration saved."); }
    catch (caught) { setError(errorMessage(caught)); }
    finally { setSaving(false); }
  }

  const source = kind === "config" ? config : hooks;
  const dirty = kind === "config" && config ? raw !== config.raw : false;
  return (
    <PageShell title={title} subtitle={subtitle} sourcePath={source?.path} actions={<div className="flex gap-2"><Button onClick={() => void load()} disabled={loading || saving}>Refresh</Button>{kind === "config" && <Button tone="accent" onClick={() => void save()} disabled={!dirty || saving}>{saving ? "Saving..." : "Save JSON"}</Button>}</div>}>
      <ErrorBanner message={error} /><NoticeBanner message={notice} />
      {kind === "hooks" && hooks && <div className="mb-4 rounded-xl border border-border bg-app-card px-4 py-3 text-sm text-text-secondary"><span className="font-semibold text-text-primary">{hooks.hook_count}</span> configured hook entries</div>}
      {loading ? <LoadingState label={`Loading Zcode ${kind}...`} /> : (
        <textarea value={raw} onChange={(event) => kind === "config" && setRaw(event.target.value)} readOnly={kind === "hooks"} spellCheck={false} className="min-h-[620px] w-full resize-y rounded-xl border border-border bg-app-card p-5 font-mono text-xs leading-6 text-text-primary focus:border-[#7c6cff] focus:outline-none read-only:text-text-secondary" />
      )}
    </PageShell>
  );
}

export function ZcodeGlobalConfigPage() {
  return <JsonEditorPage title="Zcode Global Config" subtitle="Edit ~/.zcode/cli/config.json with JSON validation and atomic writes." kind="config" />;
}

export function ZcodeHooksPage() {
  return <JsonEditorPage title="Zcode Hooks" subtitle="Inspect hooks configured in Zcode's global CLI configuration." kind="hooks" />;
}

export function ZcodeSkillsPage() {
  const [projects, setProjects] = useState<ZcodeProject[]>([]);
  const [projectPath, setProjectPath] = useState<string | null>(null);
  const [skills, setSkills] = useState<ZcodeSkill[]>([]);
  const [selected, setSelected] = useState<ZcodeSkill | null>(null);
  const [content, setContent] = useState<ZcodeTextFile | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => { getZcodeProjects().then(setProjects).catch(() => setProjects([])); }, []);
  const load = useCallback(async () => {
    setLoading(true); setError(null); setSelected(null); setContent(null);
    try { setSkills(await listZcodeSkills(projectPath)); }
    catch (caught) { setError(errorMessage(caught)); }
    finally { setLoading(false); }
  }, [projectPath]);
  useEffect(() => { void load(); }, [load]);

  async function openSkill(skill: ZcodeSkill) {
    setSelected(skill); setError(null);
    try { setContent(await readZcodeSkillFile(skill.path)); }
    catch (caught) { setError(errorMessage(caught)); }
  }

  return (
    <PageShell title="Zcode Skills" subtitle="Browse user and project skills available to Zcode." actions={<div className="flex gap-2"><ProjectSelect projects={projects} value={projectPath} onChange={setProjectPath} includeGlobal /><Button onClick={() => void load()} disabled={loading}>Refresh</Button></div>}>
      <ErrorBanner message={error} />
      {loading ? <LoadingState label="Loading Zcode skills..." /> : skills.length === 0 ? <EmptyState title="No skills found" detail="Zcode checks ~/.zcode/skills, ~/.agents/skills, and the selected project's .zcode/skills folder." /> : (
        <div className="grid gap-4 xl:grid-cols-[360px_minmax(0,1fr)]">
          <div className="space-y-2">{skills.map((skill) => (
            <button key={skill.path} type="button" onClick={() => void openSkill(skill)} className={`w-full rounded-xl border p-4 text-left ${selected?.path === skill.path ? "border-[#7c6cff]/60 bg-[#7c6cff]/10" : "border-border bg-app-card hover:bg-app-card-hover"}`}>
              <div className="flex items-center justify-between gap-3"><h2 className="truncate text-sm font-semibold text-text-primary">{skill.name}</h2><span className="rounded bg-app-bg px-1.5 py-0.5 text-[9px] uppercase text-text-muted">{skill.scope}</span></div>
              <p className="mt-2 truncate font-mono text-[10px] text-text-muted">{skill.path}</p>
              <div className="mt-2 flex gap-2 text-[10px] text-text-secondary">{skill.has_scripts && <span>Scripts</span>}{skill.has_resources && <span>Resources</span>}</div>
            </button>
          ))}</div>
          <div className="min-h-[560px] rounded-xl border border-border bg-app-card p-5">{content ? <><h2 className="mb-1 text-base font-semibold text-text-primary">{selected?.name}</h2><p className="mb-5 font-mono text-[10px] text-text-muted">{content.path}</p><pre className="whitespace-pre-wrap break-words font-mono text-xs leading-6 text-text-secondary">{content.content}</pre></> : <div className="flex h-full min-h-[500px] items-center justify-center text-sm text-text-muted">Select a skill to read SKILL.md.</div>}</div>
        </div>
      )}
    </PageShell>
  );
}
