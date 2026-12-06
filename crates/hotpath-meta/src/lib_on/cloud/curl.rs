//! HTTP for the upload through the `curl` binary, so no TLS stack is
//! compiled into the profiled program: TLS, proxies and CA certificates are
//! the system's.
//!
//! Everything but `-q` (skip `~/.curlrc`, honoured only as the first
//! argument) and `--config -` goes in a config written to curl's stdin, so
//! tokens never appear in the process list. A request body is passed as a
//! file. Response headers (`-D -`), body and a `--write-out` tail share
//! stdout; the tail's `size_header` says where the headers end, so nothing
//! in the body can be misread as either.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

pub(crate) struct Response {
    pub(crate) status: u16,
    pub(crate) request_id: Option<String>,
    pub(crate) body: String,
}

pub(crate) enum Error {
    /// curl could not be started; retrying cannot help.
    Unavailable(String),
    /// curl ran and failed: connection, TLS, timeout or a cut-off body.
    Transport(String),
}

pub(crate) struct Request<'a> {
    pub(crate) url: &'a str,
    pub(crate) headers: &'a [(&'a str, &'a str)],
    /// File sent as the POST body; `None` sends a GET.
    pub(crate) body: Option<&'a Path>,
    pub(crate) timeout: Duration,
}

/// The tail `--write-out` appends after the body, parsed from the end.
const WRITE_OUT: &str = "\\n%{http_code} %{size_header}";

pub(crate) fn send(request: &Request) -> Result<Response, Error> {
    let config = config(request).map_err(Error::Transport)?;
    let mut child = Command::new("curl")
        .args(["-q", "--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            Error::Unavailable(format!(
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
        .map_err(|e| Error::Transport(format!("curl failed: {e}")))?;
    if let Err(e) = written {
        return Err(Error::Transport(format!("could not configure curl: {e}")));
    }
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stderr = stderr.trim();
        return Err(Error::Transport(if stderr.is_empty() {
            format!("curl exited with {}", output.status)
        } else {
            stderr.to_string()
        }));
    }
    parse(&output.stdout)
        .ok_or_else(|| Error::Transport("curl printed an unparsable response".to_string()))
}

fn config(request: &Request) -> Result<String, String> {
    // Millisecond precision; `max-time = 0` would mean no limit at all.
    let timeout = request.timeout.max(Duration::from_millis(1)).as_secs_f64();
    let mut config = format!(
        "silent\nshow-error\ngloboff\nproto = \"=http,https\"\ndump-header = \"-\"\n\
         max-time = {timeout:.3}\nwrite-out = \"{WRITE_OUT}\"\nuser-agent = {}\nurl = {}\n",
        quote(concat!("hotpath/", env!("CARGO_PKG_VERSION")))?,
        quote(request.url)?,
    );
    for (name, value) in request.headers {
        config.push_str(&format!(
            "header = {}\n",
            quote(&format!("{name}: {value}"))?
        ));
    }
    if let Some(path) = request.body {
        let path = path.to_str().ok_or("the upload file path is not UTF-8")?;
        // An empty `Expect:` keeps curl from waiting on `100 Continue`.
        config.push_str(&format!(
            "header = \"Expect:\"\ndata-binary = {}\n",
            quote(&format!("@{path}"))?
        ));
    }
    Ok(config)
}

/// A double-quoted curl config value. Control characters are refused: a
/// newline in an environment-supplied value would start a new option.
fn quote(value: &str) -> Result<String, String> {
    if value.chars().any(char::is_control) {
        return Err(format!("refusing a control character in {value:?}"));
    }
    Ok(format!(
        "\"{}\"",
        value.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}

fn parse(stdout: &[u8]) -> Option<Response> {
    let newline = stdout.iter().rposition(|&b| b == b'\n')?;
    let tail = std::str::from_utf8(&stdout[newline + 1..]).ok()?;
    let (status, size_header) = tail.split_once(' ')?;
    let status = status.parse().ok()?;
    let size_header: usize = size_header.parse().ok()?;
    let headers = stdout.get(..size_header)?;
    let body = stdout.get(size_header..newline)?;
    Some(Response {
        status,
        request_id: request_id(headers),
        body: String::from_utf8_lossy(body).into_owned(),
    })
}

/// `x-request-id` of the final response; earlier blocks (`100 Continue`, a
/// proxy's `CONNECT`) are skipped.
fn request_id(headers: &[u8]) -> Option<String> {
    let headers = String::from_utf8_lossy(headers);
    let last = headers
        .split("\r\n\r\n")
        .filter(|block| !block.trim().is_empty())
        .last()?;
    last.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case("x-request-id")
            .then(|| value.trim().to_string())
    })
}

/// A request body file, removed when dropped.
pub(crate) struct BodyFile(PathBuf);

impl BodyFile {
    pub(crate) fn create(name: &str, contents: &[u8]) -> std::io::Result<Self> {
        let path = std::env::temp_dir().join(name);
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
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
    use crate::lib_on::cloud::curl::{parse, quote};

    #[test]
    fn quote_escapes_and_refuses_control_characters() {
        assert_eq!(quote(r#"a "b" \c"#).unwrap(), r#""a \"b\" \\c""#);
        assert!(quote("token\nurl = file:///etc/passwd").is_err());
        assert!(quote("a\rb").is_err());
    }

    #[test]
    fn parse_splits_headers_body_and_tail() {
        let headers = "HTTP/1.1 100 Continue\r\nX-Request-Id: early\r\n\r\n\
                       HTTP/1.1 201 Created\r\nx-request-id: req-1\r\n\r\n";
        let stdout = format!("{headers}body\n201 999\n201 {}", headers.len());

        let response = parse(stdout.as_bytes()).unwrap();

        assert_eq!(response.status, 201);
        assert_eq!(response.request_id.as_deref(), Some("req-1"));
        assert_eq!(response.body, "body\n201 999");
    }
}
