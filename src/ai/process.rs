//! Running a command-line agent and talking to it line by line.

use std::{
    env,
    io::{BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, RecvTimeoutError, channel},
    },
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use super::Cancel;

/// Find a program the way a terminal would. Apps started from a desktop icon
/// often get a shorter PATH, so also look where installers usually put things.
pub fn locate(name: &str) -> Option<PathBuf> {
    let direct = PathBuf::from(name);
    if direct.is_absolute() {
        return direct.is_file().then_some(direct);
    }
    let mut dirs: Vec<PathBuf> =
        env::var_os("PATH").map(|p| env::split_paths(&p).collect()).unwrap_or_default();
    if let Some(home) = dirs::home_dir() {
        for d in [".local/bin", ".npm-global/bin", ".bun/bin", ".grok/bin", ".cargo/bin", ".volta/bin", "AppData/Roaming/npm"] {
            dirs.push(home.join(d));
        }
        // Node version managers keep one folder per version. Newest first.
        if let Ok(versions) = std::fs::read_dir(home.join(".nvm/versions/node")) {
            let mut bins: Vec<_> = versions.flatten().map(|v| v.path().join("bin")).collect();
            bins.sort();
            dirs.extend(bins.into_iter().rev());
        }
    }
    dirs.push("/usr/local/bin".into());
    dirs.push("/opt/homebrew/bin".into());
    let suffixes: &[&str] = if cfg!(windows) { &[".exe", ".cmd", ".bat"] } else { &[""] };
    dirs.iter()
        .filter(|d| d.is_absolute())
        .flat_map(|d| suffixes.iter().map(move |s| d.join(format!("{name}{s}"))))
        .find(|p| p.is_file())
}

/// An empty folder to work in, so an agent finds no project files to read.
fn empty_dir() -> Result<PathBuf, String> {
    let dir = crate::data::data_dir().unwrap_or_else(env::temp_dir).join("agent-workspace");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    Ok(dir)
}

pub struct Agent {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    stderr: Arc<Mutex<String>>,
    pub cwd: PathBuf,
    next_id: u64,
}

impl Agent {
    pub fn spawn<S: AsRef<std::ffi::OsStr>>(program: &str, args: &[S]) -> Result<Self, String> {
        let path = locate(program).ok_or_else(|| format!("{program} is not installed"))?;
        let cwd = empty_dir()?;
        let mut cmd = Command::new(&path);
        cmd.args(args)
            .current_dir(&cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // Script launchers need to find node, which lives beside them.
        if let Some(dir) = path.parent() {
            let old = env::var_os("PATH").unwrap_or_default();
            let all = std::iter::once(dir.to_path_buf()).chain(env::split_paths(&old));
            if let Ok(joined) = env::join_paths(all) {
                cmd.env("PATH", joined);
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = cmd.spawn().map_err(|e| format!("Could not start {program}: {e}"))?;

        let (tx, lines) = channel();
        let out = child.stdout.take().expect("stdout is piped");
        std::thread::spawn(move || {
            for line in BufReader::new(out).split(b'\n').map_while(Result::ok) {
                if tx.send(String::from_utf8_lossy(&line).into_owned()).is_err() {
                    break;
                }
            }
        });
        let stderr = Arc::new(Mutex::new(String::new()));
        let mut err = child.stderr.take().expect("stderr is piped");
        let sink = stderr.clone();
        std::thread::spawn(move || {
            let mut buf = [0; 2048];
            while let Ok(n @ 1..) = err.read(&mut buf) {
                let mut s = sink.lock().unwrap();
                if s.len() < 16_000 {
                    s.push_str(&String::from_utf8_lossy(&buf[..n]));
                }
            }
        });
        Ok(Self { stdin: child.stdin.take(), child, lines, stderr, cwd, next_id: 1 })
    }

    pub fn write(&mut self, msg: &Value) -> Result<(), String> {
        let stdin = self.stdin.as_mut().ok_or("The assistant is no longer listening")?;
        writeln!(stdin, "{msg}")
            .and_then(|()| stdin.flush())
            .map_err(|_| self.last_words("The assistant stopped unexpectedly"))
    }

    /// End it now, without the grace period `drop` gives.
    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    pub fn close_stdin(&mut self) {
        self.stdin = None;
    }

    /// The next JSON message, or `None` when the output ends.
    pub fn read(&mut self, cancel: &Cancel, patience: Duration) -> Result<Option<Value>, String> {
        let start = Instant::now();
        loop {
            if cancel.is_set() {
                return Err("Stopped".into());
            }
            match self.lines.recv_timeout(Duration::from_millis(80)) {
                // Agents may print a banner or a warning between messages.
                Ok(line) => {
                    if let Ok(v @ Value::Object(_)) = serde_json::from_str(&line) {
                        return Ok(Some(v));
                    }
                }
                Err(RecvTimeoutError::Timeout) if start.elapsed() > patience => {
                    return Err(self.last_words("The assistant took too long to answer"));
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(None),
            }
        }
    }

    pub fn raw_line(&mut self, patience: Duration) -> Option<String> {
        self.lines.recv_timeout(patience).ok()
    }

    pub fn last_words(&self, fallback: &str) -> String {
        std::thread::sleep(Duration::from_millis(50));
        let err = self.stderr.lock().unwrap();
        match err.lines().rev().find(|l| !l.trim().is_empty()) {
            Some(l) => format!("{fallback}: {}", l.trim().chars().take(300).collect::<String>()),
            None => fallback.to_owned(),
        }
    }

    // JSON-RPC, as spoken by Codex and by ACP agents.

    pub fn notify(&mut self, method: &str, params: Value) -> Result<(), String> {
        self.write(&json!({"jsonrpc": "2.0", "method": method, "params": params}))
    }

    pub fn request(&mut self, method: &str, params: Value) -> Result<u64, String> {
        let id = self.next_id;
        self.next_id += 1;
        self.write(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        Ok(id)
    }

    /// Send a request and wait for its answer. Everything else that arrives
    /// first goes to `other`.
    pub fn call(
        &mut self,
        method: &str,
        params: Value,
        cancel: &Cancel,
        patience: Duration,
        other: &mut dyn FnMut(&Value),
    ) -> Result<Value, String> {
        let id = self.request(method, params)?;
        loop {
            let msg = self
                .read(cancel, patience)?
                .ok_or_else(|| self.last_words("The assistant stopped unexpectedly"))?;
            if msg.get("method").is_some() {
                self.refuse(&msg)?;
                other(&msg);
            } else if msg["id"] == id {
                if let Some(e) = msg.get("error") {
                    return Err(e["message"].as_str().unwrap_or("The assistant reported an error").into());
                }
                return Ok(msg["result"].clone());
            }
        }
    }

    /// Agents ask before running tools or touching files. A reader's assistant
    /// should do neither, so the answer is always no.
    pub fn refuse(&mut self, msg: &Value) -> Result<(), String> {
        let Some(id) = msg.get("id") else { return Ok(()) };
        let reply = if msg["method"] == "session/request_permission" {
            let options = msg["params"]["options"].as_array();
            let reject = options
                .and_then(|o| o.iter().find(|o| o["kind"].as_str().is_some_and(|k| k.starts_with("reject"))));
            let outcome = match reject {
                Some(o) => json!({"outcome": "selected", "optionId": o["optionId"]}),
                None => json!({"outcome": "cancelled"}),
            };
            json!({"jsonrpc": "2.0", "id": id, "result": {"outcome": outcome}})
        } else {
            json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "Not available in a reader"}})
        };
        self.write(&reply)
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        // Closing stdin lets well-behaved agents, and their children, leave.
        self.stdin = None;
        for _ in 0..10 {
            if !matches!(self.child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        self.kill();
    }
}
