export function ActiveAgentsToggle({
  count,
  expanded,
  onToggle,
  title,
  providerName,
}: {
  count: number;
  expanded: boolean;
  onToggle: () => void;
  title?: string;
  providerName: string;
}) {
  const agentLabel = `${count} active agent${count === 1 ? "" : "s"}`;

  return (
    <button
      type="button"
      onClick={onToggle}
      aria-expanded={expanded}
      aria-label={`${expanded ? "Hide" : "Show"} ${agentLabel} for ${providerName}`}
      title={title ?? `${expanded ? "Hide" : "Show"} running agents`}
      className="inline-flex items-center gap-1 text-[10px] px-1.5 py-0.5 rounded whitespace-nowrap bg-emerald-500/20 text-emerald-400 hover:bg-emerald-500/30 transition-colors focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-emerald-300"
    >
      <span
        className="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400 animate-pulse"
        aria-hidden="true"
      />
      {agentLabel}
      <svg
        width="9"
        height="9"
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="3"
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden="true"
        className={`transition-transform ${expanded ? "rotate-180" : ""}`}
      >
        <path d="M6 9l6 6 6-6" />
      </svg>
    </button>
  );
}
