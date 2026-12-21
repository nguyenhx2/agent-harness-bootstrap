//! Starting a process for an operation (ADR 0006, points 5 and 6): no shell, an environment
//! rebuilt from a short list rather than inherited, standard input closed, output read with a cap,
//! a timeout, and Cancel ending the whole process tree.
//!
//! The tree is ended without a new dependency: on Windows `taskkill /T /F` from the system folder;
//! elsewhere the child leads its own process group and the group is sent SIGKILL. (A Windows job
//! object would also catch a grandchild that broke away from the tree, but needs windows-sys
//! features the workspace does not enable; see the note in ADR 0006.)

use super::{Cancel, Event, RunState};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Most lines kept, and most bytes kept, of a run's output. Older lines are dropped and counted.
pub const MAX_LINES: usize = 2000;
pub const MAX_BYTES: usize = 1024 * 1024;
/// Events are posted at most this often while a run is going.
pub const TICK: Duration = Duration::from_millis(100);

/// The variables a child gets, by name, when the parent has them. Nothing else reaches it: no
/// token, no key, no proxy credential.
const KEEP: &[&str] = &[
    "PATH", "HOME", "USERPROFILE", "HOMEDRIVE", "HOMEPATH", "TEMP", "TMP", "TMPDIR", "SystemRoot", "SYSTEMROOT", "windir",
    "LANG", "LC_ALL",
];

/// The rebuilt environment.
pub fn environment() -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = KEEP.iter().filter_map(|k| std::env::var(k).ok().map(|v| (k.to_string(), v))).collect();
    env.extend(
        [
            ("PYTHONUTF8", "1"),
            ("PYTHONIOENCODING", "utf-8"),
            ("PYTHONDONTWRITEBYTECODE", "1"),
            ("PYTHONNOUSERSITE", "1"),
            // A script that asks git about the repository must not run what the repository's own
            // git config names: an fsmonitor command, a pager, an external diff.
            ("GIT_TERMINAL_PROMPT", "0"),
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_CONFIG_COUNT", "4"),
            ("GIT_CONFIG_KEY_0", "core.fsmonitor"),
            ("GIT_CONFIG_VALUE_0", "false"),
            ("GIT_CONFIG_KEY_1", "core.pager"),
            ("GIT_CONFIG_VALUE_1", "cat"),
            ("GIT_CONFIG_KEY_2", "diff.external"),
            ("GIT_CONFIG_VALUE_2", ""),
            ("GIT_CONFIG_KEY_3", "core.hooksPath"),
            ("GIT_CONFIG_VALUE_3", if cfg!(windows) { "NUL" } else { "/dev/null" }),
        ]
        .map(|(k, v)| (k.to_string(), v.to_string())),
    );
    env
}

/// A command with the rebuilt environment, closed input and, on Windows, no console window.
pub fn command(program: &str, args: &[String], cwd: &Path) -> Command {
    let mut c = Command::new(program);
    c.args(args).current_dir(cwd).env_clear().envs(environment()).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Its own process group, so Cancel can end the child and everything it started.
        c.process_group(0);
    }
    c
}

/// End `child` and every process it started.
pub fn kill_tree(child: &mut Child) {
    let pid = child.id().to_string();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let taskkill = PathBuf::from(root).join("System32").join("taskkill.exe");
        let _ = Command::new(taskkill)
            .args(["/T", "/F", "/PID", &pid])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000)
            .status();
    }
    #[cfg(unix)]
    {
        let kill = if Path::new("/bin/kill").exists() { "/bin/kill" } else { "kill" };
        let _ = Command::new(kill).args(["-KILL", &format!("-{pid}")]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// What to start.
#[derive(Debug, Clone)]
pub struct Spec {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub timeout: Duration,
}

#[derive(Default)]
struct Tail {
    lines: VecDeque<String>,
    bytes: usize,
    dropped: usize,
    changed: bool,
}

impl Tail {
    fn push(&mut self, line: String) {
        self.bytes += line.len();
        self.lines.push_back(line);
        while self.lines.len() > MAX_LINES || (self.bytes > MAX_BYTES && self.lines.len() > 1) {
            if let Some(old) = self.lines.pop_front() {
                self.bytes -= old.len();
                self.dropped += 1;
            }
        }
        self.changed = true;
    }
}

fn reader(src: impl Read + Send + 'static, tail: Arc<Mutex<Tail>>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut r = BufReader::new(src);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match r.read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let line = String::from_utf8_lossy(&buf).trim_end_matches(['\r', '\n']).to_string();
                    tail.lock().unwrap_or_else(|p| p.into_inner()).push(line);
                }
            }
        }
    })
}

/// Run `spec` to the end, a timeout or a cancel. `ev` is the running event to fill in.
pub fn run(spec: &Spec, cancel: &Cancel, mut ev: Event, sink: &mut dyn FnMut(&Event)) -> Event {
    let start = Instant::now();
    let mut cmd = command(&spec.program, &spec.args, &spec.cwd);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            ev.state = RunState::Failed;
            ev.message = format!("could not start {}: {e}", spec.program);
            return ev;
        }
    };
    let tail = Arc::new(Mutex::new(Tail::default()));
    let readers: Vec<_> = [
        child.stdout.take().map(|s| reader(s, tail.clone())),
        child.stderr.take().map(|s| reader(s, tail.clone())),
    ]
    .into_iter()
    .flatten()
    .collect();
    sink(&ev);
    let mut last = Instant::now();
    let fill = |ev: &mut Event| {
        let mut t = tail.lock().unwrap_or_else(|p| p.into_inner());
        ev.lines = t.lines.iter().cloned().collect();
        ev.dropped = t.dropped;
        t.changed = false;
    };
    let end = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            Err(_) => break None,
        }
        if cancel.is_set() {
            kill_tree(&mut child);
            ev.state = RunState::Cancelled;
            break None;
        }
        if start.elapsed() > spec.timeout {
            kill_tree(&mut child);
            ev.state = RunState::TimedOut;
            break None;
        }
        if last.elapsed() >= TICK && tail.lock().map(|t| t.changed).unwrap_or(false) {
            ev.elapsed_ms = start.elapsed().as_millis() as u64;
            fill(&mut ev);
            sink(&ev);
            last = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    // The pipes close when the tree is gone; a grandchild that kept one open is not waited for.
    let deadline = Instant::now() + Duration::from_secs(2);
    for r in readers {
        while !r.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    ev.elapsed_ms = start.elapsed().as_millis() as u64;
    fill(&mut ev);
    if let Some(status) = end {
        ev.code = status.code();
        ev.state = if status.success() { RunState::Succeeded } else { RunState::Failed };
    }
    ev
}
