import { invoke } from "@tauri-apps/api/core";

export type ZcodeRange = "7d" | "30d" | "all";

export interface ZcodeTotals {
  sessions: number;
  messages: number;
  user_messages: number;
  assistant_messages: number;
  turns: number;
  tokens: number;
  input_tokens: number;
  output_tokens: number;
  reasoning_tokens: number;
  cache_read_tokens: number;
  cache_write_tokens: number;
  tool_calls: number;
  tool_errors: number;
  projects: number;
  models: number;
}

export interface ZcodeDailyPoint {
  date: string;
  sessions: number;
  turns: number;
  tokens: number;
  tool_calls: number;
}

export interface ZcodeModelUsage {
  provider_id: string;
  model_id: string;
  variant: string | null;
  requests: number;
  tokens: number;
  input_tokens: number;
  output_tokens: number;
  cache_read_tokens: number;
  errors: number;
}

export interface ZcodeToolUsage {
  tool_name: string;
  calls: number;
  errors: number;
  destructive_calls: number;
  average_duration_ms: number;
}

export interface ZcodeSessionSummary {
  id: string;
  title: string;
  project_id: string;
  project_path: string;
  model: string | null;
  mode: string | null;
  outcome: string | null;
  created_at_ms: number;
  updated_at_ms: number;
  message_count: number;
  token_count: number;
  additions: number;
  deletions: number;
  files_changed: number;
}

export interface ZcodeAgent {
  session_id: string;
  title: string;
  project_path: string;
  project_name: string;
  model: string | null;
  mode: string | null;
  pid: number;
  owner_id: string;
  status: string;
  started_at_ms: number;
  can_stop: boolean;
  stop_reason: string | null;
}

export interface ZcodeOverview {
  source_path: string;
  range: ZcodeRange;
  totals: ZcodeTotals;
  daily: ZcodeDailyPoint[];
  models: ZcodeModelUsage[];
  tools: ZcodeToolUsage[];
  recent_sessions: ZcodeSessionSummary[];
  active_agents: ZcodeAgent[];
}

export interface ZcodeProject {
  id: string;
  name: string;
  path: string;
  session_count: number;
  task_count: number;
  total_tokens: number;
  last_active_ms: number;
  models: string[];
}

export interface ZcodePromptEntry {
  id: string;
  session_id: string | null;
  session_title: string;
  project_id: string;
  project_path: string;
  text: string;
  kind: string;
  time_created_ms: number;
  attachment_count: number;
}

export interface ZcodePromptPage {
  source_path: string;
  entries: ZcodePromptEntry[];
  total: number;
  has_more: boolean;
}

export interface ZcodeTranscriptMessage {
  id: string;
  role: string;
  text: string;
  model: string | null;
  provider: string | null;
  time_created_ms: number;
  input_tokens: number;
  output_tokens: number;
  reasoning_tokens: number;
  cache_read_tokens: number;
  tool_names: string[];
}

export interface ZcodeTranscript {
  session: ZcodeSessionSummary;
  messages: ZcodeTranscriptMessage[];
  truncated: boolean;
}

export interface ZcodeTranscriptPage {
  source_path: string;
  sessions: ZcodeSessionSummary[];
  total: number;
  has_more: boolean;
}

export interface ZcodeTodo {
  session_id: string;
  session_title: string;
  project_path: string;
  content: string;
  status: string;
  priority: string;
  position: number;
  updated_at_ms: number;
}

export interface ZcodeAutomation {
  id: string;
  title: string;
  prompt: string;
  cron_expression: string;
  project_path: string;
  model: string | null;
  mode: string | null;
  enabled: boolean;
  running: boolean;
  run_count: number;
  next_run_at_ms: number | null;
  last_run_at_ms: number | null;
  last_error: string | null;
}

export interface ZcodePlansAndTodos {
  source_path: string;
  todos: ZcodeTodo[];
  automations: ZcodeAutomation[];
}

export interface ZcodeTextFile {
  path: string;
  exists: boolean;
  content: string;
  scope: string;
}

export interface ZcodeConfigSnapshot {
  path: string;
  exists: boolean;
  raw: string;
}

export interface ZcodeHookSnapshot {
  path: string;
  exists: boolean;
  raw: string;
  hook_count: number;
}

export interface ZcodeSkill {
  name: string;
  path: string;
  scope: string;
  has_scripts: boolean;
  has_resources: boolean;
}

export interface ZcodeProjectPermission {
  project_path: string;
  mode: string;
  session_count: number;
  last_active_ms: number;
}

export interface ZcodeControlSnapshot {
  source_path: string;
  active_agents: ZcodeAgent[];
  permissions: ZcodeProjectPermission[];
}

export interface ZcodeStopOutcome {
  session_id: string;
  pid: number;
  result: string;
  message: string;
}

export function getZcodeOverview(range: ZcodeRange): Promise<ZcodeOverview> {
  return invoke<ZcodeOverview>("get_zcode_overview", { range });
}

export function getZcodeProjects(): Promise<ZcodeProject[]> {
  return invoke<ZcodeProject[]>("get_zcode_projects");
}

export function getZcodePromptHistory(
  query: string,
  projectPath: string | null,
  offset: number,
  pageSize = 100,
): Promise<ZcodePromptPage> {
  return invoke<ZcodePromptPage>("get_zcode_prompt_history", {
    query: query || null,
    projectPath,
    offset,
    pageSize,
  });
}

export function listZcodeTranscriptSessions(
  query: string,
  projectPath: string | null,
  offset: number,
  pageSize = 100,
): Promise<ZcodeTranscriptPage> {
  return invoke<ZcodeTranscriptPage>("list_zcode_transcript_sessions", {
    query: query || null,
    projectPath,
    offset,
    pageSize,
  });
}

export function readZcodeTranscript(sessionId: string): Promise<ZcodeTranscript> {
  return invoke<ZcodeTranscript>("read_zcode_transcript", { sessionId });
}

export function getZcodePlansAndTodos(): Promise<ZcodePlansAndTodos> {
  return invoke<ZcodePlansAndTodos>("get_zcode_plans_and_todos");
}

export function readZcodeInstructions(projectPath: string | null): Promise<ZcodeTextFile> {
  return invoke<ZcodeTextFile>("read_zcode_instructions", { projectPath });
}

export function writeZcodeInstructions(
  projectPath: string | null,
  content: string,
): Promise<ZcodeTextFile> {
  return invoke<ZcodeTextFile>("write_zcode_instructions", { projectPath, content });
}

export function readZcodeConfigSnapshot(): Promise<ZcodeConfigSnapshot> {
  return invoke<ZcodeConfigSnapshot>("read_zcode_config_snapshot");
}

export function writeZcodeConfigSnapshot(raw: string): Promise<ZcodeConfigSnapshot> {
  return invoke<ZcodeConfigSnapshot>("write_zcode_config_snapshot", { raw });
}

export function getZcodeHooks(): Promise<ZcodeHookSnapshot> {
  return invoke<ZcodeHookSnapshot>("get_zcode_hooks");
}

export function listZcodeSkills(projectPath: string | null): Promise<ZcodeSkill[]> {
  return invoke<ZcodeSkill[]>("list_zcode_skills", { projectPath });
}

export function readZcodeSkillFile(path: string): Promise<ZcodeTextFile> {
  return invoke<ZcodeTextFile>("read_zcode_skill_file", { path });
}

export function getZcodeControlSnapshot(): Promise<ZcodeControlSnapshot> {
  return invoke<ZcodeControlSnapshot>("get_zcode_control_snapshot");
}

export function getZcodeAgents(): Promise<ZcodeAgent[]> {
  return invoke<ZcodeAgent[]>("get_zcode_agents");
}

export function stopZcodeAgents(sessionIds: string[]): Promise<ZcodeStopOutcome[]> {
  return invoke<ZcodeStopOutcome[]>("stop_zcode_agents", { sessionIds });
}

export function stopAllZcodeAgents(): Promise<ZcodeStopOutcome[]> {
  return invoke<ZcodeStopOutcome[]>("stop_all_zcode_agents");
}
