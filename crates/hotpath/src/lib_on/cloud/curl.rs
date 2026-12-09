//! HTTP through the `curl` binary, so no TLS stack is compiled into the
//! profiled program: TLS, proxies and CA certificates are the system's.
//!
//! The only arguments are `-q` (skip `~/.curlrc`, honoured only as the first
//! argument) and `--config -`: everything else goes in a config written to
//! curl's stdin, so tokens never appear in the process list. stdout carries
//! the body and then, after its last newline, the `--write-out` tail. curl
//! before 7.84 prints `%header{...}` verbatim, read as no request id.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const WRITE_OUT: &str = "\\n%{http_code} %header{x-request-id}";

pub(crate) struct Response {
    pub(crate) status: u16,
    pub(crate) request_id: Option<String>,
    pub(crate) body: String,
}

pub(crate) enum Error {
    /// curl could not run or be configured; retrying cannot help.
    Fatal(String),
    /// curl ran and failed: connection, TLS, timeout or a cut-off body.
    Transient(String),
}

/// Requests `url`, with `options` as extra curl config options (`header`,
/// `data-binary`) in order.
pub(crate) fn send(
    url: &str,
    options: &[(&str, &str)],
    timeout: Duration,
) -> Result<Response, Error> {
    // Millisecond precision; `max-time = 0` would mean no limit at all.
    let timeout = timeout.max(Duration::from_millis(1)).as_secs_f64();
    let mut config = format!(
        "silent\nshow-error\ngloboff\nproto = \"=http,https\"\nmax-time = {timeout:.3}\n\
         write-out = \"{WRITE_OUT}\"\n"
    );
    let user_agent = concat!("hotpath/", env!("CARGO_PKG_VERSION"));
    for (name, value) in [("user-agent", user_agent), ("url", url)]
        .iter()
        .chain(options)
    {
        config.push_str(&format!(
            "{name} = {}\n",
            quote(name, value).map_err(Error::Fatal)?
        ));
    }

    let mut child = Command::new("curl")
        .args(["-q", "--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            Error::Fatal(format!(
                "could not run curl ({e}); uploading to hotpath-cloud needs curl on PATH"
            ))
        })?;
    // The config is far below a pipe buffer: written whole before curl reads.
    let written = child
        .stdin
        .take()
        .expect("stdin is piped")
        .write_all(config.as_bytes());
    let output = child
        .wait_with_output()
        .map_err(|e| Error::Transient(format!("curl failed: {e}")))?;
    written.map_err(|e| Error::Transient(format!("could not configure curl: {e}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(Error::Transient(match stderr.trim() {
            "" => format!("curl exited with {}", output.status),
            stderr => stderr.to_string(),
        }));
    }

    let stdout = output.stdout;
    let unparsable = || Error::Transient("curl printed an unparsable response".to_string());
    let newline = stdout
        .iter()
        .rposition(|&b| b == b'\n')
        .ok_or_else(unparsable)?;
    let tail = String::from_utf8_lossy(&stdout[newline + 1..]);
    let (status, request_id) = tail.split_once(' ').ok_or_else(unparsable)?;
    Ok(Response {
        status: status.parse().map_err(|_| unparsable())?,
        request_id: (!request_id.is_empty() && !request_id.starts_with('%'))
            .then(|| request_id.to_string()),
        body: String::from_utf8_lossy(&stdout[..newline]).into_owned(),
    })
}

/// A double-quoted curl config value. Control characters are refused: a
/// newline would start a new option. The error never quotes the value,
/// which may hold a token.
fn quote(name: &str, value: &str) -> Result<String, String> {
    if value.chars().any(char::is_control) {
        return Err(format!(
            "refusing a control character in the curl {name} option"
        ));
    }
    Ok(format!(
        "\"{}\"",
        value.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}

/// A request body file, readable only by its owner, removed when dropped.
pub(crate) struct BodyFile(PathBuf);

impl BodyFile {
    pub(crate) fn create(name: &str, contents: &[u8]) -> std::io::Result<Self> {
        let path = std::env::temp_dir().join(name);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&path)?;
        // Owns the path from here, so a failed write still removes it.
        let body_file = Self(path);
        file.write_all(contents)?;
        Ok(body_file)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for BodyFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::time::Duration;

    use crate::lib_on::cloud::curl::{quote, send, BodyFile, Error};

    #[test]
    fn quote_escapes_and_never_echoes_the_value() {
        assert_eq!(quote("url", r#"a "b" \c"#).unwrap(), r#""a \"b\" \\c""#);
        let err = quote("header", "Authorization: Bearer secret\nurl = file:///").unwrap_err();
        assert!(!err.contains("secret"), "{err}");
        assert!(quote("header", "a\rb").is_err());
        assert!(matches!(
            send("http://127.0.0.1:1/\n", &[], Duration::from_secs(1)),
            Err(Error::Fatal(_))
        ));
    }

    /// A chunked response's trailer must not end up in the body.
    #[test]
    fn trailers_stay_out_of_the_body() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut byte = [0];
            while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap() == 1 {
                request.push(byte[0]);
            }
            stream
                .write_all(
                    b"HTTP/1.1 201 Created\r\nx-request-id: req-1\r\nTransfer-Encoding: chunked\r\n\
                      Trailer: x-checksum\r\nConnection: close\r\n\r\n\
                      7\r\nhello\n2\r\n0\r\nx-checksum: abc\r\n\r\n",
                )
                .unwrap();
        });

        let Ok(response) = send(&url, &[], Duration::from_secs(10)) else {
            panic!("curl failed");
        };
        server.join().unwrap();

        assert_eq!(response.status, 201);
        assert_eq!(response.body, "hello\n2");
        assert_eq!(response.request_id.as_deref(), Some("req-1"));
    }

    #[cfg(unix)]
    #[test]
    fn body_file_is_private_and_removed() {
        use std::os::unix::fs::PermissionsExt;
        let name = format!("hotpath-body-file-test-{}", std::process::id());
        let file = BodyFile::create(&name, b"report").unwrap();
        let path = file.path().to_path_buf();
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        drop(file);
        assert!(!path.exists());
    }
}
