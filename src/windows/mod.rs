mod elevation;
mod firewall;
mod handle;
pub(crate) mod system_proxy;
mod token;
mod uwp_loopback;

pub use elevation::{launch_elevated, launch_unelevated, run_elevated};
pub use firewall::ensure_kokoro_box_core_firewall;
pub use token::{current_user_sid, is_running_as_admin};
pub use uwp_loopback::{UwpLoopbackApp, list_uwp_loopback_apps, set_uwp_loopback_exemption};

pub(crate) use handle::Handle;
pub(crate) use token::process_owned_by_current_user;
