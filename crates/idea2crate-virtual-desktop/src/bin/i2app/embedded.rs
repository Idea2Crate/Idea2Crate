//! Browser resources shared by the desktop and standalone application pages.
use crate::{Result, asset::Assets, mounts, package::Bundle};

pub const PUBLIC_PAGE: &str = include_str!("../../platform/browser/assets/site.html");
pub const WORKSPACE_HTML: &str = include_str!("../../platform/browser/assets/workspace.html");
pub const CLIENT: &[u8] = include_bytes!("../../platform/browser/assets/client.mjs");
pub const APP_WORKER: &[u8] = include_bytes!("../../platform/browser/assets/app-worker.mjs");
pub const SITE_ISOLATION: &[u8] =
    include_bytes!("../../platform/browser/assets/site-isolation.mjs");
pub const RUN: &[u8] = include_bytes!("../../platform/browser/assets/run.mjs");
pub const SITE: &[u8] = include_bytes!("../../platform/browser/assets/site.mjs");
const THREADS: &[u8] = include_bytes!("../../platform/browser/assets/i2app-threads.mjs");

macro_rules! browser_files {
    ($($name:literal),* $(,)?) => {
        [$(($name.to_owned(), include_bytes!(concat!("../../platform/browser/assets/", $name)).as_slice().into())),*]
    };
}

fn runtime() -> Assets {
    let license = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/LICENSE"));
    let mut assets = Assets::from(browser_files!("i18n.mjs", "launch.mjs", "mounts.mjs"));
    assets.insert("LICENSE.txt".into(), license.as_slice().into());
    assets
}

pub fn workspace() -> Assets {
    let mut assets = runtime();
    assets.extend(browser_files!(
        "workspace.mjs",
        "workspace.css",
        "workspace-capture.mjs",
        "workspace-files.mjs",
        "file-dialog.mjs",
        "clipboard.mjs",
        "install.mjs",
        "app-host.mjs",
        "app-input.mjs",
        "wallpaper.mjs",
    ));
    assets.insert("client.mjs".into(), CLIENT.into());
    assets.insert("app-worker.mjs".into(), APP_WORKER.into());
    assets.insert("i2app-threads.mjs".into(), THREADS.into());
    assets.insert("site-isolation.mjs".into(), SITE_ISOLATION.into());
    assets
}

pub fn application(bundle: Bundle) -> Result<Assets> {
    let thread_path = bundle.thread_runtime_path();
    let mut assets = bundle.assets;
    assets.extend(runtime());
    assets.insert(thread_path, THREADS.into());
    let manifest = mounts::manifest(&assets, &mounts::Files::new(), "")?;
    assets.insert(mounts::MANIFEST.into(), manifest);
    Ok(assets)
}
