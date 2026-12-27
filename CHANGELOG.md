# Changelog

## 1.2.16 (2026-12-27)

- Add a complete Zcode adapter with analytics, projects, prompt history, transcripts, plans, instructions, configuration, hooks, skills, and permissions pages.
- Show verified live Zcode token and MCP plan limits, together with local session, model, tool, token, and project statistics.
- Show active Zcode agents in the tray and allow verified sessions to be stopped safely on macOS and Linux.
- Add normal and warning Zcode icons to the macOS menu bar indicator.
- Report Codex as 100% used when any account-level limit is exhausted, including the weekly limit.

## 1.2.15 (2026-12-20)

- Show the Codex Team plan's primary 5-hour usage in the menu bar. Pro and other plans continue to show weekly usage, and model-specific limits no longer override the account quota.

## 1.2.14 (2026-12-14)

- Show local Cursor AI code attribution in the tray even when Cursor usage is disconnected.
- Detect encrypted Cursor logins and explain how to connect with a WorkosCursorSessionToken cookie. Encrypted local tokens are never sent as login credentials.
- Show clear reconnect instructions for rejected logins, while keeping connections active during network errors, rate limits, and temporary service failures.
- Clarify that pasted Cursor cookies are stored encrypted on this computer, with the encryption key in the OS keychain.

## 1.2.13 (2026-12-09)

- Show model effort level and the working folder in the default Claude Code status line, with home paths shortened to `~` and brighter colors for readability.
- Automatically upgrade untouched AgentHarbor status line scripts on launch and when saving settings. Custom commands, edited scripts, and symlinks are preserved.
- Sanitize model and folder text to prevent terminal escape sequences from being interpreted.

## 1.2.12 (2026-12-02)

- Fix the tray panel opening on the wrong display when using multiple monitors, including mixed Retina and standard display scaling.
- Keep the panel within the clicked display's usable area. Clicking the tray icon on another display moves the open panel there; clicking it again in the same place closes it.

## 1.2.11 (2026-12-01)

- Claude Code: AgentHarbor uses your Claude Code login read-only, or its own sign-in, so checking usage no longer refreshes Claude Code's login or logs you out. Paused usage shows clear next steps and a countdown to the next automatic check.
- Security: saved provider tokens are encrypted, with the encryption key kept in your OS keychain. The old plain-text token file is migrated and removed, and token copies no longer appear in the Secrets Manager.
- See running Claude Code agents from the tray or Claude page, including name, folder, branch, model, run time, estimated cost and context. Stop one agent or all of them.
- The tray now has an "Update available" pill with Skip, Later (reminds you again in 3 days), and Install and Relaunch.

Upgrade notes:

- On first launch, macOS asks for access to "AgentHarbor Safe Storage". Choose Always Allow.
- If you previously used "Sign in with Claude", sign in once more. Unmarked legacy tokens are removed for safety.
- Going back to an older version loses access to saved provider tokens because older versions cannot read the encrypted file.
- Stopping agents works on macOS only. Agent cost and context are estimates.

## 1.2.10 (2026-10-04)

- Show live Codex activity in the macOS menu-bar panel: working conversations, active helper agents, and conversations waiting for a reply or approval.
- Refresh counts every three seconds while the panel is visible. Idle conversations are excluded, and an unavailable service is reported explicitly.
- Read activity from the existing local Codex service without starting conversations or reading their message history.

Live Codex activity is currently unavailable on Windows and does not include separately hosted Codex processes.
