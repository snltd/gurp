use super::{atomic_write, hash};
use crate::checksum::Checksum;
use anyhow::{Context, ensure};
use camino::Utf8Path;
use common::constants::{CLIENT_API_VERSION, CLIENT_RETRIES, SERVER_PORT, UREQ_BUFFER_SIZE};
use common::types::{ApplyOpts, CompileError, NetworkError};
use std::io::Write;
use std::io::{self, BufWriter};
use std::net::Ipv6Addr;
use std::thread;
use std::time::Duration;
use ureq::http::Response;
use url::Url;

pub struct RemoteFileCopy<'a> {
    pub url: &'a Url,
    pub path: &'a Utf8Path,
    pub checksum: Option<&'a Checksum>,
    pub backup_suffix: Option<&'a str>,
}

/// Downloads a remote file to local disk, optionally checking its hash.
pub fn url_to_disk(file: &RemoteFileCopy, opts: &ApplyOpts) -> anyhow::Result<()> {
    let mut response = get(file.url).map_err(|e| anyhow::anyhow!(e))?;

    let mut reader = response
        .body_mut()
        .with_config()
        .limit(UREQ_BUFFER_SIZE)
        .reader();

    atomic_write::install(file.path, file.backup_suffix, opts, |f| {
        {
            let mut writer = BufWriter::new(&mut *f);
            io::copy(&mut reader, &mut writer).with_context(|| {
                format!("failed to copy content of {} to {}", file.url, file.path)
            })?;
            writer.flush()?;
        }

        if let Some(checksum) = file.checksum {
            let actual = hash::of_reader(f, &checksum.algorithm)?;

            ensure!(
                checksum.resolve_and_compare(&actual, Some(file.url))?,
                "incorrect checksum for {}",
                file.url
            );
        }

        Ok(())
    })?;

    Ok(())
}

fn get(url: &Url) -> Result<Response<ureq::Body>, NetworkError> {
    tracing::debug!("fetching {url}");

    match ureq::get(url.as_str()).call() {
        Ok(resp) => Ok(resp),
        Err(ureq::Error::StatusCode(code)) => Err(NetworkError::Http(code)),
        Err(e) => {
            log_ureq_error(url, &e);
            Err(NetworkError::Transport(e.to_string()))
        }
    }
}

/// Downloads a remote file to a Vec<u8> in memory.
pub fn url_to_memory(url: &Url) -> Result<Vec<u8>, NetworkError> {
    let mut response = get(url)?;

    response
        .body_mut()
        .with_config()
        .limit(UREQ_BUFFER_SIZE)
        .read_to_vec()
        .map_err(|e| NetworkError::Transport(e.to_string()))
}

pub fn url_to_string(url: &Url) -> anyhow::Result<String> {
    String::from_utf8(url_to_memory(url).with_context(|| format!("failed to fetch {url}"))?)
        .context("failed to convert remote file to string")
}

/// Fetches Gurp config for the given host from the given server in the given format. Returns
/// a Vec<u8> as it may be JSON or a binary jimage.
pub fn config_from_server(server: &str, host: &str, format: &str) -> Result<Vec<u8>, CompileError> {
    with_retries(CLIENT_RETRIES, thread::sleep, || {
        fetch_precompiled_file(server, host, format)
    })
}

fn with_retries<T>(
    max_tries: u64,
    sleep: impl Fn(Duration),
    mut op: impl FnMut() -> Result<T, CompileError>,
) -> Result<T, CompileError> {
    let mut tries = 1;
    loop {
        tracing::debug!("try {tries}/{max_tries}");
        match op() {
            Ok(v) => return Ok(v),
            Err(e) if !e.is_retryable() => {
                tracing::error!("error is not retryable: {e}");
                return Err(e);
            }
            Err(e) if tries >= max_tries => return Err(e),
            Err(e) => {
                tracing::warn!("attempt {tries} failed, will retry: {e}");
                sleep(Duration::from_secs(tries * tries));
                tries += 1;
            }
        }
    }
}

fn config_url(server: &str, host: &str, format: &str) -> Result<Url, CompileError> {
    if host.contains("..") || host.starts_with("/") {
        return Err(CompileError::Other(anyhow::anyhow!(
            "invalid host definition"
        )));
    }

    let authority = if server.parse::<Ipv6Addr>().is_ok() {
        format!("[{server}]")
    } else {
        server.to_string()
    };

    let mut url = Url::parse(&format!("http://{authority}:{SERVER_PORT}"))
        .context("failed to parse server URL")
        .map_err(CompileError::Other)?;

    url.path_segments_mut()
        .ok()
        .context("failed to set up path segments")
        .map_err(CompileError::Other)?
        .push(CLIENT_API_VERSION)
        .push("config")
        .push(host);

    url.query_pairs_mut()
        .append_pair("server_name", server)
        .append_pair("format", format);

    Ok(url)
}

fn fetch_precompiled_file(server: &str, host: &str, format: &str) -> Result<Vec<u8>, CompileError> {
    // We tell the server what we think it's called so it can build file resources we can find.
    // This lets us use a raw IP address, DNS name, whatever.
    let url = config_url(server, host, format)?;
    tracing::info!("fetching config from {url}");
    url_to_memory(&url).map_err(CompileError::Network)
}

fn log_ureq_error(url: &Url, e: &ureq::Error) {
    match e {
        ureq::Error::Io(err) => {
            tracing::error!("I/O error: {err} on {url}")
        }
        ureq::Error::HostNotFound => {
            tracing::error!("Host not found: {url}")
        }
        ureq::Error::Http(err) => {
            tracing::error!("HTTP error: {err} on {url}")
        }
        ureq::Error::BadUri(err) => {
            tracing::error!("Bad URI: {err} on {url}")
        }
        ureq::Error::BodyExceedsLimit(size) => {
            tracing::error!("file sent back is too big: limit {size}b for {url}")
        }
        _ => tracing::error!("unhandled error: {e} on {url}"),
    }
}

// Mostly LLM-generated tests
#[cfg(test)]
mod test {
    use super::*;
    use crate::checksum::HashValue;
    use crate::hash::HashAlgorithm;
    use camino::Utf8PathBuf;
    use camino_tempfile::Utf8TempDir;
    use std::cell::{Cell, RefCell};
    use std::io::Read;
    use std::net::TcpListener;

    // ---------- helpers ----------

    /// Serves one canned response per incoming connection, in order. Returns the base URL.
    fn serve(responses: Vec<Vec<u8>>) -> Url {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for resp in responses {
                let (mut sock, _) = listener.accept().unwrap();
                let mut req = Vec::new();
                let mut buf = [0u8; 4096];
                while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = sock.read(&mut buf).unwrap();
                    if n == 0 {
                        break;
                    }
                    req.extend_from_slice(&buf[..n]);
                }
                let _ = sock.write_all(&resp);
            }
        });
        Url::parse(&format!("http://127.0.0.1:{port}/file")).unwrap()
    }

    fn http(status: &str, body: &[u8]) -> Vec<u8> {
        let mut r = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        r.extend_from_slice(body);
        r
    }

    fn ok(body: &[u8]) -> Vec<u8> {
        http("200 OK", body)
    }

    /// A URL nothing is listening on.
    fn dead_url() -> Url {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        drop(l);
        Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap()
    }

    fn tmp_path() -> (Utf8TempDir, Utf8PathBuf) {
        let dir = camino_tempfile::tempdir().unwrap();
        let path = dir.path().join("out.bin");
        (dir, path)
    }

    fn copy(url: &Url, path: &Utf8Path, checksum: Option<&Checksum>) -> anyhow::Result<()> {
        url_to_disk(
            &RemoteFileCopy {
                url,
                path,
                checksum,
                backup_suffix: None,
            },
            &ApplyOpts::default(),
        )
    }

    fn checksum_of(expected_hex: &str) -> Checksum {
        Checksum {
            algorithm: HashAlgorithm::Sha256,
            value: HashValue::Literal(expected_hex.to_owned()),
        }
    }

    // ---------- url_to_memory ----------

    #[test]
    fn memory_returns_body() {
        let url = serve(vec![ok(b"hello")]);
        assert_eq!(url_to_memory(&url).unwrap(), b"hello");
    }

    #[test]
    fn memory_empty_body() {
        let url = serve(vec![ok(b"")]);
        assert_eq!(url_to_memory(&url).unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn memory_binary_body_is_untouched() {
        let body: Vec<u8> = (0..=255).collect();
        let url = serve(vec![ok(&body)]);
        assert_eq!(url_to_memory(&url).unwrap(), body);
    }

    #[test]
    fn memory_404_is_http_error() {
        let url = serve(vec![http("404 Not Found", b"nope")]);
        assert!(matches!(url_to_memory(&url), Err(NetworkError::Http(404))));
    }

    #[test]
    fn memory_500_is_http_error() {
        let url = serve(vec![http("500 Internal Server Error", b"")]);
        assert!(matches!(url_to_memory(&url), Err(NetworkError::Http(500))));
    }

    #[test]
    fn memory_connection_refused_is_transport_error() {
        assert!(matches!(
            url_to_memory(&dead_url()),
            Err(NetworkError::Transport(_))
        ));
    }

    #[test]
    fn memory_follows_redirects() {
        let redirect = b"HTTP/1.1 302 Found\r\nLocation: /final\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec();
        let url = serve(vec![redirect, ok(b"landed")]);
        assert_eq!(url_to_memory(&url).unwrap(), b"landed");
    }

    #[test]
    fn memory_truncated_body_is_transport_error() {
        // Promises 100 bytes, sends 5, then closes.
        let resp =
            b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\nhello".to_vec();
        let url = serve(vec![resp]);
        assert!(matches!(
            url_to_memory(&url),
            Err(NetworkError::Transport(_))
        ));
    }

    // ---------- url_to_string ----------

    #[test]
    fn string_returns_utf8_body() {
        let url = serve(vec![ok("héllo ✓".as_bytes())]);
        assert_eq!(url_to_string(&url).unwrap(), "héllo ✓");
    }

    #[test]
    fn string_invalid_utf8_errors_with_context() {
        let url = serve(vec![ok(&[0xff, 0xfe, 0xfd])]);
        let err = url_to_string(&url).unwrap_err();
        assert_eq!(err.to_string(), "failed to convert remote file to string");
    }

    #[test]
    fn string_http_error_keeps_network_error_as_cause() {
        let url = serve(vec![http("404 Not Found", b"")]);
        let err = url_to_string(&url).unwrap_err();
        assert_eq!(err.to_string(), format!("failed to fetch {url}"));
        assert!(matches!(
            err.downcast_ref::<NetworkError>(),
            Some(NetworkError::Http(404))
        ));
    }

    // ---------- url_to_disk ----------

    #[test]
    fn disk_writes_body() {
        let (_dir, path) = tmp_path();
        let url = serve(vec![ok(b"contents")]);
        copy(&url, &path, None).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"contents");
    }

    #[test]
    fn disk_writes_large_body_larger_than_buffers() {
        let (_dir, path) = tmp_path();
        let body: Vec<u8> = (0..3 * 1024 * 1024).map(|i| (i % 251) as u8).collect();
        let url = serve(vec![ok(&body)]);
        copy(&url, &path, None).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), body);
    }

    #[test]
    fn disk_overwrites_existing_file() {
        let (_dir, path) = tmp_path();
        std::fs::write(&path, b"old").unwrap();
        let url = serve(vec![ok(b"new")]);
        copy(&url, &path, None).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
    }

    #[test]
    fn disk_http_error_is_network_error_and_creates_no_file() {
        let (_dir, path) = tmp_path();
        let url = serve(vec![http("404 Not Found", b"")]);
        let err = copy(&url, &path, None).unwrap_err();
        assert!(matches!(
            err.downcast_ref::<NetworkError>(),
            Some(NetworkError::Http(404))
        ));
        assert!(!path.exists());
    }

    #[test]
    fn disk_http_error_leaves_existing_file_alone() {
        let (_dir, path) = tmp_path();
        std::fs::write(&path, b"precious").unwrap();
        let url = serve(vec![http("500 Internal Server Error", b"")]);
        assert!(copy(&url, &path, None).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"precious");
    }

    #[test]
    fn disk_connection_refused_is_transport_error() {
        let (_dir, path) = tmp_path();
        let err = copy(&dead_url(), &path, None).unwrap_err();
        assert!(matches!(
            err.downcast_ref::<NetworkError>(),
            Some(NetworkError::Transport(_))
        ));
    }

    #[test]
    fn disk_truncated_body_fails_and_installs_nothing() {
        let (_dir, path) = tmp_path();
        let resp =
            b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\nhello".to_vec();
        let url = serve(vec![resp]);
        assert!(copy(&url, &path, None).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn disk_matching_checksum_installs_file() {
        let (_dir, path) = tmp_path();
        let url = serve(vec![ok(b"hello")]);
        // sha256("hello")
        let sum = checksum_of("2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824");
        copy(&url, &path, Some(&sum)).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"hello");
    }

    #[test]
    fn disk_wrong_checksum_fails_and_leaves_existing_file() {
        let (_dir, path) = tmp_path();
        std::fs::write(&path, b"old").unwrap();
        let url = serve(vec![ok(b"hello")]);
        let sum = checksum_of(&"0".repeat(64));
        let err = copy(&url, &path, Some(&sum)).unwrap_err();
        assert!(format!("{err:#}").contains(&format!("incorrect checksum for {url}")));
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
    }

    // ---------- config_url ----------

    #[test]
    fn config_url_basic_shape() {
        let url = config_url("example.com", "myhost", "json").unwrap();
        assert_eq!(url.scheme(), "http");
        assert_eq!(url.host_str(), Some("example.com"));
        assert_eq!(url.port_or_known_default(), Some(SERVER_PORT));
        assert_eq!(url.path(), format!("/{CLIENT_API_VERSION}/config/myhost"));
        let q: Vec<_> = url.query_pairs().into_owned().collect();
        assert_eq!(
            q,
            vec![
                ("server_name".to_string(), "example.com".to_string()),
                ("format".to_string(), "json".to_string()),
            ]
        );
    }

    #[test]
    fn config_url_ipv4_server() {
        let url = config_url("192.168.1.10", "h", "json").unwrap();
        assert_eq!(url.host_str(), Some("192.168.1.10"));
    }

    #[test]
    fn config_url_ipv6_server_is_bracketed() {
        let url = config_url("::1", "h", "json").unwrap();
        assert_eq!(url.host_str(), Some("[::1]"));
        assert_eq!(url.port_or_known_default(), Some(SERVER_PORT));
    }

    #[test]
    fn config_url_host_with_slash_is_one_encoded_segment() {
        let url = config_url("example.com", "a/b", "json").unwrap();
        assert_eq!(url.path(), format!("/{CLIENT_API_VERSION}/config/a%2Fb"));
    }

    #[test]
    fn dots_dont_escape() {
        let err = config_url("example.com", "../../../etc/passwd", "json").unwrap_err();
        assert!(matches!(err, CompileError::Other(_)));
    }

    #[test]
    fn qualified_paths_are_not_allowed() {
        let err = config_url("example.com", "/etc/passwd", "json").unwrap_err();
        assert!(matches!(err, CompileError::Other(_)));
    }

    #[test]
    fn config_url_host_with_space_is_encoded() {
        let url = config_url("example.com", "my host", "json").unwrap();
        assert_eq!(
            url.path(),
            format!("/{CLIENT_API_VERSION}/config/my%20host")
        );
    }

    #[test]
    fn config_url_query_values_are_encoded() {
        let url = config_url("example.com", "h", "a&b=c").unwrap();
        let q: Vec<_> = url.query_pairs().into_owned().collect();
        assert_eq!(q[1], ("format".to_string(), "a&b=c".to_string()));
        assert_eq!(url.query_pairs().count(), 2, "& must not split the value");
    }

    #[test]
    fn config_url_invalid_server_is_other_error() {
        let err = config_url("bad host", "h", "json").unwrap_err();
        assert!(matches!(err, CompileError::Other(_)));
    }

    // ---------- with_retries ----------

    fn retryable(msg: &str) -> CompileError {
        CompileError::Network(NetworkError::Transport(msg.to_string()))
    }

    fn fatal(msg: &str) -> CompileError {
        CompileError::Other(anyhow::anyhow!(msg.to_string()))
    }

    #[test]
    fn retries_success_first_time_never_sleeps() {
        let sleeps = RefCell::new(vec![]);
        let r = with_retries(
            3,
            |d| sleeps.borrow_mut().push(d),
            || Ok::<_, CompileError>(42),
        );
        assert_eq!(r.unwrap(), 42);
        assert!(sleeps.borrow().is_empty());
    }

    #[test]
    fn retries_then_succeeds_with_quadratic_backoff() {
        let calls = Cell::new(0);
        let sleeps = RefCell::new(vec![]);
        let r = with_retries(
            5,
            |d| sleeps.borrow_mut().push(d),
            || {
                calls.set(calls.get() + 1);
                if calls.get() < 3 {
                    Err(retryable("flaky"))
                } else {
                    Ok("done")
                }
            },
        );
        assert_eq!(r.unwrap(), "done");
        assert_eq!(calls.get(), 3);
        assert_eq!(
            *sleeps.borrow(),
            vec![Duration::from_secs(1), Duration::from_secs(4)]
        );
    }

    #[test]
    fn retries_exhausted_returns_the_last_error() {
        let calls = Cell::new(0);
        let sleeps = RefCell::new(vec![]);
        let r: Result<(), _> = with_retries(
            3,
            |d| sleeps.borrow_mut().push(d),
            || {
                calls.set(calls.get() + 1);
                Err(retryable(&format!("attempt {}", calls.get())))
            },
        );
        assert_eq!(calls.get(), 3);
        assert_eq!(sleeps.borrow().len(), 2, "no sleep after the final attempt");
        assert!(r.unwrap_err().to_string().contains("attempt 3"));
    }

    #[test]
    fn retries_non_retryable_error_bails_immediately() {
        let calls = Cell::new(0);
        let sleeps = RefCell::new(vec![]);
        let r: Result<(), _> = with_retries(
            5,
            |d| sleeps.borrow_mut().push(d),
            || {
                calls.set(calls.get() + 1);
                Err(fatal("bad config"))
            },
        );
        assert!(r.unwrap_err().to_string().contains("bad config"));
        assert_eq!(calls.get(), 1);
        assert!(sleeps.borrow().is_empty());
    }

    #[test]
    fn retries_max_one_try_returns_error_instead_of_panicking() {
        let calls = Cell::new(0);
        let r: Result<(), _> = with_retries(
            1,
            |_| {},
            || {
                calls.set(calls.get() + 1);
                Err(retryable("once"))
            },
        );
        assert!(r.is_err());
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn retries_max_zero_tries_once_and_terminates() {
        let calls = Cell::new(0);
        let r: Result<(), _> = with_retries(
            0,
            |_| {},
            || {
                calls.set(calls.get() + 1);
                Err(retryable("zero"))
            },
        );
        assert!(r.is_err());
        assert_eq!(calls.get(), 1);
    }
}
