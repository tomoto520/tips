#![cfg_attr(not(feature = "gpui-component-ui"), allow(dead_code))]

//! In-app debug terminal log capture.
//!
//! Log records are still forwarded to `env_logger` (stderr) and are also kept
//! in a small in-memory ring buffer so the optional debug terminal panel can
//! display recent runtime output without spawning an external terminal.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};

use log::{Log, Metadata, Record};

const MAX_LINES: usize = 160;

static LINES: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();

fn buffer() -> &'static Mutex<VecDeque<String>> {
    LINES.get_or_init(|| Mutex::new(VecDeque::new()))
}

struct CaptureLogger {
    inner: env_logger::Logger,
}

impl Log for CaptureLogger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        self.inner.enabled(metadata)
    }

    fn log(&self, record: &Record<'_>) {
        if self.inner.enabled(record.metadata()) {
            push_line(format!("[{}] {}", record.level(), record.args()));
            self.inner.log(record);
        }
    }

    fn flush(&self) {
        self.inner.flush();
    }
}

/// Initialize `env_logger` wrapped with the in-memory debug terminal capture.
pub fn init_logging(default_filter: &str) {
    let mut builder =
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(default_filter));
    let inner = builder.build();
    let max_level = inner.filter();
    let logger = CaptureLogger { inner };
    if log::set_boxed_logger(Box::new(logger)).is_ok() {
        log::set_max_level(max_level);
    }
}

pub fn push_line(line: String) {
    let mut lines = buffer()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if lines.len() >= MAX_LINES {
        lines.pop_front();
    }
    lines.push_back(line);
}

pub fn recent_lines(limit: usize) -> Vec<String> {
    let lines = buffer()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let skip = lines.len().saturating_sub(limit);
    lines.iter().skip(skip).cloned().collect()
}

pub fn clear_lines() {
    buffer()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_buffer_keeps_newest_lines_with_limit() {
        clear_lines();
        for index in 0..(MAX_LINES + 5) {
            push_line(format!("line-{index}"));
        }
        let expected_last = format!("line-{}", MAX_LINES + 4);
        let all = recent_lines(usize::MAX);
        assert_eq!(all.len(), MAX_LINES);
        assert_eq!(all.first().map(String::as_str), Some("line-5"));
        assert_eq!(all.last().map(String::as_str), Some(expected_last.as_str()));
        let tail = recent_lines(3);
        assert_eq!(tail.len(), 3);
        assert_eq!(
            tail.last().map(String::as_str),
            Some(expected_last.as_str())
        );
    }
}
