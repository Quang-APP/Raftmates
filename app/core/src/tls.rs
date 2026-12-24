//! One way to encrypt, for every request and for the live connection: a server is trusted when Mozilla's list or this
//! computer trusts it. The computer's own list matters where a virus scanner or an office network reads along.

use std::sync::{Arc, OnceLock};

use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned, pki_types::ServerName};
use ureq::unversioned::transport::{Buffers, ConnectionDetails, Connector, Either, LazyBuffers, NextTimeout, Transport, TransportAdapter};

/// `ring` is far smaller than the newer default, which would add several megabytes to the app.
#[allow(deprecated)]
fn provider() -> Arc<rustls::crypto::CryptoProvider> { Arc::new(rustls::crypto::ring::default_provider()) }

/// Made on the first encrypted call, away from the window, then shared.
pub fn config() -> Arc<ClientConfig> {
    static ONE: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    ONE.get_or_init(|| {
        let mut roots = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
        roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
        let mut c = ClientConfig::builder_with_provider(provider()).with_safe_default_protocol_versions().expect("ring knows both versions").with_root_certificates(roots).with_no_client_auth();
        c.alpn_protocols = vec![b"http/1.1".to_vec()];
        Arc::new(c)
    }).clone()
}
pub fn client(host: &str) -> Option<ClientConnection> { ClientConnection::new(config(), ServerName::try_from(host.to_string()).ok()?).ok() }

/// Puts the encryption above on a connection of `ureq`.
#[derive(Debug)]
pub struct Secure;
impl<In: Transport> Connector<In> for Secure {
    type Out = Either<In, Line>;
    fn connect(&self, d: &ConnectionDetails, chained: Option<In>) -> Result<Option<Self::Out>, ureq::Error> {
        let Some(t) = chained else { return Err(ureq::Error::ConnectionFailed) };
        if !d.needs_tls() || t.is_tls() { return Ok(Some(Either::A(t))); }
        let mut conn = d.uri.host().and_then(client).ok_or(ureq::Error::Tls("the name of the server"))?;
        let mut sock = TransportAdapter::new(t.boxed(), d.current_time.clone());
        sock.set_timeout(d.timeout);
        conn.complete_io(&mut sock)?;
        Ok(Some(Either::B(Line { buffers: LazyBuffers::new(d.config.input_buffer_size(), d.config.output_buffer_size()), stream: StreamOwned { conn, sock } })))
    }
}
pub struct Line { buffers: LazyBuffers, stream: StreamOwned<ClientConnection, TransportAdapter> }
impl std::fmt::Debug for Line { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("Line") } }
impl Transport for Line {
    fn buffers(&mut self) -> &mut dyn Buffers { &mut self.buffers }
    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), ureq::Error> {
        use std::io::Write;
        self.stream.get_mut().set_timeout(timeout);
        self.stream.write_all(&self.buffers.output()[..amount])?;
        Ok(())
    }
    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, ureq::Error> {
        use std::io::Read;
        self.stream.get_mut().set_timeout(timeout);
        let n = self.stream.read(self.buffers.input_append_buf())?;
        self.buffers.input_appended(n);
        Ok(n > 0)
    }
    fn is_open(&mut self) -> bool { self.stream.get_mut().get_mut().is_open() }
    fn is_tls(&self) -> bool { true }
}
