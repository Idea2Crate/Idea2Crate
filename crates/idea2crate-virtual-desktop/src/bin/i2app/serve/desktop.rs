//! Index the desktop and its packaged applications for one read-only listener.
use super::{http, transport::Transport};
use crate::{Result, asset::Assets, embedded, mounts, package, site};
use idea2crate_virtual_desktop::DESKTOP_API_VERSION;
use std::{
    collections::BTreeMap,
    fs, io,
    net::SocketAddr,
    path::{Path, PathBuf},
};

const BUILT_IN_APPS: &[&str] = &[
    "org.idea2crate.app-manager",
    "org.idea2crate.files",
    "org.idea2crate.notes",
    "org.idea2crate.settings",
    "org.idea2crate.task-manager",
];

pub(super) struct GuestApp {
    app: package::Application,
    bundle: package::Bundle,
    files: mounts::Files,
}

impl GuestApp {
    pub(super) fn development(
        index: usize,
        input: &Path,
        bundle: package::Bundle,
        files: mounts::Files,
    ) -> Self {
        let name = input
            .file_stem()
            .and_then(|stem| stem.to_str())
            .filter(|stem| !stem.trim().is_empty())
            .unwrap_or("Web App")
            .replace('_', " ");
        Self {
            app: package::Application {
                app_id: format!("@{index}"),
                name,
                host_api: DESKTOP_API_VERSION.to_owned(),
                icon: None,
                desktop_settings: false,
            },
            bundle,
            files,
        }
    }

    fn index(self, assets: &mut Assets, files: &mut mounts::Files) -> Result<String> {
        let prefix = format!("apps/{}/", self.app.app_id);
        let resources = site::guest_assets(self.bundle, &self.files)?;
        assets.extend(
            resources
                .into_iter()
                .map(|(name, asset)| (format!("{prefix}{name}"), asset)),
        );
        files.extend(
            self.files
                .into_iter()
                .map(|(name, file)| (format!("{prefix}{name}"), file)),
        );
        Ok(prefix)
    }
}

pub(super) async fn serve(
    apps: Vec<package::Bundle>,
    development: Vec<GuestApp>,
    mounts: mounts::Files,
    address: SocketAddr,
    transport: Transport,
    no_system_clipboard: bool,
) -> Result<()> {
    let mut packages = BTreeMap::new();
    let autostart = if apps.is_empty()
        && let [app] = development.as_slice()
    {
        format!(r#" data-sandbox-autostart="{}""#, app.app.app_id)
    } else {
        String::new()
    };
    let defaults = bundled_apps()?.into_iter().map(|path| {
        package::open_catalog(&path)
            .map(|bundle| (bundle, false))
            .map_err(|error| format!("could not index {}: {error}", path.display()))
    });
    for bundle in defaults.chain(apps.into_iter().map(|bundle| Ok((bundle, true)))) {
        let (mut bundle, explicit) = bundle?;
        let info = bundle
            .install
            .take()
            .ok_or("missing application metadata")?;
        packages.insert(info.application.app_id.clone(), (bundle, info, explicit));
    }
    let mut assets = BTreeMap::from([
        (
            "index.html".into(),
            embedded::WORKSPACE_HTML
                .replace("{{VERSION}}", env!("CARGO_PKG_VERSION"))
                .replace("{{HOST_API}}", DESKTOP_API_VERSION)
                .replace("{{FORMAT}}", &package::FORMAT_VERSION.to_string())
                .replace("{{AUTOSTART}}", &autostart)
                .replace(
                    "{{CLIPBOARD_MODE}}",
                    if no_system_clipboard {
                        " data-no-system-clipboard"
                    } else {
                        ""
                    },
                )
                .into_bytes()
                .into(),
        ),
        ("workspace.mjs".into(), embedded::WORKSPACE.to_vec().into()),
        (
            "file-dialog.mjs".into(),
            embedded::FILE_DIALOG.to_vec().into(),
        ),
        (
            "workspace.css".into(),
            embedded::WORKSPACE_STYLE.to_vec().into(),
        ),
        (
            "workspace-capture.mjs".into(),
            embedded::WORKSPACE_CAPTURE.to_vec().into(),
        ),
        (
            "workspace-files.mjs".into(),
            embedded::WORKSPACE_FILES.to_vec().into(),
        ),
        ("client.mjs".into(), embedded::CLIENT.to_vec().into()),
        ("clipboard.mjs".into(), embedded::CLIPBOARD.to_vec().into()),
    ]);
    assets.extend(site::local_install_assets());
    let mut files = BTreeMap::new();
    let mut entries = Vec::new();
    for (id, (bundle, info, explicit)) in packages {
        let mut entry = serde_json::to_value(&info)?;
        entry["entry"] = bundle.entry.clone().into();
        if let Some(icon) = &info.application.icon {
            entry["icon_url"] = format!("apps/{id}/{icon}").into();
        }
        entry["preinstalled"] = (!explicit && BUILT_IN_APPS.contains(&id.as_str())).into();
        let app = GuestApp {
            app: info.application,
            bundle,
            files: if explicit {
                mounts.clone()
            } else {
                BTreeMap::new()
            },
        };
        entry["url"] = app.index(&mut assets, &mut files)?.into();
        entries.push(entry);
    }
    let mut dev_entries = Vec::new();
    for app in development {
        let mut entry = serde_json::to_value(&app.app)?;
        entry["entry"] = app.bundle.entry.clone().into();
        entry["url"] = app.index(&mut assets, &mut files)?.into();
        dev_entries.push(entry);
    }
    let catalog = serde_json::json!({"packages": entries, "development": dev_entries});
    assets.insert("catalog.json".into(), serde_json::to_vec(&catalog)?.into());
    http::serve(assets, files, address, transport).await
}

fn bundled_apps() -> Result<Vec<PathBuf>> {
    let executable = std::env::current_exe()?;
    let parent = executable.parent().ok_or("missing executable directory")?;
    let entries = match fs::read_dir(parent.join("apps")) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut paths = Vec::new();
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|ext| ext == package::EXTENSION)
            && entry.file_type()?.is_file()
        {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}
