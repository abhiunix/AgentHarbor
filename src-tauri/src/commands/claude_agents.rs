//! Running Claude Code sessions ("active agents"): list them with details and
//! stop them safely.
//!
//! Source of truth: Claude Code writes one file per running session at
//! `~/.claude/sessions/<pid>.json` (pid, sessionId, cwd, procStart, kind,
//! status, name). Only those `.json` files are read; the `.key` files next to
//! them are private and never opened. Model, branch, cost and context come
//! from the session transcript (`~/.claude/projects/<dir>/<sessionId>.jsonl`),
//! read incrementally so a refresh only parses lines added since the last one.
//!
//! Stopping is the sensitive part. A session file can outlive its process, and
//! macOS can hand the same PID to an unrelated program. So a session is only
//! listed when its process is owned by this user, looks like Claude Code and
//! started when the session file says it did, and that check runs again right
//! before any signal is sent. The UI only ever sends session ids; PIDs always
//! come from this fresh check, never from the caller.

use crate::analytics::cost_engine;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const STANDARD_CONTEXT_WINDOW: u64 = 200_000;
const LONG_CONTEXT_WINDOW: u64 = 1_000_000;
const MAX_STOP_BATCH: usize = 64;
const GRACEFUL_WAIT: Duration = Duration::from_secs(5);
const FORCE_WAIT: Duration = Duration::from_secs(2);

// ── Types sent to the UI ────────────────────────────────────────────────────

#[derive(Serialize, Clone, Debug)]
pub struct ClaudeAgent {
    pub session_id: String,
    pub pid: u32,
    /// Session name, or the folder name when the session has none.
    pub title: String,
    pub folder: String,
    pub cwd: String,
    pub branch: Option<String>,
    /// Display name such as "Opus 5.5".
    pub model: Option<String>,
    /// "terminal" | "background" | "vscode" | "desktop"
    pub kind: String,
    /// "working" | "waiting" | "unknown"
    pub status: String,
    pub started_at_ms: i64,
    /// Estimated from the tokens this session used (same engine as the
    /// analytics totals).
    pub cost_usd: Option<f64>,
    /// Size of the main conversation in the last reply.
    pub context_tokens: Option<u64>,
    /// 1M when the session has gone past 200k tokens, else 200k (estimate).
    pub context_window: Option<u64>,
    /// False where this platform cannot prove the process identity.
    pub can_stop: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct StopOutcome {
    pub session_id: String,
    /// "stopped" | "still_running" | "not_found" | "not_allowed" | "failed"
    pub result: String,
    /// Plain-language text for the user.
    pub message: String,
}

// ── Session files ───────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
struct SessionFile {
    pid: u32,
    session_id: String,
    cwd: String,
    started_at_ms: i64,
    proc_start: Option<String>,
    kind: Option<String>,
    entrypoint: Option<String>,
    status: Option<String>,
    name: Option<String>,
}

/// Session ids are UUIDs. Anything else is rejected, which also keeps them
/// safe to use in a file name.
fn is_valid_session_id(s: &str) -> bool {
    (8..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn parse_session_file(raw: &str) -> Option<SessionFile> {
    let v: serde_json::Value = serde_json::from_str(raw).ok()?;
    let pid = v
        .get("pid")?
        .as_u64()
        .filter(|p| *p > 1 && *p <= i32::MAX as u64)? as u32;
    let session_id = v
        .get("sessionId")?
        .as_str()
        .filter(|s| is_valid_session_id(s))?
        .to_string();
    let text = |k: &str| {
        v.get(k)
            .and_then(|x| x.as_str())
            .map(str::trim)
            .filter(|x| !x.is_empty())
            .map(str::to_string)
    };
    Some(SessionFile {
        pid,
        session_id,
        cwd: text("cwd").unwrap_or_default(),
        started_at_ms: v.get("startedAt").and_then(|x| x.as_i64()).unwrap_or(0),
        proc_start: text("procStart"),
        kind: text("kind"),
        entrypoint: text("entrypoint"),
        status: text("status"),
        name: text("name"),
    })
}

fn claude_dir() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".claude"))
}

fn read_session_files() -> Vec<SessionFile> {
    let Some(dir) = claude_dir().map(|d| d.join("sessions")) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        // Only `<pid>.json`. The `.key` files beside them are never opened.
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .filter_map(|p| std::fs::read_to_string(&p).ok())
        .filter_map(|s| parse_session_file(&s))
        .collect()
}

// ── Process identity ────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Identity {
    /// Same user, Claude Code binary, matching start time: safe to stop.
    Verified,
    /// Alive, but this platform cannot prove who it is: list, never stop.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Unverifiable,
    /// Gone, or the PID now belongs to a different program.
    NotRunning,
}

/// `procStart` looks like "Sat Nov 21 15:58:22 2026" (UTC, ctime style, the
/// day may be space-padded).
fn parse_proc_start(s: &str) -> Option<i64> {
    let normalized = s.split_whitespace().collect::<Vec<_>>().join(" ");
    chrono::NaiveDateTime::parse_from_str(&normalized, "%a %b %d %H:%M:%S %Y")
        .ok()
        .map(|dt| dt.and_utc().timestamp())
}

/// Does a process that started at `actual_start` (epoch seconds) belong to the
/// session file? With `procStart` the times must match. Without it, a reused
/// PID always belongs to a NEWER program, so the process must not have started
/// after the session did.
fn start_time_matches(actual_start: i64, proc_start: Option<i64>, started_at_ms: i64) -> bool {
    match proc_start {
        Some(expected) => (actual_start - expected).abs() <= 2,
        None => started_at_ms > 0 && actual_start <= started_at_ms / 1000 + 2,
    }
}

/// The native installer runs `.../claude` or `.../claude/versions/<v>`; npm
/// installs run under `node` (or `bun`).
fn looks_like_claude_code(exe: &str) -> bool {
    let lower = exe.to_ascii_lowercase();
    let base = Path::new(&lower)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    lower.contains("/claude") || base == "node" || base == "bun"
}

/// (owner uid, start time in epoch seconds, executable path)
#[cfg(target_os = "macos")]
fn process_info(pid: u32) -> Option<(u32, i64, String)> {
    use std::mem::{size_of, zeroed};
    let pid = pid as libc::c_int;

    // SAFETY: `proc_bsdinfo` is a plain C struct, so all-zero is a valid
    // value, and proc_pidinfo writes at most `size` bytes into it.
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

    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: proc_pidpath writes at most `buf.len()` bytes into `buf`.
    let len = unsafe {
        libc::proc_pidpath(pid, buf.as_mut_ptr() as *mut libc::c_void, buf.len() as u32)
    };
    let exe = if len > 0 {
        String::from_utf8_lossy(&buf[..len as usize]).into_owned()
    } else {
        String::new()
    };
    Some((info.pbi_uid, info.pbi_start_tvsec as i64, exe))
}

#[cfg(target_os = "macos")]
fn identity(s: &SessionFile) -> Identity {
    let Some((uid, started, exe)) = process_info(s.pid) else {
        return Identity::NotRunning;
    };
    // SAFETY: getuid has no preconditions and cannot fail.
    let me = unsafe { libc::getuid() };
    let proc_start = s.proc_start.as_deref().and_then(parse_proc_start);
    if uid == me
        && s.pid != std::process::id()
        && start_time_matches(started, proc_start, s.started_at_ms)
        && looks_like_claude_code(&exe)
    {
        Identity::Verified
    } else {
        // A stale session file whose PID now belongs to something else.
        Identity::NotRunning
    }
}

#[cfg(not(target_os = "macos"))]
fn identity(s: &SessionFile) -> Identity {
    if crate::commands::claude_history::check_pid_alive(s.pid) {
        Identity::Unverifiable
    } else {
        Identity::NotRunning
    }
}

fn live_sessions() -> Vec<(SessionFile, Identity)> {
    read_session_files()
        .into_iter()
        .filter_map(|s| {
            let id = identity(&s);
            (id != Identity::NotRunning).then_some((s, id))
        })
        .collect()
}

/// Number of running Claude Code sessions (tray badge, analytics page).
pub fn active_agent_count() -> usize {
    live_sessions().len()
}

// ── Transcript stats (incremental) ──────────────────────────────────────────

#[derive(Default, Clone, Debug)]
struct TranscriptStats {
    /// Bytes already parsed (always ends on a line break).
    offset: u64,
    /// (message.id, requestId) pairs already counted.
    seen: HashSet<(String, String)>,
    cost: f64,
    model: Option<String>,
    branch: Option<String>,
    last_context: u64,
    max_context: u64,
    saw_usage: bool,
}

lazy_static::lazy_static! {
    /// session id -> (transcript path, stats so far)
    static ref TRANSCRIPTS: Mutex<HashMap<String, (PathBuf, TranscriptStats)>> =
        Mutex::new(HashMap::new());
}

fn find_transcript(session_id: &str, cwd: &str) -> Option<PathBuf> {
    let projects = claude_dir()?.join("projects");
    let file = format!("{session_id}.jsonl");
    // Claude Code names the folder after the cwd with every character other
    // than letters and digits turned into '-'. Fall back to a scan.
    let guess: String = cwd
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let direct = projects.join(&guess).join(&file);
    if direct.is_file() {
        return Some(direct);
    }
    std::fs::read_dir(&projects)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path().join(&file))
        .find(|p| p.is_file())
}

/// Fold one transcript line into the stats.
fn apply_line(line: &[u8], stats: &mut TranscriptStats) {
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(line) else {
        return;
    };
    if let Some(b) = v
        .get("gitBranch")
        .and_then(|b| b.as_str())
        .filter(|b| !b.is_empty())
    {
        stats.branch = Some(b.to_string());
    }
    if v.get("type").and_then(|t| t.as_str()) != Some("assistant") {
        return;
    }
    let Some(msg) = v.get("message") else { return };
    let Some(usage) = msg.get("usage") else { return };

    // Claude Code logs one reply in several chunks that share these ids.
    if let (Some(id), Some(req)) = (
        msg.get("id").and_then(|x| x.as_str()),
        v.get("requestId").and_then(|x| x.as_str()),
    ) {
        if !stats.seen.insert((id.to_string(), req.to_string())) {
            return;
        }
    }

    let model = msg
        .get("model")
        .and_then(|m| m.as_str())
        .filter(|m| !m.is_empty() && !m.starts_with('<'));
    let n = |k: &str| usage.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
    let input = n("input_tokens");
    let output = n("output_tokens");
    let cache_read = n("cache_read_input_tokens");
    let cache_write = n("cache_creation_input_tokens");

    if let Some(m) = model {
        let mut comps = cost_engine::estimate_cost_components(
            Some(m),
            &cost_engine::TokensForCost { input, output, cache_read, cache_write },
        );
        // 1-hour cache writes cost more than the table's 5-minute rate (same
        // adjustment as the analytics totals).
        let eph_1h = usage
            .get("cache_creation")
            .and_then(|c| c.get("ephemeral_1h_input_tokens"))
            .and_then(|x| x.as_u64())
            .unwrap_or(0)
            .min(cache_write);
        comps.cache_write += cost_engine::cache_write_1h_premium(Some(m), eph_1h);
        stats.cost += comps.total();
    }
    stats.saw_usage = true;

    // Context belongs to the main conversation; subagents have their own.
    if v.get("isSidechain").and_then(|x| x.as_bool()) != Some(true) {
        let context = input + cache_read + cache_write;
        stats.last_context = context;
        stats.max_context = stats.max_context.max(context);
        if let Some(m) = model {
            stats.model = Some(m.to_string());
        }
    }
}

/// Parse only what was appended since the last call. A half-written last line
/// is left for next time; a file that shrank (rewritten) starts over.
fn update_transcript(path: &Path, stats: &mut TranscriptStats) {
    let Ok(mut file) = std::fs::File::open(path) else { return };
    let Ok(len) = file.metadata().map(|m| m.len()) else { return };
    if len < stats.offset {
        *stats = TranscriptStats::default();
    }
    if len == stats.offset || file.seek(SeekFrom::Start(stats.offset)).is_err() {
        return;
    }
    let mut buf = Vec::new();
    if Read::by_ref(&mut file)
        .take(len - stats.offset)
        .read_to_end(&mut buf)
        .is_err()
    {
        return;
    }
    let Some(last_newline) = buf.iter().rposition(|b| *b == b'\n') else {
        return;
    };
    for line in buf[..last_newline].split(|b| *b == b'\n') {
        if !line.is_empty() {
            apply_line(line, stats);
        }
    }
    stats.offset += (last_newline + 1) as u64;
}

// ── Labels ──────────────────────────────────────────────────────────────────

/// "claude-opus-5-5" -> "Opus 5.5", "claude-3-5-haiku-20241022" -> "Haiku 3.5".
fn display_model(id: &str) -> String {
    let base = id.split('[').next().unwrap_or(id).trim();
    let rest = base.strip_prefix("claude-").unwrap_or(base);
    let parts: Vec<&str> = rest
        .split('-')
        .filter(|p| !(p.len() == 8 && p.bytes().all(|b| b.is_ascii_digit())))
        .collect();
    let Some(family) = parts.iter().find(|p| p.bytes().any(|b| b.is_ascii_alphabetic())) else {
        return id.to_string();
    };
    let mut name = family.to_string();
    if let Some(first) = name.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    let version: Vec<&str> = parts
        .iter()
        .filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        .copied()
        .collect();
    if version.is_empty() {
        name
    } else {
        format!("{name} {}", version.join("."))
    }
}

fn kind_label(kind: Option<&str>, entrypoint: Option<&str>) -> &'static str {
    if matches!(kind, Some("bg") | Some("background")) {
        return "background";
    }
    let ep = entrypoint.unwrap_or("").to_ascii_lowercase();
    if ep.contains("vscode") {
        "vscode"
    } else if ep.contains("desktop") {
        "desktop"
    } else {
        "terminal"
    }
}

fn status_label(status: Option<&str>) -> &'static str {
    match status {
        Some("busy") => "working",
        Some("idle") => "waiting",
        _ => "unknown",
    }
}

fn folder_name(cwd: &str) -> String {
    Path::new(cwd)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty())
        .unwrap_or("Unknown folder")
        .to_string()
}

// ── Listing ─────────────────────────────────────────────────────────────────

fn list_agents() -> Vec<ClaudeAgent> {
    let sessions = live_sessions();
    let mut cache = TRANSCRIPTS.lock().unwrap_or_else(|e| e.into_inner());
    let live_ids: HashSet<String> = sessions.iter().map(|(s, _)| s.session_id.clone()).collect();
    cache.retain(|id, _| live_ids.contains(id));

    let mut agents: Vec<ClaudeAgent> = sessions
        .iter()
        .map(|(s, id)| {
            if !cache.contains_key(&s.session_id) {
                if let Some(path) = find_transcript(&s.session_id, &s.cwd) {
                    cache.insert(s.session_id.clone(), (path, TranscriptStats::default()));
                }
            }
            let stats = cache.get_mut(&s.session_id).map(|(path, stats)| {
                update_transcript(path, stats);
                stats.clone()
            });
            let used = stats.as_ref().filter(|t| t.saw_usage);
            let folder = folder_name(&s.cwd);
            ClaudeAgent {
                session_id: s.session_id.clone(),
                pid: s.pid,
                title: s.name.clone().unwrap_or_else(|| folder.clone()),
                folder,
                cwd: s.cwd.clone(),
                branch: stats.as_ref().and_then(|t| t.branch.clone()),
                model: used.and_then(|t| t.model.as_deref()).map(display_model),
                kind: kind_label(s.kind.as_deref(), s.entrypoint.as_deref()).to_string(),
                status: status_label(s.status.as_deref()).to_string(),
                started_at_ms: s.started_at_ms,
                cost_usd: used.map(|t| t.cost),
                context_tokens: used.map(|t| t.last_context),
                context_window: used.map(|t| {
                    if t.max_context > STANDARD_CONTEXT_WINDOW {
                        LONG_CONTEXT_WINDOW
                    } else {
                        STANDARD_CONTEXT_WINDOW
                    }
                }),
                can_stop: *id == Identity::Verified,
            }
        })
        .collect();

    // Working first, then waiting, newest first within each group.
    let rank = |s: &str| match s {
        "working" => 0,
        "waiting" => 1,
        _ => 2,
    };
    agents.sort_by(|a, b| {
        rank(&a.status)
            .cmp(&rank(&b.status))
            .then(b.started_at_ms.cmp(&a.started_at_ms))
    });
    agents
}

#[tauri::command]
pub async fn get_claude_agents() -> Result<Vec<ClaudeAgent>, String> {
    tauri::async_runtime::spawn_blocking(list_agents)
        .await
        .map_err(|_| "Could not read the running agents. Please try again.".to_string())
}

// ── Stopping ────────────────────────────────────────────────────────────────

/// SIGTERM asks Claude Code to exit cleanly (its conversation is already
/// saved line by line); SIGKILL ends it at once.
#[cfg(unix)]
fn send_signal(pid: u32, force: bool) -> bool {
    let signal = if force { libc::SIGKILL } else { libc::SIGTERM };
    // SAFETY: kill() has no memory-safety preconditions. The PID was verified
    // as this user's Claude Code session immediately before this call.
    unsafe { libc::kill(pid as libc::pid_t, signal) == 0 }
}

#[cfg(not(unix))]
fn send_signal(_pid: u32, _force: bool) -> bool {
    false
}

fn outcome(session_id: &str, result: &str, message: &str) -> StopOutcome {
    StopOutcome {
        session_id: session_id.to_string(),
        result: result.to_string(),
        message: message.to_string(),
    }
}

fn stop_sessions(ids: &[String], force: bool) -> Vec<StopOutcome> {
    let sessions: HashMap<String, SessionFile> = read_session_files()
        .into_iter()
        .map(|s| (s.session_id.clone(), s))
        .collect();

    let mut outcomes = Vec::new();
    let mut waiting: Vec<(String, SessionFile)> = Vec::new();
    let mut handled = HashSet::new();

    for id in ids {
        if !handled.insert(id.clone()) {
            continue;
        }
        let Some(session) = sessions.get(id) else {
            outcomes.push(outcome(id, "not_found", "This agent had already stopped."));
            continue;
        };
        match identity(session) {
            Identity::NotRunning => {
                outcomes.push(outcome(id, "not_found", "This agent had already stopped."))
            }
            Identity::Unverifiable => outcomes.push(outcome(
                id,
                "not_allowed",
                "Stopping agents from AgentHarbor is not supported on this system yet.",
            )),
            Identity::Verified => {
                if send_signal(session.pid, force) {
                    waiting.push((id.clone(), session.clone()));
                } else {
                    outcomes.push(outcome(
                        id,
                        "failed",
                        "Could not stop this agent. Close it from its own window instead.",
                    ));
                }
            }
        }
    }

    let deadline = Instant::now() + if force { FORCE_WAIT } else { GRACEFUL_WAIT };
    loop {
        waiting.retain(|(id, session)| {
            if identity(session) == Identity::Verified {
                true
            } else {
                outcomes.push(outcome(id, "stopped", "Stopped. Its conversation is saved."));
                false
            }
        });
        if waiting.is_empty() || Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    for (id, _) in waiting {
        outcomes.push(outcome(
            &id,
            "still_running",
            if force {
                "It is still running. Close it from its own window."
            } else {
                "Still running after 5 seconds. Use Force stop to end it now."
            },
        ));
    }
    outcomes
}

/// Stop the given sessions. Ids are re-checked against Claude Code's own
/// session files and the live process list; PIDs never come from the caller.
#[tauri::command]
pub async fn stop_claude_agents(
    session_ids: Vec<String>,
    force: bool,
) -> Result<Vec<StopOutcome>, String> {
    if session_ids.is_empty() || session_ids.len() > MAX_STOP_BATCH {
        return Err("Choose between 1 and 64 agents to stop.".into());
    }
    if !session_ids.iter().all(|s| is_valid_session_id(s)) {
        return Err("That agent could not be found. Refresh the list and try again.".into());
    }
    tauri::async_runtime::spawn_blocking(move || stop_sessions(&session_ids, force))
        .await
        .map_err(|_| "Something went wrong. Please try again.".to_string())
}

// ── Tests (pure helpers and a throwaway child process only) ─────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_ids_must_be_plain_uuids() {
        assert!(is_valid_session_id("7f3c2a91-1b2c-4d5e-8f90-123456789abc"));
        assert!(!is_valid_session_id("../../etc/passwd"));
        assert!(!is_valid_session_id("abc/def-123456"));
        assert!(!is_valid_session_id("short"));
        assert!(!is_valid_session_id(""));
    }

    #[test]
    fn parses_session_file_and_rejects_bad_pids_and_ids() {
        let ok = r#"{"pid":4242,"sessionId":"7f3c2a91-1b2c-4d5e-8f90-123456789abc","cwd":"/Users/me/work/payments-api","startedAt":1764000000000,"procStart":"Mon Nov 30 10:07:34 2026","kind":"interactive","entrypoint":"cli","status":"busy","name":"Fix tests"}"#;
        let s = parse_session_file(ok).unwrap();
        assert_eq!(s.pid, 4242);
        assert_eq!(s.name.as_deref(), Some("Fix tests"));
        assert_eq!(folder_name(&s.cwd), "payments-api");

        for bad_pid in ["0", "1", "-5", "99999999999"] {
            let raw = format!(r#"{{"pid":{bad_pid},"sessionId":"7f3c2a91-1b2c-4d5e-8f90-123456789abc"}}"#);
            assert!(parse_session_file(&raw).is_none(), "pid {bad_pid} accepted");
        }
        assert!(parse_session_file(r#"{"pid":4242,"sessionId":"../x"}"#).is_none());
        assert!(parse_session_file("not json").is_none());
    }

    #[test]
    fn proc_start_parses_ctime_formats() {
        let a = parse_proc_start("Sat Nov 21 15:58:22 2026").unwrap();
        assert_eq!(chrono::DateTime::from_timestamp(a, 0).unwrap().to_rfc3339(), "2026-11-21T15:58:22+00:00");
        // Space-padded single-digit day.
        assert!(parse_proc_start("Tue Dec  1 09:05:01 2026").is_some());
        assert!(parse_proc_start("yesterday").is_none());
    }

    #[test]
    fn start_time_check_rejects_reused_pids() {
        let expected = 1_000_000;
        assert!(start_time_matches(expected, Some(expected), 0));
        assert!(start_time_matches(expected + 2, Some(expected), 0));
        // A different, newer program got the same PID.
        assert!(!start_time_matches(expected + 3_600, Some(expected), 0));
        // No procStart: the process may not be newer than the session.
        assert!(start_time_matches(expected, None, (expected + 10) * 1000));
        assert!(!start_time_matches(expected + 60, None, expected * 1000));
        assert!(!start_time_matches(expected, None, 0));
    }

    #[test]
    fn recognises_claude_code_binaries_only() {
        assert!(looks_like_claude_code("/Users/me/.local/bin/claude"));
        assert!(looks_like_claude_code("/Users/me/.local/share/claude/versions/2.1.326"));
        assert!(looks_like_claude_code("/opt/homebrew/bin/node"));
        assert!(!looks_like_claude_code("/Applications/Safari.app/Contents/MacOS/Safari"));
        assert!(!looks_like_claude_code(""));
    }

    #[test]
    fn model_names_are_readable() {
        assert_eq!(display_model("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(display_model("claude-opus-4-8"), "Opus 4.8");
        assert_eq!(display_model("claude-sonnet-5"), "Sonnet 5");
        assert_eq!(display_model("claude-haiku-4-5-20251001"), "Haiku 4.5");
        assert_eq!(display_model("claude-3-5-haiku-20241022"), "Haiku 3.5");
        assert_eq!(display_model("claude-opus-5-5[1m]"), "Opus 5.5");
    }

    #[test]
    fn labels() {
        assert_eq!(kind_label(Some("bg"), Some("cli")), "background");
        assert_eq!(kind_label(Some("interactive"), Some("cli")), "terminal");
        assert_eq!(kind_label(None, Some("claude-vscode")), "vscode");
        assert_eq!(kind_label(None, Some("claude-desktop")), "desktop");
        assert_eq!(status_label(Some("busy")), "working");
        assert_eq!(status_label(Some("idle")), "waiting");
        assert_eq!(status_label(None), "unknown");
    }

    fn assistant(id: &str, req: &str, model: &str, input: u64, cache_read: u64, sidechain: bool) -> String {
        format!(
            r#"{{"type":"assistant","requestId":"{req}","isSidechain":{sidechain},"gitBranch":"main","message":{{"id":"{id}","model":"{model}","usage":{{"input_tokens":{input},"output_tokens":100,"cache_read_input_tokens":{cache_read},"cache_creation_input_tokens":0}}}}}}"#
        )
    }

    #[test]
    fn transcript_lines_dedupe_and_keep_main_context() {
        let mut s = TranscriptStats::default();
        let first = assistant("m1", "r1", "claude-opus-5-5", 10, 250_000, false);
        apply_line(first.as_bytes(), &mut s);
        let cost_after_first = s.cost;
        assert!(cost_after_first > 0.0);
        // Same reply logged again as another chunk: counted once.
        apply_line(first.as_bytes(), &mut s);
        assert_eq!(s.cost, cost_after_first);
        // A subagent reply adds cost but not main-conversation context.
        apply_line(assistant("m2", "r2", "claude-haiku-4-5", 5, 1_000, true).as_bytes(), &mut s);
        assert!(s.cost > cost_after_first);
        assert_eq!(s.last_context, 250_010);
        assert_eq!(s.model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(s.branch.as_deref(), Some("main"));
        assert!(s.max_context > STANDARD_CONTEXT_WINDOW);
    }

    #[test]
    fn transcript_reads_only_new_complete_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.jsonl");
        let line1 = assistant("m1", "r1", "claude-opus-5-5", 10, 0, false);
        let line2 = assistant("m2", "r2", "claude-opus-5-5", 20, 0, false);
        // Second line is only half written.
        std::fs::write(&path, format!("{line1}\n{}", &line2[..20])).unwrap();
        let mut s = TranscriptStats::default();
        update_transcript(&path, &mut s);
        assert_eq!(s.last_context, 10);
        assert_eq!(s.offset, (line1.len() + 1) as u64);

        std::fs::write(&path, format!("{line1}\n{line2}\n")).unwrap();
        update_transcript(&path, &mut s);
        assert_eq!(s.last_context, 20);
        assert_eq!(s.seen.len(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn signals_end_a_child_process() {
        // A throwaway `sleep` child of this test, never a real session.
        let mut child = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        assert!(send_signal(child.id(), false));
        let status = child.wait().unwrap();
        assert!(!status.success());
    }
}
