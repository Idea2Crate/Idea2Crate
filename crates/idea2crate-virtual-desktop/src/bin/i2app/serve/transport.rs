use crate::{Result, cli::RunOptions};
use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{
        ServerConfig,
        pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
    },
};

#[derive(Clone, Default)]
pub(super) struct Transport {
    pub(super) tls: Option<TlsAcceptor>,
    host: Option<String>,
}

impl Transport {
    pub(super) fn from_options(options: &RunOptions) -> Result<Self> {
        let (Some(host), Some(cert), Some(key)) =
            (&options.host, &options.tls_cert, &options.tls_key)
        else {
            return Ok(Self::default());
        };
        let host = normalize_host(host)?;
        let certs = CertificateDer::pem_file_iter(cert)
            .map_err(|error| format!("could not read TLS certificate: {error}"))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let key = PrivateKeyDer::from_pem_file(key)
            .map_err(|error| format!("could not read TLS private key: {error}"))?;
        let config = ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(certs, key)?;
        Ok(Self {
            tls: Some(TlsAcceptor::from(Arc::new(config))),
            host: Some(host),
        })
    }

    pub(super) fn scheme(&self) -> &'static str {
        if self.tls.is_some() { "https" } else { "http" }
    }

    pub(super) fn authority(&self, address: SocketAddr) -> String {
        let Some(host) = &self.host else {
            if address.port() == 80 {
                return match address.ip() {
                    IpAddr::V4(address) => address.to_string(),
                    IpAddr::V6(address) => format!("[{address}]"),
                };
            }
            return address.to_string();
        };
        if address.port() == 443 {
            host.clone()
        } else {
            format!("{host}:{}", address.port())
        }
    }
}

fn normalize_host(host: &str) -> Result<String> {
    let unbracketed = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(host);
    if let Ok(address) = unbracketed.parse::<IpAddr>() {
        if address.is_unspecified() {
            return Err("--host must be the address that browsers use to connect".into());
        }
        return Ok(match address {
            IpAddr::V4(address) => address.to_string(),
            IpAddr::V6(address) => format!("[{address}]"),
        });
    }
    if host.len() > 253
        || host.split('.').any(|label| {
            label.len() > 63
                || !label.starts_with(|c: char| c.is_ascii_alphanumeric())
                || !label.ends_with(|c: char| c.is_ascii_alphanumeric())
                || !label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
    {
        return Err("--host requires a hostname or IP address without a port".into());
    }
    Ok(host.to_ascii_lowercase())
}
