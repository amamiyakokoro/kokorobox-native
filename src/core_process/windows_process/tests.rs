use super::*;
use std::cell::RefCell;
use std::collections::VecDeque;

const STARTED: &str = "31295302:3407307090";

#[derive(Debug)]
enum Call {
    Open(Access, ApiResult<usize>),
    Exited(ApiResult<bool>),
    Started(&'static str),
    Image(ApiResult<bool>),
    Owner(bool),
    Snapshot(ApiResult<Option<String>>),
    Same(bool),
    Wait(u32, ApiResult<bool>),
    Terminate(ApiResult<()>),
}

struct Mock(RefCell<VecDeque<Call>>);

impl Mock {
    fn next(&self) -> Call {
        self.0
            .borrow_mut()
            .pop_front()
            .expect("unexpected API call")
    }
}

impl ProcessApi for Mock {
    type Handle = usize;

    fn open(&self, pid: u32, access: Access) -> ApiResult<usize> {
        assert_eq!(pid, 3888);
        let Call::Open(expected, result) = self.next() else {
            panic!("expected OpenProcess")
        };
        assert_eq!(access, expected);
        result
    }

    fn exited(&self, handle: &usize) -> ApiResult<bool> {
        assert_eq!(*handle, 1);
        let Call::Exited(result) = self.next() else {
            panic!("expected GetExitCodeProcess")
        };
        result
    }

    fn started(&self, handle: &usize) -> ApiResult<String> {
        assert_eq!(*handle, 1);
        let Call::Started(value) = self.next() else {
            panic!("expected GetProcessTimes")
        };
        Ok(value.into())
    }

    fn image_matches(&self, handle: &usize, _: &Path) -> ApiResult<bool> {
        assert_eq!(*handle, 1);
        let Call::Image(result) = self.next() else {
            panic!("expected QueryFullProcessImageNameW")
        };
        result
    }

    fn owner_matches(&self, handle: &usize) -> ApiResult<bool> {
        assert_eq!(*handle, 1);
        let Call::Owner(result) = self.next() else {
            panic!("expected owner check")
        };
        Ok(result)
    }

    fn snapshot_image_name(&self, pid: u32) -> ApiResult<Option<String>> {
        assert_eq!(pid, 3888);
        let Call::Snapshot(result) = self.next() else {
            panic!("expected process snapshot")
        };
        result
    }

    fn same_process(&self, query: &usize, stop: &usize) -> ApiResult<bool> {
        assert_eq!((*query, *stop), (1, 2));
        let Call::Same(result) = self.next() else {
            panic!("expected kernel handle comparison")
        };
        Ok(result)
    }

    fn wait_for_exit(&self, handle: &usize, timeout_ms: u32) -> ApiResult<bool> {
        assert_eq!(*handle, 2);
        let Call::Wait(expected, result) = self.next() else {
            panic!("expected WaitForSingleObject")
        };
        assert_eq!(timeout_ms, expected);
        result
    }

    fn terminate(&self, handle: &usize) -> ApiResult<()> {
        assert_eq!(*handle, 2);
        let Call::Terminate(result) = self.next() else {
            panic!("expected TerminateProcess")
        };
        result
    }
}

fn error(operation: &'static str, win32: u32) -> ApiError {
    ApiError {
        operation,
        win32: Some(win32),
        source: anyhow::anyhow!("simulated Win32 error"),
    }
}

fn record() -> CoreProcessIdentity {
    CoreProcessIdentity {
        pid: 3888,
        executable: if cfg!(windows) {
            r"\\?\C:\Users\Test\KokoroBox\sidecar\mihomo.exe"
        } else {
            "/test/KokoroBox/sidecar/mihomo.exe"
        }
        .into(),
        started: STARTED.into(),
    }
}

fn run(
    calls: impl IntoIterator<Item = Call>,
    identity: &CoreProcessIdentity,
) -> Result<(bool, Option<String>)> {
    let mock = Mock(RefCell::new(calls.into_iter().collect()));
    let result = stop(&mock, identity);
    assert!(
        mock.0.borrow().is_empty(),
        "unconsumed API calls: {:?}",
        mock.0
    );
    result
}

fn assert_stale(calls: impl IntoIterator<Item = Call>, reason: &str) {
    let (stopped, diagnostic) = run(calls, &record()).unwrap();
    assert!(!stopped);
    let diagnostic = diagnostic.unwrap();
    assert!(diagnostic.contains("pid=3888"));
    assert!(diagnostic.contains(reason), "{diagnostic}");
}

fn assert_error(calls: impl IntoIterator<Item = Call>, expected: &str) {
    let error = format!("{:#}", run(calls, &record()).unwrap_err());
    assert!(error.contains("pid=3888"));
    assert!(error.contains(expected), "{error}");
}

fn verified() -> [Call; 6] {
    [
        Call::Open(Access::Query, Ok(1)),
        Call::Exited(Ok(false)),
        Call::Started(STARTED),
        Call::Image(Ok(true)),
        Call::Owner(true),
        Call::Exited(Ok(false)),
    ]
}

#[test]
fn reused_system_pid_recovers_when_open_process_is_denied() {
    assert_stale(
        [
            Call::Open(
                Access::Query,
                Err(error("OpenProcess(query)", ACCESS_DENIED)),
            ),
            Call::Snapshot(Ok(Some("svchost.exe".into()))),
        ],
        "reason=snapshot_image_name_mismatch, operation=OpenProcess(query), win32_error=5",
    );
}

#[test]
fn creation_time_mismatch_does_not_query_path_or_owner() {
    assert_stale(
        [
            Call::Open(Access::Query, Ok(1)),
            Call::Exited(Ok(false)),
            Call::Started("31295302:3407307091"),
        ],
        "expected_started=31295302:3407307090, observed_started=31295302:3407307091",
    );
}

#[test]
fn different_executable_with_matching_creation_time_is_stale() {
    assert_stale(
        [
            Call::Open(Access::Query, Ok(1)),
            Call::Exited(Ok(false)),
            Call::Started(STARTED),
            Call::Image(Ok(false)),
        ],
        "reason=executable_path_mismatch",
    );
}

#[test]
fn path_denial_can_be_resolved_by_independent_image_name() {
    assert_stale(
        [
            Call::Open(Access::Query, Ok(1)),
            Call::Exited(Ok(false)),
            Call::Started(STARTED),
            Call::Image(Err(error("QueryFullProcessImageNameW", ACCESS_DENIED))),
            Call::Exited(Ok(false)),
            Call::Snapshot(Ok(Some("svchost.exe".into()))),
        ],
        "reason=snapshot_image_name_mismatch",
    );
}

#[test]
fn image_path_denial_for_possible_core_is_not_a_match() {
    assert_error(
        [
            Call::Open(Access::Query, Ok(1)),
            Call::Exited(Ok(false)),
            Call::Started(STARTED),
            Call::Image(Err(error("QueryFullProcessImageNameW", ACCESS_DENIED))),
            Call::Exited(Ok(false)),
            Call::Snapshot(Ok(Some("mihomo.exe".into()))),
        ],
        "QueryFullProcessImageNameW failed: pid=3888, result=identity_unverifiable, win32_error=5",
    );
}

#[test]
fn different_account_cannot_be_terminated() {
    assert_stale(
        [
            Call::Open(Access::Query, Ok(1)),
            Call::Exited(Ok(false)),
            Call::Started(STARTED),
            Call::Image(Ok(true)),
            Call::Owner(false),
        ],
        "reason=owner_mismatch",
    );
}

#[test]
fn possible_mihomo_or_missing_image_name_keeps_denied_record() {
    for name in ["MIHOMO.EXE", "mihomo-alpha.exe", ""] {
        assert_error(
            [
                Call::Open(
                    Access::Query,
                    Err(error("OpenProcess(query)", ACCESS_DENIED)),
                ),
                Call::Snapshot(Ok(Some(name.into()))),
            ],
            "result=identity_unverifiable, win32_error=5",
        );
    }
}

#[test]
fn snapshot_failure_preserves_both_errors() {
    assert_error(
        [
            Call::Open(
                Access::Query,
                Err(error("OpenProcess(query)", ACCESS_DENIED)),
            ),
            Call::Snapshot(Err(error("CreateToolhelp32Snapshot", 31))),
        ],
        "result=snapshot_failed, win32_error=31: simulated Win32 error: OpenProcess(query) failed: pid=3888, result=identity_unverifiable, win32_error=5",
    );
}

#[test]
fn nonexistent_pid_or_snapshot_absence_is_stale() {
    assert_stale(
        [Call::Open(
            Access::Query,
            Err(error("OpenProcess(query)", INVALID_PARAMETER)),
        )],
        "result=process_exited",
    );
    assert_stale(
        [
            Call::Open(
                Access::Query,
                Err(error("OpenProcess(query)", ACCESS_DENIED)),
            ),
            Call::Snapshot(Ok(None)),
        ],
        "result=process_exited",
    );
}

#[test]
fn natural_exit_during_verification_is_stale() {
    assert_stale(
        [
            Call::Open(Access::Query, Ok(1)),
            Call::Exited(Ok(false)),
            Call::Started(STARTED),
            Call::Image(Err(error("QueryFullProcessImageNameW", ACCESS_DENIED))),
            Call::Exited(Ok(true)),
        ],
        "result=process_exited",
    );
}

#[test]
fn verified_core_termination_waits_for_exit() {
    let calls = verified().into_iter().chain([
        Call::Open(Access::TerminateAndWait, Ok(2)),
        Call::Same(true),
        Call::Wait(0, Ok(false)),
        Call::Terminate(Ok(())),
        Call::Wait(STOP_TIMEOUT_MS, Ok(true)),
    ]);
    assert_eq!(run(calls, &record()).unwrap(), (true, None));
}

#[test]
fn denied_open_and_denied_terminate_on_live_core_propagate() {
    assert_error(
        verified().into_iter().chain([
            Call::Open(
                Access::TerminateAndWait,
                Err(error("OpenProcess(terminate)", ACCESS_DENIED)),
            ),
            Call::Exited(Ok(false)),
        ]),
        "OpenProcess(terminate) failed: pid=3888, result=termination_permission_denied, win32_error=5",
    );
    assert_error(
        verified().into_iter().chain([
            Call::Open(Access::TerminateAndWait, Ok(2)),
            Call::Same(true),
            Call::Wait(0, Ok(false)),
            Call::Terminate(Err(error("TerminateProcess", ACCESS_DENIED))),
            Call::Wait(STOP_TIMEOUT_MS, Ok(false)),
        ]),
        "TerminateProcess failed: pid=3888, result=termination_permission_denied, win32_error=5",
    );
}

#[test]
fn replaced_pid_between_handles_is_never_terminated() {
    assert_stale(
        verified().into_iter().chain([
            Call::Open(Access::TerminateAndWait, Ok(2)),
            Call::Same(false),
        ]),
        "reason=process_changed_before_termination",
    );
}

#[test]
fn exit_between_verification_and_termination_is_stale() {
    assert_stale(
        verified().into_iter().chain([
            Call::Open(
                Access::TerminateAndWait,
                Err(error("OpenProcess(terminate)", ACCESS_DENIED)),
            ),
            Call::Exited(Ok(true)),
        ]),
        "result=process_exited",
    );
    assert_stale(
        verified().into_iter().chain([
            Call::Open(Access::TerminateAndWait, Ok(2)),
            Call::Same(true),
            Call::Wait(0, Ok(false)),
            Call::Terminate(Err(error("TerminateProcess", ACCESS_DENIED))),
            Call::Wait(STOP_TIMEOUT_MS, Ok(true)),
        ]),
        "result=process_exited",
    );
}

#[test]
fn unexpected_inspection_or_wait_error_is_not_stale() {
    assert_error(
        [Call::Open(
            Access::Query,
            Err(error("OpenProcess(query)", 6)),
        )],
        "result=unexpected_error, win32_error=6",
    );
    assert_error(
        verified().into_iter().chain([
            Call::Open(Access::TerminateAndWait, Ok(2)),
            Call::Same(true),
            Call::Wait(0, Ok(false)),
            Call::Terminate(Ok(())),
            Call::Wait(STOP_TIMEOUT_MS, Err(error("WaitForSingleObject", 6))),
        ]),
        "WaitForSingleObject failed: pid=3888, result=unexpected_error, win32_error=6",
    );
    assert_error(
        verified().into_iter().chain([
            Call::Open(Access::TerminateAndWait, Ok(2)),
            Call::Same(true),
            Call::Wait(0, Ok(false)),
            Call::Terminate(Ok(())),
            Call::Wait(STOP_TIMEOUT_MS, Ok(false)),
        ]),
        "WaitForSingleObject timed out: pid=3888, result=termination_unconfirmed",
    );
}

#[test]
fn invalid_pid_or_filetime_never_reaches_win32() {
    for pid in [0, u32::MAX, std::process::id()] {
        let identity = CoreProcessIdentity { pid, ..record() };
        assert!(
            run([], &identity)
                .unwrap_err()
                .to_string()
                .contains("invalid core process id")
        );
    }
    for started in ["", "0:0", "123", "1:4294967296", "-1:2", "1:2:3", "01:2"] {
        let identity = CoreProcessIdentity {
            started: started.into(),
            ..record()
        };
        assert!(
            run([], &identity)
                .unwrap_err()
                .to_string()
                .contains("invalid Windows core process creation identity")
        );
    }
    assert!(valid_started(STARTED));
    assert!(valid_started("4294967295:4294967295"));
}
