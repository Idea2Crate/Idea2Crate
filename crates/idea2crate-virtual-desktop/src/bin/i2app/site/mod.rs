//! Build browser entry pages and export them for static hosting.
mod page;

use crate::{
    Result,
    asset::Assets,
    cli::ExportSiteOptions,
    embedded, mounts,
    package::{self, Bundle, MANIFEST, SITE_INDEX, Version},
};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, ErrorKind},
    path::Path,
};

pub(super) const URL_COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'_')
    .remove(b'.')
    .remove(b'-')
    .remove(b'~');
const ISOLATION_MODULE: &str = "site-isolation.mjs";

fn application_assets(
    bundle: Bundle,
    live_files: &mounts::Files,
    hosted: Option<&package::Application>,
) -> Result<(&'static str, Assets)> {
    let standalone_info = hosted.is_none().then(|| bundle.application()).flatten();
    let application_info = hosted.or(standalone_info.as_ref());
    let thread_paths = bundle.thread_runtime_paths();
    let mut assets = bundle.assets;
    for path in thread_paths {
        assets.insert(path, embedded::THREADS.to_vec().into());
    }
    mounts::overlay(&mut assets, live_files);
    let files = assets
        .keys()
        .chain(live_files.keys())
        .filter_map(|name| name.strip_prefix(mounts::PREFIX))
        .collect::<Vec<_>>();
    assets.insert("mounts.json".into(), serde_json::to_vec(&files)?.into());
    let runtime = if bundle.runtime.is_web() {
        "web"
    } else {
        assets.insert(
            "emscripten.mjs".into(),
            embedded::EMSCRIPTEN.to_vec().into(),
        );
        "emscripten"
    };
    let application = if bundle.entry == SITE_INDEX {
        SITE_INDEX
    } else {
        let module = utf8_percent_encode(&bundle.entry, URL_COMPONENT).to_string();
        let metadata = application_info.map_or_else(String::new, |info| {
            let name = page::escape(&info.name);
            let icon = if info.icon.is_some() {
                "\n<link rel=\"icon\" href=\"./icon.png\">"
            } else {
                ""
            };
            format!(r#"<meta name="application-name" content="{name}">{icon}"#)
        });
        let host = hosted.map_or("", |_| {
            assets.insert("guest.mjs".into(), embedded::GUEST.to_vec().into());
            GUEST_HOST
        });
        let html = embedded::APP_HTML;
        assets.insert(
            "application.html".into(),
            html.replace("{{APPLICATION_MODULE}}", &module)
                .replace("{{APPLICATION_RUNTIME}}", runtime)
                .replace("{{DESKTOP_HOST}}", host)
                .replace("{{APPLICATION_METADATA}}", &metadata)
                .into_bytes()
                .into(),
        );
        "application.html"
    };
    assets.extend([
        ("launch.mjs".into(), embedded::LAUNCH.to_vec().into()),
        ("mounts.mjs".into(), embedded::MOUNTS.to_vec().into()),
        (
            "LICENSE.txt".into(),
            include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/LICENSE"))
                .to_vec()
                .into(),
        ),
    ]);
    Ok((application, assets))
}

pub(super) fn guest_assets(
    bundle: Bundle,
    app: &package::Application,
    files: &mounts::Files,
) -> Result<(&'static str, Assets)> {
    application_assets(bundle, files, Some(app))
}

const GUEST_HOST: &str = "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'self'; script-src 'self' 'unsafe-inline' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' blob: data:; worker-src 'self' blob:; connect-src 'self'; base-uri 'none'; form-action 'none'\">\n\
     <script type=\"module\" src=\"./guest.mjs\"></script>\n";

pub(super) fn local_install_assets() -> Assets {
    BTreeMap::from([
        ("install.mjs".into(), embedded::INSTALL.to_vec().into()),
        (
            "local-app-worker.mjs".into(),
            embedded::LOCAL_APP_WORKER.to_vec().into(),
        ),
        (
            "local-app-template.txt".into(),
            embedded::APP_HTML
                .replace("{{DESKTOP_HOST}}", GUEST_HOST)
                .into_bytes()
                .into(),
        ),
        ("guest.mjs".into(), embedded::GUEST.to_vec().into()),
        ("launch.mjs".into(), embedded::LAUNCH.to_vec().into()),
        ("mounts.mjs".into(), embedded::MOUNTS.to_vec().into()),
        (
            "i2app-threads.mjs".into(),
            embedded::THREADS.to_vec().into(),
        ),
        (
            "emscripten.mjs".into(),
            embedded::EMSCRIPTEN.to_vec().into(),
        ),
    ])
}

pub fn assets(bundle: Bundle, live_files: &mounts::Files) -> Result<Assets> {
    desktop_assets(bundle, live_files, false)
}

fn desktop_assets(
    bundle: Bundle,
    live_files: &mounts::Files,
    service_worker: bool,
) -> Result<Assets> {
    let (application, mut assets) = application_assets(bundle, live_files, None)?;
    let isolation = if service_worker {
        assets.insert(
            ISOLATION_MODULE.into(),
            embedded::SITE_ISOLATION.to_vec().into(),
        );
        ISOLATION_MODULE
    } else {
        ""
    };
    let html = embedded::DESKTOP_HTML;
    let index = html
        .replace("{{APPLICATION_ENTRY}}", application)
        .replace("{{ISOLATION_MODULE}}", isolation)
        .into_bytes();
    assets.extend([
        ("index.html".into(), index.into()),
        ("client.mjs".into(), embedded::CLIENT.to_vec().into()),
    ]);
    Ok(assets)
}

fn public_site(
    mut bundle: Bundle,
    name: String,
    download: Option<String>,
    links: &[String],
) -> Result<Bundle> {
    if !bundle.runtime.is_web() {
        return Err("a named demo page requires wasm-bindgen browser bindings".into());
    }
    let manifest = bundle
        .assets
        .remove(MANIFEST)
        .ok_or("missing binding metadata")?;
    let mut version: Version = serde_json::from_slice(&manifest.contents()?)?;
    let mut hash = Sha256::new();
    for (name, asset) in &bundle.assets {
        hash.update((name.len() as u64).to_le_bytes());
        hash.update(name);
        hash.update(asset.len().to_le_bytes());
        hash.update(asset.contents()?);
    }
    let digest: String = hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let prefix = format!("app-{digest}/pkg");
    let bindings = format!("{prefix}/{}", bundle.entry);
    let mut assets = bundle
        .assets
        .into_iter()
        .map(|(name, bytes)| (format!("site/{prefix}/{name}"), bytes))
        .collect();
    let html = page::render_export(&name, &bindings, download.as_deref(), links, &mut assets)?;
    assets.insert(SITE_INDEX.into(), html.into_bytes().into());
    version.entry = SITE_INDEX.into();
    assets.insert(MANIFEST.into(), serde_json::to_vec_pretty(&version)?.into());
    Ok(Bundle {
        entry: version.entry,
        assets,
        runtime: version.runtime,
    })
}

pub fn export(options: ExportSiteOptions) -> Result<()> {
    let output = options.output;
    let parent = output.parent().ok_or("output must name a directory")?;
    let parent = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    check_destination(&output)?;
    let source = options.source;
    let input_type = source.extension().and_then(|extension| extension.to_str());
    let directory = source.is_dir();
    let mut bundle = if let Some(name) = options.name {
        if directory || !matches!(input_type, Some("wasm" | "js")) {
            return Err("--name requires .wasm or Web .js input".into());
        }
        let bundle = package::open(&source, &options.bindings, true)?;
        public_site(bundle, name, options.download, &options.link)?
    } else if matches!(input_type, Some("wasm" | "js" | package::EXTENSION)) && !directory {
        package::open(&source, &options.bindings, true)?
    } else {
        package::read_site(&source)?
    };
    mounts::copy(&mut bundle.assets, &options.copy.files)?;
    fs::create_dir_all(parent)?;
    let staging = tempfile::tempdir_in(parent)?;
    let completed = staging.path().join("desktop");
    fs::create_dir(&completed)?;
    fs::File::create_new(completed.join(".nojekyll"))?;
    let assets = desktop_assets(bundle, &BTreeMap::new(), !options.no_service_worker)?;
    for (name, asset) in assets {
        // Require portable relative paths before materializing archive entries.
        if name.contains(['\\', ':'])
            || name.split('/').any(|part| {
                part.is_empty() || part == "." || part == ".." || part.ends_with(['.', ' '])
            })
        {
            return Err(format!("asset cannot be exported as a file: {name:?}").into());
        }
        let path = completed.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        io::copy(&mut asset.reader(), &mut fs::File::create_new(path)?)?;
    }
    // Windows cannot rename a directory over an existing one, even if empty.
    if check_destination(&output)? {
        fs::remove_dir(&output)?;
    }
    fs::rename(completed, output)?;
    Ok(())
}

fn check_destination(output: &Path) -> Result<bool> {
    match fs::symlink_metadata(output) {
        Ok(metadata) if metadata.is_dir() => {
            if fs::read_dir(output)?.next().is_none() {
                Ok(true)
            } else {
                Err(format!("output directory must be empty: {}", output.display()).into())
            }
        }
        Ok(_) => Err(format!("output must be a directory: {}", output.display()).into()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}
