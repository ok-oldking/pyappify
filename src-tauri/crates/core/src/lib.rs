//! Shared managed-install operations. No dependency on a window system or the CI builder.
pub mod app;
mod changelog;
pub mod command;
pub mod compatibility;
pub mod git;
pub mod path;
pub mod pip;
pub mod pip_mirror;
pub mod process;
pub mod progress;
mod submodule;

#[cfg(windows)]
#[path = "windows.rs"]
mod platform;
#[cfg(unix)]
#[path = "unix.rs"]
mod platform;

rust_i18n::i18n!("../../locales", fallback = "en");
