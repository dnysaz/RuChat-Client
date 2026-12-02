//! TLS setup for the RuChat client, including certificate pinning.

use anyhow::{bail, Context, Result};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::ring;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, Error, SignatureScheme};
use sha2::Digest;
use std::sync::Arc;

/// Expected TLS certificate fingerprint: 64 lowercase hex characters (SHA-256, no separators).
pub const FINGERPRINT_LEN: usize = 64;

#[derive(Debug, Clone)]
struct PinnedVerifier {
    pin: [u8; 32],
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl PinnedVerifier {
    fn new(pin_hex: &str) -> Result<Self> {
        Ok(Self {
            pin: parse_fingerprint(pin_hex)?,
            provider: Arc::new(ring::default_provider()),
        })
    }
}

impl ServerCertVerifier for PinnedVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let digest = sha2::Sha256::digest(end_entity.as_ref());
        if digest.as_slice() != self.pin.as_ref() {
            return Err(Error::General(
                "TLS certificate fingerprint mismatch: the server presented a different certificate than the one you pinned. Re-run the setup to refresh the pin.".to_string(),
            ));
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// Parse a TLS certificate fingerprint in any common format (with or without
/// separators, optional `sha256:` prefix) into the raw 32-byte SHA-256 digest.
pub fn parse_fingerprint(input: &str) -> Result<[u8; 32]> {
    let cleaned: String = input
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect::<String>()
        .to_lowercase();
    let hex = cleaned.strip_prefix("sha256:").unwrap_or(cleaned.as_str());
    if hex.len() != FINGERPRINT_LEN {
        bail!("TLS certificate fingerprint must be {FINGERPRINT_LEN} hex characters (got {hex})");
    }
    let bytes = hex.as_bytes();
    let mut out = [0u8; 32];
    for (i, &b) in bytes.iter().enumerate() {
        let v = if b.is_ascii_digit() {
            (b - b'0') as u8
        } else {
            (b.to_ascii_lowercase() - b'a' + 10) as u8
        };
        if i % 2 == 0 {
            out[i / 2] = v << 4;
        } else {
            out[i / 2] |= v;
        }
    }
    Ok(out)
}

/// Build a rustls client config that only accepts the pinned certificate.
pub fn build_client_config(pin: &str) -> Result<Arc<rustls::ClientConfig>> {
    let verifier = Arc::new(PinnedVerifier::new(pin)?);
    let provider = Arc::new(ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .context("failed to configure TLS protocol versions")?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    Ok(Arc::new(config))
}
