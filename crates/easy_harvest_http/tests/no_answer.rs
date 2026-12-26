#![cfg(test)]
//! What the user is told when no answer comes, against local servers that refuse in the ways of a
//! company network.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use easy_harvest_http::{Limit, client_builder, no_answer_text};

const NOT_REACHED: &str =
    "Harvest cannot be reached. Check your internet connection, VPN or proxy.";
const NOT_TRUSTED: &str = "The secure connection to Harvest failed: this computer does not trust the certificate. Ask your IT.";

/// Serves each connection with `serve`; returns the address.
fn server(serve: impl Fn(TcpStream) + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || listener.incoming().flatten().for_each(serve));
    address
}

/// Reads a request head and answers it with `status`.
fn answer(stream: TcpStream, status: &str) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    while reader.read_line(&mut line).unwrap_or(0) > 0 && line != "\r\n" {
        line.clear();
    }
    let reply = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    drop(reader.get_mut().write_all(reply.as_bytes()));
}

/// The text for a request to `https://<address>` that fails, through `proxy` if there is one.
async fn text_of(address: &str, proxy: Option<&str>) -> String {
    let builder = client_builder(Limit::Whole(Duration::from_secs(20))).no_proxy();
    let builder = match proxy {
        Some(proxy) => builder.proxy(reqwest::Proxy::all(format!("http://{proxy}")).unwrap()),
        None => builder,
    };
    let client = builder.build().unwrap();
    let e = client
        .get(format!("https://{address}/users/me"))
        .send()
        .await
        .unwrap_err();
    no_answer_text("Harvest", &e)
}

/// A server whose certificate nobody issued. The key it should prove is not needed: the client
/// rejects the certificate first.
fn untrusted_server() -> String {
    let certificate = include_bytes!("fixtures/untrusted.der").as_slice().into();
    let key = rustls::sign::CertifiedKey::new(vec![certificate], Arc::new(NoKey));
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(rustls::sign::SingleCertAndKey::from(key)));
    let config = Arc::new(config);
    server(move |mut stream| {
        let mut tls = rustls::ServerConnection::new(Arc::clone(&config)).unwrap();
        while tls.is_handshaking() && tls.complete_io(&mut stream).is_ok() {}
    })
}

#[derive(Debug)]
struct NoKey;

impl rustls::sign::SigningKey for NoKey {
    fn choose_scheme(
        &self,
        _: &[rustls::SignatureScheme],
    ) -> Option<Box<dyn rustls::sign::Signer>> {
        Some(Box::new(Self))
    }

    fn algorithm(&self) -> rustls::SignatureAlgorithm {
        rustls::SignatureAlgorithm::ECDSA
    }
}

impl rustls::sign::Signer for NoKey {
    fn sign(&self, _: &[u8]) -> Result<Vec<u8>, rustls::Error> {
        Ok(vec![0; 64])
    }

    fn scheme(&self) -> rustls::SignatureScheme {
        rustls::SignatureScheme::ECDSA_NISTP256_SHA256
    }
}

#[tokio::test]
async fn an_untrusted_certificate_has_its_own_text() {
    assert_eq!(text_of(&untrusted_server(), None).await, NOT_TRUSTED);
}

/// A proxy that opens the encrypted connections of the company answers with its own certificate.
#[tokio::test]
async fn an_untrusted_certificate_behind_a_proxy_has_the_same_text() {
    let inside = untrusted_server();
    let proxy = server(move |client| {
        let mut head = BufReader::new(client.try_clone().unwrap());
        let mut line = String::new();
        while head.read_line(&mut line).unwrap_or(0) > 0 && line != "\r\n" {
            line.clear();
        }
        let (mut client, mut server) = (client, TcpStream::connect(&inside).unwrap());
        client.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
        let (mut from_server, mut to_client) =
            (server.try_clone().unwrap(), client.try_clone().unwrap());
        std::thread::spawn(move || std::io::copy(&mut from_server, &mut to_client));
        drop(std::io::copy(&mut client, &mut server));
    });
    assert_eq!(text_of("127.0.0.1:9", Some(&proxy)).await, NOT_TRUSTED);
}

#[tokio::test]
async fn a_proxy_that_refuses_is_named_as_a_possible_cause() {
    for status in ["407 Proxy Authentication Required", "403 Forbidden"] {
        let proxy = server(move |stream| answer(stream, status));
        let text = text_of("127.0.0.1:9", Some(&proxy)).await;
        assert_eq!(text, NOT_REACHED, "{status}");
    }
}

#[tokio::test]
async fn nobody_listening_is_told_without_the_certificate() {
    assert_eq!(text_of("127.0.0.1:9", None).await, NOT_REACHED);
    assert_eq!(
        text_of("127.0.0.1:9", Some("127.0.0.1:9")).await,
        NOT_REACHED
    );
}

/// A plain server where TLS is expected is a wrong proxy address, not an untrusted certificate.
#[tokio::test]
async fn a_server_that_speaks_no_tls_is_not_reached() {
    let plain = server(|stream| {
        let mut stream = stream;
        drop(stream.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n"));
    });
    assert_eq!(text_of(&plain, None).await, NOT_REACHED);
}
