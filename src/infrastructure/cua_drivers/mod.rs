// [LAYER: INFRASTRUCTURE]
//! Curated Native CUA Driver Factory Directory (`src/infrastructure/cua_drivers/`).
//!
//! Organizes OS-level desktop execution into capability-family driver routers backed by
//! [`crate::plumbing::cua_factory`] metadata so `OsNativeDesktopBridge` stays lean, extensible,
//! and strictly synchronized with Core's `DesktopCuaFactory`.

#[cfg(all(target_os = "macos", feature = "desktop-cua"))]
pub mod macos_desktop_router;
