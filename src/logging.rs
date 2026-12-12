use log::LevelFilter;
use std::{fs, path::PathBuf};

/// Environment variable that overrides the log level, e.g. `AVTUI_LOG=debug`.
const LOG_LEVEL_ENV: &str = "AVTUI_LOG";

/// Directory for log files: `$XDG_STATE_HOME/avtui` (usually `~/.local/state/avtui`) on Linux,
/// falling back to the local data dir on platforms without a state dir.
pub fn get_log_dir() -> Option<PathBuf> {
    dirs::state_dir()
        .or_else(dirs::data_local_dir)
        .map(|d| d.join("avtui"))
}

/// Routes `log` macros (`warn!`, `info!`, ...) to `avtui.log` in the log dir.
/// Never logs to stdout/stderr, since that would corrupt the TUI.
pub fn init_logging() -> Result<PathBuf, String> {
    let level = std::env::var(LOG_LEVEL_ENV)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(LevelFilter::Info);
    let log_dir = get_log_dir().ok_or("Couldn't determine log directory")?;
    fs::create_dir_all(&log_dir).map_err(|e| format!("Couldn't create {log_dir:?}: {e}"))?;
    let log_path = log_dir.join("avtui.log");
    let log_file =
        fern::log_file(&log_path).map_err(|e| format!("Couldn't open {log_path:?}: {e}"))?;
    fern::Dispatch::new()
        .format(|out, message, record| {
            out.finish(format_args!(
                "{} {:<5} [{}] {}",
                chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"),
                record.level(),
                record.target(),
                message
            ))
        })
        .level(level)
        .chain(log_file)
        .apply()
        .map_err(|e| e.to_string())?;
    Ok(log_path)
}
