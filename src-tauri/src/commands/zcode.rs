use chrono::Utc;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

const MAX_PAGE_SIZE: i64 = 250;
const MAX_TRANSCRIPT_MESSAGES: i64 = 1_000;

#[derive(Debug, Clone, Serialize, Default)]
pub struct ZcodeTotals {
    pub sessions: u64,
    pub messages: u64,
    pub user_messages: u64,
    pub assistant_messages: u64,
    pub turns: u64,
    pub tokens: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub tool_calls: u64,
    pub tool_errors: u64,
    pub projects: u64,
    pub models: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZcodeDailyPoint {
    pub date: String,
    pub sessions: u64,
    pub turns: u64,
    pub tokens: u64,
    pub tool_calls: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZcodeModelUsage {
    pub provider_id: String,
    pub model_id: String,
    pub variant: Option<String>,
    pub requests: u64,
    pub tokens: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub errors: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZcodeToolUsage {
    pub tool_name: String,
    pub calls: u64,
    pub errors: u64,
    pub destructive_calls: u64,
    pub average_duration_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZcodeSessionSummary {
    pub id: String,
    pub title: String,
    pub project_id: String,
    pub project_path: String,
    pub model: Option<String>,
    pub mode: Option<String>,
    pub outcome: Option<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub message_count: u64,
    pub token_count: u64,
    pub additions: u64,
    pub deletions: u64,
    pub files_changed: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZcodeOverview {
    pub source_path: String,
    pub range: String,
    pub totals: ZcodeTotals,
    pub daily: Vec<ZcodeDailyPoint>,
    pub models: Vec<ZcodeModelUsage>,
    pub tools: Vec<ZcodeToolUsage>,
    pub recent_sessions: Vec<ZcodeSessionSummary>,
    pub active_agents: Vec<ZcodeAgent>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZcodeProject {
    pub id: String,
    pub name: String,
    pub path: String,
    pub session_count: u64,
    pub task_count: u64,
    pub total_tokens: u64,
    pub last_active_ms: i64,
    pub models: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZcodePromptEntry {
    pub id: String,
    pub session_id: Option<String>,
    pub session_title: String,
    pub project_id: String,
    pub project_path: String,
    pub text: String,
    pub kind: String,
    pub time_created_ms: i64,
    pub attachment_count: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZcodePromptPage {
    pub source_path: String,
    pub entries: Vec<ZcodePromptEntry>,
    pub total: u64,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZcodeTranscriptMessage {
    pub id: String,
    pub role: String,
    pub text: String,
    pub model: Option<String>,
    pub provider: Option<String>,
    pub time_created_ms: i64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_tokens: u64,
    pub cache_read_tokens: u64,
    pub tool_names: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZcodeTranscript {
    pub session: ZcodeSessionSummary,
    pub messages: Vec<ZcodeTranscriptMessage>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZcodeTranscriptPage {
    pub source_path: String,
    pub sessions: Vec<ZcodeSessionSummary>,
    pub total: u64,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZcodeTodo {
    pub session_id: String,
    pub session_title: String,
    pub project_path: String,
    pub content: String,
    pub status: String,
    pub priority: String,
    pub position: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZcodeAutomation {
    pub id: String,
    pub title: String,
    pub prompt: String,
    pub cron_expression: String,
    pub project_path: String,
    pub model: Option<String>,
    pub mode: Option<String>,
    pub enabled: bool,
    pub running: bool,
    pub run_count: u64,
    pub next_run_at_ms: Option<i64>,
    pub last_run_at_ms: Option<i64>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZcodePlansAndTodos {
    pub source_path: String,
    pub todos: Vec<ZcodeTodo>,
    pub automations: Vec<ZcodeAutomation>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZcodeTextFile {
    pub path: String,
    pub exists: bool,
    pub content: String,
    pub scope: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZcodeConfigSnapshot {
    pub path: String,
    pub exists: bool,
    pub raw: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZcodeHookSnapshot {
    pub path: String,
    pub exists: bool,
    pub raw: String,
    pub hook_count: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZcodeSkill {
    pub name: String,
    pub path: String,
    pub scope: String,
    pub has_scripts: bool,
    pub has_resources: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZcodeProjectPermission {
    pub project_path: String,
    pub mode: String,
    pub session_count: u64,
    pub last_active_ms: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZcodeControlSnapshot {
    pub source_path: String,
    pub active_agents: Vec<ZcodeAgent>,
    pub permissions: Vec<ZcodeProjectPermission>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZcodeAgent {
    pub session_id: String,
    pub title: String,
    pub project_path: String,
    pub project_name: String,
    pub model: Option<String>,
    pub mode: Option<String>,
    pub pid: i32,
    pub owner_id: String,
    pub status: String,
    pub started_at_ms: i64,
    pub can_stop: bool,
    pub stop_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZcodeStopOutcome {
    pub session_id: String,
    pub pid: i32,
    pub result: String,
    pub message: String,
}

fn zcode_home() -> Result<PathBuf, String> {
    if let Some(value) = std::env::var_os("ZCODE_HOME") {
        if !value.is_empty() {
            let path = PathBuf::from(value);
            if !path.is_absolute() {
                return Err("ZCODE_HOME must be an absolute path".to_string());
            }
            return Ok(path);
        }
    }
    dirs::home_dir()
        .map(|home| home.join(".zcode"))
        .ok_or_else(|| "Unable to find the home directory".to_string())
}

fn cli_db_path() -> Result<PathBuf, String> {
    Ok(zcode_home()?.join("cli/db/db.sqlite"))
}

fn tasks_db_path() -> Result<PathBuf, String> {
    Ok(zcode_home()?.join("v2/tasks-index.sqlite"))
}

fn config_path() -> Result<PathBuf, String> {
    Ok(zcode_home()?.join("cli/config.json"))
}

fn open_read_only(path: &Path) -> Result<Connection, String> {
    if !path.is_file() {
        return Err(format!("Zcode data was not found at {}", path.display()));
    }
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| format!("Failed to open {}: {error}", path.display()))?;
    connection
        .busy_timeout(Duration::from_secs(2))
        .map_err(|error| format!("Failed to configure the Zcode database: {error}"))?;
    connection
        .pragma_update(None, "query_only", "ON")
        .map_err(|error| format!("Failed to enable read-only mode: {error}"))?;
    Ok(connection)
}

fn table_exists(connection: &Connection, table: &str) -> bool {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
            [table],
            |row| row.get::<_, i64>(0),
        )
        .map(|value| value == 1)
        .unwrap_or(false)
}

fn require_tables(connection: &Connection, tables: &[&str]) -> Result<(), String> {
    let missing: Vec<_> = tables
        .iter()
        .filter(|table| !table_exists(connection, table))
        .copied()
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "This Zcode database schema is not supported. Missing: {}",
            missing.join(", ")
        ))
    }
}

fn bounded_page_size(value: Option<u64>) -> i64 {
    value.unwrap_or(100).clamp(1, MAX_PAGE_SIZE as u64) as i64
}

fn range_cutoff_ms(range: &str) -> Result<(String, i64), String> {
    let normalized = match range.trim().to_ascii_lowercase().as_str() {
        "7d" => "7d",
        "30d" => "30d",
        "all" | "all_time" => "all",
        _ => return Err("Range must be 7d, 30d, or all".to_string()),
    };
    let now = Utc::now().timestamp_millis();
    let cutoff = match normalized {
        "7d" => now.saturating_sub(7 * 24 * 60 * 60 * 1_000),
        "30d" => now.saturating_sub(30 * 24 * 60 * 60 * 1_000),
        _ => 0,
    };
    Ok((normalized.to_string(), cutoff))
}

fn row_u64(value: i64) -> u64 {
    value.max(0) as u64
}

fn count_query(connection: &Connection, sql: &str, cutoff: i64) -> u64 {
    connection
        .query_row(sql, [cutoff], |row| row.get::<_, i64>(0))
        .map(row_u64)
        .unwrap_or(0)
}

fn json_string(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(ToOwned::to_owned)
}

fn json_u64(value: Option<&Value>) -> u64 {
    value.and_then(Value::as_u64).unwrap_or(0)
}

fn project_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("Unknown project")
        .to_string()
}

fn session_summary_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ZcodeSessionSummary> {
    let permission: Option<String> = row.get(6)?;
    let permission_json = permission
        .as_deref()
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok());
    Ok(ZcodeSessionSummary {
        id: row.get(0)?,
        title: row.get(1)?,
        project_id: row.get(2)?,
        project_path: row.get(3)?,
        model: row.get(4)?,
        mode: row.get::<_, Option<String>>(5)?.or_else(|| {
            permission_json
                .as_ref()
                .and_then(|value| json_string(value, "mode"))
        }),
        outcome: row.get(7)?,
        created_at_ms: row.get(8)?,
        updated_at_ms: row.get(9)?,
        message_count: row_u64(row.get(10)?),
        token_count: row_u64(row.get(11)?),
        additions: row_u64(row.get::<_, Option<i64>>(12)?.unwrap_or(0)),
        deletions: row_u64(row.get::<_, Option<i64>>(13)?.unwrap_or(0)),
        files_changed: row_u64(row.get::<_, Option<i64>>(14)?.unwrap_or(0)),
    })
}

const SESSION_SUMMARY_SQL: &str = "
    SELECT s.id, s.title, s.project_id, s.directory,
           (SELECT mu.model_id FROM model_usage mu WHERE mu.session_id=s.id ORDER BY mu.started_at DESC LIMIT 1),
           (SELECT mu.mode FROM model_usage mu WHERE mu.session_id=s.id AND mu.mode IS NOT NULL ORDER BY mu.started_at DESC LIMIT 1),
           s.permission, s.last_outcome, s.time_created, s.time_updated,
           (SELECT COUNT(*) FROM message m WHERE m.session_id=s.id),
           (SELECT COALESCE(SUM(tu.computed_total_tokens),0) FROM turn_usage tu WHERE tu.session_id=s.id),
           s.summary_additions, s.summary_deletions, s.summary_files
    FROM session s
";

pub(crate) fn build_zcode_overview(range: &str) -> Result<ZcodeOverview, String> {
    let (range, cutoff) = range_cutoff_ms(range)?;
    let path = cli_db_path()?;
    let connection = open_read_only(&path)?;
    require_tables(
        &connection,
        &[
            "session",
            "message",
            "turn_usage",
            "model_usage",
            "tool_usage",
        ],
    )?;

    let totals = ZcodeTotals {
        sessions: count_query(
            &connection,
            "SELECT COUNT(*) FROM session WHERE time_deleted IS NULL AND time_updated >= ?1",
            cutoff,
        ),
        messages: count_query(
            &connection,
            "SELECT COUNT(*) FROM message WHERE time_created >= ?1",
            cutoff,
        ),
        user_messages: count_query(
            &connection,
            "SELECT COUNT(*) FROM message WHERE time_created >= ?1 AND json_extract(data,'$.role')='user'",
            cutoff,
        ),
        assistant_messages: count_query(
            &connection,
            "SELECT COUNT(*) FROM message WHERE time_created >= ?1 AND json_extract(data,'$.role')='assistant'",
            cutoff,
        ),
        turns: count_query(
            &connection,
            "SELECT COUNT(*) FROM turn_usage WHERE started_at >= ?1",
            cutoff,
        ),
        tokens: count_query(
            &connection,
            "SELECT COALESCE(SUM(computed_total_tokens),0) FROM turn_usage WHERE started_at >= ?1",
            cutoff,
        ),
        input_tokens: count_query(
            &connection,
            "SELECT COALESCE(SUM(input_tokens),0) FROM turn_usage WHERE started_at >= ?1",
            cutoff,
        ),
        output_tokens: count_query(
            &connection,
            "SELECT COALESCE(SUM(output_tokens),0) FROM turn_usage WHERE started_at >= ?1",
            cutoff,
        ),
        reasoning_tokens: count_query(
            &connection,
            "SELECT COALESCE(SUM(reasoning_tokens),0) FROM turn_usage WHERE started_at >= ?1",
            cutoff,
        ),
        cache_read_tokens: count_query(
            &connection,
            "SELECT COALESCE(SUM(cache_read_input_tokens),0) FROM turn_usage WHERE started_at >= ?1",
            cutoff,
        ),
        cache_write_tokens: count_query(
            &connection,
            "SELECT COALESCE(SUM(cache_creation_input_tokens),0) FROM turn_usage WHERE started_at >= ?1",
            cutoff,
        ),
        tool_calls: count_query(
            &connection,
            "SELECT COUNT(*) FROM tool_usage WHERE started_at >= ?1",
            cutoff,
        ),
        tool_errors: count_query(
            &connection,
            "SELECT COUNT(*) FROM tool_usage WHERE started_at >= ?1 AND status='error'",
            cutoff,
        ),
        projects: count_query(
            &connection,
            "SELECT COUNT(DISTINCT directory) FROM session WHERE time_deleted IS NULL AND time_updated >= ?1",
            cutoff,
        ),
        models: count_query(
            &connection,
            "SELECT COUNT(DISTINCT model_id) FROM model_usage WHERE started_at >= ?1",
            cutoff,
        ),
    };

    let mut daily_statement = connection
        .prepare(
            "SELECT date(started_at / 1000, 'unixepoch', 'localtime') AS day,
                    COUNT(DISTINCT session_id), COUNT(*),
                    COALESCE(SUM(computed_total_tokens),0),
                    COALESCE(SUM(tool_call_count),0)
             FROM turn_usage WHERE started_at >= ?1
             GROUP BY day ORDER BY day ASC",
        )
        .map_err(|error| format!("Failed to prepare Zcode daily usage: {error}"))?;
    let daily = daily_statement
        .query_map([cutoff], |row| {
            Ok(ZcodeDailyPoint {
                date: row.get(0)?,
                sessions: row_u64(row.get(1)?),
                turns: row_u64(row.get(2)?),
                tokens: row_u64(row.get(3)?),
                tool_calls: row_u64(row.get(4)?),
            })
        })
        .map_err(|error| format!("Failed to read Zcode daily usage: {error}"))?
        .filter_map(Result::ok)
        .collect();

    let mut model_statement = connection
        .prepare(
            "SELECT provider_id, model_id, variant, COUNT(*),
                    COALESCE(SUM(computed_total_tokens),0), COALESCE(SUM(input_tokens),0),
                    COALESCE(SUM(output_tokens),0), COALESCE(SUM(cache_read_input_tokens),0),
                    SUM(CASE WHEN status='error' THEN 1 ELSE 0 END)
             FROM model_usage WHERE started_at >= ?1
             GROUP BY provider_id, model_id, variant
             ORDER BY SUM(computed_total_tokens) DESC",
        )
        .map_err(|error| format!("Failed to prepare Zcode model usage: {error}"))?;
    let models = model_statement
        .query_map([cutoff], |row| {
            Ok(ZcodeModelUsage {
                provider_id: row.get(0)?,
                model_id: row.get(1)?,
                variant: row.get(2)?,
                requests: row_u64(row.get(3)?),
                tokens: row_u64(row.get(4)?),
                input_tokens: row_u64(row.get(5)?),
                output_tokens: row_u64(row.get(6)?),
                cache_read_tokens: row_u64(row.get(7)?),
                errors: row_u64(row.get(8)?),
            })
        })
        .map_err(|error| format!("Failed to read Zcode model usage: {error}"))?
        .filter_map(Result::ok)
        .collect();

    let mut tool_statement = connection
        .prepare(
            "SELECT tool_name, COUNT(*),
                    SUM(CASE WHEN status='error' THEN 1 ELSE 0 END),
                    SUM(CASE WHEN destructive=1 THEN 1 ELSE 0 END),
                    CAST(COALESCE(AVG(duration_ms),0) AS INTEGER)
             FROM tool_usage WHERE started_at >= ?1
             GROUP BY tool_name ORDER BY COUNT(*) DESC LIMIT 20",
        )
        .map_err(|error| format!("Failed to prepare Zcode tool usage: {error}"))?;
    let tools = tool_statement
        .query_map([cutoff], |row| {
            Ok(ZcodeToolUsage {
                tool_name: row.get(0)?,
                calls: row_u64(row.get(1)?),
                errors: row_u64(row.get(2)?),
                destructive_calls: row_u64(row.get(3)?),
                average_duration_ms: row_u64(row.get(4)?),
            })
        })
        .map_err(|error| format!("Failed to read Zcode tool usage: {error}"))?
        .filter_map(Result::ok)
        .collect();

    let recent_sql = format!(
        "{SESSION_SUMMARY_SQL} WHERE s.time_deleted IS NULL AND s.time_updated >= ?1 ORDER BY s.time_updated DESC LIMIT 12"
    );
    let mut recent_statement = connection
        .prepare(&recent_sql)
        .map_err(|error| format!("Failed to prepare Zcode sessions: {error}"))?;
    let recent_sessions = recent_statement
        .query_map([cutoff], session_summary_from_row)
        .map_err(|error| format!("Failed to read Zcode sessions: {error}"))?
        .filter_map(Result::ok)
        .collect();

    Ok(ZcodeOverview {
        source_path: path.to_string_lossy().to_string(),
        range,
        totals,
        daily,
        models,
        tools,
        recent_sessions,
        active_agents: list_verified_agents().unwrap_or_default(),
    })
}

#[tauri::command]
pub async fn get_zcode_overview(range: String) -> Result<ZcodeOverview, String> {
    tauri::async_runtime::spawn_blocking(move || build_zcode_overview(&range))
        .await
        .map_err(|error| format!("Zcode analytics worker failed: {error}"))?
}

#[tauri::command]
pub async fn get_zcode_projects() -> Result<Vec<ZcodeProject>, String> {
    tauri::async_runtime::spawn_blocking(build_zcode_projects)
        .await
        .map_err(|error| format!("Zcode projects worker failed: {error}"))?
}

fn build_zcode_projects() -> Result<Vec<ZcodeProject>, String> {
    let cli = open_read_only(&cli_db_path()?)?;
    require_tables(&cli, &["session", "turn_usage", "model_usage"])?;

    let mut projects: BTreeMap<String, ZcodeProject> = BTreeMap::new();
    let mut statement = cli
        .prepare(
            "SELECT s.project_id, s.directory, COUNT(*), MAX(s.time_updated),
                    COALESCE(SUM((SELECT COALESCE(SUM(tu.computed_total_tokens),0) FROM turn_usage tu WHERE tu.session_id=s.id)),0)
             FROM session s WHERE s.time_deleted IS NULL
             GROUP BY s.project_id, s.directory ORDER BY MAX(s.time_updated) DESC",
        )
        .map_err(|error| format!("Failed to prepare Zcode projects: {error}"))?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
            ))
        })
        .map_err(|error| format!("Failed to read Zcode projects: {error}"))?;
    for row in rows.flatten() {
        let (id, path, sessions, updated, tokens) = row;
        projects.insert(
            path.clone(),
            ZcodeProject {
                id,
                name: project_name(&path),
                path,
                session_count: row_u64(sessions),
                task_count: 0,
                total_tokens: row_u64(tokens),
                last_active_ms: updated,
                models: Vec::new(),
            },
        );
    }

    let mut model_statement = cli
        .prepare(
            "SELECT s.directory, mu.model_id FROM model_usage mu
             JOIN session s ON s.id=mu.session_id
             GROUP BY s.directory, mu.model_id ORDER BY MAX(mu.started_at) DESC",
        )
        .map_err(|error| format!("Failed to prepare Zcode project models: {error}"))?;
    let model_rows = model_statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|error| format!("Failed to read Zcode project models: {error}"))?;
    for (path, model) in model_rows.flatten() {
        if let Some(project) = projects.get_mut(&path) {
            if !project.models.contains(&model) {
                project.models.push(model);
            }
        }
    }

    if let Ok(task_path) = tasks_db_path() {
        if let Ok(tasks) = open_read_only(&task_path) {
            if table_exists(&tasks, "tasks") {
                let mut task_statement = tasks
                    .prepare(
                        "SELECT COALESCE(root_path,workspace_path), COUNT(*), MAX(updated_at)
                         FROM tasks WHERE deleted=0 AND COALESCE(root_path,workspace_path) IS NOT NULL
                         GROUP BY COALESCE(root_path,workspace_path)",
                    )
                    .map_err(|error| format!("Failed to prepare Zcode tasks: {error}"))?;
                let task_rows = task_statement
                    .query_map([], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, i64>(1)?,
                            row.get::<_, i64>(2)?,
                        ))
                    })
                    .map_err(|error| format!("Failed to read Zcode tasks: {error}"))?;
                for (path, count, updated) in task_rows.flatten() {
                    let entry = projects
                        .entry(path.clone())
                        .or_insert_with(|| ZcodeProject {
                            id: path.clone(),
                            name: project_name(&path),
                            path: path.clone(),
                            session_count: 0,
                            task_count: 0,
                            total_tokens: 0,
                            last_active_ms: updated,
                            models: Vec::new(),
                        });
                    entry.task_count = row_u64(count);
                    entry.last_active_ms = entry.last_active_ms.max(updated);
                }
            }
        }
    }

    let mut values: Vec<_> = projects.into_values().collect();
    values.sort_by(|left, right| right.last_active_ms.cmp(&left.last_active_ms));
    Ok(values)
}

#[tauri::command]
pub async fn get_zcode_prompt_history(
    query: Option<String>,
    project_path: Option<String>,
    offset: Option<u64>,
    page_size: Option<u64>,
) -> Result<ZcodePromptPage, String> {
    tauri::async_runtime::spawn_blocking(move || {
        build_zcode_prompt_history(query, project_path, offset, page_size)
    })
    .await
    .map_err(|error| format!("Zcode prompt history worker failed: {error}"))?
}

fn build_zcode_prompt_history(
    query: Option<String>,
    project_path: Option<String>,
    offset: Option<u64>,
    page_size: Option<u64>,
) -> Result<ZcodePromptPage, String> {
    let path = cli_db_path()?;
    let connection = open_read_only(&path)?;
    require_tables(&connection, &["input_history", "session"])?;
    let query = query.unwrap_or_default().trim().to_string();
    let project_path = project_path.unwrap_or_default().trim().to_string();
    let offset = offset.unwrap_or(0).min(i64::MAX as u64) as i64;
    let limit = bounded_page_size(page_size);
    let pattern = format!("%{}%", query.replace('%', "\\%").replace('_', "\\_"));

    let where_sql = "WHERE (?1='' OR ih.text LIKE ?2 ESCAPE '\\') AND (?3='' OR s.directory=?3)";
    let total = connection
        .query_row(
            &format!(
                "SELECT COUNT(*) FROM input_history ih LEFT JOIN session s ON s.id=ih.session_id {where_sql}"
            ),
            params![query, pattern, project_path],
            |row| row.get::<_, i64>(0),
        )
        .map(row_u64)
        .map_err(|error| format!("Failed to count Zcode prompts: {error}"))?;

    let sql = format!(
        "SELECT ih.id, ih.session_id, COALESCE(s.title,''), ih.project_id,
                COALESCE(s.directory,''), ih.text, ih.kind, ih.time_created, ih.attachments
         FROM input_history ih LEFT JOIN session s ON s.id=ih.session_id
         {where_sql} ORDER BY ih.time_created DESC, ih.id DESC LIMIT ?4 OFFSET ?5"
    );
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| format!("Failed to prepare Zcode prompts: {error}"))?;
    let entries = statement
        .query_map(
            params![query, pattern, project_path, limit, offset],
            |row| {
                let attachments: Option<String> = row.get(8)?;
                let attachment_count = attachments
                    .as_deref()
                    .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
                    .and_then(|value| value.as_array().map(|items| items.len() as u64))
                    .unwrap_or(0);
                Ok(ZcodePromptEntry {
                    id: row.get(0)?,
                    session_id: row.get(1)?,
                    session_title: row.get(2)?,
                    project_id: row.get(3)?,
                    project_path: row.get(4)?,
                    text: row.get(5)?,
                    kind: row.get(6)?,
                    time_created_ms: row.get(7)?,
                    attachment_count,
                })
            },
        )
        .map_err(|error| format!("Failed to read Zcode prompts: {error}"))?
        .filter_map(Result::ok)
        .collect::<Vec<_>>();
    Ok(ZcodePromptPage {
        source_path: path.to_string_lossy().to_string(),
        has_more: offset.saturating_add(entries.len() as i64) < total as i64,
        total,
        entries,
    })
}

#[tauri::command]
pub async fn list_zcode_transcript_sessions(
    query: Option<String>,
    project_path: Option<String>,
    offset: Option<u64>,
    page_size: Option<u64>,
) -> Result<ZcodeTranscriptPage, String> {
    tauri::async_runtime::spawn_blocking(move || {
        build_zcode_transcript_sessions(query, project_path, offset, page_size)
    })
    .await
    .map_err(|error| format!("Zcode transcripts worker failed: {error}"))?
}

fn build_zcode_transcript_sessions(
    query: Option<String>,
    project_path: Option<String>,
    offset: Option<u64>,
    page_size: Option<u64>,
) -> Result<ZcodeTranscriptPage, String> {
    let path = cli_db_path()?;
    let connection = open_read_only(&path)?;
    require_tables(
        &connection,
        &["session", "message", "turn_usage", "model_usage"],
    )?;
    let query = query.unwrap_or_default().trim().to_string();
    let project_path = project_path.unwrap_or_default().trim().to_string();
    let pattern = format!("%{}%", query.replace('%', "\\%").replace('_', "\\_"));
    let offset = offset.unwrap_or(0).min(i64::MAX as u64) as i64;
    let limit = bounded_page_size(page_size);
    let where_sql = "WHERE s.time_deleted IS NULL AND (?1='' OR s.title LIKE ?2 ESCAPE '\\' OR s.directory LIKE ?2 ESCAPE '\\') AND (?3='' OR s.directory=?3)";
    let total = connection
        .query_row(
            &format!("SELECT COUNT(*) FROM session s {where_sql}"),
            params![query, pattern, project_path],
            |row| row.get::<_, i64>(0),
        )
        .map(row_u64)
        .map_err(|error| format!("Failed to count Zcode transcripts: {error}"))?;
    let sql = format!(
        "{SESSION_SUMMARY_SQL} {where_sql} ORDER BY s.time_updated DESC LIMIT ?4 OFFSET ?5"
    );
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| format!("Failed to prepare Zcode transcripts: {error}"))?;
    let sessions = statement
        .query_map(
            params![query, pattern, project_path, limit, offset],
            session_summary_from_row,
        )
        .map_err(|error| format!("Failed to read Zcode transcripts: {error}"))?
        .filter_map(Result::ok)
        .collect::<Vec<_>>();
    Ok(ZcodeTranscriptPage {
        source_path: path.to_string_lossy().to_string(),
        has_more: offset.saturating_add(sessions.len() as i64) < total as i64,
        total,
        sessions,
    })
}

fn visible_message(data: &Value) -> bool {
    data.get("semantics")
        .and_then(|value| value.get("transcriptVisibility"))
        .and_then(Value::as_str)
        != Some("hidden")
}

fn extract_message_tokens(data: &Value) -> (u64, u64, u64, u64) {
    let tokens = data.get("tokens");
    let cache = tokens.and_then(|value| value.get("cache"));
    (
        json_u64(tokens.and_then(|value| value.get("input"))),
        json_u64(tokens.and_then(|value| value.get("output"))),
        json_u64(tokens.and_then(|value| value.get("reasoning"))),
        json_u64(cache.and_then(|value| value.get("read"))),
    )
}

fn part_text_and_tool(raw: &str) -> (Option<String>, Option<String>) {
    let Ok(value) = serde_json::from_str::<Value>(raw) else {
        return (None, None);
    };
    match value.get("type").and_then(Value::as_str) {
        Some("text") => (json_string(&value, "text"), None),
        Some("tool") => {
            let tool = json_string(&value, "tool").unwrap_or_else(|| "Tool".to_string());
            let state = value.get("state");
            let status = state
                .and_then(|item| item.get("status"))
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            let output = state
                .and_then(|item| item.get("output"))
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty());
            let text = output
                .map(|value| format!("{tool} [{status}]\n{value}"))
                .unwrap_or_else(|| format!("{tool} [{status}]"));
            (Some(text), Some(tool))
        }
        _ => (None, None),
    }
}

#[tauri::command]
pub async fn read_zcode_transcript(session_id: String) -> Result<ZcodeTranscript, String> {
    tauri::async_runtime::spawn_blocking(move || build_zcode_transcript(&session_id))
        .await
        .map_err(|error| format!("Zcode transcript worker failed: {error}"))?
}

fn build_zcode_transcript(session_id: &str) -> Result<ZcodeTranscript, String> {
    if session_id.trim().is_empty() || session_id.len() > 160 {
        return Err("The Zcode session id is invalid".to_string());
    }
    let connection = open_read_only(&cli_db_path()?)?;
    require_tables(&connection, &["session", "message", "part"])?;
    let sql = format!("{SESSION_SUMMARY_SQL} WHERE s.id=?1 AND s.time_deleted IS NULL");
    let session = connection
        .query_row(&sql, [session_id], session_summary_from_row)
        .optional()
        .map_err(|error| format!("Failed to read the Zcode session: {error}"))?
        .ok_or_else(|| "Zcode session was not found".to_string())?;

    let mut message_statement = connection
        .prepare(
            "SELECT id, time_created, data FROM message WHERE session_id=?1
             ORDER BY COALESCE(sequence,9223372036854775807), time_created, id
             LIMIT ?2",
        )
        .map_err(|error| format!("Failed to prepare Zcode messages: {error}"))?;
    let message_rows = message_statement
        .query_map(params![session_id, MAX_TRANSCRIPT_MESSAGES + 1], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(|error| format!("Failed to read Zcode messages: {error}"))?;

    let mut rows: Vec<_> = message_rows.filter_map(Result::ok).collect();
    let truncated = rows.len() as i64 > MAX_TRANSCRIPT_MESSAGES;
    rows.truncate(MAX_TRANSCRIPT_MESSAGES as usize);
    let mut parts_statement = connection
        .prepare(
            "SELECT data FROM part WHERE message_id=?1
             ORDER BY COALESCE(sequence,9223372036854775807), time_created, id",
        )
        .map_err(|error| format!("Failed to prepare Zcode message parts: {error}"))?;
    let mut messages = Vec::new();
    for (id, created, raw) in rows {
        let Ok(data) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        if !visible_message(&data) {
            continue;
        }
        let role = json_string(&data, "role").unwrap_or_else(|| "unknown".to_string());
        let mut text_parts = Vec::new();
        let mut tool_names = Vec::new();
        let part_rows = parts_statement
            .query_map([&id], |row| row.get::<_, String>(0))
            .map_err(|error| format!("Failed to read Zcode message parts: {error}"))?;
        for part_raw in part_rows.flatten() {
            let (text, tool) = part_text_and_tool(&part_raw);
            if let Some(text) = text {
                text_parts.push(text);
            }
            if let Some(tool) = tool {
                if !tool_names.contains(&tool) {
                    tool_names.push(tool);
                }
            }
        }
        let text = text_parts.join("\n\n");
        if text.trim().is_empty() && tool_names.is_empty() {
            continue;
        }
        let (input, output, reasoning, cache_read) = extract_message_tokens(&data);
        messages.push(ZcodeTranscriptMessage {
            id,
            role,
            text,
            model: json_string(&data, "modelId"),
            provider: json_string(&data, "providerId"),
            time_created_ms: created,
            input_tokens: input,
            output_tokens: output,
            reasoning_tokens: reasoning,
            cache_read_tokens: cache_read,
            tool_names,
        });
    }

    Ok(ZcodeTranscript {
        session,
        messages,
        truncated,
    })
}

#[tauri::command]
pub async fn get_zcode_plans_and_todos() -> Result<ZcodePlansAndTodos, String> {
    tauri::async_runtime::spawn_blocking(build_zcode_plans_and_todos)
        .await
        .map_err(|error| format!("Zcode plans worker failed: {error}"))?
}

fn build_zcode_plans_and_todos() -> Result<ZcodePlansAndTodos, String> {
    let cli_path = cli_db_path()?;
    let connection = open_read_only(&cli_path)?;
    require_tables(&connection, &["todo", "session"])?;
    let mut todo_statement = connection
        .prepare(
            "SELECT t.session_id, s.title, s.directory, t.content, t.status,
                    t.priority, t.position, t.time_updated
             FROM todo t JOIN session s ON s.id=t.session_id
             WHERE s.time_deleted IS NULL
             ORDER BY t.time_updated DESC, t.session_id, t.position",
        )
        .map_err(|error| format!("Failed to prepare Zcode todos: {error}"))?;
    let todos = todo_statement
        .query_map([], |row| {
            Ok(ZcodeTodo {
                session_id: row.get(0)?,
                session_title: row.get(1)?,
                project_path: row.get(2)?,
                content: row.get(3)?,
                status: row.get(4)?,
                priority: row.get(5)?,
                position: row.get(6)?,
                updated_at_ms: row.get(7)?,
            })
        })
        .map_err(|error| format!("Failed to read Zcode todos: {error}"))?
        .filter_map(Result::ok)
        .collect();

    let mut automations = Vec::new();
    if let Ok(path) = tasks_db_path() {
        if let Ok(tasks) = open_read_only(&path) {
            if table_exists(&tasks, "automations") {
                let mut statement = tasks
                    .prepare(
                        "SELECT automation_id, title, prompt, cron_expr, workspace_path,
                                model, mode, enabled, running, run_count,
                                next_run_at, last_run_at, last_error
                         FROM automations ORDER BY updated_at DESC",
                    )
                    .map_err(|error| format!("Failed to prepare Zcode automations: {error}"))?;
                automations = statement
                    .query_map([], |row| {
                        Ok(ZcodeAutomation {
                            id: row.get(0)?,
                            title: row.get(1)?,
                            prompt: row.get(2)?,
                            cron_expression: row.get(3)?,
                            project_path: row.get(4)?,
                            model: row.get(5)?,
                            mode: row.get(6)?,
                            enabled: row.get::<_, i64>(7)? != 0,
                            running: row.get::<_, i64>(8)? != 0,
                            run_count: row_u64(row.get(9)?),
                            next_run_at_ms: row.get(10)?,
                            last_run_at_ms: row.get(11)?,
                            last_error: row.get(12)?,
                        })
                    })
                    .map_err(|error| format!("Failed to read Zcode automations: {error}"))?
                    .filter_map(Result::ok)
                    .collect();
            }
        }
    }

    Ok(ZcodePlansAndTodos {
        source_path: cli_path.to_string_lossy().to_string(),
        todos,
        automations,
    })
}

fn checked_project_file(project_path: &str, relative: &str) -> Result<PathBuf, String> {
    let project = dunce::canonicalize(project_path)
        .map_err(|error| format!("Failed to resolve the project path: {error}"))?;
    if !project.is_dir() {
        return Err("The selected project is not a directory".to_string());
    }
    let target = project.join(relative);
    if let Ok(metadata) = fs::symlink_metadata(&target) {
        if metadata.file_type().is_symlink() {
            return Err("The target file must not be a symbolic link".to_string());
        }
        let canonical = dunce::canonicalize(&target)
            .map_err(|error| format!("Failed to resolve the target file: {error}"))?;
        if !canonical.starts_with(&project) {
            return Err("The target file is outside the selected project".to_string());
        }
    }
    Ok(target)
}

fn instructions_path(project_path: Option<&str>) -> Result<(PathBuf, String), String> {
    match project_path
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(project) => Ok((
            checked_project_file(project, "AGENTS.md")?,
            "project".to_string(),
        )),
        None => Ok((zcode_home()?.join("AGENTS.md"), "global".to_string())),
    }
}

#[tauri::command]
pub fn read_zcode_instructions(project_path: Option<String>) -> Result<ZcodeTextFile, String> {
    let (path, scope) = instructions_path(project_path.as_deref())?;
    let exists = path.is_file();
    let content = if exists {
        fs::read_to_string(&path)
            .map_err(|error| format!("Failed to read {}: {error}", path.display()))?
    } else {
        String::new()
    };
    Ok(ZcodeTextFile {
        path: path.to_string_lossy().to_string(),
        exists,
        content,
        scope,
    })
}

#[tauri::command]
pub fn write_zcode_instructions(
    project_path: Option<String>,
    content: String,
) -> Result<ZcodeTextFile, String> {
    let (path, scope) = instructions_path(project_path.as_deref())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("Failed to create {}: {error}", parent.display()))?;
    }
    crate::utils::paths::atomic_write_str(&path, &content)
        .map_err(|error| format!("Failed to write {}: {error}", path.display()))?;
    Ok(ZcodeTextFile {
        path: path.to_string_lossy().to_string(),
        exists: true,
        content,
        scope,
    })
}

#[tauri::command]
pub fn read_zcode_config_snapshot() -> Result<ZcodeConfigSnapshot, String> {
    let path = config_path()?;
    let exists = path.is_file();
    let raw = if exists {
        fs::read_to_string(&path)
            .map_err(|error| format!("Failed to read {}: {error}", path.display()))?
    } else {
        "{}\n".to_string()
    };
    Ok(ZcodeConfigSnapshot {
        path: path.to_string_lossy().to_string(),
        exists,
        raw,
    })
}

#[tauri::command]
pub fn write_zcode_config_snapshot(raw: String) -> Result<ZcodeConfigSnapshot, String> {
    let value: Value = serde_json::from_str(&raw)
        .map_err(|error| format!("Zcode config must be valid JSON: {error}"))?;
    if !value.is_object() {
        return Err("Zcode config must be a JSON object".to_string());
    }
    let path = config_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("Failed to create {}: {error}", parent.display()))?;
    }
    let formatted = serde_json::to_string_pretty(&value)
        .map_err(|error| format!("Failed to format Zcode config: {error}"))?
        + "\n";
    crate::utils::paths::atomic_write_str(&path, &formatted)
        .map_err(|error| format!("Failed to write {}: {error}", path.display()))?;
    Ok(ZcodeConfigSnapshot {
        path: path.to_string_lossy().to_string(),
        exists: true,
        raw: formatted,
    })
}

fn count_hook_nodes(value: &Value) -> u64 {
    match value {
        Value::Array(items) => items.len() as u64,
        Value::Object(map) => map.values().map(count_hook_nodes).sum(),
        Value::Null => 0,
        _ => 1,
    }
}

#[tauri::command]
pub fn get_zcode_hooks() -> Result<ZcodeHookSnapshot, String> {
    let config = read_zcode_config_snapshot()?;
    let value =
        serde_json::from_str::<Value>(&config.raw).unwrap_or(Value::Object(Default::default()));
    let hooks = value
        .get("hooks")
        .cloned()
        .unwrap_or(Value::Object(Default::default()));
    let raw = serde_json::to_string_pretty(&hooks).unwrap_or_else(|_| "{}".to_string());
    Ok(ZcodeHookSnapshot {
        path: config.path,
        exists: config.exists && !hooks.is_null(),
        hook_count: count_hook_nodes(&hooks),
        raw,
    })
}

fn collect_skill_root(root: &Path, scope: &str, output: &mut Vec<ZcodeSkill>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() || !path.join("SKILL.md").is_file() {
            continue;
        }
        let name = entry
            .file_name()
            .to_str()
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| "Unnamed skill".to_string());
        output.push(ZcodeSkill {
            name,
            path: path.to_string_lossy().to_string(),
            scope: scope.to_string(),
            has_scripts: path.join("scripts").is_dir(),
            has_resources: path.join("references").is_dir()
                || path.join("resources").is_dir()
                || path.join("assets").is_dir(),
        });
    }
}

#[tauri::command]
pub fn list_zcode_skills(project_path: Option<String>) -> Result<Vec<ZcodeSkill>, String> {
    let mut output = Vec::new();
    if let Some(project) = project_path
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let root = checked_project_file(project, ".zcode/skills")?;
        collect_skill_root(&root, "project", &mut output);
        let compatibility = checked_project_file(project, ".agents/skills")?;
        collect_skill_root(&compatibility, "project compatibility", &mut output);
    } else {
        collect_skill_root(&zcode_home()?.join("skills"), "global", &mut output);
        if let Some(home) = dirs::home_dir() {
            collect_skill_root(
                &home.join(".agents/skills"),
                "global compatibility",
                &mut output,
            );
        }
    }
    output.sort_by(|left, right| left.name.to_lowercase().cmp(&right.name.to_lowercase()));
    output.dedup_by(|left, right| left.path == right.path);
    Ok(output)
}

#[tauri::command]
pub fn read_zcode_skill_file(
    skill_path: String,
    project_path: Option<String>,
) -> Result<String, String> {
    let target = dunce::canonicalize(Path::new(&skill_path).join("SKILL.md"))
        .map_err(|error| format!("Failed to resolve the skill file: {error}"))?;
    let mut roots = vec![zcode_home()?.join("skills")];
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join(".agents/skills"));
    }
    if let Some(project) = project_path
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let project = dunce::canonicalize(project)
            .map_err(|error| format!("Failed to resolve the project path: {error}"))?;
        roots.push(project.join(".zcode/skills"));
        roots.push(project.join(".agents/skills"));
    }
    let allowed = roots
        .iter()
        .filter_map(|root| dunce::canonicalize(root).ok())
        .any(|root| target.starts_with(root));
    if !allowed || !target.is_file() {
        return Err("The skill file is outside the allowed Zcode skill folders".to_string());
    }
    fs::read_to_string(&target)
        .map_err(|error| format!("Failed to read {}: {error}", target.display()))
}

#[tauri::command]
pub async fn get_zcode_control_snapshot() -> Result<ZcodeControlSnapshot, String> {
    tauri::async_runtime::spawn_blocking(build_zcode_control_snapshot)
        .await
        .map_err(|error| format!("Zcode control worker failed: {error}"))?
}

fn build_zcode_control_snapshot() -> Result<ZcodeControlSnapshot, String> {
    let path = cli_db_path()?;
    let connection = open_read_only(&path)?;
    require_tables(&connection, &["session"])?;
    let mut statement = connection
        .prepare(
            "SELECT directory,
                    COALESCE(json_extract(permission,'$.mode'),'build'),
                    COUNT(*), MAX(time_updated)
             FROM session WHERE time_deleted IS NULL
             GROUP BY directory, COALESCE(json_extract(permission,'$.mode'),'build')
             ORDER BY MAX(time_updated) DESC",
        )
        .map_err(|error| format!("Failed to prepare Zcode permissions: {error}"))?;
    let permissions = statement
        .query_map([], |row| {
            Ok(ZcodeProjectPermission {
                project_path: row.get(0)?,
                mode: row.get(1)?,
                session_count: row_u64(row.get(2)?),
                last_active_ms: row.get(3)?,
            })
        })
        .map_err(|error| format!("Failed to read Zcode permissions: {error}"))?
        .filter_map(Result::ok)
        .collect();
    Ok(ZcodeControlSnapshot {
        source_path: path.to_string_lossy().to_string(),
        active_agents: list_verified_agents()?,
        permissions,
    })
}

fn pid_is_alive(pid: i32) -> bool {
    if pid <= 1 {
        return false;
    }
    #[cfg(unix)]
    unsafe {
        if libc::kill(pid, 0) == 0 {
            return true;
        }
        return std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        false
    }
}

#[cfg(target_os = "macos")]
fn process_started_at_ms(pid: i32) -> Option<i64> {
    use std::mem::{size_of, zeroed};
    let mut info: libc::proc_bsdinfo = unsafe { zeroed() };
    let size = size_of::<libc::proc_bsdinfo>() as libc::c_int;
    let written = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            &mut info as *mut _ as *mut libc::c_void,
            size,
        )
    };
    if written != size {
        return None;
    }
    Some(
        (info.pbi_start_tvsec as i64)
            .saturating_mul(1_000)
            .saturating_add((info.pbi_start_tvusec as i64) / 1_000),
    )
}

#[cfg(target_os = "linux")]
fn process_started_at_ms(pid: i32) -> Option<i64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let fields = stat
        .rsplit_once(')')?
        .1
        .split_whitespace()
        .collect::<Vec<_>>();
    let start_ticks = fields.get(19)?.parse::<i64>().ok()?;
    let boot_seconds = fs::read_to_string("/proc/stat")
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix("btime "))?
        .trim()
        .parse::<i64>()
        .ok()?;
    let ticks_per_second = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if ticks_per_second <= 0 {
        return None;
    }
    Some(
        boot_seconds
            .saturating_mul(1_000)
            .saturating_add(start_ticks.saturating_mul(1_000) / ticks_per_second),
    )
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn process_started_at_ms(_pid: i32) -> Option<i64> {
    None
}

#[cfg(target_os = "macos")]
fn process_executable(pid: i32) -> Option<PathBuf> {
    use std::ffi::CStr;
    let mut buffer = vec![0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let read = unsafe {
        libc::proc_pidpath(
            pid,
            buffer.as_mut_ptr() as *mut libc::c_void,
            buffer.len() as u32,
        )
    };
    if read <= 0 {
        return None;
    }
    CStr::from_bytes_until_nul(&buffer)
        .ok()
        .and_then(|value| value.to_str().ok())
        .map(PathBuf::from)
}

#[cfg(target_os = "linux")]
fn process_executable(pid: i32) -> Option<PathBuf> {
    fs::read_link(format!("/proc/{pid}/exe")).ok()
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn process_executable(_pid: i32) -> Option<PathBuf> {
    None
}

#[cfg(unix)]
fn process_command_name(pid: i32) -> Option<String> {
    let output = Command::new("/bin/ps")
        .args(["-p", &pid.to_string(), "-o", "comm="])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!value.is_empty()).then_some(value)
}

#[cfg(not(unix))]
fn process_command_name(_pid: i32) -> Option<String> {
    None
}

fn is_zcode_cli_executable(executable: &Path) -> bool {
    executable
        .file_name()
        .and_then(|name| name.to_str())
        .map(|name| name.to_ascii_lowercase().contains("zcode-cli"))
        .unwrap_or(false)
}

#[cfg(target_os = "macos")]
fn is_verified_zcode_desktop_helper(executable: &Path, command_name: &str) -> bool {
    let executable_lower = executable.to_string_lossy().to_ascii_lowercase();
    let expected_helper_path = executable_lower
        .contains("/zcode.app/contents/frameworks/zcode helper.app/contents/macos/zcode helper");
    if !expected_helper_path || !command_name.to_ascii_lowercase().contains("zcode-cli") {
        return false;
    }

    let verified = Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict"])
        .arg(executable)
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false);
    if !verified {
        return false;
    }

    let Ok(details) = Command::new("/usr/bin/codesign")
        .args(["-dv", "--verbose=4"])
        .arg(executable)
        .output()
    else {
        return false;
    };
    let details = String::from_utf8_lossy(&details.stderr);
    let identifier_matches = details
        .lines()
        .any(|line| line.trim() == "Identifier=dev.zcode.app.helper");
    let has_team_identifier = details.lines().any(|line| {
        line.strip_prefix("TeamIdentifier=")
            .map(str::trim)
            .is_some_and(|value| !value.is_empty() && value != "not set")
    });
    identifier_matches && has_team_identifier
}

#[cfg(not(target_os = "macos"))]
fn is_verified_zcode_desktop_helper(_executable: &Path, _command_name: &str) -> bool {
    false
}

#[cfg(target_os = "macos")]
fn process_cwd(pid: i32) -> Option<PathBuf> {
    let output = Command::new("/usr/sbin/lsof")
        .args(["-a", "-p", &pid.to_string(), "-d", "cwd", "-Fn"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| line.strip_prefix('n'))
        .map(PathBuf::from)
}

#[cfg(target_os = "linux")]
fn process_cwd(pid: i32) -> Option<PathBuf> {
    fs::read_link(format!("/proc/{pid}/cwd")).ok()
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn process_cwd(_pid: i32) -> Option<PathBuf> {
    None
}

#[cfg(unix)]
fn process_parent(pid: i32) -> Option<i32> {
    let output = Command::new("/bin/ps")
        .args(["-p", &pid.to_string(), "-o", "ppid="])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout).trim().parse().ok()
}

#[cfg(not(unix))]
fn process_parent(_pid: i32) -> Option<i32> {
    None
}

fn normalize_existing_path(path: &Path) -> Option<PathBuf> {
    dunce::canonicalize(path).ok()
}

fn zcode_parent_chain(pid: i32) -> Vec<String> {
    let mut chain = Vec::new();
    let mut current = pid;
    let mut seen = HashSet::new();
    for _ in 0..8 {
        let Some(parent) = process_parent(current) else {
            break;
        };
        if parent <= 1 || !seen.insert(parent) {
            break;
        }
        if let Some(executable) = process_executable(parent) {
            chain.push(executable.to_string_lossy().to_string());
        }
        current = parent;
    }
    chain
}

fn process_matches_zcode(pid: i32, expected_directory: &str) -> Result<(), String> {
    if !pid_is_alive(pid) {
        return Err("The recorded process is no longer running".to_string());
    }
    let executable = process_executable(pid)
        .ok_or_else(|| "The process executable could not be verified".to_string())?;
    let command_name = process_command_name(pid)
        .ok_or_else(|| "The process command name could not be verified".to_string())?;
    if !is_zcode_cli_executable(&executable)
        && !is_verified_zcode_desktop_helper(&executable, &command_name)
    {
        return Err("The recorded process is not a Zcode CLI process".to_string());
    }

    let expected = normalize_existing_path(Path::new(expected_directory))
        .ok_or_else(|| "The session project folder could not be verified".to_string())?;
    let cwd = process_cwd(pid)
        .and_then(|path| normalize_existing_path(&path))
        .ok_or_else(|| "The process working directory could not be verified".to_string())?;
    if cwd != expected {
        return Err("The process working directory does not match the session".to_string());
    }

    let chain = zcode_parent_chain(pid);
    let has_zcode_parent = chain.iter().any(|path| {
        let lower = path.to_ascii_lowercase();
        lower.contains("zcode-host-local")
            || lower.contains("/zcode.app/")
            || lower.ends_with("/zcode")
    });
    if !has_zcode_parent {
        return Err("The process parent chain is not owned by Zcode".to_string());
    }
    Ok(())
}

fn runtime_mapping_exists(session_id: &str, owner_id: &str, pid: i32) -> bool {
    let Ok(path) = cli_db_path() else {
        return false;
    };
    let Ok(connection) = open_read_only(&path) else {
        return false;
    };
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM session_runtime_presence WHERE session_id=?1 AND owner_id=?2 AND process_id=?3)",
            params![session_id, owner_id, pid],
            |row| row.get::<_, i64>(0),
        )
        .map(|value| value == 1)
        .unwrap_or(false)
}

fn list_verified_agents() -> Result<Vec<ZcodeAgent>, String> {
    let connection = open_read_only(&cli_db_path()?)?;
    require_tables(
        &connection,
        &[
            "session",
            "session_runtime_presence",
            "model_usage",
            "tool_usage",
        ],
    )?;
    let mut statement = connection
        .prepare(
            "SELECT rp.session_id, rp.owner_id, rp.process_id, s.title, s.directory,
                    (SELECT mu.model_id FROM model_usage mu WHERE mu.session_id=s.id ORDER BY mu.started_at DESC LIMIT 1),
                    (SELECT mu.mode FROM model_usage mu WHERE mu.session_id=s.id AND mu.mode IS NOT NULL ORDER BY mu.started_at DESC LIMIT 1),
                    s.time_created,
                    CASE WHEN EXISTS(SELECT 1 FROM model_usage mu WHERE mu.session_id=s.id AND mu.status='running')
                               OR EXISTS(SELECT 1 FROM tool_usage tu WHERE tu.session_id=s.id AND tu.status='running')
                         THEN 'working' ELSE 'waiting' END
             FROM session_runtime_presence rp JOIN session s ON s.id=rp.session_id
             WHERE s.time_deleted IS NULL ORDER BY s.time_updated DESC",
        )
        .map_err(|error| format!("Failed to prepare Zcode agents: {error}"))?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i32>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, i64>(7)?,
                row.get::<_, String>(8)?,
            ))
        })
        .map_err(|error| format!("Failed to read Zcode agents: {error}"))?;

    let mut agents = Vec::new();
    let mut seen = HashSet::new();
    for row in rows.flatten() {
        let (session_id, owner_id, pid, title, directory, model, mode, started, status) = row;
        if !seen.insert((session_id.clone(), pid)) || !pid_is_alive(pid) {
            continue;
        }
        let verification = process_matches_zcode(pid, &directory);
        let (can_stop, stop_reason) = match verification {
            Ok(()) => (true, None),
            Err(reason) => (false, Some(reason)),
        };
        agents.push(ZcodeAgent {
            session_id,
            title,
            project_name: project_name(&directory),
            project_path: directory,
            model,
            mode,
            pid,
            owner_id,
            status,
            started_at_ms: process_started_at_ms(pid).unwrap_or(started),
            can_stop,
            stop_reason,
        });
    }
    Ok(agents)
}

#[tauri::command]
pub async fn get_zcode_agents() -> Result<Vec<ZcodeAgent>, String> {
    tauri::async_runtime::spawn_blocking(list_verified_agents)
        .await
        .map_err(|error| format!("Zcode agents worker failed: {error}"))?
}

fn stop_one_agent(agent: &ZcodeAgent) -> ZcodeStopOutcome {
    let failure = |message: String| ZcodeStopOutcome {
        session_id: agent.session_id.clone(),
        pid: agent.pid,
        result: "not_allowed".to_string(),
        message,
    };
    if !runtime_mapping_exists(&agent.session_id, &agent.owner_id, agent.pid) {
        return failure("The Zcode ownership record changed before Stop was sent".to_string());
    }
    if let Err(reason) = process_matches_zcode(agent.pid, &agent.project_path) {
        return failure(reason);
    }

    #[cfg(unix)]
    unsafe {
        if libc::kill(agent.pid, libc::SIGTERM) != 0 {
            return ZcodeStopOutcome {
                session_id: agent.session_id.clone(),
                pid: agent.pid,
                result: "failed".to_string(),
                message: format!("Failed to send Stop: {}", std::io::Error::last_os_error()),
            };
        }
    }
    #[cfg(not(unix))]
    {
        return failure(
            "Safe Zcode process stopping is not available on this platform".to_string(),
        );
    }

    for _ in 0..10 {
        if !pid_is_alive(agent.pid) {
            return ZcodeStopOutcome {
                session_id: agent.session_id.clone(),
                pid: agent.pid,
                result: "stopped".to_string(),
                message: "Zcode agent stopped".to_string(),
            };
        }
        thread::sleep(Duration::from_millis(100));
    }

    if !runtime_mapping_exists(&agent.session_id, &agent.owner_id, agent.pid)
        || process_matches_zcode(agent.pid, &agent.project_path).is_err()
    {
        return failure("The process identity changed after Stop was sent".to_string());
    }
    #[cfg(unix)]
    unsafe {
        if libc::kill(agent.pid, libc::SIGKILL) != 0 {
            return ZcodeStopOutcome {
                session_id: agent.session_id.clone(),
                pid: agent.pid,
                result: "failed".to_string(),
                message: format!("Failed to force stop: {}", std::io::Error::last_os_error()),
            };
        }
    }
    ZcodeStopOutcome {
        session_id: agent.session_id.clone(),
        pid: agent.pid,
        result: "stopped".to_string(),
        message: "Zcode agent stopped".to_string(),
    }
}

#[tauri::command]
pub async fn stop_zcode_agents(session_ids: Vec<String>) -> Result<Vec<ZcodeStopOutcome>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let requested: HashSet<_> = session_ids.into_iter().collect();
        let agents = list_verified_agents()?;
        let mut outcomes = Vec::new();
        let mut found = HashSet::new();
        for agent in agents {
            if requested.contains(&agent.session_id) {
                found.insert(agent.session_id.clone());
                outcomes.push(stop_one_agent(&agent));
            }
        }
        for session_id in requested.difference(&found) {
            outcomes.push(ZcodeStopOutcome {
                session_id: session_id.clone(),
                pid: 0,
                result: "not_found".to_string(),
                message: "No verified live Zcode process was found for this session".to_string(),
            });
        }
        Ok(outcomes)
    })
    .await
    .map_err(|error| format!("Zcode Stop worker failed: {error}"))?
}

#[tauri::command]
pub async fn stop_all_zcode_agents() -> Result<Vec<ZcodeStopOutcome>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let agents = list_verified_agents()?;
        let mut stopped_pids = HashSet::new();
        Ok(agents
            .into_iter()
            .filter(|agent| agent.can_stop)
            .filter(|agent| stopped_pids.insert(agent.pid))
            .map(|agent| stop_one_agent(&agent))
            .collect())
    })
    .await
    .map_err(|error| format!("Zcode Stop all worker failed: {error}"))?
}

pub(crate) fn zcode_connection_status() -> (bool, String, Option<String>) {
    let path = match cli_db_path() {
        Ok(path) => path,
        Err(error) => return (false, "none".to_string(), Some(error)),
    };
    match open_read_only(&path) {
        Ok(connection) if table_exists(&connection, "session") => {
            (true, "local-file".to_string(), None)
        }
        Ok(_) => (
            false,
            "local-file".to_string(),
            Some("The Zcode database schema is not supported".to_string()),
        ),
        Err(error) => (false, "none".to_string(), Some(error)),
    }
}

pub(crate) fn zcode_source_path() -> Option<String> {
    cli_db_path()
        .ok()
        .map(|path| path.to_string_lossy().to_string())
}

pub(crate) fn zcode_active_agent_count() -> u64 {
    list_verified_agents()
        .map(|agents| agents.into_iter().filter(|agent| agent.can_stop).count() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_validation_is_strict() {
        assert_eq!(range_cutoff_ms("7d").unwrap().0, "7d");
        assert_eq!(range_cutoff_ms("30d").unwrap().0, "30d");
        assert_eq!(range_cutoff_ms("all").unwrap().0, "all");
        assert!(range_cutoff_ms("week").is_err());
    }

    #[test]
    fn transcript_visibility_hides_internal_messages() {
        let hidden = serde_json::json!({"semantics":{"transcriptVisibility":"hidden"}});
        let visible = serde_json::json!({"semantics":{"transcriptVisibility":"visible"}});
        assert!(!visible_message(&hidden));
        assert!(visible_message(&visible));
    }

    #[test]
    fn tool_parts_expose_name_and_state() {
        let raw = r#"{"type":"tool","tool":"Bash","state":{"status":"completed","output":"ok"}}"#;
        let (text, tool) = part_text_and_tool(raw);
        assert_eq!(tool.as_deref(), Some("Bash"));
        assert!(text.unwrap().contains("completed"));
    }

    #[test]
    fn hook_count_handles_nested_config() {
        let value = serde_json::json!({"PreToolUse":[{"command":"one"},{"command":"two"}]});
        assert_eq!(count_hook_nodes(&value), 2);
    }

    #[test]
    fn standalone_zcode_cli_executable_is_recognized() {
        assert!(is_zcode_cli_executable(Path::new(
            "/opt/zcode/bin/zcode-cli"
        )));
        assert!(!is_zcode_cli_executable(Path::new("/opt/zcode/bin/node")));
    }
}
