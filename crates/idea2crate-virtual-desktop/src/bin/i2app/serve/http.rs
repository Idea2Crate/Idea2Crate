use super::transport::Transport;
use crate::{
    Result,
    asset::{Asset, Assets},
    mounts,
};
use futures_util::stream;
use http_body_util::{BodyExt, Full, StreamBody, combinators::UnsyncBoxBody};
use hyper::{
    Method, StatusCode,
    body::{Bytes, Frame, Incoming},
    header,
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use percent_encoding::percent_decode_str;
use std::{
    collections::BTreeMap,
    convert::Infallible,
    future::{Future, pending},
    io::{self, Read, Seek, SeekFrom},
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
    ops::Range,
    path::PathBuf,
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpListener,
    task::{JoinSet, spawn_blocking},
    time::timeout,
};

const FILE_CHUNK_SIZE: u64 = 64 * 1024;

pub type Request = hyper::Request<Incoming>;
type Body = UnsyncBoxBody<Bytes, io::Error>;
pub type Response = hyper::Response<Body>;

pub async fn serve(
    assets: Assets,
    files: BTreeMap<String, PathBuf>,
    address: SocketAddr,
    transport: Transport,
) -> Result<()> {
    let (listener, _) = listen(address, &transport).await?;
    let resources = Arc::new((assets, files));
    serve_requests(listener, &transport, pending(), move |request| {
        let resources = resources.clone();
        async move { respond(request, &resources.0, &resources.1).await }
    })
    .await?;
    Ok(())
}

pub(super) async fn listen(
    address: SocketAddr,
    transport: &Transport,
) -> io::Result<(TcpListener, SocketAddr)> {
    let listener = TcpListener::bind(address).await.map_err(|error| {
        let hint = if error.kind() == io::ErrorKind::AddrInUse {
            " Use --port 0 to pick a free port."
        } else {
            ""
        };
        io::Error::new(
            error.kind(),
            format!("could not listen on {address}: {error}.{hint}"),
        )
    })?;
    let address = listener.local_addr()?;
    let mut url_address = address;
    if address.ip().is_unspecified() {
        url_address.set_ip(match address {
            SocketAddr::V4(_) => Ipv4Addr::LOCALHOST.into(),
            SocketAddr::V6(_) => Ipv6Addr::LOCALHOST.into(),
        });
    }
    println!(
        "Serving {} on {} port {} ({}://{}/) ...",
        if transport.tls.is_some() {
            "HTTPS"
        } else {
            "HTTP"
        },
        address.ip(),
        address.port(),
        transport.scheme(),
        transport.authority(url_address)
    );
    Ok((listener, address))
}

pub(super) async fn serve_requests<F, Fut>(
    listener: TcpListener,
    transport: &Transport,
    shutdown: impl Future<Output = ()>,
    respond: F,
) -> io::Result<()>
where
    F: Fn(Request) -> Fut + Clone + Send + 'static,
    Fut: Future<Output = Response> + Send + 'static,
{
    tokio::pin!(shutdown);
    let port = listener.local_addr()?.port();
    let mut connections = JoinSet::new();
    loop {
        let (socket, peer) = tokio::select! {
            () = &mut shutdown => break,
            connection = listener.accept() => connection?,
            _ = connections.join_next(), if !connections.is_empty() => continue,
        };
        let respond = respond.clone();
        let tls = transport.tls.clone();
        connections.spawn(async move {
            if let Some(tls) = tls {
                if let Ok(Ok(stream)) = timeout(Duration::from_secs(10), tls.accept(socket)).await {
                    serve_connection(stream, peer, port, respond).await;
                }
            } else {
                serve_connection(socket, peer, port, respond).await;
            }
        });
    }
    drop(listener);
    connections.shutdown().await;
    Ok(())
}

async fn serve_connection<F, Fut>(
    socket: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
    peer: SocketAddr,
    port: u16,
    respond: F,
) where
    F: Fn(Request) -> Fut + Send + 'static,
    Fut: Future<Output = Response> + Send + 'static,
{
    let service = service_fn(move |request: Request| {
        let method = request.method().clone();
        let path = request.uri().path();
        let path = if path.starts_with("/api/stop/") {
            "/api/stop/[app]"
        } else {
            path
        }
        .to_owned();
        let response = respond(request);
        async move {
            let response = response.await;
            eprintln!(
                "{} - :{port} {method} {path:?} {}",
                peer.ip(),
                response.status().as_u16()
            );
            Ok::<_, Infallible>(response)
        }
    });
    let _ = http1::Builder::new()
        .timer(TokioTimer::new())
        .serve_connection(TokioIo::new(socket), service)
        .await;
}

pub(super) async fn respond(
    request: Request,
    assets: &Assets,
    files: &BTreeMap<String, PathBuf>,
) -> Response {
    if request.method() != Method::GET && request.method() != Method::HEAD {
        return empty(StatusCode::METHOD_NOT_ALLOWED);
    }
    let Ok(path) = percent_decode_str(request.uri().path()).decode_utf8() else {
        return empty(StatusCode::NOT_FOUND);
    };
    let name = if path == "/" {
        "index.html"
    } else {
        path.trim_start_matches('/')
    };
    let mime = mime_guess::from_path(name)
        .first_raw()
        .unwrap_or("application/octet-stream");
    let asset = if let Some(asset) = assets.get(name) {
        asset.clone()
    } else if let Some(path) = files.get(name).cloned() {
        match spawn_blocking(move || Asset::file(mounts::open(&path)?)).await {
            Ok(Ok(asset)) => asset,
            Ok(Err(_)) => return empty(StatusCode::NOT_FOUND),
            Err(_) => return empty(StatusCode::INTERNAL_SERVER_ERROR),
        }
    } else {
        return empty(StatusCode::NOT_FOUND);
    };
    send(&request, mime, asset)
}

fn send(request: &Request, mime: &str, asset: Asset) -> Response {
    let size = asset.len();
    let content_type = if mime.starts_with("text/") {
        format!("{mime}; charset=utf-8").into()
    } else {
        std::borrow::Cow::Borrowed(mime)
    };
    let mut response = hyper::Response::builder()
        .header(header::CONTENT_TYPE, content_type.as_ref())
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::ACCEPT_RANGES, "bytes")
        .header("cross-origin-opener-policy", "same-origin")
        .header("cross-origin-embedder-policy", "require-corp");
    if mime == "text/html" {
        // The workspace and each application document have distinct loopback origins.
        response = response.header("cross-origin-resource-policy", "cross-origin");
    }
    let range =
        if request.method() == Method::GET && !request.headers().contains_key(header::IF_RANGE) {
            request
                .headers()
                .get(header::RANGE)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| byte_range(value, size))
        } else {
            None
        };
    let (status, range) = match range {
        Some(range) if range.is_empty() => {
            return response
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{size}"))
                .body(full(Bytes::new()))
                .unwrap();
        }
        Some(range) => {
            let value = format!("bytes {}-{}/{size}", range.start, range.end - 1);
            response = response.header(header::CONTENT_RANGE, value);
            (StatusCode::PARTIAL_CONTENT, range)
        }
        None => (StatusCode::OK, 0..size),
    };
    response
        .status(status)
        .header(header::CONTENT_LENGTH, range.end - range.start)
        .body(if request.method() == Method::HEAD {
            full(Bytes::new())
        } else {
            stream_asset(asset, range)
        })
        .unwrap()
}

pub(super) fn empty(status: StatusCode) -> Response {
    hyper::Response::builder()
        .status(status)
        .body(full(Bytes::new()))
        .unwrap()
}

pub(super) fn full(bytes: impl Into<Bytes>) -> Body {
    Full::new(bytes.into())
        .map_err(|never| match never {})
        .boxed_unsync()
}

fn stream_asset(asset: Asset, range: Range<u64>) -> Body {
    if let Some(bytes) = asset.memory(range.clone()) {
        return full(bytes);
    }
    let chunks = stream::try_unfold((asset, range), |(asset, mut range)| async move {
        if range.is_empty() {
            return Ok(None);
        }
        let start = range.start;
        let length = (range.end - start).min(FILE_CHUNK_SIZE);
        let source = asset.clone();
        let bytes = spawn_blocking(move || {
            let mut bytes = vec![0; length as usize];
            let mut reader = source.reader();
            reader.seek(SeekFrom::Start(start))?;
            reader.read_exact(&mut bytes)?;
            Ok::<_, io::Error>(Bytes::from(bytes))
        })
        .await
        .map_err(io::Error::other)??;
        range.start += length;
        Ok(Some((Frame::data(bytes), (asset, range))))
    });
    StreamBody::new(chunks).boxed_unsync()
}

// An empty range is unsatisfiable. Ignore unsupported units, malformed and
// multipart ranges so a client can still read the complete representation.
fn byte_range(value: &str, size: u64) -> Option<Range<u64>> {
    let (unit, value) = value.trim().split_once('=')?;
    if !unit.eq_ignore_ascii_case("bytes") {
        return None;
    }
    let (start, end) = value.split_once('-')?;
    if start.is_empty() {
        let suffix: u64 = end.parse().ok()?;
        return Some(size.saturating_sub(suffix)..size);
    }
    let start: u64 = start.parse().ok()?;
    let end = if end.is_empty() {
        size
    } else {
        let last: u64 = end.parse().ok()?;
        if last < start {
            return None;
        }
        last.saturating_add(1).min(size)
    };
    Some(start..end)
}
