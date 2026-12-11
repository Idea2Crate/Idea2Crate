//! Build browser entry pages and export them for static hosting.
mod page;

use crate::{
    Result,
    asset::Assets,
    cli::ExportSiteOptions,
    embedded, mounts,
    package::{self, Bundle, MANIFEST, Version},
};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC};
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

fn runtime_assets(bundle: Bundle, live_files: &mounts::Files) -> Result<Assets> {
    let thread_path = bundle.thread_runtime_path();
    let mut assets = bundle.assets;
    assets.insert(thread_path, embedded::THREADS.to_vec().into());
    mounts::overlay(&mut assets, live_files);
    let manifest = mounts::manifest(&assets, &mounts::Files::new(), "")?;
    assets.insert(mounts::MANIFEST.into(), manifest);
    assets.extend([
        ("i18n.mjs".into(), embedded::I18N.to_vec().into()),
        ("launch.mjs".into(), embedded::LAUNCH.to_vec().into()),
        ("mounts.mjs".into(), embedded::MOUNTS.to_vec().into()),
        (
            "LICENSE.txt".into(),
            include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/LICENSE"))
                .to_vec()
                .into(),
        ),
    ]);
    Ok(assets)
}

pub(super) fn guest_assets(bundle: Bundle, files: &mounts::Files) -> Result<Assets> {
    let mut assets = runtime_assets(bundle, files)?;
    assets.insert(
        "app-worker.mjs".into(),
        embedded::APP_WORKER.to_vec().into(),
    );
    Ok(assets)
}

pub(super) fn local_install_assets() -> Assets {
    BTreeMap::from([
        ("i18n.mjs".into(), embedded::I18N.to_vec().into()),
        ("install.mjs".into(), embedded::INSTALL.to_vec().into()),
        (
            "app-worker.mjs".into(),
            embedded::APP_WORKER.to_vec().into(),
        ),
        ("app-host.mjs".into(), embedded::APP_HOST.to_vec().into()),
        ("app-input.mjs".into(), embedded::APP_INPUT.to_vec().into()),
        ("wallpaper.mjs".into(), embedded::WALLPAPER.to_vec().into()),
        (
            "local-app-worker.mjs".into(),
            embedded::LOCAL_APP_WORKER.to_vec().into(),
        ),
        ("launch.mjs".into(), embedded::LAUNCH.to_vec().into()),
        ("mounts.mjs".into(), embedded::MOUNTS.to_vec().into()),
        (
            "i2app-threads.mjs".into(),
            embedded::THREADS.to_vec().into(),
        ),
    ])
}

fn version_bindings(bundle: &mut Bundle) -> Result<()> {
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
    bundle.entry = format!("{prefix}/{}", bundle.entry);
    bundle.assets = std::mem::take(&mut bundle.assets)
        .into_iter()
        .map(|(name, bytes)| (format!("{prefix}/{name}"), bytes))
        .collect();
    version.entry.clone_from(&bundle.entry);
    bundle
        .assets
        .insert(MANIFEST.into(), serde_json::to_vec_pretty(&version)?.into());
    Ok(())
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
    let mut bundle = package::open(&source, &options.bindings, false)?;
    let name = match options.name {
        Some(name) => {
            if source
                .extension()
                .is_some_and(|ext| ext == package::EXTENSION)
            {
                return Err("--name requires .wasm or .js input".into());
            }
            version_bindings(&mut bundle)?;
            name
        }
        None => bundle.install.as_ref().map_or_else(
            || {
                let stem = bundle.entry.trim_end_matches(".js");
                let name = stem.replace('_', " ");
                if name.trim().is_empty() {
                    stem.to_owned()
                } else {
                    name
                }
            },
            |info| info.application.name.clone(),
        ),
    };
    mounts::copy(&mut bundle.assets, &options.copy.files)?;
    let entry = bundle.entry.clone();
    let mut assets = runtime_assets(bundle, &BTreeMap::new())?;
    let html = page::render_export(
        &name,
        &entry,
        options.download.as_deref(),
        &options.link,
        !options.no_service_worker,
        &mut assets,
    )?;
    assets.extend([
        ("index.html".into(), html.into_bytes().into()),
        ("client.mjs".into(), embedded::CLIENT.to_vec().into()),
    ]);
    if !options.no_service_worker {
        assets.insert(
            ISOLATION_MODULE.into(),
            embedded::SITE_ISOLATION.to_vec().into(),
        );
    }
    fs::create_dir_all(parent)?;
    let staging = tempfile::tempdir_in(parent)?;
    let completed = staging.path().join("desktop");
    fs::create_dir(&completed)?;
    fs::File::create_new(completed.join(".nojekyll"))?;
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
