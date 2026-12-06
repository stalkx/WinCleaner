//! File-based diagnostics logging.
//!
//! Logs stay in the local data directory. Nothing is sent over the network and
//! log contents are never uploaded.

use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::EnvFilter;

use crate::config::LogLevel;
use crate::error::{CoreError, Result};

/// Keeps the background log writer alive for the lifetime of the process.
pub struct LogGuard {
    _worker: WorkerGuard,
}

/// Initialize tracing with a rolling file in `log_dir`.
///
/// `RUST_LOG` can override the configured level for development builds.
pub fn init(log_dir: &Path, level: LogLevel) -> Result<LogGuard> {
    std::fs::create_dir_all(log_dir).map_err(|e| CoreError::io(log_dir.to_path_buf(), e))?;

    let appender = tracing_appender::rolling::never(log_dir, "clearwin.log");
    let (writer, worker) = tracing_appender::non_blocking(appender);

    let filter = EnvFilter::builder()
        .with_default_directive(level_filter(level).into())
        .from_env_lossy();

    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_ansi(false)
        .with_target(true)
        .with_thread_names(false)
        .with_thread_ids(false)
        .try_init()
        .map_err(|error| CoreError::Config(format!("could not initialize logging: {error}")))?;

    Ok(LogGuard { _worker: worker })
}

fn level_filter(level: LogLevel) -> tracing::level_filters::LevelFilter {
    use tracing::level_filters::LevelFilter;
    match level {
        LogLevel::Off => LevelFilter::OFF,
        LogLevel::Error => LevelFilter::ERROR,
        LogLevel::Warn => LevelFilter::WARN,
        LogLevel::Info => LevelFilter::INFO,
        LogLevel::Debug => LevelFilter::DEBUG,
        LogLevel::Trace => LevelFilter::TRACE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_every_level() {
        use tracing::level_filters::LevelFilter;
        assert_eq!(level_filter(LogLevel::Off), LevelFilter::OFF);
        assert_eq!(level_filter(LogLevel::Error), LevelFilter::ERROR);
        assert_eq!(level_filter(LogLevel::Warn), LevelFilter::WARN);
        assert_eq!(level_filter(LogLevel::Info), LevelFilter::INFO);
        assert_eq!(level_filter(LogLevel::Debug), LevelFilter::DEBUG);
        assert_eq!(level_filter(LogLevel::Trace), LevelFilter::TRACE);
    }
}
