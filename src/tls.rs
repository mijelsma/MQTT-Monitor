use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rumqttc::Transport;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{WebPkiSupportedAlgorithms, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TlsOptions {
    pub verify_server: bool,
    pub root_ca: Option<PathBuf>,
    pub client_certificate: Option<PathBuf>,
    pub client_key: Option<PathBuf>,
}

impl TlsOptions {
    pub fn transport(&self) -> Result<Transport, String> {
        #[allow(deprecated)]
        // rumqttc can use a provider without installing a process-wide default.
        let provider = rustls::crypto::ring::default_provider();
        let algorithms = provider.signature_verification_algorithms;
        let builder = ClientConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .map_err(|error| error.to_string())?;
        let builder = if self.verify_server {
            if let Some(path) = &self.root_ca {
                let mut roots = RootCertStore::empty();
                for cert in certificates(path, "Root CA")? {
                    roots
                        .add(cert)
                        .map_err(|error| format!("Invalid root CA: {error}"))?;
                }
                builder.with_root_certificates(roots)
            } else {
                // rustls-native-certs searches Unix certificate files on iOS.
                #[cfg(target_os = "ios")]
                {
                    use rustls_platform_verifier::BuilderVerifierExt;
                    builder
                        .with_platform_verifier()
                        .map_err(|error| error.to_string())?
                }
                #[cfg(not(target_os = "ios"))]
                {
                    let mut roots = RootCertStore::empty();
                    let certificates = rustls_native_certs::load_native_certs();
                    roots.add_parsable_certificates(certificates.certs);
                    if roots.is_empty() {
                        return Err(
                            "No system root certificates are available. Choose a root CA certificate."
                                .into(),
                        );
                    }
                    builder.with_root_certificates(roots)
                }
            }
        } else {
            if let Some(path) = &self.root_ca {
                certificates(path, "Root CA")?;
            }
            builder
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(UnverifiedServer(algorithms)))
        };

        let config = match (&self.client_certificate, &self.client_key) {
            (None, None) => builder.with_no_client_auth(),
            (Some(cert), Some(key)) => {
                let chain = certificates(cert, "Client certificate")?;
                let key = rustls_pemfile::private_key(&mut open(key, "Client private key")?)
                    .map_err(|error| format!("Invalid client private key: {error}"))?
                    .ok_or("Choose a PEM client private key.")?;
                builder.with_client_auth_cert(chain, key).map_err(|error| {
                    format!("Invalid client certificate or private key: {error}")
                })?
            }
            _ => return Err("Choose both a client certificate and its private key.".into()),
        };
        Ok(Transport::tls_with_config(config.into()))
    }
}

fn open(path: &Path, label: &str) -> Result<BufReader<std::io::Take<File>>, String> {
    const MAX_BYTES: u64 = 4 * 1024 * 1024;
    let metadata = path
        .metadata()
        .map_err(|error| format!("Cannot read {label}: {error}"))?;
    if !metadata.is_file() || metadata.len() > MAX_BYTES {
        return Err(format!("{label} must be a file under 4 MiB."));
    }
    let file = File::open(path).map_err(|error| format!("Cannot open {label}: {error}"))?;
    Ok(BufReader::new(file.take(MAX_BYTES)))
}

fn certificates(path: &Path, label: &str) -> Result<Vec<CertificateDer<'static>>, String> {
    let certs = rustls_pemfile::certs(&mut open(path, label)?)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("Invalid {label}: {error}"))?;
    if certs.is_empty() {
        return Err(format!("{label} must contain a PEM certificate."));
    }
    Ok(certs)
}

#[derive(Debug)]
struct UnverifiedServer(WebPkiSupportedAlgorithms);

impl ServerCertVerifier for UnverifiedServer {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, signature, &self.0)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, signature, &self.0)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.supported_schemes()
    }
}
