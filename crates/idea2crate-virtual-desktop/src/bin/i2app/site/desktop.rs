//! Assemble the same desktop, application catalog and runtime for HTTP and static hosting.
use super::{digest, page, runtime_assets};
use crate::{
    Result,
    asset::Assets,
    cli::{AppInputs, ExportSiteOptions},
    embedded, mounts, package,
};
use idea2crate_virtual_desktop::DESKTOP_API_VERSION;
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

const BUILT_IN_APPS: &[&str] = &[
    "org.idea2crate.app-manager",
    "org.idea2crate.files",
    "org.idea2crate.notes",
    "org.idea2crate.settings",
    "org.idea2crate.task-manager",
];

pub struct Desktop {
    pub assets: Assets,
    pub files: mounts::Files,
    pub default_port: u16,
}

pub fn build(
    input: &AppInputs,
    live: &mounts::Files,
    export: Option<&ExportSiteOptions>,
) -> Result<Desktop> {
    if input.apps.len() > 1
        && input
            .apps
            .iter()
            .any(|path| path.extension().is_none_or(|ext| ext != package::EXTENSION))
    {
        return Err("multiple app inputs require .i2app packages".into());
    }
    let mut packages = BTreeMap::new();
    let mut development = Vec::new();
    let defaults = bundled_apps()?;
    for (path, explicit) in defaults
        .iter()
        .map(|path| (path, false))
        .chain(input.apps.iter().map(|path| (path, true)))
    {
        let mut bundle = package::open(path, &input.bindings, export.is_none())
            .map_err(|error| format!("could not open {}: {error}", path.display()))?;
        if explicit && let Some(options) = export {
            mounts::copy(&mut bundle.assets, &options.copy.files)?;
        }
        if let Some(info) = bundle.install.take() {
            // Resolve overrides before indexing so no files from a replaced app survive.
            packages.insert(info.application.app_id.clone(), (info, bundle, explicit));
        } else if explicit {
            development.push((development_app(development.len(), path), bundle));
        } else {
            return Err(format!(
                "repackage {} with --app-id, --name, and --app-version to install it",
                path.display()
            )
            .into());
        }
    }

    let autostart = input.apps.len() == 1 && development.len() == 1;
    let mut desktop = Desktop {
        assets: shell(input, export, autostart)?,
        files: mounts::Files::new(),
        default_port: if autostart { 0 } else { 8080 },
    };
    let empty = mounts::Files::new();
    let mut entries = Vec::new();
    for (id, (info, bundle, explicit)) in packages {
        let mut entry = serde_json::to_value(&info)?;
        entry["entry"] = bundle.entry.clone().into();
        entry["preinstalled"] = (!explicit && BUILT_IN_APPS.contains(&id.as_str())).into();
        let files = if explicit { live } else { &empty };
        let url = desktop.index(&id, bundle, files, export.is_some())?;
        if let Some(icon) = &info.application.icon {
            entry["icon_url"] = format!("{url}{icon}").into();
        }
        entry["url"] = url.into();
        entries.push(entry);
    }
    let mut dev_entries = Vec::new();
    for (app, bundle) in development {
        let mut entry = serde_json::to_value(&app)?;
        entry["entry"] = bundle.entry.clone().into();
        entry["url"] = desktop
            .index(&app.app_id, bundle, live, export.is_some())?
            .into();
        dev_entries.push(entry);
    }
    let catalog = serde_json::json!({"packages": entries, "development": dev_entries});
    desktop
        .assets
        .insert("catalog.json".into(), serde_json::to_vec(&catalog)?.into());
    Ok(desktop)
}

impl Desktop {
    fn index(
        &mut self,
        id: &str,
        bundle: package::Bundle,
        live: &mounts::Files,
        exporting: bool,
    ) -> Result<String> {
        let mut resources = runtime_assets(bundle, live)?;
        resources.insert("app-worker.mjs".into(), embedded::APP_WORKER.into());
        // The server scopes requests per page. Static hosts need stable, immutable URLs.
        let prefix = if exporting {
            format!("apps/{id}/{}/", digest(&resources)?)
        } else {
            format!("apps/{id}/")
        };
        self.assets.extend(
            resources
                .into_iter()
                .map(|(name, asset)| (format!("{prefix}{name}"), asset)),
        );
        self.files.extend(
            live.iter()
                .map(|(name, file)| (format!("{prefix}{name}"), file.clone())),
        );
        Ok(prefix)
    }
}

fn development_app(index: usize, path: &Path) -> package::Application {
    let name = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.trim().is_empty())
        .unwrap_or("Web App")
        .replace('_', " ");
    package::Application {
        app_id: format!("@{index}"),
        name,
        host_api: DESKTOP_API_VERSION.to_owned(),
        icon: None,
        desktop_settings: false,
    }
}

fn shell(input: &AppInputs, export: Option<&ExportSiteOptions>, autostart: bool) -> Result<Assets> {
    let mut assets: Assets = [
        ("workspace.mjs", embedded::WORKSPACE),
        ("file-dialog.mjs", embedded::FILE_DIALOG),
        ("workspace.css", embedded::WORKSPACE_STYLE),
        ("workspace-capture.mjs", embedded::WORKSPACE_CAPTURE),
        ("workspace-files.mjs", embedded::WORKSPACE_FILES),
        ("client.mjs", embedded::CLIENT),
        ("clipboard.mjs", embedded::CLIPBOARD),
        ("i18n.mjs", embedded::I18N),
        ("install.mjs", embedded::INSTALL),
        ("app-worker.mjs", embedded::APP_WORKER),
        ("app-host.mjs", embedded::APP_HOST),
        ("app-input.mjs", embedded::APP_INPUT),
        ("wallpaper.mjs", embedded::WALLPAPER),
        ("launch.mjs", embedded::LAUNCH),
        ("mounts.mjs", embedded::MOUNTS),
        ("i2app-threads.mjs", embedded::THREADS),
        ("LICENSE.txt", embedded::LICENSE),
        (super::ISOLATION_MODULE, embedded::SITE_ISOLATION),
    ]
    .into_iter()
    .map(|(name, bytes)| (name.to_owned(), bytes.into()))
    .collect();
    let mut attributes = String::new();
    if autostart {
        attributes.push_str(r#" data-sandbox-autostart="@0""#);
    }
    if input.no_system_clipboard {
        attributes.push_str(" data-no-system-clipboard");
    }
    let mut links = String::new();
    if let Some(options) = export {
        attributes.push_str(" data-static");
        if options.no_service_worker {
            attributes.push_str(" data-no-service-worker");
        }
        links = page::render_links(&options.link, &mut assets)?;
    }
    let html = embedded::WORKSPACE_HTML
        .replace("{{VERSION}}", env!("CARGO_PKG_VERSION"))
        .replace("{{HOST_API}}", DESKTOP_API_VERSION)
        .replace("{{FORMAT}}", &package::FORMAT_VERSION.to_string())
        .replace("{{OPTIONS}}", &attributes)
        .replace("{{LINKS}}", &links);
    assets.insert("index.html".into(), html.into_bytes().into());
    Ok(assets)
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
