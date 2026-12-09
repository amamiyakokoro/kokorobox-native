# JavaScript API

`kokorobox-native` is an ESM package. Use `getNativeCapabilities()` to check
optional features before calling platform-specific APIs. The exact signatures
and return types are in [`napi/index.d.ts`](../napi/index.d.ts); this page
describes what each API does and where it is available.

## Discovery and data

| API | Purpose |
| --- | --- |
| `getNativeCapabilities()` | Report features compiled into the loaded binary. |
| `fileToDataUrl(path)`, `getAppName(path)` | Read an icon as a data URL or get an application's display name. |
| `inspectApplication(path)` | Resolve a validated application to its executable, routing identifier, and optional icon. |
| `scanWindowsApplications(directory, ...)` | Scan a Windows directory, with optional result limit and executable-name exclusions. |
| `findExecutables(options)` | Search additional directories, `PATH`, and standard locations for executable names. |
| `fileToStr(path, options?)` | Convert a rule file and return outputs, metadata, and skipped rules. |

`inspectApplication()` and `scanWindowsApplications()` run off the Node.js main
thread. Application identifiers are executable paths on Windows and Linux, or
code signing identifiers on macOS. Executable discovery uses no shell and
deduplicates results by canonical path; prefix matching is opt-in. Rule
conversion accepts the targets and formats in `RuleConvertOptions`.

## Desktop integration

| API | Purpose |
| --- | --- |
| `getLaunchAtLogin(options)`, `setLaunchAtLogin(options, enabled)` | Inspect or change the current user's login entry. |
| `getNetworkContext()` | Get a best-effort network snapshot. |
| `waitForNetworkContextChange(previous, timeoutMs?)` | Wait for a changed snapshot; return `null` on timeout. |
| `openServiceIdentity(options, legacy?)`, `deleteServiceIdentity(options)` | Manage an Ed25519 identity in platform credential storage. |
| `ServiceIdentity.getInfo()`, `ServiceIdentity.sign(data)` | Inspect the public identity or sign data without exposing the private key. |
| `getTrafficPresenterPath()` | Locate the traffic presenter in the current platform package. |
| `getPortableUpdaterPath()` | Locate the Windows portable updater sidecar. |

Launch-at-login uses the Windows current-user Run key, macOS `SMAppService`, or
Linux XDG Autostart. Network fields can be absent when the operating system
cannot provide them. Service identity uses Windows Credential Manager, macOS
Keychain, or Linux Secret Service; Linux can report a protected file fallback.
See [platform services](platform-services.md) for validation and backend details
and the [traffic presenter contract](traffic-presenter.md) for its input
protocol.

## Services and platform operations

| API | Platform and purpose |
| --- | --- |
| `getWindowsServiceStatus()` | Windows: read KokoroBox Service status. |
| `getLinuxServiceStatus()` | Linux: read KokoroBox Service status through systemd. |
| `getMacosServiceProcessStatus()` | macOS: read the managed daemon's process status. |
| `getMacosManagedServiceStatus(plistName)`, `registerMacosManagedService(plistName)`, `unregisterMacosManagedService(plistName)`, `reloadMacosManagedService(plistName)`, `openMacosLoginItemsSettings()` | macOS: manage an embedded LaunchDaemon and open its approval settings. |
| `applyMacosApplicationRouting(configuration)`, `getMacosApplicationRoutingStatus()`, `stopMacosApplicationRouting()`, `openMacosApplicationRoutingSettings()` | macOS: control application routing through typed policies and status calls. |
| `setTerminalProxyEnvironment(host, port, bypass)`, `clearTerminalProxyEnvironment()` | Linux: manage KokoroBox's user-session proxy configuration. |
| `runServiceLifecycleElevated(options)` | Run a validated KokoroBox Service `init`, `install`, `uninstall`, `start`, `stop`, or `restart` action. |
| `cleanupLegacyMacosService()`, `stopMacosManagedService()` | macOS: remove legacy service files or stop the managed service. |
| `repairManagedFilePermissions(target, managedRoot, uid, gid)` | macOS/Linux: repair one validated managed file. |
| `getCorePrivilegeStatus(paths)`, `setCorePrivileges(paths, enabled)` | macOS/Linux: inspect or change constrained Mihomo executable permissions. |

The macOS managed-service functions accept only the basename of an embedded
LaunchDaemon plist. Application routing runs its control plane off the Node.js
main thread; packet forwarding stays in a separate System Extension. The Linux
proxy calls manage only KokoroBox's user-session file; setting returns whether
the systemd user manager was updated, and clearing returns `null` when no
managed file exists. See [platform services](platform-services.md) for the
specific paths, validation rules, and privilege boundaries.

## Diagnostics

`drainNativeLogs()` returns and clears the Node.js bridge's bounded diagnostic
queue. Each entry contains `ts` (ISO 8601), `level` (`debug`, `info`, `warn`, or
`error`), `target` (operation name), and `msg`. Use one application-owned consumer.
At most 500 entries are retained, plus an overflow warning when draining.
`setNativeLogLevel(level)` controls recording; the default is `info`.

Errors are recorded without changing thrown exceptions or promise rejection.
Healthy reads only generate `debug` records. Service lifecycle and other configuration
operations record successful completion without retaining argument values.
Sidecar errors use JSON Lines on stderr; Desktop can combine them with its own
logs. Portable updates additionally preserve their last run in the user's
temporary directory as `kokorobox-portable-updater.log`.

## Windows Direct Run process recovery

`inspectCoreProcess(pid, executable)` captures the canonical Mihomo path and
the decimal `FILETIME` high and low words in the existing `started` field.
`stopCoreProcess(identity)` opens a limited-query handle and checks creation
time, executable path and account SID. A creation-time mismatch can establish
PID reuse before the image path or token is queried. If access is denied, a
system process snapshot can establish that the PID is absent or has a
non-Mihomo executable name. A possible Mihomo process with unverifiable
identity produces an error and requires the caller to retain the record.

Native requests termination and synchronization rights only after verification.
It compares the new handle with the retained query handle using
`CompareObjectHandles` and waits for the verified process to exit. Both
`true` (stopped) and `false` (conclusively stale) allow the caller to remove
its record. Permission failures identify the operation, PID and Win32 code.
Stale records produce a debug diagnostic with the reason and, when available,
the expected and observed creation timestamps. No Service or elevation is
needed for this recovery path.

Desktop owns the child process and the `core.pid` file. Its existing startup
path can recover from a stale full identity after upgrading the Native package.
It removes the record after a resolved stop call and aborts cleanup if Native
rejects. Desktop's Service fallback runs through separate Service connection
handling.

File lifecycle hardening belongs to Desktop's Direct Run manager. To protect
record updates, serialize start, stop and record writes in the same lifecycle
transaction, and scope exit callbacks and cleanup to the child and record they
observed. Atomically replace the record after successful identity capture and
report real removal failures while treating a missing file as already clean.
A legacy PID-only record can identify a candidate by executable and account,
but it cannot prove historical ownership if the same binary has been relaunched.
Desktop should require independent ownership evidence before stopping a
legacy candidate and should surface an unresolved record when that evidence
is unavailable.

## Windows operations

| API | Purpose |
| --- | --- |
| `getCurrentUserSid()`, `isRunningAsAdmin()` | Read the current account SID or elevation state. |
| `relaunchCurrentApplicationWithPrivilege(args, elevated)` | Start a new copy of the current application with the requested privilege level. |
| `ensureKokoroBoxCoreFirewall(mihomoPath, mihomoAlphaPath, applicationPath)` | Manage fixed Firewall rules for validated KokoroBox executables. |
| `listUwpLoopbackApps()`, `setUwpLoopbackExemption(id, enabled)` | List app containers and change an exemption using the returned opaque ID. |

The relaunch API accepts no arbitrary executable path and creates no persistent
elevation. An elevated relaunch presents UAC; an unelevated one uses the
interactive desktop shell token. UWP app records include category, package
type, and exemption status. Windows-only APIs report `UNSUPPORTED_PLATFORM:`
on other operating systems.

## Capability checks

Capability flags describe individual operations rather than general operating
system support. In particular:

| Flag | API group |
| --- | --- |
| `serviceLifecycle` | `runServiceLifecycleElevated` |
| `managedFilePermissions` | `repairManagedFilePermissions` |
| `windowsPrivilegeRelaunch` | `relaunchCurrentApplicationWithPrivilege` |
| `windowsUwpLoopback` | `listUwpLoopbackApps`, `setUwpLoopbackExemption` |
| `linuxTerminalProxy` | Terminal proxy environment calls |

Use the full [`NativeCapabilities` interface](../napi/index.d.ts) for the
other feature flags and the precise API types.
