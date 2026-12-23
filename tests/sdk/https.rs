// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use beepy::{Beepy, kit};
use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, DnType, ExtendedKeyUsagePurpose, IsCa, KeyPair};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::ServerConfig;
use tokio_rustls::rustls::crypto::aws_lc_rs;
use tokio_rustls::rustls::pki_types::PrivateKeyDer;

use crate::support::{KEY, network_reason, ok, request_on, without_waiting};

struct SecureServer {
    port: u16,
    /// The certificate of the authority that signed the server's, which no machine trusts.
    authority: Vec<u8>,
    requests: Arc<AtomicU32>,
}

/// Valid for a month: some platforms refuse a certificate that is valid for years.
fn valid_now(mut params: CertificateParams) -> CertificateParams {
    let day = Duration::from_hours(24);
    let now = rcgen::date_time_ymd(1970, 1, 1) + SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    params.not_before = now - day;
    params.not_after = now + 30 * day;
    params
}

/// Its certificate is for `localhost` and no other name.
async fn secure_server() -> SecureServer {
    let mut params = valid_now(CertificateParams::new(Vec::new()).unwrap());
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    // Its own name: with one name for both, Windows takes the certificate of the server for a self-signed one.
    params.distinguished_name.push(DnType::CommonName, "Beepy test authority");
    let authority = CertifiedIssuer::self_signed(params, KeyPair::generate().unwrap()).unwrap();
    let mut params = valid_now(CertificateParams::new(vec!["localhost".to_owned()]).unwrap());
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let key = KeyPair::generate().unwrap();
    let certificate = params.signed_by(&key, &authority).unwrap();

    let config = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![certificate.der().clone()], PrivateKeyDer::Pkcs8(key.serialize_der().into()))
        .unwrap();
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(AtomicU32::new(0));
    let counter = Arc::clone(&requests);
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let Ok(mut stream) = acceptor.accept(stream).await else { continue };
            let request = request_on(&mut stream).await;
            assert!(request.contains(&format!("\r\nauthorization: Bearer {KEY}\r\n")));
            counter.fetch_add(1, Ordering::Relaxed);
            let _ = stream.write_all(ok(r#"{"id":"p"}"#).as_bytes()).await;
            let _ = stream.shutdown().await;
        }
    });
    SecureServer { port, authority: authority.der().to_vec(), requests }
}

#[tokio::test]
async fn a_trusted_certificate_is_taken() {
    let server = secure_server().await;
    let builder = Beepy::builder(KEY).base_url(&format!("https://localhost:{}", server.port));
    let beepy = kit::with_root_certificate(builder, &server.authority).build().unwrap();
    assert_eq!(beepy.posts().get("p").await.unwrap().id, "p");
    assert_eq!(server.requests.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn a_certificate_of_an_unknown_authority_is_refused() {
    let server = secure_server().await;
    let builder = Beepy::builder(KEY).base_url(&format!("https://localhost:{}", server.port));
    let reason = network_reason(without_waiting(builder).build().unwrap().posts().get("p").await);
    assert!(reason.contains("certificate"), "{reason}");
    assert_eq!(server.requests.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn a_certificate_for_another_host_is_refused() {
    let server = secure_server().await;
    let builder = Beepy::builder(KEY).base_url(&format!("https://127.0.0.1:{}", server.port));
    let builder = kit::with_root_certificate(without_waiting(builder), &server.authority);
    let reason = network_reason(builder.build().unwrap().posts().get("p").await);
    assert!(reason.contains("certificate"), "{reason}");
    assert_eq!(server.requests.load(Ordering::Relaxed), 0);
}
