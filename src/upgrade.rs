//! Keeps an installed copy up to date from the project's releases.
//!
//! A release holds `latest.json`, which names the newest version and the size
//! and SHA-256 of each file. A newer file is downloaded in the background,
//! checked, and handed to the same installer a person would run. Copies that
//! no installer put in place, such as one built from source, are left alone.
//!
//! Those who want to try changes early follow the development builds instead.
//! Every merge to `development` replaces the files of one pre-release. Its
//! version stays the same between merges, so the number of the build decides.

use std::{
    collections::BTreeMap,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::state::Phase;

pub const RELEASES: &str = "https://github.com/afiq234/txtPrompto/releases";
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The number GitHub gave the build this copy came from, if it came from there.
const BUILD: Option<&str> = option_env!("TXTPROMTO_BUILD");
/// This copy was itself published as a development build.
pub const DEVELOPMENT: bool = option_env!("TXTPROMTO_DEVELOPMENT").is_some();
/// The pre-release with the newest development build. Not called `development`:
/// a tag with the name of a branch makes that name ambiguous to Git.
const DEVELOPMENT_TAG: &str = "development-build";
/// How long between two looks for a new version.
pub const EVERY: Duration = Duration::from_secs(4 * 60 * 60);

fn build() -> u64 {
    BUILD.and_then(|b| b.parse().ok()).unwrap_or(0)
}

/// What to call a version in front of people.
fn name(version: &str, build: u64) -> String {
    if build == 0 { version.into() } else { format!("{version} build {build}") }
}

/// What this copy is called.
pub fn this() -> String {
    name(VERSION, build())
}

/// How this copy came to be here, which decides how to replace it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `txtPromto-Setup-x64.exe`
    Windows,
    /// `install.sh`, into the person's own folder.
    Linux,
    /// The `.deb` package, which only an administrator may replace.
    Deb,
}

impl Kind {
    pub fn file(self) -> &'static str {
        match self {
            Self::Windows => "txtPromto-Setup-x64.exe",
            Self::Linux => "txtPromto-linux-x86_64.tar.gz",
            Self::Deb => "txtPromto-linux-amd64.deb",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Installed {
    kind: Kind,
    exe: PathBuf,
    releases: String,
}

impl Installed {
    /// This copy, if an installer put it where it is.
    pub fn find() -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        let kind = kind_at(&exe, dirs::data_local_dir().as_deref())?;
        // Lets the tests of the installers bring their own releases.
        let releases = std::env::var("TXTPROMTO_RELEASES").unwrap_or_else(|_| RELEASES.into());
        Some(Self { kind, exe, releases })
    }

    /// Look for a newer version and download it. Ends in `Current` or `Ready`.
    pub fn fetch(&self, development: bool, tell: &mut dyn FnMut(Phase)) -> Result<Phase, String> {
        let dir = dirs::cache_dir().ok_or("There is no folder for downloads")?.join("txtpromto").join("updates");
        let have = if development { Have::Build(build()) } else { Have::Version(VERSION) };
        fetch(&self.releases, self.kind, have, &dir, tell)
    }

    /// What has to succeed while the app is still open. Only a package asks
    /// for a password; the others are put in place as the app closes.
    pub fn prepare(&self, file: &Path) -> Result<(), String> {
        if self.kind != Kind::Deb {
            return Ok(());
        }
        let done = Command::new("pkexec")
            .args(["apt-get", "install", "-y"])
            .arg(file)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("Could not ask for permission to update: {e}"))?;
        match done.status.code() {
            Some(0) => Ok(()),
            // pkexec's own answers: dismissed, and not allowed.
            Some(126 | 127) => Err("The update needs your password. Nothing was changed.".into()),
            _ => {
                let why = String::from_utf8_lossy(&done.stderr);
                Err(format!("The update was not installed: {}", why.lines().last().unwrap_or("unknown reason")))
            }
        }
    }

    /// The last thing the app does. What it starts goes on without it.
    pub fn finish(&self, file: &Path, restart: bool) -> std::io::Result<()> {
        let mut command = match self.kind {
            Kind::Windows => {
                let mut c = Command::new(file);
                c.args(["/S", "/UPDATE"]);
                if restart {
                    c.arg("/RESTART");
                }
                c
            }
            Kind::Linux => {
                let mut c = Command::new("sh");
                c.args(["-c", REPLACE, "sh"]).arg(file);
                if restart {
                    c.arg(&self.exe);
                }
                c
            }
            // Installed in `prepare`, or waiting for someone to say yes.
            Kind::Deb if restart => Command::new(&self.exe),
            Kind::Deb => return Ok(()),
        };
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            // Closing the terminal the app came from must not stop it halfway.
            command.process_group(0);
        }
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(drop)
    }
}

/// Unpack a release and run the installer inside. Whatever comes of it, the
/// app opens again if that was asked for.
const REPLACE: &str = r#"
dir=$(mktemp -d) && tar -xzf "$1" -C "$dir" && sh "$dir/txtpromto/install.sh" --update
rm -rf "$dir"
[ -z "${2:-}" ] || exec "$2"
"#;

/// The installers and this function have to agree on the places.
fn kind_at(exe: &Path, data: Option<&Path>) -> Option<Kind> {
    let dir = exe.parent()?;
    if !cfg!(target_arch = "x86_64") {
        None
    } else if cfg!(windows) {
        dir.join("Uninstall.exe").exists().then_some(Kind::Windows)
    } else if dir == Path::new("/usr/lib/txtpromto") {
        Some(Kind::Deb)
    } else {
        (Some(dir) == data.map(|d| d.join("txtpromto-app")).as_deref()).then_some(Kind::Linux)
    }
}

#[derive(Deserialize)]
struct Latest {
    version: String,
    /// Only development builds are told apart by it.
    #[serde(default)]
    build: u64,
    files: BTreeMap<String, Asset>,
}

#[derive(Deserialize)]
struct Asset {
    size: u64,
    sha256: String,
}

/// "1.2.3" as numbers, so that 0.10.0 comes after 0.9.0.
fn version(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.split('.').map(|p| p.parse().ok());
    let out = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(out)
}

/// What is here now, in the terms of the releases it is compared with.
#[derive(Clone, Copy)]
enum Have<'a> {
    Version(&'a str),
    Build(u64),
}

fn fetch(
    releases: &str,
    kind: Kind,
    have: Have,
    dir: &Path,
    tell: &mut dyn FnMut(Phase),
) -> Result<Phase, String> {
    let agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(60 * 60)))
        .build()
        .new_agent();
    let get = |url: String| agent.get(url).call().map_err(|e| format!("Could not look for updates: {e}"));

    let list = match have {
        Have::Version(_) => format!("{releases}/latest/download/latest.json"),
        Have::Build(_) => format!("{releases}/download/{DEVELOPMENT_TAG}/latest.json"),
    };
    let latest: Latest = get(list)?
        .body_mut()
        .read_json()
        .map_err(|e| format!("The list of releases could not be read: {e}"))?;
    let new = version(&latest.version).ok_or("The newest release has no proper version")?;
    let newer = match have {
        Have::Version(have) => Some(new) > version(have),
        Have::Build(have) => latest.build > have,
    };
    if !newer {
        return Ok(Phase::Current);
    }
    // Written out again from numbers: it becomes part of a path.
    let number = new.map(|n| n.to_string()).join(".");
    let file = kind.file();
    let (tag, start, from) = match have {
        Have::Version(_) => (number.clone(), format!("{number}-"), format!("v{number}/{file}")),
        Have::Build(_) => {
            // The files of one build never take the place of another's, so a
            // download that has begun is not mixed up by the next merge.
            let start = format!("build-{}-", latest.build);
            (name(&number, latest.build), start.clone(), format!("{DEVELOPMENT_TAG}/{start}{file}"))
        }
    };
    let asset = latest.files.get(file).ok_or_else(|| format!("Version {tag} has no {file} yet"))?;

    let io = |e: std::io::Error| format!("The update could not be saved: {e}");
    std::fs::create_dir_all(dir).map_err(io)?;
    for old in std::fs::read_dir(dir).map_err(io)?.flatten() {
        if !old.file_name().to_string_lossy().starts_with(&start) {
            let _ = std::fs::remove_file(old.path());
        }
    }
    let file = dir.join(format!("{start}{file}"));
    let ready = Phase::Ready { version: tag.clone(), file: file.clone() };
    if std::fs::File::open(&file).is_ok_and(|f| copy(f, None, &mut |_| {}).is_ok_and(|sum| sum == asset.sha256)) {
        return Ok(ready);
    }

    let mut percent = 0;
    tell(Phase::Downloading { version: tag.clone(), percent });
    let body = get(format!("{releases}/download/{from}"))?.into_body().into_reader();
    // Two open windows may both be downloading.
    let part = dir.join(format!("{start}{}.part", std::process::id()));
    let sum = std::fs::File::create(&part).and_then(|out| {
        // One byte more than promised is enough to know it is wrong.
        copy(body.take(asset.size + 1), Some(out), &mut |done| {
            let now = (done * 100 / asset.size.max(1)).min(100) as u8;
            if now != percent {
                percent = now;
                tell(Phase::Downloading { version: tag.clone(), percent });
            }
        })
    });
    let kept = match sum {
        Ok(sum) if sum == asset.sha256 => std::fs::rename(&part, &file).map_err(io),
        Ok(_) => Err("The download was damaged. It will be tried again later.".into()),
        Err(e) => Err(format!("The download stopped: {e}")),
    };
    if kept.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    kept.map(|()| ready)
}

/// Read to the end, keep a copy if there is somewhere to put it, and return
/// the SHA-256.
fn copy(mut from: impl Read, mut to: Option<std::fs::File>, done: &mut dyn FnMut(u64)) -> std::io::Result<String> {
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1 << 16];
    let mut total = 0;
    loop {
        let n = from.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
        if let Some(to) = &mut to {
            to.write_all(&buffer[..n])?;
        }
        total += n as u64;
        done(total);
    }
    if let Some(to) = to {
        to.sync_all()?;
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
    };

    use super::*;

    /// A server with these files, by path. Anything else is not there.
    fn serve(files: Vec<(String, Vec<u8>)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok);
                let first = lines.next().unwrap_or_default();
                lines.take_while(|l| !l.is_empty()).for_each(drop);
                let path = first.split(' ').nth(1).unwrap_or_default();
                let found = files.iter().find(|(p, _)| p == path);
                let status = if found.is_some() { "200 OK" } else { "404 Not Found" };
                let body = found.map_or(&[][..], |(_, b)| b);
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body));
            }
        });
        at
    }

    /// A release whose list promises `promised` and whose file holds `body`.
    fn release(version: &str, promised: &[u8], body: &[u8]) -> String {
        let sum = copy(promised, None, &mut |_| {}).unwrap();
        let name = Kind::Linux.file();
        let list = serde_json::json!({
            "version": version,
            "files": { name: { "size": promised.len(), "sha256": sum } },
        });
        serve(vec![
            ("/latest/download/latest.json".into(), list.to_string().into_bytes()),
            (format!("/download/v{version}/{name}"), body.to_vec()),
        ])
    }

    /// The same for a development build.
    fn development(build: u64, body: &[u8]) -> String {
        let sum = copy(body, None, &mut |_| {}).unwrap();
        let name = Kind::Linux.file();
        let list = serde_json::json!({
            "version": "0.2.0",
            "build": build,
            "files": { name: { "size": body.len(), "sha256": sum } },
        });
        serve(vec![
            ("/download/development-build/latest.json".into(), list.to_string().into_bytes()),
            (format!("/download/development-build/build-{build}-{name}"), body.to_vec()),
        ])
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("txtpromto-upgrade-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(version("0.10.0") > version("0.9.9"));
        assert_eq!(version("1.2.3"), Some([1, 2, 3]));
        for bad in ["1.2", "1.2.3.4", "1.2.x", "../1.2.3", ""] {
            assert_eq!(version(bad), None, "{bad}");
        }
        assert!(version(VERSION).is_some(), "the version in Cargo.toml has to be one releases can use");
    }

    #[test]
    fn a_newer_version_is_downloaded_once() {
        let dir = folder("new");
        std::fs::write(dir.join("0.0.9-old"), "old").unwrap();
        let body = vec![7; 300_000];
        let at = release("0.10.0", &body, &body);
        let mut seen = Vec::new();
        let got = fetch(&at, Kind::Linux, Have::Version("0.9.0"), &dir, &mut |p| seen.push(p)).unwrap();
        let Phase::Ready { version, file } = got.clone() else { panic!("{got:?}") };
        assert_eq!((version.as_str(), std::fs::read(&file).unwrap()), ("0.10.0", body));
        assert!(matches!(seen.last(), Some(Phase::Downloading { percent: 100, .. })));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "nothing else is left behind");

        // The next start finds it there.
        seen.clear();
        assert_eq!(fetch(&at, Kind::Linux, Have::Version("0.9.0"), &dir, &mut |p| seen.push(p)), Ok(got));
        assert!(seen.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_same_or_an_older_version_is_left_alone() {
        let dir = folder("same");
        for have in ["0.2.0", "0.2.1", "1.0.0"] {
            let at = release("0.2.0", b"x", b"x");
            assert_eq!(fetch(&at, Kind::Linux, Have::Version(have), &dir, &mut |_| {}), Ok(Phase::Current), "{have}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn development_builds_go_by_their_number() {
        let dir = folder("development");
        std::fs::write(dir.join("build-5-old"), "old").unwrap();
        let at = development(57, b"new");
        for have in [57, 58] {
            assert_eq!(fetch(&at, Kind::Linux, Have::Build(have), &dir, &mut |_| {}), Ok(Phase::Current));
        }
        // A copy built by hand has no number, so any build is newer.
        for have in [56, 0] {
            let got = fetch(&at, Kind::Linux, Have::Build(have), &dir, &mut |_| {}).unwrap();
            let Phase::Ready { version, file } = got else { panic!("{got:?}") };
            assert_eq!((version.as_str(), std::fs::read(&file).unwrap()), ("0.2.0 build 57", b"new".to_vec()));
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        // The two kinds of release do not see each other.
        assert!(fetch(&at, Kind::Linux, Have::Version("0.1.0"), &dir, &mut |_| {}).is_err());
        let release = release("9.0.0", b"x", b"x");
        assert!(fetch(&release, Kind::Linux, Have::Build(1), &dir, &mut |_| {}).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_wrong_file_is_never_kept() {
        let dir = folder("wrong");
        for body in [&b"evil"[..], b"goo", b"good and then some"] {
            let at = release("9.0.0", b"good", body);
            assert!(fetch(&at, Kind::Linux, Have::Version("0.1.0"), &dir, &mut |_| {}).is_err());
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        }
        // No such file for this system, and no release at all.
        assert!(fetch(&release("9.0.0", b"x", b"x"), Kind::Deb, Have::Version("0.1.0"), &dir, &mut |_| {}).is_err());
        assert!(fetch(&serve(vec![]), Kind::Linux, Have::Version("0.1.0"), &dir, &mut |_| {}).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(all(unix, target_arch = "x86_64"))]
    #[test]
    fn only_installed_copies_update() {
        let home = Path::new("/home/me/.local/share");
        let kind = |exe: &str| kind_at(Path::new(exe), Some(home));
        assert_eq!(kind("/home/me/.local/share/txtpromto-app/txtpromto"), Some(Kind::Linux));
        assert_eq!(kind("/usr/lib/txtpromto/txtpromto"), Some(Kind::Deb));
        assert_eq!(kind("/home/me/txtPrompto/target/release/txtpromto"), None);
    }
}
