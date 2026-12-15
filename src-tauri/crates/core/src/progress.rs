//! The current launcher and builder each host one progress consumer per process.
use std::sync::OnceLock;

type Listener = fn(String, &str, bool, bool);
static LISTENER: OnceLock<Listener> = OnceLock::new();

pub fn set_listener(listener: Listener) {
    LISTENER.get_or_init(|| listener);
}

#[doc(hidden)]
pub fn report(app: String, text: &str, replace: bool, error: bool) {
    if let Some(listener) = LISTENER.get() {
        listener(app, text, replace, error);
    } else if error {
        tracing::error!(%app, "{text}");
    } else {
        tracing::info!(%app, "{text}");
    }
}

#[macro_export]
macro_rules! emit_info {
    ($app_name:expr, $fmt:literal $(, $($args:tt)*)?) => {
        $crate::progress::report($app_name.to_string(), &::std::format!($fmt $(, $($args)*)?), false, false);
    };
    ($app_name:expr, $message:expr) => {
        $crate::progress::report($app_name.to_string(), &::std::format!("{}", $message), false, false);
    };
}

#[macro_export]
macro_rules! emit_error {
    ($app_name:expr, $fmt:literal $(, $($args:tt)*)?) => {
        $crate::progress::report($app_name.to_string(), &::std::format!($fmt $(, $($args)*)?), false, true);
    };
    ($app_name:expr, $message:expr) => {
        $crate::progress::report($app_name.to_string(), &::std::format!("{}", $message), false, true);
    };
}

#[macro_export]
macro_rules! emit_update_info {
    ($app_name:expr, $fmt:literal $(, $($args:tt)*)?) => {
        $crate::progress::report($app_name.to_string(), &::std::format!($fmt $(, $($args)*)?), true, false);
    };
    ($app_name:expr, $message:expr) => {
        $crate::progress::report($app_name.to_string(), &::std::format!("{}", $message), true, false);
    };
}
