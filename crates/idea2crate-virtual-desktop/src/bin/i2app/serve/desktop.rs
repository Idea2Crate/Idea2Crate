//! Serve the desktop shell and isolate each installed app on its own origin.
use super::{
    http::{self, Request, Response},
    transport::Transport,
};
use crate::{
    Result,
    asset::{Asset, Assets},
    embedded, package, site,
};
use http_body_util::{BodyExt, LengthLimitError, Limited};
use hyper::{Method, StatusCode, body::Body as _, header};
use idea2crate_virtual_desktop::DESKTOP_API_VERSION;
use serde::Serialize;
use std::{
    collections::BTreeMap,
    fs,
    future::pending,
    io::{self, Read},
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tokio::{
    net::TcpListener,
    sync::oneshot,
    task::{JoinHandle, spawn_blocking},
};

const BROWSER: &str = env!("CARGO_PKG_VERSION");
const MAX_APPS: usize = 16;
const BUILT_IN_APPS: &[&str] = &[
    "org.idea2crate.app-manager",
    "org.idea2crate.files",
    "org.idea2crate.notes",
    "org.idea2crate.settings",
    "org.idea2crate.task-manager",
];

struct GuestServer {
    stop: oneshot::Sender<()>,
    task: JoinHandle<io::Result<()>>,
}

struct Desktop {
    address: SocketAddr,
    transport: Transport,
    host: String,
    origin: String,
    assets: Assets,
    guests: Mutex<BTreeMap<String, GuestServer>>,
    catalog: BTreeMap<String, Arc<GuestPage>>,
    development: Vec<Arc<GuestPage>>,
    mounts: PackageMounts,
}

struct PackageMounts {
    packages: BTreeMap<String, Vec<Asset>>,
    files: BTreeMap<String, PathBuf>,
}

impl PackageMounts {
    fn for_package(&self, app_id: &str, bytes: &[u8]) -> BTreeMap<String, PathBuf> {
        let matches = |asset: &Asset| {
            if asset.len() != bytes.len() as u64 {
                return false;
            }
            let mut reader = asset.reader();
            let mut buffer = [0; 8192];
            bytes.chunks(buffer.len()).all(|chunk| {
                let buffer = &mut buffer[..chunk.len()];
                reader.read_exact(buffer).is_ok() && buffer == chunk
            })
        };
        if self
            .packages
            .get(app_id)
            .is_some_and(|assets| assets.iter().any(matches))
        {
            self.files.clone()
        } else {
            BTreeMap::new()
        }
    }
}

#[derive(Serialize)]
struct Inspection<'a> {
    #[serde(flatten)]
    info: &'a package::InstallInfo,
    icon_png: Option<&'a [u8]>,
}

pub(super) struct DevelopmentApp {
    app: package::Application,
    bundle: package::Bundle,
    files: BTreeMap<String, PathBuf>,
}

impl DevelopmentApp {
    pub(super) fn new(
        index: usize,
        input: &Path,
        bundle: package::Bundle,
        files: BTreeMap<String, PathBuf>,
        screen_capture: bool,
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
                screen_capture,
            },
            bundle,
            files,
        }
    }
}

struct GuestPage {
    entry: &'static str,
    assets: Assets,
    files: BTreeMap<String, PathBuf>,
}

impl GuestPage {
    fn new(
        bundle: package::Bundle,
        app: &package::Application,
        origin: &str,
        files: BTreeMap<String, PathBuf>,
    ) -> Result<Arc<Self>> {
        let (entry, assets) = site::guest_assets(bundle, app, origin, &files)?;
        Ok(Arc::new(Self {
            entry,
            assets,
            files,
        }))
    }
}

pub(super) async fn serve(
    apps: &[PathBuf],
    development: Vec<DevelopmentApp>,
    files: BTreeMap<String, PathBuf>,
    address: SocketAddr,
    transport: Transport,
) -> Result<()> {
    let mut packages = BTreeMap::new();
    let mut mount_packages = BTreeMap::new();
    let defaults = bundled_apps()?;
    for (path, explicit) in defaults
        .iter()
        .map(|path| (path, false))
        .chain(apps.iter().map(|path| (path, true)))
    {
        let (archive, bundle, info) = package::open_catalog(path)
            .map_err(|error| format!("could not index {}: {error}", path.display()))?;
        if explicit && !files.is_empty() {
            mount_packages
                .entry(info.application.app_id.clone())
                .or_insert_with(Vec::new)
                .push(archive.clone());
        }
        packages.insert(info.application.app_id.clone(), (bundle, info, explicit));
    }
    let (listener, address) = http::listen(address, &transport).await?;
    let host = transport.authority(address);
    let origin = format!("{}://{host}", transport.scheme());
    let mut catalog = BTreeMap::new();
    let mut icons = BTreeMap::new();
    let mut entries = Vec::new();
    for (id, (bundle, info, explicit)) in packages {
        let icon_url = info.application.icon.as_ref().map(|name| {
            let path = format!("catalog/{id}/icon.png");
            icons.insert(path.clone(), bundle.assets[name].clone());
            path
        });
        let mut entry = serde_json::to_value(&info)?;
        entry["icon_url"] = serde_json::to_value(icon_url)?;
        entry["preinstalled"] = (!explicit && BUILT_IN_APPS.contains(&id.as_str())).into();
        entries.push(entry);
        let mounts = if explicit {
            files.clone()
        } else {
            BTreeMap::new()
        };
        catalog.insert(
            id,
            GuestPage::new(bundle, &info.application, &origin, mounts)?,
        );
    }
    let catalog_index = serde_json::to_vec(&serde_json::json!({
        "packages": entries,
        "development": development.iter().map(|app| &app.app).collect::<Vec<_>>(),
    }))?;
    let autostart = if apps.is_empty()
        && let [app] = development.as_slice()
    {
        format!(r#" data-sandbox-autostart="{}""#, app.app.app_id)
    } else {
        String::new()
    };
    let mut assets = BTreeMap::from([
        (
            "index.html".to_owned(),
            embedded::WORKSPACE_HTML
                .replace("{{VERSION}}", BROWSER)
                .replace("{{HOST_API}}", DESKTOP_API_VERSION)
                .replace("{{FORMAT}}", &package::INSTALLABLE_FORMAT.to_string())
                .replace("{{AUTOSTART}}", &autostart)
                .into_bytes()
                .into(),
        ),
        (
            "workspace.mjs".to_owned(),
            embedded::WORKSPACE.to_vec().into(),
        ),
        (
            "workspace.css".to_owned(),
            embedded::WORKSPACE_STYLE.to_vec().into(),
        ),
        (
            "workspace-files.mjs".to_owned(),
            embedded::WORKSPACE_FILES.to_vec().into(),
        ),
        ("client.mjs".to_owned(), embedded::CLIENT.to_vec().into()),
        ("catalog.json".to_owned(), catalog_index.into()),
    ]);
    assets.extend(icons);
    let development = development
        .into_iter()
        .map(|app| GuestPage::new(app.bundle, &app.app, &origin, app.files))
        .collect::<Result<Vec<_>>>()?;
    let desktop = Arc::new(Desktop {
        address,
        transport: transport.clone(),
        host,
        origin,
        assets,
        guests: Mutex::new(BTreeMap::new()),
        catalog,
        development,
        mounts: PackageMounts {
            packages: mount_packages,
            files,
        },
    });
    http::serve_requests(listener, &transport, pending(), move |request| {
        desktop.clone().respond(request)
    })
    .await?;
    Ok(())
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

enum Upload {
    Inspect(serde_json::Value),
    Start(Arc<GuestPage>),
}

impl Desktop {
    async fn respond(self: Arc<Self>, request: Request) -> Response {
        if header_text(&request, header::HOST) != Some(self.host.as_str()) {
            return http::empty(StatusCode::FORBIDDEN);
        }
        let path = request
            .uri()
            .path_and_query()
            .map_or("/", |path| path.as_str());
        if !path.starts_with("/api/") {
            return http::respond(request, &self.assets, &BTreeMap::new()).await;
        }
        if request.method() != Method::POST {
            return http::empty(StatusCode::METHOD_NOT_ALLOWED);
        }
        if header_text(&request, header::ORIGIN) != Some(self.origin.as_str()) {
            return http::empty(StatusCode::FORBIDDEN);
        }
        if let Some(id) = path.strip_prefix("/api/stop/") {
            let stopped = self.guests.lock().unwrap().remove(id);
            if let Some(guest) = stopped {
                let _ = guest.stop.send(());
                let _ = guest.task.await;
            }
            return http::empty(StatusCode::NO_CONTENT);
        }
        if let Some(index) = path.strip_prefix("/api/start-development/@") {
            let Some(page) = index
                .parse::<usize>()
                .ok()
                .and_then(|index| self.development.get(index))
            else {
                return http::empty(StatusCode::NOT_FOUND);
            };
            return respond_json(self.start_guest(page.clone()).await);
        }
        if let Some(id) = path.strip_prefix("/api/start-catalog/") {
            let Some(page) = self.catalog.get(id) else {
                return http::empty(StatusCode::NOT_FOUND);
            };
            return respond_json(self.start_guest(page.clone()).await);
        }
        let start = match path {
            "/api/inspect" => false,
            "/api/start" => true,
            _ => return http::empty(StatusCode::NOT_FOUND),
        };
        if request
            .body()
            .size_hint()
            .upper()
            .is_some_and(|size| size > package::MAX_INSTALL_BYTES)
        {
            return http::empty(StatusCode::PAYLOAD_TOO_LARGE);
        }
        let archive = match Limited::new(request.into_body(), package::MAX_INSTALL_BYTES as usize)
            .collect()
            .await
        {
            Ok(body) => Asset::from(body.to_bytes()),
            Err(error) if error.is::<LengthLimitError>() => {
                return http::empty(StatusCode::PAYLOAD_TOO_LARGE);
            }
            Err(_) => return http::empty(StatusCode::BAD_REQUEST),
        };
        let desktop = self.clone();
        let upload = spawn_blocking(move || desktop.inspect(archive, start)).await;
        let outcome = match upload {
            Ok(Ok(Upload::Inspect(info))) => Ok(info),
            Ok(Ok(Upload::Start(page))) => self.start_guest(page).await,
            Ok(Err(error)) => Err(error),
            Err(_) => return http::empty(StatusCode::INTERNAL_SERVER_ERROR),
        };
        respond_json(outcome)
    }

    fn inspect(&self, archive: Asset, start: bool) -> Result<Upload> {
        let (bundle, info) = package::inspect_install(&archive)?;
        if start {
            let files = self
                .mounts
                .for_package(&info.application.app_id, &archive.contents()?);
            return Ok(Upload::Start(GuestPage::new(
                bundle,
                &info.application,
                &self.origin,
                files,
            )?));
        }
        let icon_png = info
            .application
            .icon
            .as_ref()
            .map(|name| bundle.assets[name].contents())
            .transpose()?;
        Ok(Upload::Inspect(serde_json::to_value(Inspection {
            info: &info,
            icon_png: icon_png.as_deref(),
        })?))
    }

    async fn start_guest(&self, page: Arc<GuestPage>) -> Result<serde_json::Value> {
        let listener = TcpListener::bind((self.address.ip(), 0)).await?;
        let address = listener.local_addr()?;
        let transport = self.transport.clone();
        let host = transport.authority(address);
        let url = format!("{}://{host}/{}", transport.scheme(), page.entry);
        let mut id = [0; 16];
        getrandom::fill(&mut id)
            .map_err(|error| format!("could not create an application ID: {error}"))?;
        let id = format!("{:032x}", u128::from_ne_bytes(id));
        let mut guests = self.guests.lock().unwrap();
        guests.retain(|_, guest| !guest.task.is_finished());
        if guests.len() >= MAX_APPS {
            return Err("too many active desktop applications".into());
        }
        let (stop, shutdown) = oneshot::channel();
        let shutdown = async {
            let _ = shutdown.await;
        };
        let task = tokio::spawn(async move {
            http::serve_requests(listener, &transport, shutdown, move |request| {
                let page = page.clone();
                let allowed = header_text(&request, header::HOST) == Some(host.as_str());
                async move {
                    if allowed {
                        http::respond(request, &page.assets, &page.files).await
                    } else {
                        http::empty(StatusCode::FORBIDDEN)
                    }
                }
            })
            .await
        });
        guests.insert(id.clone(), GuestServer { stop, task });
        Ok(serde_json::json!({"id": id, "url": url}))
    }
}

fn respond_json(outcome: Result<serde_json::Value>) -> Response {
    let (status, body) = match outcome {
        Ok(body) => (StatusCode::OK, body),
        Err(error) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            serde_json::json!({"error": error.to_string()}),
        ),
    };
    hyper::Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .body(http::full(body.to_string()))
        .unwrap()
}

fn header_text(request: &Request, name: header::HeaderName) -> Option<&str> {
    request.headers().get(name)?.to_str().ok()
}
