use crate::Result;
use bytes::Bytes;
use http_body_util::{BodyExt, Full, Limited};
use hyper::{Method, Request, Uri, client::conn::http1, header};
use hyper_util::rt::TokioIo;
use std::{net::SocketAddr, time::Duration};
use tokio::{
    net::{TcpStream, lookup_host},
    task::JoinHandle,
    time::timeout,
};

#[derive(Clone, Debug)]
pub struct Target {
    pub label: String,
    pub url: String,
    authority: String,
    addresses: Vec<SocketAddr>,
}
impl Target {
    pub async fn resolve(label: &str, url: &str) -> Result<Self> {
        let uri: Uri = url.parse()?;
        if uri.scheme_str() != Some("http")
            || uri.authority().is_none()
            || uri.path_and_query().is_some_and(|p| p.as_str() != "/")
            || uri.authority().unwrap().as_str().contains('@')
        {
            return Err("Targets must be plain HTTP origins: http://HOST:PORT (no credentials, path or query)".into());
        }
        let host = uri
            .host()
            .ok_or("Target has no host")?
            .trim_start_matches('[')
            .trim_end_matches(']');
        let addresses = lookup_host((host, uri.port_u16().unwrap_or(80)))
            .await?
            .collect::<Vec<_>>();
        if addresses.is_empty() {
            return Err("DNS returned no addresses".into());
        }
        Ok(Self {
            label: label.into(),
            url: url.trim_end_matches('/').into(),
            authority: uri.authority().unwrap().to_string(),
            addresses,
        })
    }
}

pub struct Connection {
    target: Target,
    sender: Option<http1::SendRequest<Full<Bytes>>>,
    driver: Option<JoinHandle<()>>,
    timeout: Duration,
    pub connects: u64,
}
pub struct Reply {
    pub status: u16,
    pub body: Bytes,
    pub total: Option<usize>,
}
impl Drop for Connection {
    fn drop(&mut self) {
        self.disconnect();
    }
}
impl Connection {
    pub async fn open(target: &Target, timeout: Duration) -> Result<Self> {
        let mut c = Self {
            target: target.clone(),
            sender: None,
            driver: None,
            timeout,
            connects: 0,
        };
        tokio::time::timeout(timeout, c.connect()).await??;
        Ok(c)
    }
    fn disconnect(&mut self) {
        self.sender = None;
        if let Some(driver) = self.driver.take() {
            driver.abort();
        }
    }
    async fn connect(&mut self) -> Result<()> {
        self.disconnect();
        let stream = TcpStream::connect(self.target.addresses.as_slice()).await?;
        stream.set_nodelay(true)?;
        let (sender, driver) = http1::handshake(TokioIo::new(stream)).await?;
        self.sender = Some(sender);
        self.driver = Some(tokio::spawn(async move {
            let _ = driver.await;
        }));
        self.connects += 1;
        Ok(())
    }
    // One logical client owns its socket. No shared connection-pool lock,
    // no HTTP pipelining, redirects, proxy environment, or automatic POST retry.
    pub async fn request(&mut self, method: Method, path: &str, body: Bytes) -> Result<Reply> {
        let result = timeout(self.timeout, async {
            if self.sender.as_ref().is_none_or(|s| s.is_closed()) {
                self.connect().await?;
            }
            let request = Request::builder()
                .method(method)
                .uri(path)
                .header(header::HOST, &self.target.authority)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Full::new(body))?;
            // A fully consumed response (especially an empty DELETE response)
            // can precede the connection driver's next poll. Wait for readiness
            // before reusing the socket; send_request alone can report canceled.
            self.sender.as_mut().unwrap().ready().await?;
            let response = self.sender.as_mut().unwrap().send_request(request).await?;
            let status = response.status().as_u16();
            let total = response
                .headers()
                .get("x-total-count")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse().ok());
            // Always consume the whole response, including failures, for honest
            // keep-alive timing. Bound unexpected responses to 1 MiB.
            let body = Limited::new(response.into_body(), 1024 * 1024)
                .collect()
                .await?
                .to_bytes();
            Ok::<_, crate::Error>(Reply {
                status,
                body,
                total,
            })
        })
        .await;
        match result {
            Ok(Ok(reply)) => Ok(reply),
            Ok(Err(error)) => {
                self.disconnect();
                Err(error)
            }
            Err(_) => {
                self.disconnect();
                Err("request timed out".into())
            }
        }
    }
    pub async fn checked(
        &mut self,
        method: Method,
        path: &str,
        body: Bytes,
        expected: u16,
    ) -> Result<Reply> {
        let reply = self.request(method, path, body).await?;
        if reply.status != expected {
            return Err(format!("{path}: expected HTTP {expected}, got {}", reply.status).into());
        }
        Ok(reply)
    }
}
