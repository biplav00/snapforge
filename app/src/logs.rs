use std::collections::VecDeque;
use std::fmt::{Debug, Write as _};
use std::fs::{self, File, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use gpui::{App, Global};
use jiff::ZonedDateTime;
use snapforge_storage::config::AppConfig;
use tracing::field::{Field, Visit};
use tracing::level_filters::LevelFilter;
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

const NAME: &str = "snapforge.log";
const MOST_BYTES: u64 = 10 * 1024 * 1024;
const MOST_LINES: usize = 2000;
const DETAIL: Level = if cfg!(debug_assertions) {
    Level::DEBUG
} else {
    Level::INFO
};

pub struct Line {
    pub level: Level,
    pub text: String,
}

enum Job {
    Write(String),
    Clear,
}

struct Queue {
    recent: VecDeque<Arc<Line>>,
    jobs: mpsc::Sender<Job>,
}

pub struct Log {
    pub path: PathBuf,
    pub changes: async_channel::Receiver<()>,
    changed: async_channel::Sender<()>,
    queue: Mutex<Queue>,
}

pub struct Logs(pub Arc<Log>);

impl Global for Logs {}

pub fn start(cx: &mut App) {
    let log = Log::new(&folder());
    if let Err(error) = tracing::subscriber::set_global_default(log.clone()) {
        eprintln!("Logging is off: {error}");
    }
    tracing::info!(
        "Snapforge {} started on {} {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    cx.set_global(Logs(log));
}

fn folder() -> PathBuf {
    if cfg!(target_os = "macos") {
        let home = std::env::home_dir().unwrap_or_default();
        home.join("Library/Logs/Snapforge")
    } else {
        AppConfig::config_path().with_file_name("logs")
    }
}

impl Log {
    pub fn new(folder: &Path) -> Arc<Self> {
        let path = folder.join(NAME);
        let (jobs, work) = mpsc::channel();
        let (changed, changes) = async_channel::bounded(1);
        let target = path.clone();
        std::thread::spawn(move || write_all(&target, &work, MOST_BYTES));
        Arc::new(Self {
            path,
            changes,
            changed,
            queue: Mutex::new(Queue {
                recent: VecDeque::new(),
                jobs,
            }),
        })
    }

    pub fn recent(&self) -> Vec<Arc<Line>> {
        self.queue().recent.iter().cloned().collect()
    }

    pub fn clear(&self) {
        let mut queue = self.queue();
        queue.recent.clear();
        let _ = queue.jobs.send(Job::Clear);
        let _ = self.changed.try_send(());
    }

    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn add(&self, level: Level, target: &str, message: &str) {
        let now = ZonedDateTime::now();
        let thread = std::thread::current();
        let name = level.as_str();
        let stored = format!(
            "{} [{name}] {}/{target}: {message}\n",
            now.strftime("%Y-%m-%dT%H:%M:%S.%3f"),
            thread.name().unwrap_or("worker"),
        );
        let shown = format!(
            "{} {:<5} {message}",
            now.strftime("%H:%M:%S"),
            name.to_lowercase()
        );
        let mut queue = self.queue();
        if queue.recent.len() == MOST_LINES {
            queue.recent.pop_front();
        }
        queue
            .recent
            .push_back(Arc::new(Line { level, text: shown }));
        let _ = queue.jobs.send(Job::Write(stored));
        let _ = self.changed.try_send(());
    }
}

fn write_all(path: &Path, work: &mpsc::Receiver<Job>, most: u64) {
    let old = path.with_extension("log.1");
    let mut file = None;
    for job in work {
        match job {
            Job::Clear => {
                file = None;
                let _ = fs::remove_file(&old);
                let _ = File::create(path);
            }
            Job::Write(line) => {
                if !cfg!(test) {
                    let _ = std::io::stderr().write_all(line.as_bytes());
                }
                if file.is_none() {
                    file = open(path);
                }
                if let Some(open) = &mut file {
                    let _ = open.write_all(line.as_bytes());
                    if open.metadata().is_ok_and(|about| about.len() >= most) {
                        file = None;
                        let _ = fs::rename(path, &old);
                    }
                }
            }
        }
    }
}

fn open(path: &Path) -> Option<File> {
    fs::create_dir_all(path.parent()?).ok()?;
    OpenOptions::new().create(true).append(true).open(path).ok()
}

struct Message(String);

impl Visit for Message {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        let _ = if field.name() == "message" {
            write!(self.0, "{value:?}")
        } else {
            write!(self.0, " {field}={value:?}")
        };
    }
}

impl Subscriber for Log {
    fn enabled(&self, about: &Metadata<'_>) -> bool {
        about.is_event() && *about.level() <= DETAIL && about.target().starts_with("snapforge")
    }

    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(DETAIL.into())
    }

    fn event(&self, event: &Event<'_>) {
        let mut message = Message(String::new());
        event.record(&mut message);
        let about = event.metadata();
        self.add(*about.level(), about.target(), &message.0);
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_our_events_and_drops_other_libraries() {
        let folder = tempfile::tempdir().unwrap();
        let log = Log::new(folder.path());
        tracing::subscriber::with_default(log.clone(), || {
            tracing::error!(target: "gpui::window", "not ours");
            tracing::trace!("too much detail");
            tracing::warn!(count = 3, "low disk");
            for number in 0..MOST_LINES {
                tracing::info!("line {number}");
            }
        });
        let lines = log.recent();
        assert_eq!(lines.len(), MOST_LINES);
        assert!(
            lines[0].text.ends_with(" info  line 0"),
            "{}",
            lines[0].text
        );
        assert!(log.changes.try_recv().is_ok());
        log.clear();
        assert!(log.recent().is_empty());
    }

    #[test]
    fn the_file_has_a_size_limit_and_can_be_cleared() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("new").join(NAME);
        let old = path.with_file_name("snapforge.log.1");
        let run = |jobs: Vec<Job>| {
            let (sender, work) = mpsc::channel();
            for job in jobs {
                sender.send(job).unwrap();
            }
            drop(sender);
            write_all(&path, &work, 10);
        };
        let line = |text: &str| Job::Write(format!("{text}\n"));
        run(vec![line("one"), line("two")]);
        assert_eq!(fs::read_to_string(&path).unwrap(), "one\ntwo\n");
        run(vec![line("three"), line("four")]);
        assert_eq!(fs::read_to_string(&old).unwrap(), "one\ntwo\nthree\n");
        assert_eq!(fs::read_to_string(&path).unwrap(), "four\n");
        run(vec![Job::Clear, line("five")]);
        assert!(!old.exists());
        assert_eq!(fs::read_to_string(&path).unwrap(), "five\n");
    }
}
