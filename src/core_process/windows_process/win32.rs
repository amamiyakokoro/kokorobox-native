use super::{Access, ApiError, ApiResult, ProcessApi, inspect, stop};
use crate::core_process::{CoreProcessIdentity, core_path, validate_pid};
use crate::windows::{Handle, process_owned_by_current_user};
use anyhow::{Context, Result};
use std::ffi::OsString;
use std::fs::{OpenOptions, canonicalize};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use windows::Win32::{
    Foundation::{
        CompareObjectHandles, ERROR_NO_MORE_FILES, ERROR_NOT_SAME_OBJECT, FILETIME, HANDLE,
        STILL_ACTIVE, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT,
    },
    Globalization::{CSTR_EQUAL, CompareStringOrdinal},
    Storage::FileSystem::{
        FILE_ID_INFO, FILE_READ_ATTRIBUTES, FileIdInfo, GetFileInformationByHandleEx,
    },
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        Threading::{
            GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
            QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
        },
    },
};
use windows::core::{Error, PWSTR};

fn api_error(operation: &'static str, source: impl Into<anyhow::Error>) -> ApiError {
    let source = source.into();
    let win32 = source
        .downcast_ref::<Error>()
        .and_then(|error| {
            let code = error.code().0 as u32;
            (code >> 16 == 0x8007).then_some(code & 0xffff)
        })
        .or_else(|| {
            source
                .downcast_ref::<std::io::Error>()
                .and_then(|error| error.raw_os_error().map(|code| code as u32))
        });
    ApiError {
        operation,
        win32,
        source,
    }
}

fn read_image(process: &Handle) -> ApiResult<PathBuf> {
    let mut buffer = vec![0u16; 32768];
    let mut size = buffer.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            process.0,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut size,
        )
    }
    .map_err(|error| api_error("QueryFullProcessImageNameW", error))?;
    if size == 0 {
        return Err(api_error(
            "QueryFullProcessImageNameW",
            anyhow::anyhow!("empty process image path"),
        ));
    }
    Ok(PathBuf::from(OsString::from_wide(&buffer[..size as usize])))
}

fn file_id(path: &Path) -> ApiResult<FILE_ID_INFO> {
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .open(path)
        .map_err(|error| api_error("open executable for file ID", error))?;
    let mut id = FILE_ID_INFO::default();
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileIdInfo,
            (&mut id as *mut FILE_ID_INFO).cast(),
            std::mem::size_of::<FILE_ID_INFO>() as u32,
        )
    }
    .map_err(|error| api_error("GetFileInformationByHandleEx(FileIdInfo)", error))?;
    Ok(id)
}

fn same_executable(observed: &Path, expected: &Path) -> ApiResult<bool> {
    // Canonicalization resolves links, short names, separators, and DOS/UNC
    // extended-length prefixes before applying Windows ordinal case folding.
    let observed = canonicalize(observed)
        .map_err(|error| api_error("resolve observed executable path", error))?;
    let expected = canonicalize(expected)
        .map_err(|error| api_error("resolve expected executable path", error))?;
    if observed.as_os_str() == expected.as_os_str() {
        return Ok(true);
    }
    let observed_wide: Vec<_> = observed.as_os_str().encode_wide().collect();
    let expected_wide: Vec<_> = expected.as_os_str().encode_wide().collect();
    let comparison = unsafe { CompareStringOrdinal(&observed_wide, &expected_wide, true) };
    if comparison.0 == 0 {
        return Err(api_error("CompareStringOrdinal", Error::from_thread()));
    }
    // Case-sensitive directories can have distinct files whose names compare
    // equal under case folding. Require file identity when spelling differs.
    Ok(comparison == CSTR_EQUAL && file_id(&observed)? == file_id(&expected)?)
}

struct Win32;

impl ProcessApi for Win32 {
    type Handle = Handle;

    fn open(&self, pid: u32, access: Access) -> ApiResult<Handle> {
        let (rights, operation) = match access {
            Access::Query => (PROCESS_QUERY_LIMITED_INFORMATION, "OpenProcess(query)"),
            Access::TerminateAndWait => (
                PROCESS_TERMINATE | PROCESS_SYNCHRONIZE,
                "OpenProcess(terminate)",
            ),
        };
        unsafe { OpenProcess(rights, false, pid) }
            .map(Handle)
            .map_err(|error| api_error(operation, error))
    }

    fn exited(&self, handle: &Handle) -> ApiResult<bool> {
        let mut code = 0;
        unsafe { GetExitCodeProcess(handle.0, &mut code) }
            .map_err(|error| api_error("GetExitCodeProcess", error))?;
        // Exit code 259 is ambiguous. A stop always checks the waitable
        // process handle before terminating.
        Ok(code != STILL_ACTIVE.0 as u32)
    }

    fn started(&self, handle: &Handle) -> ApiResult<String> {
        let mut created = FILETIME::default();
        let mut exited = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        unsafe { GetProcessTimes(handle.0, &mut created, &mut exited, &mut kernel, &mut user) }
            .map_err(|error| api_error("GetProcessTimes", error))?;
        if created == FILETIME::default() {
            return Err(api_error(
                "GetProcessTimes",
                anyhow::anyhow!("empty process creation time"),
            ));
        }
        Ok(format!(
            "{}:{}",
            created.dwHighDateTime, created.dwLowDateTime
        ))
    }

    fn image_matches(&self, handle: &Handle, expected: &Path) -> ApiResult<bool> {
        same_executable(&read_image(handle)?, expected)
    }

    fn owner_matches(&self, handle: &Handle) -> ApiResult<bool> {
        process_owned_by_current_user(handle.0)
            .map_err(|error| api_error("verify process token owner", error))
    }

    fn snapshot_image_name(&self, pid: u32) -> ApiResult<Option<String>> {
        let snapshot = Handle(
            unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
                .map_err(|error| api_error("CreateToolhelp32Snapshot", error))?,
        );
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        unsafe { Process32FirstW(snapshot.0, &mut entry) }
            .map_err(|error| api_error("Process32FirstW", error))?;
        loop {
            if entry.th32ProcessID == pid {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|unit| *unit == 0)
                    .unwrap_or(entry.szExeFile.len());
                return Ok(Some(String::from_utf16_lossy(&entry.szExeFile[..len])));
            }
            match unsafe { Process32NextW(snapshot.0, &mut entry) } {
                Ok(()) => {}
                Err(error) if error.code() == ERROR_NO_MORE_FILES.to_hresult() => return Ok(None),
                Err(error) => return Err(api_error("Process32NextW", error)),
            }
        }
    }

    fn same_process(&self, query: &Handle, stop: &Handle) -> ApiResult<bool> {
        if unsafe { CompareObjectHandles(query.0, stop.0) }.as_bool() {
            return Ok(true);
        }
        let error = Error::from_thread();
        if error.code() == ERROR_NOT_SAME_OBJECT.to_hresult() {
            Ok(false)
        } else {
            Err(api_error("CompareObjectHandles", error))
        }
    }

    fn wait_for_exit(&self, handle: &Handle, timeout_ms: u32) -> ApiResult<bool> {
        match unsafe { WaitForSingleObject(handle.0, timeout_ms) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            WAIT_FAILED => Err(api_error("WaitForSingleObject", Error::from_thread())),
            result => Err(api_error(
                "WaitForSingleObject",
                anyhow::anyhow!("unexpected wait result {}", result.0),
            )),
        }
    }

    fn terminate(&self, handle: &Handle) -> ApiResult<()> {
        unsafe { TerminateProcess(handle.0, 0) }
            .map_err(|error| api_error("TerminateProcess", error))
    }
}

pub fn inspect_core_process(pid: u32, executable: &str) -> Result<Option<CoreProcessIdentity>> {
    validate_pid(pid)?;
    let expected = core_path(executable)?;
    match inspect(&Win32, pid, &expected, None) {
        Ok((_, started)) => Ok(Some(CoreProcessIdentity {
            pid,
            executable: expected
                .to_str()
                .context("canonical core executable path is not valid Unicode")?
                .into(),
            started,
        })),
        Err(failure) => {
            failure.stale_diagnostic(pid)?;
            Ok(None)
        }
    }
}

pub(in crate::core_process) fn stop_core_process(
    identity: &CoreProcessIdentity,
) -> Result<(bool, Option<String>)> {
    stop(&Win32, identity)
}

#[cfg(test)]
mod tests;
