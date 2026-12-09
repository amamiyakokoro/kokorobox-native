#![deny(clippy::all)]

mod application;
mod core_process;
mod core_validation;
#[cfg(target_os = "windows")]
#[doc(hidden)]
pub use core_process::stop_core_process_with_diagnostic;
pub use core_process::{CoreProcessIdentity, inspect_core_process, stop_core_process};
pub use core_validation::{CoreValidationOptions, CoreValidationResult, validate_core_profile};
mod executables;
mod icons;
mod linux_service_status;
#[cfg(any(target_os = "linux", test))]
mod linux_system_proxy;
mod macos_app_routing;
mod macos_service;
mod macos_service_process_status;
#[cfg(target_os = "macos")]
mod macos_system_proxy;
mod platform;
mod privileged_operations;
mod privileges;
mod rules;
mod service_identity;
mod service_process_status;
mod service_status;
pub use service_process_status::get_service_process_status;
mod system_dns;
mod system_proxy;
pub use system_dns::{DNSQuery, SystemDNSDiagnostics, get_system_dns_diagnostics};
mod terminal_proxy;
pub use system_proxy::{
    AppContainerState, LinuxProxyDetails, MacNetworkService, MacOSProxyDetails, MacProxyProtocol,
    MacProxyState, ProxyEndpoint, ProxyEnvironmentEntry, ProxyPortalState, SystemProxyDiagnostics,
    SystemProxyMutation, SystemProxySettings, WinHttpProxyState, WindowsProxyDetails,
    get_system_proxy_diagnostics, set_system_proxy,
};

#[cfg(not(target_os = "windows"))]
mod non_windows;
#[cfg(target_os = "windows")]
mod windows;

pub use application::{
    ApplicationInfo, ApplicationScanResult, inspect_application, scan_windows_applications,
};
pub use executables::{ExecutableCandidate, ExecutableSearchOptions, find_executables};
pub use icons::{file_to_data_url, get_app_name};
pub use linux_service_status::{LinuxServiceStatus, get_linux_service_status};
pub use macos_app_routing::{
    MacosApplicationRoutingAction, MacosApplicationRoutingConfiguration,
    MacosApplicationRoutingIdentifierKind, MacosApplicationRoutingProtocol,
    MacosApplicationRoutingRule, MacosApplicationRoutingSnapshot, MacosApplicationRoutingState,
    MacosApplicationRoutingStatus, MacosApplicationRoutingLog, apply_macos_application_routing,
    get_macos_application_routing_logs, clear_macos_application_routing_logs,
    get_macos_application_routing_status, open_macos_application_routing_settings,
    reconcile_macos_application_routing, stop_macos_application_routing,
};
pub use macos_service::{
    MacOSManagedServiceStatus, get_macos_managed_service_status, open_macos_login_items_settings,
    register_macos_managed_service, reload_macos_managed_service, unregister_macos_managed_service,
};
pub use macos_service_process_status::{
    MacosServiceProcessStatus, get_macos_service_process_status,
};
#[cfg(not(target_os = "windows"))]
pub use non_windows::{
    current_user_sid, ensure_kokoro_box_core_firewall, is_running_as_admin, list_uwp_loopback_apps,
    set_uwp_loopback_exemption,
};
pub use platform::{
    LaunchAtLoginOptions, LaunchAtLoginStatus, NetworkContext, get_launch_at_login,
    get_network_context, set_launch_at_login, wait_for_network_context_change,
};
pub use privileged_operations::{
    ServiceLifecycleAction, ServiceLifecycleOptions, cleanup_legacy_macos_service,
    relaunch_current_application_with_privilege, repair_managed_file_permissions,
    run_service_lifecycle, stop_macos_managed_service,
};
pub use privileges::{CorePrivilegeStatus, get_core_privilege_status, set_core_privileges};
pub use rules::{
    RuleConvertOptions, RuleOutputInfo, RuleSkippedItem, RuleStringResult, rule_file_to_string,
};
pub use service_identity::{
    LegacyServiceIdentity, ServiceIdentity, ServiceIdentityInfo, ServiceIdentityOptions,
    delete_service_identity, open_service_identity,
};
pub use service_status::{WindowsServiceStatus, get_windows_service_status};
pub use terminal_proxy::{clear_terminal_proxy_environment, set_terminal_proxy_environment};
#[cfg(target_os = "windows")]
pub use windows::{
    current_user_sid, ensure_kokoro_box_core_firewall, is_running_as_admin, list_uwp_loopback_apps,
    set_uwp_loopback_exemption,
};

#[cfg(not(target_os = "windows"))]
#[derive(Debug, Clone)]
pub struct UwpLoopbackApp {
    pub id: String,
    pub package_family_name: String,
    pub package_full_name: Option<String>,
    pub display_name: String,
    pub description: Option<String>,
    pub enabled: bool,
    pub category: UwpLoopbackAppCategory,
    pub package_type: Option<UwpLoopbackPackageType>,
    pub framework: bool,
    pub resource_package: bool,
}

#[cfg(target_os = "windows")]
pub use windows::UwpLoopbackApp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UwpLoopbackAppCategory {
    User,
    Microsoft,
    System,
}

impl UwpLoopbackAppCategory {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Microsoft => "microsoft",
            Self::System => "system",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UwpLoopbackPackageType {
    Main,
    Framework,
    Resource,
    Optional,
}

impl UwpLoopbackPackageType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Framework => "framework",
            Self::Resource => "resource",
            Self::Optional => "optional",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct NativeCapabilities {
    pub application_inspection: bool,
    pub executable_discovery: bool,
    pub windows_application_scan: bool,
    pub windows_account: bool,
    pub windows_elevation: bool,
    pub windows_firewall: bool,
    pub launch_at_login: bool,
    pub network_context: bool,
    pub network_monitor: bool,
    pub core_process_control: bool,
    pub core_profile_validation: bool,
    pub service_process_status: bool,
    pub system_dns_diagnostics: bool,
    pub service_lifecycle: bool,
    pub managed_file_permissions: bool,
    pub macos_service_management: bool,
    pub macos_application_routing: bool,
    pub macos_routing_reconcile: bool,
    pub windows_privilege_relaunch: bool,
    pub windows_uwp_loopback: bool,
    pub windows_service_status: bool,
    pub core_file_privileges: bool,
    pub service_identity: bool,
    pub linux_terminal_proxy: bool,
    pub linux_service_status: bool,
    pub macos_service_process_status: bool,
}

pub fn native_capabilities() -> NativeCapabilities {
    NativeCapabilities {
        application_inspection: true,
        core_profile_validation: true,
        service_process_status: cfg!(any(
            target_os = "windows",
            target_os = "macos",
            target_os = "linux"
        )),
        executable_discovery: true,
        windows_application_scan: cfg!(target_os = "windows"),
        windows_account: cfg!(target_os = "windows"),
        windows_elevation: cfg!(target_os = "windows"),
        windows_firewall: cfg!(target_os = "windows"),
        launch_at_login: cfg!(any(
            target_os = "windows",
            target_os = "macos",
            target_os = "linux"
        )),
        network_context: cfg!(any(
            target_os = "windows",
            target_os = "macos",
            target_os = "linux"
        )),
        network_monitor: cfg!(any(
            target_os = "windows",
            target_os = "macos",
            target_os = "linux"
        )),
        core_process_control: cfg!(any(
            target_os = "windows",
            target_os = "macos",
            target_os = "linux"
        )),
        system_dns_diagnostics: cfg!(any(
            target_os = "windows",
            target_os = "macos",
            target_os = "linux"
        )),
        service_lifecycle: cfg!(any(
            target_os = "windows",
            target_os = "macos",
            target_os = "linux"
        )),
        managed_file_permissions: cfg!(any(target_os = "macos", target_os = "linux")),
        macos_service_management: cfg!(target_os = "macos"),
        macos_application_routing: cfg!(target_os = "macos"),
        macos_routing_reconcile: cfg!(target_os = "macos"),
        windows_privilege_relaunch: cfg!(target_os = "windows"),
        windows_uwp_loopback: cfg!(target_os = "windows"),
        windows_service_status: cfg!(target_os = "windows"),
        core_file_privileges: cfg!(any(target_os = "macos", target_os = "linux")),
        service_identity: true,
        linux_terminal_proxy: cfg!(target_os = "linux"),
        linux_service_status: cfg!(target_os = "linux"),
        macos_service_process_status: cfg!(target_os = "macos"),
    }
}

#[cfg(test)]
mod capability_tests {
    use super::*;

    #[test]
    fn reports_platform_specific_operation_boundaries() {
        let capabilities = native_capabilities();

        assert_eq!(
            capabilities.service_lifecycle,
            cfg!(any(
                target_os = "windows",
                target_os = "macos",
                target_os = "linux"
            ))
        );
        assert_eq!(
            capabilities.managed_file_permissions,
            cfg!(any(target_os = "macos", target_os = "linux"))
        );
        assert_eq!(
            capabilities.windows_privilege_relaunch,
            cfg!(target_os = "windows")
        );
        assert_eq!(
            capabilities.windows_uwp_loopback,
            cfg!(target_os = "windows")
        );
        assert_eq!(
            capabilities.windows_service_status,
            cfg!(target_os = "windows")
        );
        assert_eq!(capabilities.linux_terminal_proxy, cfg!(target_os = "linux"));
        assert_eq!(capabilities.linux_service_status, cfg!(target_os = "linux"));
        assert_eq!(
            capabilities.macos_service_process_status,
            cfg!(target_os = "macos")
        );
    }

    #[test]
    fn exposes_typed_macos_application_routing_contract() {
        let declarations = include_str!("../napi/index.d.ts");
        let javascript = include_str!("../napi/index.js");

        for export in [
            "applyMacosApplicationRouting",
            "getMacosApplicationRoutingStatus",
            "stopMacosApplicationRouting",
            "openMacosApplicationRoutingSettings",
        ] {
            assert!(declarations.contains(export));
            assert!(javascript.contains(export));
        }
        assert!(!declarations.contains("invokeMacosApplicationRouting"));
        assert!(!javascript.contains("invokeMacosApplicationRouting"));
    }
}
