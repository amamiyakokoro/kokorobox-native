use super::{CoreProcessIdentity, is_core_name, validate_core_name, validate_pid};
use anyhow::{Result, bail};
use std::path::Path;

#[cfg(target_os = "windows")]
mod win32;
#[cfg(target_os = "windows")]
pub use win32::inspect_core_process;
#[cfg(target_os = "windows")]
pub(super) use win32::stop_core_process;

const ACCESS_DENIED: u32 = 5;
const INVALID_PARAMETER: u32 = 87;
const STOP_TIMEOUT_MS: u32 = 8000;

#[derive(Debug)]
struct ApiError {
    operation: &'static str,
    win32: Option<u32>,
    source: anyhow::Error,
}

impl ApiError {
    fn with_context(self, pid: u32, result: &str) -> anyhow::Error {
        let Self {
            operation,
            win32,
            source,
        } = self;
        let code = win32.map_or_else(String::new, |code| format!(", win32_error={code}"));
        source.context(format!(
            "{operation} failed: pid={pid}, result={result}{code}"
        ))
    }
}

type ApiResult<T> = std::result::Result<T, ApiError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Access {
    Query,
    TerminateAndWait,
}

// A successful inspection retains the verified process object. The snapshot is
// only evidence that a PID is absent or belongs to a non-Mihomo image.
trait ProcessApi {
    type Handle;

    fn open(&self, pid: u32, access: Access) -> ApiResult<Self::Handle>;
    fn exited(&self, handle: &Self::Handle) -> ApiResult<bool>;
    fn started(&self, handle: &Self::Handle) -> ApiResult<String>;
    fn image_matches(&self, handle: &Self::Handle, expected: &Path) -> ApiResult<bool>;
    fn owner_matches(&self, handle: &Self::Handle) -> ApiResult<bool>;
    fn snapshot_image_name(&self, pid: u32) -> ApiResult<Option<String>>;
    fn same_process(&self, query: &Self::Handle, stop: &Self::Handle) -> ApiResult<bool>;
    fn wait_for_exit(&self, handle: &Self::Handle, timeout_ms: u32) -> ApiResult<bool>;
    fn terminate(&self, handle: &Self::Handle) -> ApiResult<()>;
}

#[derive(Debug)]
enum InspectionFailure {
    ProcessExited,
    IdentityMismatch(String),
    IdentityUnverifiable(anyhow::Error),
    PermissionDenied(anyhow::Error),
    UnexpectedError(anyhow::Error),
}

impl InspectionFailure {
    fn stale_diagnostic(self, pid: u32) -> Result<String> {
        match self {
            Self::ProcessExited => Ok(format!("pid={pid}, result=process_exited")),
            Self::IdentityMismatch(reason) => {
                Ok(format!("pid={pid}, result=identity_mismatch, {reason}"))
            }
            Self::IdentityUnverifiable(error)
            | Self::PermissionDenied(error)
            | Self::UnexpectedError(error) => Err(error),
        }
    }
}

fn inaccessible(api: &impl ProcessApi, pid: u32, error: ApiError) -> InspectionFailure {
    let operation = error.operation;
    let error = error.with_context(pid, "identity_unverifiable");
    match api.snapshot_image_name(pid) {
        Ok(None) => InspectionFailure::ProcessExited,
        Ok(Some(name)) if !name.is_empty() && !is_core_name(&name) => {
            InspectionFailure::IdentityMismatch(format!(
                "reason=snapshot_image_name_mismatch, operation={operation}, win32_error={ACCESS_DENIED}"
            ))
        }
        Ok(Some(_)) => InspectionFailure::IdentityUnverifiable(error),
        Err(snapshot) => InspectionFailure::IdentityUnverifiable(error.context(format!(
            "{:#}",
            snapshot.with_context(pid, "snapshot_failed")
        ))),
    }
}

enum Observation {
    VerifiedRunning(String),
    ProcessExited,
    IdentityMismatch(String),
}

fn inspect_handle<P: ProcessApi>(
    api: &P,
    handle: &P::Handle,
    executable: &Path,
    expected_started: Option<&str>,
) -> ApiResult<Observation> {
    if api.exited(handle)? {
        return Ok(Observation::ProcessExited);
    }
    let started = api.started(handle)?;
    if let Some(expected) = expected_started
        && started != expected
    {
        return Ok(Observation::IdentityMismatch(format!(
            "reason=creation_time_mismatch, expected_started={expected}, observed_started={started}"
        )));
    }
    if !api.image_matches(handle, executable)? {
        return Ok(Observation::IdentityMismatch(
            "reason=executable_path_mismatch".into(),
        ));
    }
    if !api.owner_matches(handle)? {
        return Ok(Observation::IdentityMismatch(
            "reason=owner_mismatch".into(),
        ));
    }
    if api.exited(handle)? {
        return Ok(Observation::ProcessExited);
    }
    Ok(Observation::VerifiedRunning(started))
}

fn inspect<P: ProcessApi>(
    api: &P,
    pid: u32,
    executable: &Path,
    expected_started: Option<&str>,
) -> std::result::Result<(P::Handle, String), InspectionFailure> {
    let handle = api
        .open(pid, Access::Query)
        .map_err(|error| match error.win32 {
            Some(INVALID_PARAMETER) => InspectionFailure::ProcessExited,
            Some(ACCESS_DENIED) => inaccessible(api, pid, error),
            _ => InspectionFailure::UnexpectedError(error.with_context(pid, "unexpected_error")),
        })?;
    match inspect_handle(api, &handle, executable, expected_started) {
        Ok(Observation::VerifiedRunning(started)) => Ok((handle, started)),
        Ok(Observation::ProcessExited) => Err(InspectionFailure::ProcessExited),
        Ok(Observation::IdentityMismatch(reason)) => {
            Err(InspectionFailure::IdentityMismatch(reason))
        }
        Err(_) if matches!(api.exited(&handle), Ok(true)) => Err(InspectionFailure::ProcessExited),
        Err(error) if error.win32 == Some(ACCESS_DENIED) => Err(inaccessible(api, pid, error)),
        Err(error) => Err(InspectionFailure::UnexpectedError(
            error.with_context(pid, "unexpected_error"),
        )),
    }
}

fn valid_started(started: &str) -> bool {
    let Some((high, low)) = started.split_once(':') else {
        return false;
    };
    let (Ok(high), Ok(low)) = (high.parse::<u32>(), low.parse::<u32>()) else {
        return false;
    };
    (high != 0 || low != 0) && started == format!("{high}:{low}")
}

fn termination_error(pid: u32, error: ApiError) -> InspectionFailure {
    if error.win32 == Some(ACCESS_DENIED) {
        InspectionFailure::PermissionDenied(
            error.with_context(pid, "termination_permission_denied"),
        )
    } else {
        InspectionFailure::UnexpectedError(error.with_context(pid, "unexpected_error"))
    }
}

fn terminate<P: ProcessApi>(
    api: &P,
    pid: u32,
    query: &P::Handle,
) -> std::result::Result<(), InspectionFailure> {
    let stop = api.open(pid, Access::TerminateAndWait).map_err(|error| {
        if error.win32 == Some(INVALID_PARAMETER) || matches!(api.exited(query), Ok(true)) {
            InspectionFailure::ProcessExited
        } else {
            termination_error(pid, error)
        }
    })?;
    let on_error = |error| termination_error(pid, error);
    // Compare the retained query handle with the new handle. Kernel object
    // equality revalidates the verified identity even if a PID or time is reused.
    if !api.same_process(query, &stop).map_err(on_error)? {
        return Err(InspectionFailure::IdentityMismatch(
            "reason=process_changed_before_termination".into(),
        ));
    }
    if api.wait_for_exit(&stop, 0).map_err(on_error)? {
        return Err(InspectionFailure::ProcessExited);
    }
    if let Err(error) = api.terminate(&stop) {
        // TerminateProcess can report access denied if another caller or the
        // process itself is already shutting it down. Require a signaled handle
        // before treating that error as a normal exit.
        let timeout = if error.win32 == Some(ACCESS_DENIED) {
            STOP_TIMEOUT_MS
        } else {
            0
        };
        return Err(if matches!(api.wait_for_exit(&stop, timeout), Ok(true)) {
            InspectionFailure::ProcessExited
        } else {
            on_error(error)
        });
    }
    if !api
        .wait_for_exit(&stop, STOP_TIMEOUT_MS)
        .map_err(on_error)?
    {
        return Err(InspectionFailure::UnexpectedError(anyhow::anyhow!(
            "WaitForSingleObject timed out: pid={pid}, result=termination_unconfirmed"
        )));
    }
    Ok(())
}

fn stop(api: &impl ProcessApi, identity: &CoreProcessIdentity) -> Result<(bool, Option<String>)> {
    let pid = identity.pid;
    validate_pid(pid)?;
    if !valid_started(&identity.started) {
        bail!("invalid Windows core process creation identity: pid={pid}");
    }
    let executable = Path::new(&identity.executable);
    if !executable.is_absolute() {
        bail!("core executable path must be absolute: pid={pid}");
    }
    validate_core_name(executable)?;

    let result = inspect(api, pid, executable, Some(&identity.started))
        .and_then(|(query, _)| terminate(api, pid, &query));
    match result {
        Ok(()) => Ok((true, None)),
        Err(failure) => Ok((false, Some(failure.stale_diagnostic(pid)?))),
    }
}

#[cfg(test)]
mod tests;
