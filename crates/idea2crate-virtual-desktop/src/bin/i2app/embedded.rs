//! Browser files embedded in the CLI and served at the documented URLs.

pub(super) const CLIENT: &[u8] = include_bytes!("../../platform/browser/assets/client.mjs");
pub(super) const I18N: &[u8] = include_bytes!("../../platform/browser/assets/i18n.mjs");
pub(super) const INSTALL: &[u8] = include_bytes!("../../platform/browser/assets/install.mjs");
pub(super) const LOCAL_APP_WORKER: &[u8] =
    include_bytes!("../../platform/browser/assets/local-app-worker.mjs");
pub(super) const WORKSPACE_HTML: &str =
    include_str!("../../platform/browser/assets/workspace.html");
pub(super) const WORKSPACE: &[u8] = include_bytes!("../../platform/browser/assets/workspace.mjs");
pub(super) const WORKSPACE_CAPTURE: &[u8] =
    include_bytes!("../../platform/browser/assets/workspace-capture.mjs");
pub(super) const WORKSPACE_FILES: &[u8] =
    include_bytes!("../../platform/browser/assets/workspace-files.mjs");
pub(super) const FILE_DIALOG: &[u8] =
    include_bytes!("../../platform/browser/assets/file-dialog.mjs");
pub(super) const CLIPBOARD: &[u8] = include_bytes!("../../platform/browser/assets/clipboard.mjs");
pub(super) const WORKSPACE_STYLE: &[u8] =
    include_bytes!("../../platform/browser/assets/workspace.css");
pub(super) const PUBLIC_PAGE: &str = include_str!("../../platform/browser/assets/site.html");
pub(super) const THREADS: &[u8] = include_bytes!("../../platform/browser/assets/i2app-threads.mjs");
pub(super) const LAUNCH: &[u8] = include_bytes!("../../platform/browser/assets/launch.mjs");
pub(super) const MOUNTS: &[u8] = include_bytes!("../../platform/browser/assets/mounts.mjs");
pub(super) const APP_WORKER: &[u8] = include_bytes!("../../platform/browser/assets/app-worker.mjs");
pub(super) const APP_HOST: &[u8] = include_bytes!("../../platform/browser/assets/app-host.mjs");
pub(super) const APP_INPUT: &[u8] = include_bytes!("../../platform/browser/assets/app-input.mjs");
pub(super) const WALLPAPER: &[u8] = include_bytes!("../../platform/browser/assets/wallpaper.mjs");
pub(super) const SITE_ISOLATION: &[u8] =
    include_bytes!("../../platform/browser/assets/site-isolation.mjs");
