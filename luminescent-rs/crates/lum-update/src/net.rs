use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum NetError {
    #[error("{0}")]
    Http(String),
    #[error("GitHub's answer could not be read: {0}")]
    Answer(String),
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("This run does not use the network.")]
    Offline,
}

/// How the updater reaches GitHub. The app uses [`Web`]; tests and `--smoke` use [`Files`] or [`Offline`].
pub trait Net: Send + Sync {
    /// A small answer (the API's JSON), all at once.
    fn get(&self, url: &str) -> Result<Vec<u8>, NetError>;

    /// A download into `to`, telling `progress` how far it got (bytes so far, and the total when it is known).
    fn download(
        &self,
        url: &str,
        to: &mut dyn Write,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(), NetError>;
}

/// The real network, over HTTPS with rustls.
#[derive(Debug, Default)]
pub struct Web;

impl Web {
    fn agent(timeout: Duration) -> ureq::Agent {
        ureq::Agent::config_builder().timeout_global(Some(timeout)).build().into()
    }
}

fn http(e: ureq::Error) -> NetError {
    NetError::Http(e.to_string())
}

impl Net for Web {
    fn get(&self, url: &str) -> Result<Vec<u8>, NetError> {
        Web::agent(Duration::from_secs(15))
            .get(url)
            .header("User-Agent", "Luminescent")
            .header("Accept", "application/vnd.github+json")
            .call()
            .map_err(http)?
            .body_mut()
            .with_config()
            .limit(16 * 1024 * 1024)
            .read_to_vec()
            .map_err(http)
    }

    fn download(
        &self,
        url: &str,
        to: &mut dyn Write,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(), NetError> {
        // a slow line may take a while for 20 MB, so only the connection has a short limit
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(30)))
            .timeout_recv_body(Some(Duration::from_secs(600)))
            .build()
            .into();
        let response = agent.get(url).header("User-Agent", "Luminescent").call().map_err(http)?;
        let total = response
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok());
        let mut body = response.into_body().into_with_config().limit(u64::MAX).reader();
        copy_with_progress(&mut body, to, total, progress)
    }
}

fn copy_with_progress(
    from: &mut dyn Read,
    to: &mut dyn Write,
    total: Option<u64>,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<(), NetError> {
    let mut buf = vec![0; 256 * 1024];
    let mut got = 0u64;
    loop {
        let n = from.read(&mut buf)?;
        if n == 0 {
            break;
        }
        to.write_all(&buf[..n])?;
        got += n as u64;
        progress(got, total);
    }
    to.flush()?;
    Ok(())
}

/// URLs answered from local files: the tests' and `--smoke`'s stand-in for GitHub.
#[derive(Debug, Default)]
pub struct Files {
    pub map: HashMap<String, PathBuf>,
}

impl Files {
    pub fn with(mut self, url: impl Into<String>, file: impl Into<PathBuf>) -> Files {
        self.map.insert(url.into(), file.into());
        self
    }

    fn open(&self, url: &str) -> Result<std::fs::File, NetError> {
        let path = self.map.get(url).ok_or_else(|| NetError::Http(format!("{url}: 404 Not Found")))?;
        Ok(std::fs::File::open(path)?)
    }
}

impl Net for Files {
    fn get(&self, url: &str) -> Result<Vec<u8>, NetError> {
        let mut bytes = Vec::new();
        self.open(url)?.read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    fn download(
        &self,
        url: &str,
        to: &mut dyn Write,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(), NetError> {
        let mut file = self.open(url)?;
        let total = file.metadata().ok().map(|m| m.len());
        copy_with_progress(&mut file, to, total, progress)
    }
}

/// No network at all.
#[derive(Debug, Default)]
pub struct Offline;

impl Net for Offline {
    fn get(&self, _url: &str) -> Result<Vec<u8>, NetError> {
        Err(NetError::Offline)
    }

    fn download(
        &self,
        _: &str,
        _: &mut dyn Write,
        _: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(), NetError> {
        Err(NetError::Offline)
    }
}
