import { invoke } from "@tauri-apps/api/core";
import type {
  UniversalCapability,
  AgentDefinition,
  Preset,
  ImportableAgent,
  AgentImportResult,
} from "./types";

export interface CodexActivity {
  working_conversations: number;
  working_helpers: number;
  waiting: number;
  idle: number;
  errored: number;
}

export function getCodexActivity(): Promise<CodexActivity> {
  return invoke<CodexActivity>("get_codex_activity");
}

export async function getAllCapabilities(): Promise<UniversalCapability[]> {
  return invoke<UniversalCapability[]>("get_all_capabilities");
}

export async function getAllAgents(): Promise<AgentDefinition[]> {
  return invoke<AgentDefinition[]>("get_all_agents");
}

export async function getCapabilitiesByType(
  capabilityType: string
): Promise<UniversalCapability[]> {
  return invoke<UniversalCapability[]>("get_capabilities_by_type", {
    capabilityType,
  });
}

export async function searchCapabilities(
  query: string
): Promise<UniversalCapability[]> {
  return invoke<UniversalCapability[]>("search_capabilities", { query });
}

export async function searchAgents(query: string): Promise<AgentDefinition[]> {
  return invoke<AgentDefinition[]>("search_agents", { query });
}

export async function saveAgent(agent: AgentDefinition): Promise<AgentDefinition> {
  return invoke<AgentDefinition>("save_agent", { agent });
}

export async function deleteAgent(id: string): Promise<void> {
  return invoke<void>("delete_agent", { id });
}

export async function previewImportAgents(
  path: string,
  includeCodex = false
): Promise<ImportableAgent[]> {
  return invoke<ImportableAgent[]>("preview_import_agents", { path, includeCodex });
}

export async function importAgentsFromDir(
  path: string,
  selectedPaths: string[],
  includeCodex = false,
  renameOnConflict = false
): Promise<AgentImportResult> {
  return invoke<AgentImportResult>("import_agents_from_dir", {
    path,
    selectedPaths,
    includeCodex,
    renameOnConflict,
  });
}

export async function getPresets(): Promise<Preset[]> {
  return invoke<Preset[]>("get_presets");
}

export async function savePreset(preset: Preset): Promise<Preset> {
  return invoke<Preset>("save_preset", { preset });
}

export async function updatePreset(preset: Preset): Promise<Preset> {
  return invoke<Preset>("update_preset", { preset });
}

export async function deletePreset(id: string): Promise<void> {
  return invoke<void>("delete_preset", { id });
}

export async function addCapabilityToPreset(presetId: string, capabilityId: string): Promise<Preset> {
  return invoke<Preset>("add_capability_to_preset", { presetId, capabilityId });
}

export async function removeCapabilityFromPreset(presetId: string, capabilityId: string): Promise<Preset> {
  return invoke<Preset>("remove_capability_from_preset", { presetId, capabilityId });
}

export interface NotesEntry {
  name: string;
  relative_path: string;
  is_folder: boolean;
}

export async function listNotesEntries(relativePath: string): Promise<NotesEntry[]> {
  return invoke<NotesEntry[]>("list_notes_entries", { relativePath });
}

export async function readNoteContent(relativePath: string): Promise<string> {
  return invoke<string>("read_note_content", { relativePath });
}

export async function writeNoteContent(relativePath: string, content: string): Promise<void> {
  return invoke<void>("write_note_content", { relativePath, content });
}

export async function createNotesFolder(parentRelativePath: string, name: string): Promise<NotesEntry> {
  return invoke<NotesEntry>("create_notes_folder", { parentRelativePath: parentRelativePath, name });
}

export async function createNotesFile(parentRelativePath: string, name: string): Promise<NotesEntry> {
  return invoke<NotesEntry>("create_notes_file", { parentRelativePath: parentRelativePath, name });
}

export async function renameNotesEntry(relativePath: string, newName: string): Promise<NotesEntry> {
  return invoke<NotesEntry>("rename_notes_entry", { relativePath, newName });
}

export async function deleteNotesEntry(relativePath: string): Promise<void> {
  return invoke<void>("delete_notes_entry", { relativePath });
}

export async function moveNotesEntry(relativePath: string, newParentRelativePath: string): Promise<NotesEntry> {
  return invoke<NotesEntry>("move_notes_entry", { relativePath, newParentRelativePath });
}

export interface DiffEntry {
  file_path: string;
  change_type: "add" | "modify" | "remove";
  current_content: string | null;
  proposed_content: string;
}

export interface DeployResultResponse {
  success: boolean;
  files_written: string[];
  errors: string[];
  warnings: string[];
}

export type ClaudeSettingsTarget = "local" | "project" | "user";

export async function previewDeploy(
  projectPath: string,
  adapterId: string,
  capabilityIds: string[],
  agentIds: string[],
  claudeSettingsTarget?: ClaudeSettingsTarget,
  globalDeploy?: boolean
): Promise<DiffEntry[]> {
  return invoke<DiffEntry[]>("preview_deploy", {
    projectPath,
    adapterId,
    capabilityIds,
    agentIds,
    claudeSettingsTarget: claudeSettingsTarget ?? null,
    globalDeploy: globalDeploy ?? false,
  });
}

export async function executeDeploy(
  projectPath: string,
  adapterId: string,
  capabilityIds: string[],
  agentIds: string[],
  strategies: Record<string, string>,
  claudeSettingsTarget?: ClaudeSettingsTarget,
  globalDeploy?: boolean
): Promise<DeployResultResponse> {
  return invoke<DeployResultResponse>("execute_deploy", {
    projectPath,
    adapterId,
    capabilityIds,
    agentIds,
    strategies,
    claudeSettingsTarget: claudeSettingsTarget ?? null,
    globalDeploy: globalDeploy ?? false,
  });
}

export interface RecentProject {
  name: string;
  path: string;
  last_opened: string;
}

export interface DetectedAdapter {
  id: string;
  name: string;
  capabilities: {
    mcp: boolean;
    rules: boolean;
    skills: boolean;
    hooks: boolean;
    plugins: boolean;
    agents: boolean;
  };
}

export async function selectProjectFolder(): Promise<string | null> {
  return invoke<string | null>("select_project_folder");
}

export async function openInApp(path: string, app: string): Promise<void> {
  return invoke<void>("open_in_app", { path, app });
}

export async function detectAdapters(projectPath: string): Promise<DetectedAdapter[]> {
  return invoke<DetectedAdapter[]>("detect_adapters", { projectPath });
}

export async function getRecentProjects(): Promise<RecentProject[]> {
  return invoke<RecentProject[]>("get_recent_projects");
}

export interface ProjectWithMcp {
  path: string;
  name: string;
}

export async function listProjectsWithMcp(): Promise<ProjectWithMcp[]> {
  return invoke<ProjectWithMcp[]>("list_projects_with_mcp");
}

export async function addRecentProject(projectPath: string): Promise<RecentProject[]> {
  return invoke<RecentProject[]>("add_recent_project", { projectPath });
}

export async function removeRecentProject(projectPath: string): Promise<RecentProject[]> {
  return invoke<RecentProject[]>("remove_recent_project", { projectPath });
}

export interface GeneralSettings {
  theme: string;
  launch_at_login: boolean;
  username: string;
}

export interface RegistrySettings {
  github_repo: string;
  github_branch: string;
  poll_interval_minutes: number;
  auto_update: boolean;
  last_sync: string | null;
}

export interface DeploySettings {
  default_strategy: string;
  create_backups: boolean;
  default_adapters: string[];
}

export interface SecretsInfo {
  count: number;
}

export interface AnalyticsSettings {
  refresh_interval_minutes: number;
  /** Show Anthropic experimental usage windows (omelette, tangelo, …) on Claude analytics */
  claude_experimental_features?: boolean;
  /** Native macOS notifications when usage limits change state */
  limit_notifications_enabled?: boolean;
}

/** Provider ids that can be surfaced in the tray popover, in canonical display order. */
export const ALL_TRAY_PROVIDER_IDS = [
  "claude-code",
  "cursor",
  "codex",
  "zcode",
  "gemini",
  "kimi",
  "deepseek",
  "opencode",
] as const;

export interface TraySettings {
  /** Provider ids to show in the tray popover. */
  providers: string[];
}

export interface AppSettings {
  general: GeneralSettings;
  registry: RegistrySettings;
  deploy: DeploySettings;
  secrets: SecretsInfo;
  analytics: AnalyticsSettings;
  tray: TraySettings;
}

export async function getSettings(): Promise<AppSettings> {
  return invoke<AppSettings>("get_settings");
}

export async function updateSettings(settings: AppSettings): Promise<AppSettings> {
  return invoke<AppSettings>("update_settings", { settings });
}

export async function updateGeneralSettings(general: GeneralSettings): Promise<AppSettings> {
  return invoke<AppSettings>("update_general_settings", { general });
}

export async function updateRegistrySettings(registry: RegistrySettings): Promise<AppSettings> {
  return invoke<AppSettings>("update_registry_settings", { registry });
}

export async function updateDeploySettings(deploy: DeploySettings): Promise<AppSettings> {
  return invoke<AppSettings>("update_deploy_settings", { deploy });
}

export async function updateAnalyticsSettings(analytics: AnalyticsSettings): Promise<AppSettings> {
  return invoke<AppSettings>("update_analytics_settings", { analytics });
}

export async function updateTraySettings(tray: TraySettings): Promise<AppSettings> {
  return invoke<AppSettings>("update_tray_settings", { tray });
}

export async function getUsername(): Promise<string> {
  return invoke<string>("get_username");
}

export async function getAuthorId(): Promise<string> {
  return invoke<string>("get_author_id");
}

export interface BackupInfo {
  backup_id: string;
  adapter_id: string;
  timestamp: number;
  file_count: number;
}

export async function createProjectBackup(
  projectPath: string,
  adapterId: string,
  files: string[]
): Promise<string> {
  return invoke<string>("create_project_backup", {
    projectPath,
    adapterId,
    files,
  });
}

export async function restoreProjectBackup(backupId: string): Promise<string[]> {
  return invoke<string[]>("restore_project_backup", { backupId });
}

export async function getProjectBackups(projectPath: string): Promise<BackupInfo[]> {
  return invoke<BackupInfo[]>("get_project_backups", { projectPath });
}

export async function cleanupBackups(retentionDays: number): Promise<number> {
  return invoke<number>("cleanup_backups", { retentionDays });
}

export async function deleteProjectBackup(backupId: string): Promise<void> {
  return invoke<void>("delete_project_backup", { backupId });
}

export async function runBackupCleanupOnLaunch(): Promise<number> {
  return invoke<number>("run_backup_cleanup_on_launch");
}

export interface SyncConfig {
  repo_url: string;
  branch: string;
  polling_interval_minutes: number;
  auto_update: boolean;
  github_pat: string | null;
}

export interface SyncState {
  last_etag: string | null;
  last_sync_time: string | null;
  last_error: string | null;
  is_syncing: boolean;
  capabilities_count: number;
  agents_count: number;
}

export interface SyncResult {
  success: boolean;
  message: string;
  new_capabilities: number;
  new_agents: number;
  updated: boolean;
}

export async function syncRegistryNow(config: SyncConfig): Promise<SyncResult> {
  return invoke<SyncResult>("sync_registry_now", { config });
}

export async function getSyncStatus(): Promise<SyncState> {
  return invoke<SyncState>("get_sync_status");
}

export async function startRegistryPolling(config: SyncConfig): Promise<void> {
  return invoke<void>("start_registry_polling", { config });
}

export async function stopRegistryPolling(): Promise<void> {
  return invoke<void>("stop_registry_polling");
}

export async function isRegistryPollingActive(): Promise<boolean> {
  return invoke<boolean>("is_registry_polling_active");
}

export async function getCommunityRegistryDir(): Promise<string> {
  return invoke<string>("get_community_registry_dir");
}

export interface GlobalConfigInfo {
  mcp_servers: string[];
  has_config: boolean;
}

export async function getGlobalConfig(adapterId: string): Promise<GlobalConfigInfo> {
  return invoke<GlobalConfigInfo>("get_global_config", { adapterId });
}

export async function saveCustomCapability(
  capability: UniversalCapability,
  originalId?: string
): Promise<UniversalCapability> {
  return invoke<UniversalCapability>("save_custom_capability", {
    original_id: originalId ?? null,
    capability,
  });
}

export async function deleteCustomCapability(id: string, capabilityType: string): Promise<void> {
  return invoke<void>("delete_custom_capability", { id, capabilityType });
}

export async function getCustomCapabilitiesDir(): Promise<string> {
  return invoke<string>("get_custom_capabilities_dir");
}

export async function listCustomCapabilities(): Promise<string[]> {
  return invoke<string[]>("list_custom_capabilities");
}

export interface ProjectDeployment {
  adapter: string;
  capability_ids: string[];
  agent_ids: string[];
  timestamp: string;
}

export interface ProjectInfo {
  path: string;
  name: string;
  last_deployed: string | null;
  deployments_count: number;
  detected_adapters: string[];
  capabilities_count: number;
  agents_count: number;
}

export interface AdapterStatus {
  id: string;
  name: string;
  has_config: boolean;
  config_path: string;
}

export interface ProjectDetail {
  path: string;
  name: string;
  last_deployed: string | null;
  deployments: ProjectDeployment[];
  detected_adapters: AdapterStatus[];
  deployed_capabilities: string[];
  deployed_agents: string[];
  is_tracked?: boolean;
}

export async function getAllProjects(): Promise<ProjectInfo[]> {
  return invoke<ProjectInfo[]>("get_all_projects");
}

export async function getProjectDetail(projectPath: string): Promise<ProjectDetail | null> {
  return invoke<ProjectDetail | null>("get_project_detail", { projectPath });
}

export async function addProject(projectPath: string, name: string): Promise<ProjectInfo> {
  return invoke<ProjectInfo>("add_project", { projectPath, name });
}

export async function removeProject(projectPath: string): Promise<void> {
  return invoke<void>("remove_project", { projectPath });
}

export async function recordDeployment(
  projectPath: string,
  adapter: string,
  capabilityIds: string[],
  agentIds: string[]
): Promise<void> {
  return invoke<void>("record_deployment", { projectPath, adapter, capabilityIds, agentIds });
}

export async function openProjectInFinder(projectPath: string): Promise<void> {
  return invoke<void>("open_project_in_finder", { projectPath });
}

export async function openProjectInCursor(projectPath: string): Promise<void> {
  return invoke<void>("open_project_in_cursor", { projectPath });
}

export async function openProjectInVscode(projectPath: string): Promise<void> {
  return invoke<void>("open_project_in_vscode", { projectPath });
}

export async function openProjectInTerminal(projectPath: string): Promise<void> {
  return invoke<void>("open_project_in_terminal", { projectPath });
}

export async function startClaudeInProject(projectPath: string): Promise<void> {
  return invoke<void>("start_claude_in_project", { projectPath });
}

export async function startKimiInProject(projectPath: string): Promise<void> {
  return invoke<void>("start_kimi_in_project", { projectPath });
}

// ── Kimi Code Analytics V2 (local) ──────────────────────────────────────────

export interface KimiModelInfo {
  id: string;
  provider: string | null;
  model: string | null;
  max_context_size: number | null;
  capabilities: string[];
}

export interface KimiProjectStat {
  project_path: string;
  project_name: string;
  sessions: number;
  messages: number;
  context_tokens_peak: number;
  last_activity: string | null;
  last_session_id: string | null;
}

export interface KimiPromptEntry {
  content: string;
  project_path: string;
  project_name: string;
}

export interface KimiPromptHistoryPage {
  entries: KimiPromptEntry[];
  total_count: number;
  page: number;
  page_size: number;
}

export interface KimiDailyActivity {
  date: string;
  message_count: number;
  session_count: number;
  tool_call_count: number;
}

export interface KimiRateLimitWindow {
  provider_id: string;
  label: string;
  used_percent: number;
  remaining_percent: number;
  resets_at: string | null;
  resets_in_seconds: number | null;
  window_seconds: number | null;
}

export type KimiLimitState =
  | { kind: "healthy" }
  | { kind: "approaching"; worst_pct: number; label: string; resets_at: string | null }
  | { kind: "reached"; used_pct: number; cap: number | null; resets_at: string | null }
  | { kind: "rate_limited"; retry_after_secs: number | null; message: string }
  | { kind: "unauthenticated"; message: string }
  | { kind: string };

export interface KimiMoonshotBalance {
  available: number;
  voucher: number;
  cash: number;
  currency: string;
}

export interface KimiV2Overview {
  connected: boolean;
  connection_method: string;
  default_model: string | null;
  total_sessions: number;
  total_messages: number;
  user_messages: number;
  assistant_messages: number;
  total_turns: number;
  context_tokens_peak: number;
  active_now: number;
  hour_counts: number[];
  daily_activity: KimiDailyActivity[];
  first_session_date: string | null;
  active_days: number;
  total_days: number;
  longest_streak: number;
  current_streak: number;
  most_active_weekday: string | null;
  peak_hour: number | null;
  projects: KimiProjectStat[];
  models: KimiModelInfo[];
  usage_connected: boolean;
  usage_connection_method: string;
  rate_limits: KimiRateLimitWindow[];
  limit_state: KimiLimitState | null;
  auth_mode: string;
  moonshot_balance: KimiMoonshotBalance | null;
  moonshot_source: string;
}

export async function getKimiV2Overview(
  timeRange: string,
  forceRefresh: boolean
): Promise<KimiV2Overview> {
  return invoke<KimiV2Overview>("get_kimi_v2_overview", { timeRange, forceRefresh });
}

export async function getKimiV2PromptHistory(
  query: string | null,
  page: number,
  pageSize: number
): Promise<KimiPromptHistoryPage> {
  return invoke<KimiPromptHistoryPage>("get_kimi_v2_prompt_history", { query, page, pageSize });
}

export async function getKimiV2ConnectionStatus(): Promise<boolean> {
  return invoke<boolean>("get_kimi_v2_connection_status");
}

// ── DeepSeek Harness (dsh) Analytics V2 (local) ─────────────────────────────

export interface DeepSeekWorkspaceStat {
  path: string;
  title: string;
  sessions: number;
  turns: number;
  steps: number;
  tokens: number;
  last_activity: string | null;
}

export interface DeepSeekSessionStat {
  session_id: string;
  title: string;
  workspace_path: string;
  workspace_name: string;
  created_at: string;
  turns: number;
  steps: number;
  tokens: number;
}

export interface DeepSeekBalance {
  available: number;
  currency: string;
}

export interface DeepSeekV2Overview {
  connected: boolean;
  connection_method: string;
  default_model: string | null;
  default_model_reasoning_effort: string | null;
  total_sessions: number;
  total_turns: number;
  total_steps: number;
  total_tokens: number;
  total_llm_ms: number;
  total_tool_ms: number;
  active_now: number;
  hour_counts: number[];
  daily_activity: KimiDailyActivity[];
  first_session_date: string | null;
  active_days: number;
  total_days: number;
  longest_streak: number;
  current_streak: number;
  most_active_weekday: string | null;
  peak_hour: number | null;
  workspaces: DeepSeekWorkspaceStat[];
  recent_sessions: DeepSeekSessionStat[];
  auth_mode: string;
  balance: DeepSeekBalance | null;
  balance_connected: boolean;
}

export async function getDeepSeekV2Overview(
  timeRange: string,
  forceRefresh: boolean
): Promise<DeepSeekV2Overview> {
  return invoke<DeepSeekV2Overview>("get_deepseek_v2_overview", { timeRange, forceRefresh });
}

export async function getDeepSeekV2ConnectionStatus(): Promise<boolean> {
  return invoke<boolean>("get_deepseek_v2_connection_status");
}

// ── Kimi Code Instructions (AGENTS.md, per-project) ──────────────────────────

export interface KimiInstructionFile {
  project_path: string;
  project_name: string;
  abs_path: string;
  exists: boolean;
  size_bytes: number | null;
  modified: string | null;
}

export async function listKimiInstructionFiles(): Promise<KimiInstructionFile[]> {
  return invoke<KimiInstructionFile[]>("list_kimi_instruction_files");
}

export async function readKimiInstruction(absPath: string): Promise<string> {
  return invoke<string>("read_kimi_instruction", { absPath });
}

export async function writeKimiInstruction(absPath: string, content: string): Promise<void> {
  return invoke("write_kimi_instruction", { absPath, content });
}

// ── Kimi Permissions & Control ───────────────────────────────────────────────

export interface KimiLoopControl {
  max_steps_per_turn: number | null;
  max_retries_per_step: number | null;
  reserved_context_size: number | null;
  compaction_trigger_ratio: number | null;
}

export interface KimiSessionApproval {
  session_id: string;
  project_name: string;
  yolo: boolean;
  afk: boolean;
  auto_approve_actions: string[];
}

export interface KimiControlSettings {
  default_model: string | null;
  default_yolo: boolean;
  default_thinking: boolean;
  default_plan_mode: boolean;
  loop_control: KimiLoopControl;
  models: KimiModelInfo[];
  sessions_approval: KimiSessionApproval[];
}

export async function getKimiControlSettings(): Promise<KimiControlSettings> {
  return invoke<KimiControlSettings>("get_kimi_control_settings");
}

export async function setKimiDefaultModel(modelId: string): Promise<void> {
  return invoke("set_kimi_default_model", { modelId });
}

export async function setKimiControlFlag(flag: string, value: boolean): Promise<void> {
  return invoke("set_kimi_control_flag", { flag, value });
}

export type KimiConfigValueType = "bool" | "int" | "float" | "string" | "array";

export interface KimiConfigEntry {
  key: string;
  value_type: KimiConfigValueType;
  value: string;
  editable: boolean;
}

export interface KimiConfigSection {
  section: string | null;
  entries: KimiConfigEntry[];
}

export async function getKimiConfigTunables(): Promise<KimiConfigSection[]> {
  return invoke<KimiConfigSection[]>("get_kimi_config_tunables");
}

export async function setKimiConfigValue(
  section: string | null,
  key: string,
  rawValue: string,
  valueType: KimiConfigValueType
): Promise<void> {
  return invoke("set_kimi_config_value", { section, key, rawValue, valueType });
}

// ── Kimi Prompt History (own sidebar section) ───────────────────────────────

export interface KimiPromptHistoryEntry {
  display: string;
  timestamp: string;
  timestamp_ms: number;
  project?: string;
  project_name?: string;
  session_id?: string;
}

export interface KimiPromptHistoryResult {
  entries: KimiPromptHistoryEntry[];
  total: number;
}

export interface KimiPromptHistoryStats {
  total: number;
}

export async function getKimiPromptHistory(limit: number, offset: number): Promise<KimiPromptHistoryResult> {
  return invoke<KimiPromptHistoryResult>("get_kimi_prompt_history", { limit, offset });
}

export async function searchKimiPromptHistory(query: string): Promise<KimiPromptHistoryEntry[]> {
  return invoke<KimiPromptHistoryEntry[]>("search_kimi_prompt_history", { query });
}

export async function getKimiPromptStats(): Promise<KimiPromptHistoryStats> {
  return invoke<KimiPromptHistoryStats>("get_kimi_prompt_stats");
}

export async function buildKimiResumeCommand(sessionId: string, project?: string): Promise<string> {
  return invoke<string>("build_kimi_resume_command", { sessionId, project: project ?? null });
}

export async function startKimiSession(sessionId: string, project?: string): Promise<void> {
  return invoke("start_kimi_session", { sessionId, project: project ?? null });
}

// ── DeepSeek Prompt History (own sidebar section) ────────────────────────────
// NOTE: dsh has no resume-by-id CLI, so — unlike Kimi — there is no
// buildResumeCommand/startSession pair here.

export interface DeepSeekPromptEntry {
  display: string;
  timestamp: string;
  timestamp_ms: number;
  project?: string;
  project_name?: string;
  session_id?: string;
}

export interface DeepSeekPromptHistoryPage {
  entries: DeepSeekPromptEntry[];
  total: number;
}

export interface DeepSeekPromptHistoryStats {
  total: number;
}

export async function getDeepSeekPromptHistory(
  limit: number,
  offset: number
): Promise<DeepSeekPromptHistoryPage> {
  return invoke<DeepSeekPromptHistoryPage>("get_deepseek_prompt_history", { limit, offset });
}

export async function searchDeepSeekPromptHistory(query: string): Promise<DeepSeekPromptEntry[]> {
  return invoke<DeepSeekPromptEntry[]>("search_deepseek_prompt_history", { query });
}

export async function getDeepSeekPromptStats(): Promise<DeepSeekPromptHistoryStats> {
  return invoke<DeepSeekPromptHistoryStats>("get_deepseek_prompt_stats");
}

export interface InstalledItem {
  name: string;
  item_type: string;
  adapter_id: string;
  adapter_name: string;
}

export async function getProjectInstalledItems(projectPath: string): Promise<InstalledItem[]> {
  return invoke<InstalledItem[]>("get_project_installed_items", { projectPath });
}

export async function removeProjectItem(
  projectPath: string,
  itemName: string,
  itemType: string,
  adapterId: string,
): Promise<void> {
  return invoke<void>("remove_project_item", { projectPath, itemName, itemType, adapterId });
}

export interface ExportedPreset {
  id: string;
  name: string;
  description: string;
  capability_ids: string[];
  tags: string[];
}

export interface ExportData {
  version: string;
  exported_at: string;
  capabilities: UniversalCapability[];
  agents: AgentDefinition[];
  presets: ExportedPreset[];
}

export interface ImportConflict {
  item_type: string;
  item_id: string;
  message: string;
}

export interface ImportResult {
  success: boolean;
  message: string;
  capabilities_imported: number;
  agents_imported: number;
  presets_imported: number;
  conflicts: ImportConflict[];
}

export async function exportData(
  capabilityIds: string[],
  agentIds: string[],
  presetIds: string[],
  outputPath: string
): Promise<void> {
  return invoke<void>("export_data", { capabilityIds, agentIds, presetIds, outputPath });
}

export async function importData(
  data: ExportData,
  renameConflicts: boolean
): Promise<ImportResult> {
  return invoke<ImportResult>("import_data", { data, renameConflicts });
}

export async function validateImportData(jsonString: string): Promise<ExportData> {
  return invoke<ExportData>("validate_import_data", { jsonString });
}


export interface DriftFile {
  path: string;
  relative_path: string;
  change_type: string;
  expected_hash: string | null;
  current_hash: string | null;
}

export interface DriftInfo {
  has_drift: boolean;
  files: DriftFile[];
}

export interface DriftDiff {
  expected: string;
  current: string;
}

export async function detectDrift(projectPath: string): Promise<DriftInfo> {
  return invoke<DriftInfo>("detect_drift", { projectPath });
}

export async function acceptDrift(projectPath: string): Promise<void> {
  return invoke<void>("accept_drift", { projectPath });
}

export async function restoreDrift(projectPath: string): Promise<void> {
  return invoke<void>("restore_drift", { projectPath });
}

export async function getDriftDiff(projectPath: string, filePath: string): Promise<DriftDiff | null> {
  return invoke<DriftDiff | null>("get_drift_diff", { projectPath, filePath });
}

export interface AgentMemory {
  agent_name: string;
  path: string;
  size_bytes: number;
  file_count: number;
}

export async function listAgentMemory(projectPath: string): Promise<AgentMemory[]> {
  return invoke<AgentMemory[]>("list_agent_memory", { projectPath });
}

export async function listGlobalAgentMemory(): Promise<AgentMemory[]> {
  return invoke<AgentMemory[]>("list_global_agent_memory");
}

export async function clearAgentMemory(memoryPath: string): Promise<void> {
  return invoke<void>("clear_agent_memory", { memoryPath });
}

export async function clearAllAgentMemory(projectPath: string): Promise<void> {
  return invoke<void>("clear_all_agent_memory", { projectPath });
}

export async function clearAllGlobalMemory(): Promise<void> {
  return invoke<void>("clear_all_global_memory");
}

export async function readProjectMemory(projectPath: string): Promise<string> {
  return invoke<string>("read_project_memory", { projectPath });
}

export async function writeProjectMemory(projectPath: string, content: string): Promise<void> {
  return invoke<void>("write_project_memory", { projectPath, content });
}

export interface MemoryFileEntry {
  name: string;
  path: string;
  size_bytes: number;
  modified_at: number;
}

export async function listMemoryFiles(projectPath: string | null): Promise<MemoryFileEntry[]> {
  return invoke<MemoryFileEntry[]>("list_memory_files", { projectPath });
}

export async function readMemoryFile(filePath: string): Promise<string> {
  return invoke<string>("read_memory_file", { filePath });
}

export async function writeMemoryFile(filePath: string, content: string): Promise<void> {
  return invoke<void>("write_memory_file", { filePath, content });
}

export async function createMemoryFile(projectPath: string | null, filename: string): Promise<MemoryFileEntry> {
  return invoke<MemoryFileEntry>("create_memory_file", { projectPath, filename });
}

export async function deleteMemoryFile(filePath: string): Promise<void> {
  return invoke<void>("delete_memory_file", { filePath });
}

export interface SecretInfo {
  key: string;
  has_value: boolean;
  reserved: boolean;
}

export async function storeSecret(key: string, value: string): Promise<void> {
  return invoke<void>("store_secret", { key, value });
}

export async function getSecret(key: string): Promise<string | null> {
  return invoke<string | null>("get_secret", { key });
}

export async function deleteSecret(key: string): Promise<void> {
  return invoke<void>("delete_secret", { key });
}

export async function listSecrets(): Promise<SecretInfo[]> {
  return invoke<SecretInfo[]>("list_secrets");
}

export async function getSecretsCount(): Promise<number> {
  return invoke<number>("get_secrets_count");
}

export async function readClaudeSettings(): Promise<string> {
  return invoke<string>("read_claude_settings");
}

export async function writeClaudeSettings(content: string): Promise<void> {
  return invoke<void>("write_claude_settings", { content });
}

export type ClaudeCodeProvider = "anthropic" | "ollama";

export interface ClaudeCodeSettings {
  provider: ClaudeCodeProvider;
  ollama_base_url: string;
  ollama_model: string;
  ollama_auth_token: string;
}

export async function getClaudeCodeSettings(): Promise<ClaudeCodeSettings> {
  return invoke<ClaudeCodeSettings>("get_claude_code_settings");
}

export async function applyClaudeCodeProvider(cc: ClaudeCodeSettings): Promise<unknown> {
  return invoke("apply_claude_code_provider", { cc });
}

export async function testOllamaConnection(baseUrl: string): Promise<boolean> {
  return invoke<boolean>("test_ollama_connection", { baseUrl });
}

export async function launchClaudeViaOllama(model: string): Promise<void> {
  return invoke<void>("launch_claude_via_ollama", { model });
}

export async function readClaudeMemory(): Promise<string> {
  return invoke<string>("read_claude_memory");
}

export async function writeClaudeMemory(content: string): Promise<void> {
  return invoke<void>("write_claude_memory", { content });
}

export async function readClaudeDesktopConfig(): Promise<string> {
  return invoke<string>("read_claude_desktop_config");
}

export async function writeClaudeDesktopConfig(content: string): Promise<void> {
  return invoke<void>("write_claude_desktop_config", { content });
}

export async function getClaudeDesktopConfigPath(): Promise<string> {
  return invoke<string>("get_claude_desktop_config_path");
}

export async function readGlobalConfigRaw(adapterId: string): Promise<string> {
  return invoke<string>("read_global_config_raw", { adapterId });
}

export async function writeGlobalConfigRaw(adapterId: string, content: string): Promise<void> {
  return invoke<void>("write_global_config_raw", { adapterId, content });
}

export async function addGlobalMcpServer(
  adapterId: string,
  name: string,
  config: Record<string, unknown>
): Promise<void> {
  return invoke<void>("add_global_mcp_server", { adapterId, name, config });
}

export async function removeGlobalMcpServer(adapterId: string, name: string): Promise<void> {
  return invoke<void>("remove_global_mcp_server", { adapterId, name });
}

export interface DiscoveredCapability {
  name: string;
  description: string;
  transport: string;
  command: string;
  args: string[];
  url: string;
  env: Record<string, unknown>;
  source: string;
  adapter_id: string;
  adapter_ids: string[];
}

export async function discoverCapabilities(): Promise<DiscoveredCapability[]> {
  return invoke<DiscoveredCapability[]>("discover_capabilities");
}

export interface DiscoveredSkill {
  name: string;
  description: string;
  source: string;
  adapter_ids: string[];
  managed: boolean;
  tags: string[];
}

export async function discoverSkills(): Promise<DiscoveredSkill[]> {
  return invoke<DiscoveredSkill[]>("discover_skills");
}

export interface DiscoveredPlugin {
  name: string;
  marketplace: string;
  description: string;
  version: string;
  enabled: boolean;
  scope: string;
  author: string;
  homepage: string;
  skill_count: number;
  source: string;
}

export async function discoverPlugins(): Promise<DiscoveredPlugin[]> {
  return invoke<DiscoveredPlugin[]>("discover_plugins");
}

export interface UsageData {
  input_tokens?: number;
  cache_read_input_tokens?: number;
  cache_creation_input_tokens?: number;
  output_tokens?: number;
}

export interface ProjectUsageRecord {
  uuid: string;
  timestamp: string;
  model?: string;
  usage?: UsageData;
  project_path?: string | null;
}

export async function readProjectUsageFiles(): Promise<ProjectUsageRecord[]> {
  return invoke<ProjectUsageRecord[]>("read_project_usage_files");
}

// --- AI Code Attribution ---

export interface ScoredCommit {
  commit_hash: string;
  branch_name: string;
  scored_at: number;
  lines_added?: number;
  lines_deleted?: number;
  tab_lines_added?: number;
  tab_lines_deleted?: number;
  composer_lines_added?: number;
  composer_lines_deleted?: number;
  human_lines_added?: number;
  human_lines_deleted?: number;
  blank_lines_added?: number;
  blank_lines_deleted?: number;
  commit_message?: string;
  commit_date?: string;
  ai_percentage: number;
}

export interface AiCodeSummary {
  total_commits: number;
  avg_ai_percentage: number;
  total_composer_lines: number;
  total_human_lines: number;
  total_lines_added: number;
  total_lines_deleted: number;
}

export interface ConversationSummary {
  conversation_id: string;
  title?: string;
  tldr?: string;
  overview?: string;
  summary_bullets?: string;
  model?: string;
  mode?: string;
  updated_at: number;
}

export interface FileTypeBreakdown {
  file_extension: string;
  source: string;
  count: number;
}

export async function getAiCommitScores(limit?: number, offset?: number): Promise<ScoredCommit[]> {
  return invoke<ScoredCommit[]>("get_ai_commit_scores", { limit: limit ?? null, offset: offset ?? null });
}

export async function getAiCodeSummary(): Promise<AiCodeSummary> {
  return invoke<AiCodeSummary>("get_ai_code_summary");
}

export async function getConversationSummaries(limit?: number, offset?: number): Promise<ConversationSummary[]> {
  return invoke<ConversationSummary[]>("get_conversation_summaries", { limit: limit ?? null, offset: offset ?? null });
}

export async function getAiFileTypeBreakdown(): Promise<FileTypeBreakdown[]> {
  return invoke<FileTypeBreakdown[]>("get_ai_file_type_breakdown");
}

export async function getAiTrackingModelBreakdown(): Promise<Record<string, number>> {
  return invoke<Record<string, number>>("get_ai_tracking_model_breakdown");
}

// --- Cursor Projects ---

export interface CursorProjectTotals {
  sessions: number;
  input_tokens: number;
  output_tokens: number;
  cost_cents: number;
  requests: number;
  lines_added: number;
  lines_removed: number;
  files_changed: number;
  commit_count: number;
}

export interface CursorProjectStat {
  path: string;
  name: string;
  sessions: number;
  input_tokens: number;
  output_tokens: number;
  cost_cents: number;
  requests: number;
  lines_added: number;
  lines_removed: number;
  files_changed: number;
  commit_count: number;
  ai_line_pct: number;
  mcp_count: number;
  plan_count: number;
  last_activity: string | null;
  repo_path: string | null;
}

export interface CursorProjectsOverview {
  projects: CursorProjectStat[];
  unattributed_commits: number;
  unresolved_sessions: number;
  commit_resolution_pending: boolean;
  totals: CursorProjectTotals;
}

export interface CursorComposerSummary {
  composer_id: string;
  name: string | null;
  model: string | null;
  context_usage_percent: number | null;
  lines_added: number;
  lines_removed: number;
  files_changed: number;
  input_tokens: number;
  output_tokens: number;
  is_subagent: boolean;
  is_archived: boolean;
  resolution_source: string;
  transcript_path: string | null;
  last_updated_at: string | null;
  created_at: string | null;
}

export interface CursorProjectCommit {
  commit_hash: string;
  branch_name: string;
  commit_message: string | null;
  commit_date: string | null;
  ai_percentage: number;
  lines_added: number | null;
  lines_deleted: number | null;
  tab_lines_added: number | null;
  tab_lines_deleted: number | null;
}

export interface CursorGeneration {
  unix_ms: number;
  generation_uuid: string;
  kind: string;
  text_description: string | null;
}

export interface CursorMcpEntry {
  server_identifier: string;
  server_name: string | null;
  status_summary: string | null;
}

export interface CursorPlanSummary {
  name: string;
  file_path: string;
  total_todos: number;
  completed_todos: number;
}

export interface CursorProjectDetail {
  path: string;
  name: string;
  sessions: CursorComposerSummary[];
  commits: CursorProjectCommit[];
  model_mix: Record<string, number>;
  generations: CursorGeneration[];
  mcps: CursorMcpEntry[];
  plans: CursorPlanSummary[];
}

export async function getCursorProjectsOverview(forceRefresh?: boolean): Promise<CursorProjectsOverview> {
  return invoke<CursorProjectsOverview>("get_cursor_projects_overview", { forceRefresh: forceRefresh ?? null });
}

export async function getCursorProjectDetail(projectPath: string): Promise<CursorProjectDetail> {
  return invoke<CursorProjectDetail>("get_cursor_project_detail", { projectPath });
}

export async function startCursorInProject(projectPath: string): Promise<void> {
  return invoke<void>("start_cursor_in_project", { projectPath });
}

// --- Session Stats ---

export interface LongestSession {
  session_id: string;
  duration: number;
  message_count: number;
  timestamp: string;
}

export interface DailyActivity {
  date: string;
  message_count: number;
  session_count: number;
  tool_call_count: number;
}

export interface ModelUsageEntry {
  input_tokens: number;
  output_tokens: number;
  cache_read_input_tokens: number;
  cache_creation_input_tokens: number;
  cost_usd: number;
  context_window: number;
  max_output_tokens: number;
  web_search_requests: number;
}

export interface SessionStats {
  total_sessions: number;
  total_messages: number;
  longest_session?: LongestSession;
  hour_counts: number[];
  daily_activity: DailyActivity[];
  model_usage: Record<string, ModelUsageEntry>;
  first_session_date?: string;
  total_cost_usd: number;
}

export async function getClaudeSessionStats(): Promise<SessionStats> {
  return invoke<SessionStats>("get_claude_session_stats");
}

// --- Prompt History ---

export interface PromptEntry {
  display: string;
  timestamp: string;
  timestamp_ms: number;
  project?: string;
  project_name?: string;
  session_id?: string;
}

export interface PromptStats {
  total: number;
  projects: string[];
}

export async function getPromptHistory(limit?: number, offset?: number): Promise<PromptEntry[]> {
  return invoke<PromptEntry[]>("get_prompt_history", { limit: limit ?? null, offset: offset ?? null });
}

export async function searchPromptHistory(query: string): Promise<PromptEntry[]> {
  return invoke<PromptEntry[]>("search_prompt_history", { query });
}

export async function getPromptStats(): Promise<PromptStats> {
  return invoke<PromptStats>("get_prompt_stats");
}

export async function buildResumeCommand(sessionId: string, project?: string): Promise<string> {
  return invoke<string>("build_resume_command", { sessionId, project: project ?? null });
}

export async function startClaudeSession(sessionId: string, project?: string): Promise<void> {
  return invoke("start_claude_session", { sessionId, project: project ?? null });
}

// --- Transcripts ---

export interface TranscriptSession {
  session_id: string;
  project_name: string;
  source: string;
  modified_at: string;
  file_size_bytes: number;
  file_path: string;
  missing_file: boolean;
}

export interface TranscriptMessage {
  role: string;
  content: string;
  line_index: number;
}

export async function listTranscriptSessions(): Promise<TranscriptSession[]> {
  return invoke<TranscriptSession[]>("list_transcript_sessions");
}

export async function readTranscript(filePath: string, limit?: number, offset?: number): Promise<TranscriptMessage[]> {
  return invoke<TranscriptMessage[]>("read_transcript", { filePath, limit: limit ?? null, offset: offset ?? null });
}

export async function searchTranscripts(query: string): Promise<TranscriptSession[]> {
  return invoke<TranscriptSession[]>("search_transcripts", { query });
}

export interface MatchLocation {
  line_index: number;
  byte_offset: number;
  preview: string;
  role: string;
}

export interface ReplaceResult {
  count: number;
  backup_path: string | null;
}

export async function readTranscriptRaw(filePath: string): Promise<string> {
  return invoke<string>("read_transcript_raw", { filePath });
}

export async function searchTranscriptMatches(filePath: string, query: string): Promise<MatchLocation[]> {
  return invoke<MatchLocation[]>("search_transcript_matches", { filePath, query });
}

export async function replaceInTranscript(
  filePath: string,
  find: string,
  replace: string,
  createBackup: boolean
): Promise<ReplaceResult> {
  return invoke<ReplaceResult>("replace_in_transcript", { filePath, find, replace, createBackup });
}

export async function saveTranscriptRaw(
  filePath: string,
  content: string,
  createBackup: boolean
): Promise<string | null> {
  return invoke<string | null>("save_transcript_raw", { filePath, content, createBackup });
}

export async function updateTranscriptMessage(
  filePath: string,
  lineIndex: number,
  newText: string,
  createBackup: boolean
): Promise<string | null> {
  return invoke<string | null>("update_transcript_message", {
    filePath,
    lineIndex,
    newText,
    createBackup,
  });
}

export async function openTranscriptInTextEditor(filePath: string): Promise<void> {
  return invoke<void>("open_in_text_editor", { filePath });
}

export async function deleteTranscriptBackup(backupPath: string): Promise<void> {
  return invoke<void>("delete_transcript_backup", { backupPath });
}

export async function pruneTranscriptBackups(): Promise<number> {
  return invoke<number>("prune_transcript_backups");
}

// --- Kimi Transcripts (read-only) ---

export interface KimiTranscriptSession {
  session_id: string;
  project_path: string;
  project_name: string;
  title: string;
  message_count: number;
  first_activity: string | null;
  last_activity: string | null;
}

export interface KimiTranscriptMessage {
  role: string;
  content: string;
  timestamp: string | null;
}

export async function listKimiTranscriptSessions(): Promise<KimiTranscriptSession[]> {
  return invoke<KimiTranscriptSession[]>("list_kimi_transcript_sessions");
}

export async function readKimiTranscript(
  sessionId: string,
  projectPath?: string
): Promise<KimiTranscriptMessage[]> {
  return invoke<KimiTranscriptMessage[]>("read_kimi_transcript", {
    sessionId,
    projectPath: projectPath ?? null,
  });
}

export async function searchKimiTranscripts(query: string): Promise<KimiTranscriptSession[]> {
  return invoke<KimiTranscriptSession[]>("search_kimi_transcripts", { query });
}

// --- DeepSeek Transcripts (read-only) ---

export interface DeepSeekTranscriptSession {
  session_id: string;
  workspace_path: string;
  workspace_name: string;
  title: string;
  message_count: number;
  first_activity: string | null;
  last_activity: string | null;
}

export interface DeepSeekTranscriptMessage {
  role: string;
  content: string;
  timestamp: string | null;
}

export async function listDeepSeekTranscriptSessions(): Promise<DeepSeekTranscriptSession[]> {
  return invoke<DeepSeekTranscriptSession[]>("list_deepseek_transcript_sessions");
}

export async function readDeepSeekTranscript(
  sessionId: string,
  workspacePath?: string
): Promise<DeepSeekTranscriptMessage[]> {
  return invoke<DeepSeekTranscriptMessage[]>("read_deepseek_transcript", {
    sessionId,
    workspacePath: workspacePath ?? null,
  });
}

export async function searchDeepSeekTranscripts(query: string): Promise<DeepSeekTranscriptSession[]> {
  return invoke<DeepSeekTranscriptSession[]>("search_deepseek_transcripts", { query });
}

// --- DeepSeek Plans & Todos ---

export interface DeepSeekTodoItem {
  title: string;
  status: string;
}

export interface DeepSeekTodoGroup {
  session_id: string;
  workspace_path: string;
  workspace_name: string;
  title: string;
  todos: DeepSeekTodoItem[];
}

export interface DeepSeekPlan {
  session_id: string;
  workspace_path: string;
  workspace_name: string;
  title: string;
  active: boolean;
  wanted: string | null;
  running: string | null;
}

export async function listDeepSeekTodoGroups(): Promise<DeepSeekTodoGroup[]> {
  return invoke<DeepSeekTodoGroup[]>("list_deepseek_todo_groups");
}

export async function listDeepSeekPlans(): Promise<DeepSeekPlan[]> {
  return invoke<DeepSeekPlan[]>("list_deepseek_plans");
}

// --- DeepSeek Instructions (AGENTS.md, per-workspace) ---

export interface DeepSeekInstructionFile {
  project_path: string;
  project_name: string;
  abs_path: string;
  exists: boolean;
  size_bytes: number | null;
  modified: string | null;
}

export async function listDeepSeekInstructionFiles(): Promise<DeepSeekInstructionFile[]> {
  return invoke<DeepSeekInstructionFile[]>("list_deepseek_instruction_files");
}

export async function readDeepSeekInstruction(absPath: string): Promise<string> {
  return invoke<string>("read_deepseek_instruction", { absPath });
}

export async function writeDeepSeekInstruction(absPath: string, content: string): Promise<void> {
  return invoke("write_deepseek_instruction", { absPath, content });
}

// --- DeepSeek Permissions & Control ---

export interface DeepSeekSessionPolicy {
  session_id: string;
  workspace_name: string;
  permission_preset: string | null;
  sandbox_mode: string | null;
  approval_policy: string | null;
}

export interface DeepSeekControlSettings {
  provider: string | null;
  model: string | null;
  reasoning_effort: string | null;
  model_options: string[];
  reasoning_options: string[];
  sessions_policies: DeepSeekSessionPolicy[];
  other_settings: string[];
}

export async function getDeepSeekControlSettings(): Promise<DeepSeekControlSettings> {
  return invoke<DeepSeekControlSettings>("get_deepseek_control_settings");
}

export async function setDeepSeekDefaultModel(model: string): Promise<void> {
  return invoke("set_deepseek_default_model", { model });
}

export async function setDeepSeekReasoningEffort(effort: string): Promise<void> {
  return invoke("set_deepseek_reasoning_effort", { effort });
}

// --- Kimi Plans & Todos ---

export interface KimiPlan {
  slug: string;
  name: string;
  path: string;
  size_bytes: number;
  modified: string | null;
}

export interface KimiTodoItem {
  title: string;
  status: string;
}

export interface KimiTodoGroup {
  session_id: string;
  project_path: string;
  project_name: string;
  title: string;
  plan_slug: string | null;
  todos: KimiTodoItem[];
}

export async function listKimiPlans(): Promise<KimiPlan[]> {
  return invoke<KimiPlan[]>("list_kimi_plans");
}

export async function readKimiPlan(path: string): Promise<string> {
  return invoke<string>("read_kimi_plan", { path });
}

export async function listKimiTodoGroups(): Promise<KimiTodoGroup[]> {
  return invoke<KimiTodoGroup[]>("list_kimi_todo_groups");
}

// --- Extensions ---

export interface ClaudePlugin {
  name: string;
  version: string;
  scope: string;
  project_path?: string;
  installed_at: string;
  last_updated: string;
  enabled: boolean;
}

export interface CursorExtension {
  id: string;
  name: string;
  version: string;
  publisher: string;
  installed_timestamp?: number;
  source: string;
  is_builtin: boolean;
}

export interface CursorPlugin {
  name: string;
  path: string;
}

export async function listClaudePlugins(): Promise<ClaudePlugin[]> {
  return invoke<ClaudePlugin[]>("list_claude_plugins");
}

export async function listCursorExtensions(): Promise<CursorExtension[]> {
  return invoke<CursorExtension[]>("list_cursor_extensions");
}

export async function listCursorPlugins(): Promise<CursorPlugin[]> {
  return invoke<CursorPlugin[]>("list_cursor_plugins");
}

export async function toggleClaudePlugin(pluginName: string, enabled: boolean): Promise<void> {
  return invoke<void>("toggle_claude_plugin", { pluginName, enabled });
}

// --- Plans & Todos ---

export interface PlanEntry {
  name: string;
  source: string;
  file_path: string;
  overview: string;
  modified_at: string;
}

export interface TodoItem {
  content: string;
  status: string;
  source: string;
  session_id?: string;
}

export interface TodoStats {
  total: number;
  pending: number;
  in_progress: number;
  completed: number;
}

export async function listPlans(): Promise<PlanEntry[]> {
  return invoke<PlanEntry[]>("list_plans");
}

export async function listProjectPlans(projectPath: string): Promise<PlanEntry[]> {
  return invoke<PlanEntry[]>("list_project_plans", { projectPath });
}

export async function readPlan(filePath: string): Promise<string> {
  return invoke<string>("read_plan", { filePath });
}

export async function deletePlanFile(filePath: string): Promise<void> {
  return invoke<void>("delete_plan_file", { filePath });
}

/** Returns the list of plan paths the user has hidden from the Debate page
 * (file stays on disk; just filtered client-side). */
export async function listHiddenDebatePlans(): Promise<string[]> {
  return invoke<string[]>("list_hidden_debate_plans");
}

/** Hide a plan from the Debate page without deleting the file on disk. */
export async function hidePlanFromDebate(filePath: string): Promise<void> {
  return invoke<void>("hide_plan_from_debate", { filePath });
}

/** Un-hide a single previously-hidden plan path. */
export async function unhidePlanFromDebate(filePath: string): Promise<void> {
  return invoke<void>("unhide_plan_from_debate", { filePath });
}

/** Clear the entire hidden-plans list — show everything again. */
export async function clearHiddenDebatePlans(): Promise<void> {
  return invoke<void>("clear_hidden_debate_plans");
}

export async function listTodos(projectPath?: string | null): Promise<TodoItem[]> {
  return invoke<TodoItem[]>("list_todos", { projectPath: projectPath ?? null });
}

export async function getTodoStats(projectPath?: string | null): Promise<TodoStats> {
  return invoke<TodoStats>("get_todo_stats", { projectPath: projectPath ?? null });
}

// --- Permissions ---

export interface ClaudePermissions {
  allow: string[];
  deny: string[];
  enabled_plugins: Record<string, boolean>;
  skip_dangerous_mode: boolean;
  additional_directories?: string[];
  default_mode?: string;
  always_thinking_enabled?: boolean;
  auto_memory_enabled?: boolean;
  include_git_instructions?: boolean;
  disable_all_hooks?: boolean;
  disable_agent_view?: boolean;
  disable_skill_shell_execution?: boolean;
  disable_remote_control?: boolean;
  fast_mode_per_session_opt_in?: boolean;
  respect_gitignore?: boolean;
  show_thinking_summaries?: boolean;
  effort_level?: string;
  model?: string;
  auto_updates_channel?: string;
  editor_mode?: string;
  view_mode?: string;
  default_shell?: string;
  plans_directory?: string;
  cleanup_period_days?: number;
  claude_md_excludes?: string[];
  available_models?: string[];
  status_line_command?: string;
  status_line_padding?: number;
}

export interface CursorPermissions {
  allow: string[];
  deny: string[];
}

export interface ClaudeProjectFilePermissions {
  allow: string[];
  deny: string[];
}

export interface ClaudeProjectPermissions {
  settings: ClaudeProjectFilePermissions;
  settings_local: ClaudeProjectFilePermissions;
}

export async function getClaudePermissions(): Promise<ClaudePermissions> {
  return invoke<ClaudePermissions>("get_claude_permissions");
}

export async function updateClaudePermissions(payload: ClaudePermissions): Promise<void> {
  return invoke<void>("update_claude_permissions", { payload });
}

export interface PolicyRestriction {
  key: string;
  allowed: boolean;
}

export async function getClaudePolicy(): Promise<PolicyRestriction[]> {
  return invoke<PolicyRestriction[]>("get_claude_policy");
}

export async function updateClaudePolicy(key: string, allowed: boolean): Promise<void> {
  return invoke<void>("update_claude_policy", { key, allowed });
}

export async function getClaudeProjectPermissions(projectPath: string): Promise<ClaudeProjectPermissions> {
  return invoke<ClaudeProjectPermissions>("get_claude_project_permissions", { projectPath });
}

export async function updateClaudeProjectPermissions(
  projectPath: string,
  file: "settings" | "settings_local",
  allow: string[],
  deny: string[]
): Promise<void> {
  return invoke<void>("update_claude_project_permissions", { projectPath, file, allow, deny });
}

export async function getCursorPermissions(): Promise<CursorPermissions> {
  return invoke<CursorPermissions>("get_cursor_permissions");
}

export async function updateCursorPermissions(allow: string[], deny: string[]): Promise<void> {
  return invoke<void>("update_cursor_permissions", { allow, deny });
}

// --- GitHub Skill Fetch ---

export interface FetchedSkill {
  name: string;
  description: string;
  license?: string;
  allowed_tools?: string[];
  model?: string;
  context?: string;
  agent?: string;
  argument_hint?: string;
  files: import("./types").SkillFile[];
  has_scripts: boolean;
  rate_limit_remaining?: number;
  rate_limit_reset?: number;
}

export interface OfficialSkillEntry {
  name: string;
  description: string;
  github_url: string;
  has_scripts: boolean;
  file_count: number;
}

export async function fetchGithubSkill(url: string, githubToken?: string): Promise<FetchedSkill> {
  return invoke<FetchedSkill>("fetch_github_skill", {
    url,
    githubToken: githubToken ?? null,
  });
}

export async function getOfficialSkillsIndex(forceRefresh: boolean, githubToken?: string): Promise<OfficialSkillEntry[]> {
  return invoke<OfficialSkillEntry[]>("get_official_skills_index", {
    forceRefresh,
    githubToken: githubToken ?? null,
  });
}

// --- OpenClaw Skills Registry ---

export interface OpenClawSkillEntry {
  name: string;
  display_name: string;
  description: string;
  category: string;
  author: string;
  author_github: string;
  github_url: string;
  github_stars: number;
  has_scripts: boolean;
  file_count: number;
  tags: string[];
  version: string;
  license: string;
  compatible_adapters: string[];
}

export async function getOpenClawSkillsIndex(forceRefresh: boolean, minStars?: number): Promise<OpenClawSkillEntry[]> {
  return invoke<OpenClawSkillEntry[]>("get_openclaw_skills_index", {
    forceRefresh,
    minStars: minStars ?? null,
  });
}

export async function searchOpenClawSkills(query: string, minStars?: number): Promise<OpenClawSkillEntry[]> {
  return invoke<OpenClawSkillEntry[]>("search_openclaw_skills", {
    query,
    minStars: minStars ?? null,
  });
}

// --- MCP Tool Discovery ---

export interface McpServerConfig {
  transport?: string;
  command?: string;
  args?: string[];
  url?: string;
  serverUrl?: string;
  env?: Record<string, string>;
  headers?: Record<string, string>;
}

/** Unified tool discovery — auto-detects stdio/http/sse transport */
export async function discoverMcpTools(config: McpServerConfig): Promise<import("./types").McpTool[]> {
  return invoke<import("./types").McpTool[]>("discover_mcp_tools", { config });
}

// --- MCP Registry ---

export interface McpRegistryEnvVar {
  name: string;
  description: string;
  is_required: boolean;
  is_secret: boolean;
}

export interface McpRegistryEntry {
  name: string;
  title: string;
  description: string;
  version: string;
  icon_url?: string;
  website_url?: string;
  repository_url?: string;
  transport: string;
  command?: string;
  args: string[];
  url?: string;
  env_vars: McpRegistryEnvVar[];
  is_official: boolean;
}

export interface McpRegistryPage {
  entries: McpRegistryEntry[];
  next_cursor?: string;
  page: number;
}

export async function searchMcpRegistry(query: string, limit?: number, cursor?: string, page?: number): Promise<McpRegistryPage> {
  return invoke<McpRegistryPage>("search_mcp_registry", { query, limit: limit ?? null, cursor: cursor ?? null, page: page ?? null });
}

export async function getMcpRegistryPopular(forceRefresh: boolean, cursor?: string, page?: number): Promise<McpRegistryPage> {
  return invoke<McpRegistryPage>("get_mcp_registry_popular", { forceRefresh, cursor: cursor ?? null, page: page ?? null });
}

/** HTTP-only tool discovery (kept for direct use) */
export async function discoverMcpToolsHttp(
  url: string,
  headers: Record<string, string>,
): Promise<import("./types").McpTool[]> {
  return invoke<import("./types").McpTool[]>("discover_mcp_tools_http", { url, headers });
}

// --- Debate ---

export type DebateProvider = "anthropic" | "openai";
export type DebateRole = "reviewer" | "author";
export type DebateVerdict = "APPROVED" | "REVISE";

export interface DebateModel {
  id: string;
  label: string;
  provider: DebateProvider;
}

/** Catalog the configurator dropdowns offer. First Anthropic, then OpenAI.
 * `id` is sent verbatim as the API `model` field — keep these matching the
 * provider's published model IDs. */
export const DEBATE_MODELS: DebateModel[] = [
  { id: "claude-opus-4-7", label: "Claude Opus 4.7", provider: "anthropic" },
  { id: "claude-sonnet-4-6", label: "Claude Sonnet 4.6", provider: "anthropic" },
  { id: "claude-haiku-4-5-20251001", label: "Claude Haiku 4.5", provider: "anthropic" },
  { id: "gpt-5", label: "GPT-5", provider: "openai" },
  { id: "gpt-5-mini", label: "GPT-5 mini", provider: "openai" },
  { id: "gpt-4o", label: "GPT-4o", provider: "openai" },
  { id: "gpt-4o-mini", label: "GPT-4o mini", provider: "openai" },
];

export const DEFAULT_AUTHOR_MODEL_ID = "claude-sonnet-4-6";
export const DEFAULT_REVIEWER_MODEL_ID = "gpt-5";

// ── v2 turn-based engine: shared discriminated unions ──────────────────────

export type DebateSpeaker = "author" | "reviewer";
export type DebateTurnKind = "opening" | "critique" | "response" | "finalize";

/** Structured payload extracted from a turn's raw model output. Discriminated
 * by `kind`. The Rust side serializes this with the same shape; if parsing
 * failed end-to-end, `parsed` is null and `parse_error` carries the message. */
export type ParsedTurn =
  | { kind: "opening"; plan: string }
  | { kind: "critique"; issues: string[]; verdict: "REQUEST_CHANGES" | "APPROVE" }
  | {
      kind: "response";
      accepted: string[];
      rebutted: string[];
      refined_plan: string | null;
    }
  | { kind: "finalize"; plan: string; caveats: string[] };

// ── v2 turn-based engine: events ────────────────────────────────────────────

export interface DebateTurnStartEvent {
  debate_id: string;
  /** 1-indexed sequential position in the turn stream. */
  index: number;
  speaker: DebateSpeaker;
  kind: DebateTurnKind;
  model: string;
  /** Exact `system` prompt sent to the model for this turn. */
  system_prompt: string;
  /** First-turn `user` content sent for this turn. */
  user_prompt: string;
}

export interface DebateTokenEvent {
  debate_id: string;
  /** Matches the originating turn's `index`. */
  index: number;
  text: string;
}

export interface DebateTurnCompleteEvent {
  debate_id: string;
  index: number;
  speaker: DebateSpeaker;
  kind: DebateTurnKind;
  raw_text: string;
  /** Null when both the initial parse and the corrective retry failed. */
  parsed: ParsedTurn | null;
  parse_error: string | null;
  input_tokens: number;
  output_tokens: number;
}

/** Emitted once per tool invocation made by either the author or reviewer.
 * Fires AFTER the tool runs so the payload includes the result preview. The
 * full output (truncated to ≤ 2 KiB) is persisted on the turn record. */
export interface DebateToolCallEvent {
  debate_id: string;
  /** Matches the originating turn's `index`. */
  index: number;
  /** Informational — used purely for display ("Author called …"). */
  role: DebateSpeaker;
  tool: string;
  input_preview: string;
  output_preview: string;
  is_error: boolean;
}

export interface DebateCompleteEvent {
  debate_id: string;
  final_plan: string;
  /** Auto-saved next to the original as `<basename>_v<N>.md`. Empty when no save was possible. */
  refined_plan_path: string;
  /** Reviewer's caveats from the finalize turn. Empty when nothing was flagged. */
  caveats: string[];
  turns_used: number;
  approved: boolean;
  total_input_tokens: number;
  total_output_tokens: number;
  author_input_tokens: number;
  author_output_tokens: number;
  reviewer_input_tokens: number;
  reviewer_output_tokens: number;
  cost_author_usd: number;
  cost_reviewer_usd: number;
  cost_total_usd: number;
}

// ── Legacy round-pair events (back-compat with pre-v2 persisted records) ────
//
// The v2 engine doesn't emit these anymore — they're retained so persisted
// debates that pre-date the rewrite continue to deserialize.

export interface DebateRoundStartEvent {
  debate_id: string;
  round: number;
  total_rounds: number;
  role: DebateRole;
  model: string;
  system_prompt: string;
  user_prompt: string;
}

export interface DebateRoundCompleteEvent {
  debate_id: string;
  round: number;
  role: DebateRole;
  full_text: string;
  verdict?: DebateVerdict;
  input_tokens: number;
  output_tokens: number;
}

// ── Persisted debate history ────────────────────────────────────────────────
// Wire format mirrors the Rust structs in `debate_history.rs` — keep
// snake_case keys verbatim.

/** One sandboxed tool invocation persisted on a debate round. Mirrors
 * `DebateToolCallRecord` in `debate_history.rs`. */
export interface DebateToolCallRecord {
  tool: string;
  /** Compact JSON string of the model's tool input. */
  input: string;
  /** Truncated tool result (≤ 2 KiB). */
  output: string;
  is_error: boolean;
}

/** LEGACY: one author+reviewer "round" persisted by the pre-v2 debate engine.
 * Kept around because old debates on disk still deserialize via this — newer
 * debates leave `DebateRecord.rounds` empty and use `turns` instead. */
export interface DebateRoundRecord {
  round: number;
  role: DebateRole;
  model: string;
  full_text: string;
  verdict?: DebateVerdict | null;
  input_tokens: number;
  output_tokens: number;
  /** Tool invocations the model made during this round (optional for
   * back-compat with debates persisted before the tool feature shipped). */
  tool_calls?: DebateToolCallRecord[];
  /** `system` prompt sent to the model. Empty on old records. */
  system_prompt?: string;
  /** First-turn `user` content. Empty on old records. */
  user_prompt?: string;
}

/** One model turn in the v2 engine. Mirrors the Rust `DebateTurn` struct in
 * `debate_history.rs`. The `parsed` payload is discriminated by `kind`. */
export interface DebateTurn {
  index: number;
  speaker: DebateSpeaker;
  kind: DebateTurnKind;
  model: string;
  raw_text: string;
  /** Null when both the initial parse and the corrective retry failed. */
  parsed: ParsedTurn | null;
  parse_error: string | null;
  input_tokens: number;
  output_tokens: number;
  system_prompt: string;
  user_prompt: string;
  tool_calls: DebateToolCallRecord[];
}

export interface DebateSummary {
  id: string;
  created_at: string;
  plan_path: string;
  plan_name: string;
  /** May be empty for older records or debates with no plan path. */
  project_dir?: string;
  /** Path on disk where the refined plan was auto-saved
   * (`<plan_dir>/<basename>_v<N>.md`). Empty when no save happened. */
  refined_plan_path?: string;
  author_provider: DebateProvider;
  author_model: string;
  reviewer_provider: DebateProvider;
  reviewer_model: string;
  max_rounds: number;
  rounds_used: number;
  /** Total turns executed by the v2 engine. Absent / 0 on legacy summaries —
   * those report `rounds_used` instead. */
  turns_used?: number;
  approved: boolean;
  total_input_tokens: number;
  total_output_tokens: number;
  author_input_tokens: number;
  author_output_tokens: number;
  reviewer_input_tokens: number;
  reviewer_output_tokens: number;
  cost_author_usd: number;
  cost_reviewer_usd: number;
  cost_total_usd: number;
}

export interface DebateRecord extends DebateSummary {
  original_plan: string;
  final_plan: string;
  /** LEGACY: populated only for pre-v2 debates. New records use `turns`. */
  rounds?: DebateRoundRecord[];
  /** v2 turn-based transcript. Empty for legacy records. */
  turns?: DebateTurn[];
  /** Reviewer's caveats from the finalize turn. Empty when nothing was flagged
   * or for legacy records. */
  caveats?: string[];
}

export interface DebateErrorEvent {
  debate_id: string;
  message: string;
}

export interface DebateCredentials {
  anthropic: boolean;
  openai: boolean;
}

export async function startDebate(args: {
  planContent: string;
  planPath: string | null;
  projectDir: string | null;
  authorProvider: DebateProvider;
  authorModel: string;
  reviewerProvider: DebateProvider;
  reviewerModel: string;
  maxRounds: number;
}): Promise<string> {
  return invoke<string>("start_debate", {
    args: {
      plan_content: args.planContent,
      plan_path: args.planPath,
      project_dir: args.projectDir,
      author_provider: args.authorProvider,
      author_model: args.authorModel,
      reviewer_provider: args.reviewerProvider,
      reviewer_model: args.reviewerModel,
      max_rounds: args.maxRounds,
    },
  });
}

export async function cancelDebate(debateId: string): Promise<void> {
  return invoke<void>("cancel_debate", { debate_id: debateId });
}

export async function replacePlanFile(args: {
  debateId: string;
  filePath: string;
  newContent: string;
}): Promise<void> {
  return invoke<void>("replace_plan_file", {
    args: {
      debate_id: args.debateId,
      file_path: args.filePath,
      new_content: args.newContent,
    },
  });
}

export async function saveRefinedPlan(args: {
  targetPath: string;
  content: string;
}): Promise<void> {
  return invoke<void>("save_refined_plan", {
    args: {
      target_path: args.targetPath,
      content: args.content,
    },
  });
}

export async function checkDebateCredentials(): Promise<DebateCredentials> {
  return invoke<DebateCredentials>("check_debate_credentials");
}

export interface DiscoveredPlan {
  name: string;
  source: "claude" | "cursor";
  file_path: string;
  modified_at: string;
}

/** Scan a user-picked project folder for plans inside `.claude/plans/` and
 * `.cursor/plans/`. Used by the Debate page's "Scan project folder" button —
 * the macOS file picker hides dotfolders, so this is the route that actually
 * works for project-local plans. */
export async function discoverProjectPlans(
  projectDir: string
): Promise<DiscoveredPlan[]> {
  return invoke<DiscoveredPlan[]>("discover_project_plans", {
    projectDir,
  });
}

/** Persisted debate history — newest-first. Tolerant of missing/corrupt index. */
export async function listDebates(): Promise<DebateSummary[]> {
  return invoke<DebateSummary[]>("list_debates");
}

export async function getDebate(id: string): Promise<DebateRecord> {
  return invoke<DebateRecord>("get_debate", { id });
}

export async function deleteDebate(id: string): Promise<void> {
  return invoke<void>("delete_debate", { id });
}

// --- Codex read-only history surfaces ---

export interface CodexPromptEntry {
  display: string;
  timestamp: string;
  timestampMs: number;
  project: string | null;
  projectName: string | null;
  sessionId: string;
}

export interface CodexPromptHistoryPage {
  entries: CodexPromptEntry[];
  total: number;
  offset: number;
  limit: number;
  hasMore: boolean;
  sourcePath: string;
  sourceType: string;
  truncated: boolean;
}

export async function getCodexPromptHistory(
  limit?: number,
  offset?: number,
  projectPath?: string | null,
  query?: string
): Promise<CodexPromptHistoryPage> {
  return invoke<CodexPromptHistoryPage>("get_codex_prompt_history", {
    limit: limit ?? null,
    offset: offset ?? null,
    projectPath: projectPath ?? null,
    query: query?.trim() || null,
  });
}

export interface CodexTranscriptSession {
  sessionId: string;
  title: string;
  projectPath: string;
  projectName: string;
  createdAt: string;
  updatedAt: string;
  fileSizeBytes: number;
  archived: boolean;
}

export interface CodexTranscriptSessionPage {
  sessions: CodexTranscriptSession[];
  total: number;
  offset: number;
  limit: number;
  hasMore: boolean;
  sourcePath: string;
  sourceType: string;
  truncated: boolean;
}

export interface CodexTranscriptMessage {
  role: "user" | "assistant";
  content: string;
  timestamp: string | null;
  ordinal: number;
}

export interface CodexTranscriptPage {
  session: CodexTranscriptSession;
  messages: CodexTranscriptMessage[];
  offset: number;
  limit: number;
  hasMore: boolean;
  truncated: boolean;
}

export async function listCodexTranscriptSessions(
  limit?: number,
  offset?: number,
  projectPath?: string | null,
  query?: string
): Promise<CodexTranscriptSessionPage> {
  return invoke<CodexTranscriptSessionPage>("list_codex_transcript_sessions", {
    limit: limit ?? null,
    offset: offset ?? null,
    projectPath: projectPath ?? null,
    query: query?.trim() || null,
  });
}

export async function readCodexTranscript(
  sessionId: string,
  limit?: number,
  offset?: number
): Promise<CodexTranscriptPage> {
  return invoke<CodexTranscriptPage>("read_codex_transcript", {
    sessionId,
    limit: limit ?? null,
    offset: offset ?? null,
  });
}

export interface CodexPlanItem {
  content: string;
  status: string;
}

export interface CodexPlanSnapshot {
  sessionId: string;
  title: string;
  projectPath: string;
  updatedAt: string;
  explanation: string | null;
  items: CodexPlanItem[];
}

export interface CodexTodoItem {
  content: string;
  status: string;
  sessionId: string;
  sessionTitle: string;
  projectPath: string;
  updatedAt: string;
}

export interface CodexPlansAndTodos {
  plans: CodexPlanSnapshot[];
  todos: CodexTodoItem[];
  source: string;
  sourcePath: string;
  sourceType: string;
  truncated: boolean;
}

export async function getCodexPlansAndTodos(
  limit?: number,
  projectPath?: string | null
): Promise<CodexPlansAndTodos> {
  return invoke<CodexPlansAndTodos>("get_codex_plans_and_todos", {
    limit: limit ?? null,
    projectPath: projectPath ?? null,
  });
}

export interface CodexMemoryDocument {
  id: string;
  title: string;
  relativePath: string;
  sizeBytes: number;
  modifiedAt: string;
}

export interface CodexMemoryStatus {
  available: boolean;
  scope: string;
  sourcePath: string;
  sourceType: string;
  description: string;
  warning: string | null;
  documents: CodexMemoryDocument[];
}

export interface CodexMemoryDocumentContent {
  id: string;
  title: string;
  content: string;
  truncated: boolean;
}

export async function getCodexMemoryStatus(
  projectPath?: string | null
): Promise<CodexMemoryStatus> {
  return invoke<CodexMemoryStatus>("get_codex_memory_status", {
    projectPath: projectPath ?? null,
  });
}

export async function readCodexMemoryDocument(
  documentId: string
): Promise<CodexMemoryDocumentContent> {
  return invoke<CodexMemoryDocumentContent>("read_codex_memory_document", {
    documentId,
  });
}

export async function getCodexHomePath(): Promise<string> {
  return invoke<string>("get_codex_home_path");
}

// --- Token Optimizer: Model Routing ---

export interface ModelRoutingMessage {
  timestamp: string;
  model: string | null;
  input_tokens: number;
  output_tokens: number;
  cache_read: number;
  cache_write: number;
  has_thinking: boolean;
  tool_count: number;
  project: string | null;
  current_cost: number;
  haiku_cost: number;
  sonnet_cost: number;
  prompt_preview: string | null;
}

export interface ModelRoutingAnalysis {
  period_days: number;
  messages: ModelRoutingMessage[];
  total_current_cost: number;
  total_messages: number;
  generated_at: string;
}

export async function analyzeModelRouting(days?: number): Promise<ModelRoutingAnalysis> {
  return invoke<ModelRoutingAnalysis>("analyze_model_routing", { days });
}

export interface ClaudeRetentionStatus {
  cleanup_period_days: number | null;
  effective_days: number;
  using_default: boolean;
  sessions_in_history: number;
  transcripts_on_disk: number;
  sessions_pruned: number;
  earliest_session: string | null;
  earliest_transcript: string | null;
}

/**
 * How much Claude Code session history has been pruned by its cleanup job.
 * Deleted transcripts are the only source of per-message token/cost data, so
 * this quantifies what analytics can no longer see.
 */
export async function getClaudeRetentionStatus(): Promise<ClaudeRetentionStatus> {
  return invoke<ClaudeRetentionStatus>("get_claude_retention_status");
}

/** A running Claude Code session (mirrors Rust `commands::claude_agents::ClaudeAgent`). */
export interface ClaudeAgent {
  session_id: string;
  pid: number;
  /** Session name, or the folder name when the session has none. */
  title: string;
  folder: string;
  cwd: string;
  branch: string | null;
  /** Display name such as "Opus 5.5". */
  model: string | null;
  kind: "terminal" | "background" | "vscode" | "desktop";
  status: "working" | "waiting" | "unknown";
  started_at_ms: number;
  /** Estimated from the tokens this session used. */
  cost_usd: number | null;
  context_tokens: number | null;
  context_window: number | null;
  /** False where the app cannot prove the process identity. */
  can_stop: boolean;
}

export interface StopAgentOutcome {
  session_id: string;
  result: "stopped" | "still_running" | "not_found" | "not_allowed" | "failed";
  /** Plain-language text for the user. */
  message: string;
}

/** Running Claude Code sessions on this machine, verified and with details. */
export async function getClaudeAgents(): Promise<ClaudeAgent[]> {
  return invoke<ClaudeAgent[]>("get_claude_agents");
}

/**
 * Stop sessions by id. The backend re-checks each one against Claude Code's
 * own session files and the live process list before signalling it.
 * `force` ends a session immediately instead of asking it to exit cleanly.
 */
export async function stopClaudeAgents(
  sessionIds: string[],
  force = false,
): Promise<StopAgentOutcome[]> {
  return invoke<StopAgentOutcome[]>("stop_claude_agents", { sessionIds, force });
}

export interface CodexAgentNode {
  session_id: string;
  rollout_path: string;
  nickname: string | null;
  agent_path: string | null;
  depth: number;
  parent_id: string | null;
  offsets_len: number;
  started_at: string | null;
  ended_at: string | null;
  model: string | null;
  tool_calls: number;
  messages: number;
  input_tokens: number;
  cached_input_tokens: number;
  output_tokens: number;
  total_tokens: number;
  estimated_cost: number | null;
  file_size_bytes: number;
  tools: [string, number][];
  children: CodexAgentNode[];
}

export interface CodexProjectSummary {
  project_path: string;
  project_name: string;
  sessions: number;
  subagents: number;
  total_tokens: number;
  estimated_cost: number;
  last_active: string | null;
}

export interface CodexProjectsOverview {
  projects: CodexProjectSummary[];
  total_sessions: number;
  total_subagents: number;
  scanned_files: number;
}

export interface CodexTimelineEvent {
  ordinal: number;
  timestamp: string | null;
  kind: string;
  name: string | null;
  preview: string;
  truncated: boolean;
  full_text: string | null;
}

export interface CodexTimelinePage {
  events: CodexTimelineEvent[];
  total: number;
  offset: number;
  has_more: boolean;
}

export async function getCodexProjectsOverview(): Promise<CodexProjectsOverview> {
  return invoke<CodexProjectsOverview>("get_codex_projects_overview");
}

export async function getCodexProjectSessions(projectPath?: string): Promise<CodexAgentNode[]> {
  return invoke<CodexAgentNode[]>("get_codex_project_sessions", { projectPath: projectPath ?? null });
}

export async function getCodexSessionTimeline(
  rolloutPath: string,
  offset = 0,
  limit = 100,
  expandOrdinal?: number,
): Promise<CodexTimelinePage> {
  return invoke<CodexTimelinePage>("get_codex_session_timeline", {
    rolloutPath,
    offset,
    limit,
    expandOrdinal: expandOrdinal ?? null,
  });
}
