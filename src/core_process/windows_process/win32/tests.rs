use super::*;
use crate::stop_core_process;
use std::fs;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

const CHILD_ENV: &str = "KOKOROBOX_CORE_TEST_CHILD";

#[test]
fn disposable_child() {
    if std::env::var_os(CHILD_ENV).is_some() {
        std::thread::sleep(Duration::from_secs(45));
    }
}

struct Fixture {
    root: PathBuf,
    executable: PathBuf,
    child: Option<Child>,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("Kokoro-試験-Ä-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let executable = root.join("mihomo.exe");
        let fixture = Self {
            root,
            executable,
            child: None,
        };
        fs::copy(std::env::current_exe().unwrap(), &fixture.executable).unwrap();
        fixture
    }

    fn spawn(&mut self) -> CoreProcessIdentity {
        assert!(self.child.is_none());
        let child = Command::new(&self.executable)
            .args([
                "--exact",
                concat!(module_path!(), "::disposable_child")
                    .strip_prefix("kokorobox_native::")
                    .unwrap(),
            ])
            .env(CHILD_ENV, "1")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        self.child = Some(child);
        inspect_core_process(pid, self.executable.to_str().unwrap())
            .unwrap()
            .unwrap()
    }

    fn child(&mut self) -> &mut Child {
        self.child.as_mut().unwrap()
    }

    fn reap(&mut self) {
        self.child().wait().unwrap();
        self.child = None;
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn direct_child_lifecycle_and_unrelated_identity() {
    let mut fixture = Fixture::new();
    let identity = fixture.spawn();
    assert_eq!(
        Win32
            .snapshot_image_name(identity.pid)
            .unwrap()
            .unwrap()
            .to_ascii_lowercase(),
        "mihomo.exe"
    );

    let query = Win32.open(identity.pid, Access::Query).unwrap();
    let own = Win32.open(std::process::id(), Access::Query).unwrap();
    assert!(!Win32.same_process(&query, &own).unwrap());

    let mut stale = identity.clone();
    let (high, low) = identity.started.split_once(':').unwrap();
    stale.started = format!("{high}:{}", low.parse::<u32>().unwrap() ^ 1);
    assert!(!stop_core_process(&stale).unwrap());

    let other = fixture.root.join("other");
    fs::create_dir(&other).unwrap();
    let other_executable = other.join("mihomo.exe");
    fs::copy(&fixture.executable, &other_executable).unwrap();
    stale.started = identity.started.clone();
    stale.executable = other_executable.to_str().unwrap().into();
    assert!(!stop_core_process(&stale).unwrap());
    assert!(fixture.child().try_wait().unwrap().is_none());

    // Capture uses the canonical extended-length spelling. Stop accepts an
    // ordinary spelling with different case in the Unicode directory and name.
    let spelling = fixture
        .executable
        .to_str()
        .unwrap()
        .replace("Kokoro-試験-Ä-", "kokoro-試験-ä-")
        .replace("mihomo.exe", "MIHOMO.EXE");
    let stop_identity = CoreProcessIdentity {
        executable: spelling,
        ..identity.clone()
    };
    std::thread::scope(|scope| {
        let concurrent = scope.spawn(|| stop_core_process(&stop_identity).unwrap());
        let stopped = stop_core_process(&stop_identity).unwrap();
        assert!(concurrent.join().unwrap() || stopped);
    });
    fixture.reap();
    assert!(!stop_core_process(&identity).unwrap());

    let restarted = fixture.spawn();
    fixture.child().kill().unwrap();
    fixture.reap();
    assert!(!stop_core_process(&restarted).unwrap());
}
