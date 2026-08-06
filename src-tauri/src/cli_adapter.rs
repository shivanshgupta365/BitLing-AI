//! Native Codex / Claude CLI discovery and safety helpers.
//!
//! The module intentionally owns no Tauri state. Callers can resolve a CLI once,
//! keep the returned exact path, and use that same path for status checks,
//! login, and chat execution.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    env,
    ffi::OsStr,
    fmt, fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

const STATUS_TIMEOUT: Duration = Duration::from_secs(5);
const LOGIN_SHELL_TIMEOUT: Duration = Duration::from_secs(3);
const STATUS_DETAIL_LIMIT: usize = 400;
const REDACTION: &str = "[REDACTED]";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CliProvider {
    #[serde(rename = "codex-cli")]
    Codex,
    #[serde(rename = "claude-cli")]
    Claude,
}

impl CliProvider {
    pub const fn provider_id(self) -> &'static str {
        match self {
            Self::Codex => "codex-cli",
            Self::Claude => "claude-cli",
        }
    }

    pub const fn executable_name(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude",
        }
    }

    pub const fn auth_status_args(self) -> &'static [&'static str] {
        match self {
            Self::Codex => &["login", "status"],
            Self::Claude => &["auth", "status"],
        }
    }

    pub const fn login_args(self) -> &'static [&'static str] {
        match self {
            Self::Codex => &["login"],
            Self::Claude => &["auth", "login"],
        }
    }

    /// Arguments placed before the user's prompt for non-interactive chat.
    pub const fn chat_args(self) -> &'static [&'static str] {
        match self {
            Self::Codex => &["exec", "--json"],
            Self::Claude => &["-p", "--output-format", "stream-json"],
        }
    }

    pub fn from_provider_id(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "codex" | "codex-cli" => Some(Self::Codex),
            "claude" | "claude-cli" | "claude-code" => Some(Self::Claude),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ResolutionSource {
    Override,
    Path,
    LoginShell,
    AppBundle,
    CommonPath,
    #[cfg_attr(not(test), allow(dead_code))]
    ExactPath,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedCli {
    pub provider: CliProvider,
    pub executable: PathBuf,
    pub source: ResolutionSource,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CliStatus {
    pub provider: CliProvider,
    pub available: bool,
    pub authenticated: bool,
    pub executable: Option<PathBuf>,
    pub source: Option<ResolutionSource>,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginShell {
    Posix,
    #[cfg_attr(not(any(test, windows)), allow(dead_code))]
    PowerShell,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAdapterError {
    NonUnicodePath,
    InvalidShellArgument,
}

impl fmt::Display for CliAdapterError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonUnicodePath => formatter.write_str("CLI path is not valid Unicode"),
            Self::InvalidShellArgument => {
                formatter.write_str("shell arguments may not contain NUL characters")
            }
        }
    }
}

impl std::error::Error for CliAdapterError {}

/// Resolve a provider executable. An explicit override is strict: when supplied,
/// no PATH or common-path fallback is attempted if that path is invalid.
pub fn resolve_cli(provider: CliProvider, override_path: Option<&Path>) -> Option<ResolvedCli> {
    if let Some(path) = override_path {
        return executable_path(path).map(|executable| ResolvedCli {
            provider,
            executable,
            source: ResolutionSource::Override,
        });
    }

    if let Some(executable) =
        env::var_os("PATH").and_then(|path| find_in_path(provider.executable_name(), &path))
    {
        return Some(ResolvedCli {
            provider,
            executable,
            source: ResolutionSource::Path,
        });
    }

    #[cfg(target_os = "macos")]
    if let Some(executable) = resolve_from_login_shell(provider) {
        return Some(ResolvedCli {
            provider,
            executable,
            source: ResolutionSource::LoginShell,
        });
    }

    common_candidates(provider)
        .into_iter()
        .find_map(|(path, source)| {
            executable_path(&path).map(|executable| ResolvedCli {
                provider,
                executable,
                source,
            })
        })
}

/// Resolve and check availability/authentication. This always runs the auth
/// command using the resolved exact path, never by executable name.
pub fn check_cli_status(provider: CliProvider, override_path: Option<&Path>) -> CliStatus {
    match resolve_cli(provider, override_path) {
        Some(resolved) => status_for_resolved(resolved),
        None => {
            let detail = match override_path {
                Some(path) => format!(
                    "{} override is not an executable file: {}",
                    provider.display_name(),
                    path.display()
                ),
                None => format!(
                    "{} CLI was not found on PATH, in the macOS login shell, or in common install locations",
                    provider.display_name()
                ),
            };
            CliStatus {
                provider,
                available: false,
                authenticated: false,
                executable: override_path.map(Path::to_path_buf),
                source: override_path.map(|_| ResolutionSource::Override),
                detail,
            }
        }
    }
}

/// Strictly check one executable path without searching or falling back.
#[cfg_attr(not(test), allow(dead_code))]
pub fn check_cli_status_at_path(provider: CliProvider, path: &Path) -> CliStatus {
    match executable_path(path) {
        Some(executable) => status_for_resolved(ResolvedCli {
            provider,
            executable,
            source: ResolutionSource::ExactPath,
        }),
        None => CliStatus {
            provider,
            available: false,
            authenticated: false,
            executable: Some(path.to_path_buf()),
            source: Some(ResolutionSource::ExactPath),
            detail: format!(
                "{} is not an executable {} CLI path",
                path.display(),
                provider.display_name()
            ),
        },
    }
}

/// Returns true only for a regular file the current platform can execute.
pub fn is_executable_path(path: &Path) -> bool {
    executable_path(path).is_some()
}

fn status_for_resolved(resolved: ResolvedCli) -> CliStatus {
    let provider = resolved.provider;
    let executable = resolved.executable.clone();
    let source = resolved.source;
    match run_capture(&executable, provider.auth_status_args(), STATUS_TIMEOUT) {
        Ok(result) if result.status.is_some_and(|status| status.success()) => CliStatus {
            provider,
            available: true,
            authenticated: true,
            executable: Some(executable.clone()),
            source: Some(source),
            detail: format!(
                "{} CLI is available and authenticated at {}",
                provider.display_name(),
                executable.display()
            ),
        },
        Ok(result) => {
            let reason = if result.timed_out {
                "authentication check timed out".to_string()
            } else {
                let diagnostic = if result.stderr.iter().all(|byte| byte.is_ascii_whitespace()) {
                    &result.stdout
                } else {
                    &result.stderr
                };
                let diagnostic = stderr_excerpt(diagnostic);
                if diagnostic.is_empty() {
                    "not signed in".to_string()
                } else {
                    format!("not signed in: {diagnostic}")
                }
            };
            CliStatus {
                provider,
                available: true,
                authenticated: false,
                executable: Some(executable),
                source: Some(source),
                detail: format!("{} CLI is available but {reason}", provider.display_name()),
            }
        }
        Err(error) => CliStatus {
            provider,
            available: true,
            authenticated: false,
            executable: Some(executable),
            source: Some(source),
            detail: format!(
                "{} CLI was found but its authentication status could not be checked: {}",
                provider.display_name(),
                redact_sensitive_stderr(&error.to_string())
            ),
        },
    }
}

fn executable_path(path: &Path) -> Option<PathBuf> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() {
        return None;
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return None;
        }
    }

    #[cfg(windows)]
    {
        let extension = path
            .extension()
            .and_then(OsStr::to_str)
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !matches!(extension.as_str(), "exe" | "com" | "cmd" | "bat") {
            return None;
        }
    }

    if path.is_absolute() {
        Some(path.to_path_buf())
    } else {
        env::current_dir()
            .ok()
            .map(|directory| directory.join(path))
    }
}

fn find_in_path(name: &str, path_value: &OsStr) -> Option<PathBuf> {
    for directory in env::split_paths(path_value) {
        #[cfg(windows)]
        {
            let path_ext = env::var_os("PATHEXT")
                .unwrap_or_else(|| std::ffi::OsString::from(".COM;.EXE;.BAT;.CMD"));
            let requested_has_extension = Path::new(name).extension().is_some();
            if requested_has_extension {
                if let Some(path) = executable_path(&directory.join(name)) {
                    return Some(path);
                }
            } else {
                for extension in path_ext
                    .to_string_lossy()
                    .split(';')
                    .filter(|item| !item.is_empty())
                {
                    let extension = extension.trim_start_matches('.');
                    if let Some(path) =
                        executable_path(&directory.join(format!("{name}.{extension}")))
                    {
                        return Some(path);
                    }
                }
            }
        }

        #[cfg(not(windows))]
        if let Some(path) = executable_path(&directory.join(name)) {
            return Some(path);
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn resolve_from_login_shell(provider: CliProvider) -> Option<PathBuf> {
    let shell = env::var_os("SHELL")
        .map(PathBuf::from)
        .filter(|path| is_executable_path(path))
        .unwrap_or_else(|| PathBuf::from("/bin/zsh"));
    let command = format!(
        "command -v -- {}",
        quote_posix_shell_arg(provider.executable_name()).ok()?
    );
    let result = run_capture(&shell, &["-l", "-c", &command], LOGIN_SHELL_TIMEOUT).ok()?;
    if result.timed_out || !result.status.is_some_and(|status| status.success()) {
        return None;
    }

    String::from_utf8_lossy(&result.stdout)
        .lines()
        .rev()
        .map(str::trim)
        .filter(|line| line.starts_with('/'))
        .find_map(|line| executable_path(Path::new(line)))
}

fn common_candidates(provider: CliProvider) -> Vec<(PathBuf, ResolutionSource)> {
    let name = provider.executable_name();
    let mut candidates = Vec::new();

    #[cfg(target_os = "macos")]
    {
        let app_roots = std::iter::once(PathBuf::from("/Applications"))
            .chain(home_dir().map(|home| home.join("Applications")));
        for root in app_roots {
            let app_name = provider.display_name();
            candidates.push((
                root.join(format!("{app_name}.app/Contents/Resources/{name}")),
                ResolutionSource::AppBundle,
            ));
            candidates.push((
                root.join(format!("{app_name}.app/Contents/MacOS/{name}")),
                ResolutionSource::AppBundle,
            ));
        }

        for directory in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
            candidates.push((
                Path::new(directory).join(name),
                ResolutionSource::CommonPath,
            ));
        }
        if let Some(home) = home_dir() {
            for relative in [
                ".local/bin",
                ".npm-global/bin",
                "Library/pnpm",
                ".bun/bin",
                ".volta/bin",
            ] {
                candidates.push((home.join(relative).join(name), ResolutionSource::CommonPath));
            }
            if provider == CliProvider::Claude {
                candidates.push((
                    home.join(".claude/local/claude"),
                    ResolutionSource::CommonPath,
                ));
            }
        }
    }

    #[cfg(windows)]
    {
        let file_names = [
            format!("{name}.exe"),
            format!("{name}.cmd"),
            format!("{name}.bat"),
        ];
        if let Some(app_data) = env::var_os("APPDATA").map(PathBuf::from) {
            for file_name in &file_names {
                candidates.push((
                    app_data.join("npm").join(file_name),
                    ResolutionSource::CommonPath,
                ));
            }
        }
        if let Some(local_app_data) = env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            for file_name in &file_names {
                candidates.push((
                    local_app_data.join("Programs").join(name).join(file_name),
                    ResolutionSource::CommonPath,
                ));
                candidates.push((
                    local_app_data.join("Microsoft/WindowsApps").join(file_name),
                    ResolutionSource::CommonPath,
                ));
            }
            candidates.push((
                local_app_data
                    .join(provider.display_name())
                    .join("resources")
                    .join(format!("{name}.exe")),
                ResolutionSource::AppBundle,
            ));
        }
        if let Some(home) = home_dir() {
            for file_name in &file_names {
                candidates.push((
                    home.join(".local/bin").join(file_name),
                    ResolutionSource::CommonPath,
                ));
            }
            if provider == CliProvider::Claude {
                candidates.push((
                    home.join(".claude/local/claude.exe"),
                    ResolutionSource::CommonPath,
                ));
            }
        }
    }

    candidates
}

fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        env::var_os("USERPROFILE").map(PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        env::var_os("HOME").map(PathBuf::from)
    }
}

struct CapturedCommand {
    status: Option<ExitStatus>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    timed_out: bool,
}

fn run_capture(executable: &Path, args: &[&str], timeout: Duration) -> io::Result<CapturedCommand> {
    let mut child = Command::new(executable)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stdout_reader = thread::spawn(move || read_pipe(stdout));
    let stderr_reader = thread::spawn(move || read_pipe(stderr));
    let started = Instant::now();
    let (status, timed_out) = loop {
        if let Some(status) = child.try_wait()? {
            break (Some(status), false);
        }
        if started.elapsed() >= timeout {
            let _ = child.kill();
            break (child.wait().ok(), true);
        }
        thread::sleep(Duration::from_millis(20));
    };

    let stdout = stdout_reader.join().unwrap_or_default();
    let stderr = stderr_reader.join().unwrap_or_default();
    Ok(CapturedCommand {
        status,
        stdout,
        stderr,
        timed_out,
    })
}

fn read_pipe<R: Read>(pipe: Option<R>) -> Vec<u8> {
    let mut bytes = Vec::new();
    if let Some(mut pipe) = pipe {
        let _ = pipe.read_to_end(&mut bytes);
    }
    bytes
}

/// Quote one argument for a POSIX-compatible shell using a single-quoted
/// literal. NUL is rejected because no shell command can represent it safely.
pub fn quote_posix_shell_arg(value: &str) -> Result<String, CliAdapterError> {
    reject_nul(value)?;
    Ok(format!("'{}'", value.replace('\'', "'\"'\"'")))
}

/// Quote one literal for PowerShell. This avoids cmd.exe metacharacter and
/// percent-expansion hazards when opening the Windows login terminal.
pub fn quote_powershell_literal(value: &str) -> Result<String, CliAdapterError> {
    reject_nul(value)?;
    Ok(format!("'{}'", value.replace('\'', "''")))
}

/// Quote a complete AppleScript string literal, including surrounding quotes.
pub fn quote_applescript_string(value: &str) -> Result<String, CliAdapterError> {
    reject_nul(value)?;
    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('"');
    for character in value.chars() {
        match character {
            '\\' => quoted.push_str("\\\\"),
            '"' => quoted.push_str("\\\""),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            character => quoted.push(character),
        }
    }
    quoted.push('"');
    Ok(quoted)
}

/// Build the command text passed to a newly opened terminal for an interactive
/// provider login. The executable path and every argument are quoted separately.
pub fn build_login_shell_command(
    provider: CliProvider,
    executable: &Path,
    shell: LoginShell,
) -> Result<String, CliAdapterError> {
    let executable = executable.to_str().ok_or(CliAdapterError::NonUnicodePath)?;
    let quote = |value: &str| match shell {
        LoginShell::Posix => quote_posix_shell_arg(value),
        LoginShell::PowerShell => quote_powershell_literal(value),
    };
    let mut pieces = Vec::with_capacity(provider.login_args().len() + 1);
    pieces.push(quote(executable)?);
    for argument in provider.login_args() {
        pieces.push(quote(argument)?);
    }
    let command = pieces.join(" ");
    Ok(match shell {
        LoginShell::Posix => command,
        LoginShell::PowerShell => format!("& {command}"),
    })
}

fn reject_nul(value: &str) -> Result<(), CliAdapterError> {
    if value.contains('\0') {
        Err(CliAdapterError::InvalidShellArgument)
    } else {
        Ok(())
    }
}

/// Parse one Codex `exec --json` JSONL event. Only explicit assistant message
/// payloads are returned; reasoning, tool calls, usage, IDs, and malformed lines
/// are ignored instead of being surfaced as chat text.
pub fn parse_codex_jsonl_assistant_text(line: &str) -> Option<String> {
    let value: Value = serde_json::from_str(line.trim()).ok()?;
    let event_type = value.get("type").and_then(Value::as_str)?;
    let text = match event_type {
        "item.completed" => {
            let item = value.get("item")?;
            match item.get("type").and_then(Value::as_str) {
                Some("agent_message" | "assistant_message") => message_text(item),
                _ => None,
            }
        }
        "agent_message" | "assistant_message" => message_text(&value),
        "message" if value.get("role").and_then(Value::as_str) == Some("assistant") => {
            message_text(&value)
        }
        "response.output_text.delta" | "output_text.delta" => value
            .get("delta")
            .and_then(Value::as_str)
            .map(str::to_owned),
        _ => None,
    }?;
    (!text.is_empty()).then_some(text)
}

/// Parse a complete JSONL buffer into assistant chunks in source order.
#[cfg_attr(not(test), allow(dead_code))]
pub fn parse_codex_jsonl(input: &str) -> Vec<String> {
    input
        .lines()
        .filter_map(parse_codex_jsonl_assistant_text)
        .collect()
}

fn message_text(value: &Value) -> Option<String> {
    if let Some(text) = value.get("text").and_then(Value::as_str) {
        return Some(text.to_owned());
    }
    match value.get("content")? {
        Value::String(text) => Some(text.clone()),
        Value::Array(parts) => {
            let mut output = String::new();
            for part in parts {
                let part_type = part.get("type").and_then(Value::as_str);
                if matches!(part_type, Some("text" | "output_text")) {
                    if let Some(text) = part.get("text").and_then(Value::as_str) {
                        output.push_str(text);
                    }
                }
            }
            (!output.is_empty()).then_some(output)
        }
        _ => None,
    }
}

/// Redact common API keys, bearer credentials, auth JSON fields, environment
/// assignments, and JWTs before stderr is shown to the UI or written to logs.
pub fn redact_sensitive_stderr(stderr: &str) -> String {
    let lower = stderr.to_ascii_lowercase();
    let bytes = stderr.as_bytes();
    let lower_bytes = lower.as_bytes();
    let mut spans = Vec::new();

    for key in [
        "openai_api_key",
        "anthropic_api_key",
        "api_key",
        "api-key",
        "apikey",
        "x-api-key",
        "x-goog-api-key",
        "access_token",
        "refresh_token",
        "session_token",
        "id_token",
        "authorization",
        "proxy_authorization",
        "client_secret",
        "secret_key",
        "password",
        "passwd",
        "credential",
        "token",
    ] {
        collect_key_value_spans(bytes, lower_bytes, key.as_bytes(), &mut spans);
    }

    collect_prefixed_token_spans(bytes, lower_bytes, b"bearer ", 7, &mut spans);
    collect_prefixed_token_spans(bytes, lower_bytes, b"sk-", 0, &mut spans);
    collect_prefixed_token_spans(bytes, lower_bytes, b"sk_", 0, &mut spans);
    collect_prefixed_token_spans(bytes, lower_bytes, b"ghp_", 0, &mut spans);
    collect_prefixed_token_spans(bytes, lower_bytes, b"gho_", 0, &mut spans);
    collect_prefixed_token_spans(bytes, lower_bytes, b"github_pat_", 0, &mut spans);
    collect_jwt_spans(bytes, &mut spans);

    if spans.is_empty() {
        return stderr.to_owned();
    }
    spans.sort_unstable_by_key(|span| span.0);
    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(spans.len());
    for (start, end) in spans {
        if start >= end {
            continue;
        }
        if let Some(last) = merged.last_mut().filter(|last| start <= last.1) {
            last.1 = last.1.max(end);
        } else {
            merged.push((start, end));
        }
    }

    let mut output = String::with_capacity(stderr.len());
    let mut cursor = 0;
    for (start, end) in merged {
        output.push_str(&stderr[cursor..start]);
        output.push_str(REDACTION);
        cursor = end;
    }
    output.push_str(&stderr[cursor..]);
    output
}

fn collect_key_value_spans(
    bytes: &[u8],
    lower: &[u8],
    key: &[u8],
    spans: &mut Vec<(usize, usize)>,
) {
    let mut offset = 0;
    while let Some(relative) = find_bytes(&lower[offset..], key) {
        let start = offset + relative;
        let mut cursor = start + key.len();
        if cursor < bytes.len() && matches!(bytes[cursor], b'\'' | b'"') {
            cursor += 1;
        }
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if cursor >= bytes.len() || !matches!(bytes[cursor], b':' | b'=') {
            offset = start + key.len();
            continue;
        }
        cursor += 1;
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        let quote = bytes
            .get(cursor)
            .copied()
            .filter(|byte| matches!(byte, b'\'' | b'"'));
        if quote.is_some() {
            cursor += 1;
        }
        let value_start = cursor;
        while cursor < bytes.len() {
            let byte = bytes[cursor];
            if quote.is_some_and(|quote| byte == quote)
                || (quote.is_none() && is_secret_delimiter(byte))
            {
                break;
            }
            cursor += 1;
        }
        if value_start < cursor {
            spans.push((value_start, cursor));
        }
        offset = (start + key.len()).min(bytes.len());
    }
}

fn collect_prefixed_token_spans(
    bytes: &[u8],
    lower: &[u8],
    prefix: &[u8],
    keep_prefix: usize,
    spans: &mut Vec<(usize, usize)>,
) {
    let mut offset = 0;
    while let Some(relative) = find_bytes(&lower[offset..], prefix) {
        let found = offset + relative;
        if found > 0 && is_token_byte(bytes[found - 1]) {
            offset = found + prefix.len();
            continue;
        }
        let start = found + keep_prefix;
        let mut end = found + prefix.len();
        while end < bytes.len() && !is_secret_delimiter(bytes[end]) {
            end += 1;
        }
        if end.saturating_sub(found) >= prefix.len() + 4 {
            spans.push((start, end));
        }
        offset = (found + prefix.len()).min(bytes.len());
    }
}

fn collect_jwt_spans(bytes: &[u8], spans: &mut Vec<(usize, usize)>) {
    let mut start = 0;
    while start < bytes.len() {
        while start < bytes.len() && is_secret_delimiter(bytes[start]) {
            start += 1;
        }
        let mut end = start;
        while end < bytes.len() && !is_secret_delimiter(bytes[end]) {
            end += 1;
        }
        if end.saturating_sub(start) >= 20
            && bytes[start..end].starts_with(b"eyJ")
            && bytes[start..end]
                .iter()
                .filter(|byte| **byte == b'.')
                .count()
                >= 2
        {
            spans.push((start, end));
        }
        start = end.saturating_add(1);
    }
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn is_secret_delimiter(byte: u8) -> bool {
    byte.is_ascii_whitespace()
        || matches!(
            byte,
            b'\'' | b'"' | b'`' | b',' | b';' | b'&' | b')' | b'(' | b']' | b'[' | b'}' | b'{'
        )
}

fn is_token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.')
}

fn stderr_excerpt(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let redacted = redact_sensitive_stderr(text.trim());
    let mut excerpt: String = redacted.chars().take(STATUS_DETAIL_LIMIT).collect();
    if redacted.chars().count() > STATUS_DETAIL_LIMIT {
        excerpt.push('…');
    }
    excerpt
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_ids_and_commands_are_stable() {
        assert_eq!(
            CliProvider::from_provider_id("codex-cli"),
            Some(CliProvider::Codex)
        );
        assert_eq!(CliProvider::from_provider_id("Claude Code"), None);
        assert_eq!(CliProvider::Claude.auth_status_args(), &["auth", "status"]);
        assert_eq!(CliProvider::Codex.login_args(), &["login"]);
        assert_eq!(CliProvider::Codex.chat_args(), &["exec", "--json"]);
        assert_eq!(
            serde_json::to_string(&CliProvider::Claude).unwrap(),
            "\"claude-cli\""
        );
    }

    #[test]
    fn shell_quoting_treats_metacharacters_as_literals() {
        assert_eq!(
            quote_posix_shell_arg("a b'; $(touch nope)").unwrap(),
            "'a b'\"'\"'; $(touch nope)'"
        );
        assert_eq!(
            quote_powershell_literal("C:\\Odd Path\\it's&safe.cmd").unwrap(),
            "'C:\\Odd Path\\it''s&safe.cmd'"
        );
        assert!(quote_posix_shell_arg("bad\0arg").is_err());
    }

    #[test]
    fn login_commands_quote_the_exact_path_and_args() {
        let posix = build_login_shell_command(
            CliProvider::Claude,
            Path::new("/Applications/Odd App/claude's cli"),
            LoginShell::Posix,
        )
        .unwrap();
        assert_eq!(
            posix,
            "'/Applications/Odd App/claude'\"'\"'s cli' 'auth' 'login'"
        );

        let powershell = build_login_shell_command(
            CliProvider::Codex,
            Path::new(r"C:\Program Files\Codex\codex.exe"),
            LoginShell::PowerShell,
        )
        .unwrap();
        assert_eq!(
            powershell,
            "& 'C:\\Program Files\\Codex\\codex.exe' 'login'"
        );
    }

    #[test]
    fn applescript_strings_cannot_break_out_of_the_literal() {
        assert_eq!(
            quote_applescript_string("say \"hello\" \\ done").unwrap(),
            "\"say \\\"hello\\\" \\\\ done\""
        );
    }

    #[test]
    fn codex_jsonl_returns_only_assistant_text() {
        let jsonl = r#"
{"type":"thread.started","thread_id":"secret-thread","text":"metadata"}
{"type":"item.completed","item":{"type":"reasoning","text":"private reasoning"}}
{"type":"item.completed","item":{"type":"agent_message","text":"Hello "}}
{"type":"response.output_text.delta","delta":"world"}
{"type":"turn.completed","usage":{"output_tokens":2}}
not json
{"type":"message","role":"user","content":"ignore me"}
{"type":"message","role":"assistant","content":[{"type":"output_text","text":"!"}]}
"#;
        assert_eq!(parse_codex_jsonl(jsonl), vec!["Hello ", "world", "!"]);
    }

    #[test]
    fn codex_jsonl_does_not_recursively_surface_metadata_text() {
        let line = r#"{"type":"item.completed","text":"outer","item":{"type":"tool_call","text":"tool metadata","result":{"text":"nested"}}}"#;
        assert_eq!(parse_codex_jsonl_assistant_text(line), None);
    }

    #[test]
    fn stderr_redaction_covers_headers_env_json_tokens_and_jwts() {
        let input = concat!(
            "OPENAI_API_KEY=sk-test-123456789 failed\n",
            "Authorization: Bearer abc.def.secret\n",
            "{\"access_token\":\"top-secret-value\"}\n",
            "jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.signature\n",
            "safe diagnostic"
        );
        let redacted = redact_sensitive_stderr(input);
        assert!(!redacted.contains("sk-test"));
        assert!(!redacted.contains("abc.def.secret"));
        assert!(!redacted.contains("top-secret-value"));
        assert!(!redacted.contains("eyJhbGci"));
        assert!(redacted.contains("safe diagnostic"));
        assert!(redacted.matches(REDACTION).count() >= 4);
    }

    #[test]
    fn an_invalid_override_is_strict_and_exact_status_does_not_fallback() {
        let missing = env::temp_dir().join("petcreator-definitely-missing-cli");
        assert_eq!(resolve_cli(CliProvider::Codex, Some(&missing)), None);
        let status = check_cli_status_at_path(CliProvider::Codex, &missing);
        assert!(!status.available);
        assert!(!status.authenticated);
        assert_eq!(status.source, Some(ResolutionSource::ExactPath));
    }

    #[cfg(unix)]
    #[test]
    fn path_lookup_and_exact_auth_check_use_the_selected_file() {
        use std::os::unix::fs::PermissionsExt;
        use std::sync::atomic::{AtomicU64, Ordering};

        static NEXT: AtomicU64 = AtomicU64::new(0);
        let unique = NEXT.fetch_add(1, Ordering::Relaxed);
        let directory = env::temp_dir().join(format!(
            "petcreator-cli-adapter-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).unwrap();
        let executable = directory.join("codex");
        fs::write(
            &executable,
            "#!/bin/sh\n[ \"$1\" = login ] && [ \"$2\" = status ]\n",
        )
        .unwrap();
        let mut permissions = fs::metadata(&executable).unwrap().permissions();
        permissions.set_mode(0o700);
        fs::set_permissions(&executable, permissions).unwrap();

        let found = find_in_path("codex", directory.as_os_str()).unwrap();
        assert_eq!(found, executable);
        let status = check_cli_status_at_path(CliProvider::Codex, &found);
        assert!(status.available);
        assert!(status.authenticated);
        assert_eq!(status.executable.as_deref(), Some(found.as_path()));

        fs::remove_dir_all(directory).unwrap();
    }
}
