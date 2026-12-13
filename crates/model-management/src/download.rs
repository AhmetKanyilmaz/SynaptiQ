//! Bounded, resumable transfers. The manager owns verification and publication.

use reqwest::blocking::{Client, Response};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::header::{
    ACCEPT_ENCODING, CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_RANGE, ETAG, IF_RANGE, LOCATION,
    RANGE,
};
use reqwest::{StatusCode, Url};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

const PAUSED: u8 = 1;
const CANCELLED: u8 = 2;
const MAX_REDIRECTS: usize = 8;
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone)]
pub struct DownloadSource {
    pub url: String,
    pub bytes: u64,
    pub sha256: Option<String>,
    /// Only set for a curated Hugging Face source, never a custom source.
    pub allow_hugging_face_cdn: bool,
}

#[derive(Clone, Default)]
pub struct DownloadControl(Arc<AtomicU8>);

impl DownloadControl {
    pub fn pause(&self) {
        let _ = self
            .0
            .compare_exchange(0, PAUSED, Ordering::Relaxed, Ordering::Relaxed);
    }

    pub fn cancel(&self) {
        self.0.store(CANCELLED, Ordering::Relaxed);
    }

    pub fn is_paused(&self) -> bool {
        self.0.load(Ordering::Relaxed) == PAUSED
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed) == CANCELLED
    }

    fn checkpoint(&self) -> Result<(), DownloadError> {
        match self.0.load(Ordering::Relaxed) {
            PAUSED => Err(DownloadError::Paused),
            CANCELLED => Err(DownloadError::Cancelled),
            _ => Ok(()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DownloadProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub bytes_per_second: u64,
    pub eta_seconds: Option<u64>,
}

#[derive(Debug)]
pub enum DownloadError {
    InvalidSource,
    UnsafeRedirect,
    Network,
    HttpStatus(u16),
    InvalidRange,
    SizeMismatch,
    PartialChanged,
    Io(io::Error),
    Paused,
    Cancelled,
}

impl std::fmt::Display for DownloadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSource => formatter.write_str("invalid HTTPS model download source"),
            Self::UnsafeRedirect => {
                formatter.write_str("download redirected outside the approved HTTPS hosts")
            }
            Self::Network => formatter.write_str("model download connection failed"),
            Self::HttpStatus(status) => write!(formatter, "model server returned HTTP {status}"),
            Self::InvalidRange => {
                formatter.write_str("model server returned an invalid range or changed validator")
            }
            Self::SizeMismatch => formatter.write_str("model size differs from its declared size"),
            Self::PartialChanged => formatter.write_str("partial download file changed"),
            Self::Io(_) => formatter.write_str("model download storage operation failed"),
            Self::Paused => formatter.write_str("model download paused"),
            Self::Cancelled => formatter.write_str("model download cancelled"),
        }
    }
}

impl std::error::Error for DownloadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for DownloadError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

struct PublicDns;

impl Resolve for PublicDns {
    fn resolve(&self, name: Name) -> Resolving {
        let name = name.as_str().to_owned();
        Box::pin(async move {
            let addresses: Vec<_> = tokio::net::lookup_host((name.as_str(), 0)).await?.collect();
            if addresses.is_empty() || addresses.iter().any(|address| !public_ip(address.ip())) {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "download hostname did not resolve exclusively to public addresses",
                )
                .into());
            }
            // Reqwest connects using these addresses. There is no second DNS lookup.
            Ok(Box::new(addresses.into_iter()) as Addrs)
        })
    }
}

pub(super) fn build_client() -> Result<Client, DownloadError> {
    Client::builder()
        .https_only(true)
        .no_proxy()
        .dns_resolver(Arc::new(PublicDns))
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(TRANSFER_TIMEOUT)
        .timeout(TRANSFER_TIMEOUT)
        .build()
        .map_err(|_| DownloadError::Network)
}

fn public_ip(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => public_ipv4(address),
        IpAddr::V6(address) => {
            let [first, second, ..] = address.segments();
            // Use ordinary global unicast. Reject transition, local, special-use
            // and documentation prefixes, including IPv4-mapped addresses.
            first & 0xe000 == 0x2000
                && first != 0x2002
                && first != 0x3fff
                && !(first == 0x2001 && (second <= 0x01ff || second == 0x0db8))
        }
    }
}

fn public_ipv4(address: Ipv4Addr) -> bool {
    let [first, second, third, _] = address.octets();
    !address.is_private()
        && !address.is_loopback()
        && !address.is_link_local()
        && !address.is_documentation()
        && !matches!(first, 0 | 224..=255)
        && !(first == 100 && (64..=127).contains(&second))
        && !(first == 192 && ((second == 0 && third == 0) || (second == 88 && third == 99)))
        && !(first == 198 && matches!(second, 18 | 19))
}

fn checked_https(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port_or_known_default() == Some(443)
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && url.host_str().is_some_and(|host| {
            let host = host.trim_matches(['[', ']']);
            if let Ok(address) = host.parse::<IpAddr>() {
                return public_ip(address);
            }
            host.contains('.')
                && !host.ends_with('.')
                && !host.ends_with(".localhost")
                && !host.ends_with(".local")
                && !host.ends_with(".internal")
                && !host.ends_with(".home.arpa")
                && host != "home.arpa"
        })
}

pub(super) fn validate_source(source: &DownloadSource) -> Result<Url, DownloadError> {
    let url = Url::parse(&source.url).map_err(|_| DownloadError::InvalidSource)?;
    let valid_hash = source
        .sha256
        .as_ref()
        .is_some_and(|hash| hash.len() == 64 && hash.bytes().all(|bite| bite.is_ascii_hexdigit()));
    if !checked_https(&url)
        || source.bytes == 0
        || !valid_hash
        || (source.allow_hugging_face_cdn && url.host_str() != Some("huggingface.co"))
    {
        return Err(DownloadError::InvalidSource);
    }
    Ok(url)
}

fn approved_redirect(origin: &Url, target: &Url, curated: bool) -> bool {
    checked_https(target)
        && (target.origin() == origin.origin()
            || (curated
                && matches!(
                    target.host_str(),
                    Some(
                        "cdn-lfs.huggingface.co"
                            | "cdn-lfs-us-1.huggingface.co"
                            | "cdn-lfs-eu-1.huggingface.co"
                            | "cdn-lfs.hf.co"
                            | "cdn-lfs-us-1.hf.co"
                            | "cdn-lfs-eu-1.hf.co"
                            | "cas-bridge.xethub.hf.co"
                            | "us.aws.cdn.hf.co"
                    )
                )))
}

fn request(
    client: &Client,
    origin: &Url,
    curated: bool,
    resume: Option<(u64, &str)>,
    control: &DownloadControl,
) -> Result<Response, DownloadError> {
    let mut url = origin.clone();
    for _ in 0..=MAX_REDIRECTS {
        control.checkpoint()?;
        let mut get = client.get(url.clone()).header(ACCEPT_ENCODING, "identity");
        if let Some((offset, etag)) = resume {
            get = get
                .header(RANGE, format!("bytes={offset}-"))
                .header(IF_RANGE, etag);
        }
        let response = get.send();
        control.checkpoint()?;
        let response = response.map_err(|_| DownloadError::Network)?;
        if !response.status().is_redirection() {
            return Ok(response);
        }
        let location = response
            .headers()
            .get(LOCATION)
            .and_then(|value| value.to_str().ok())
            .ok_or(DownloadError::UnsafeRedirect)?;
        let target = url
            .join(location)
            .map_err(|_| DownloadError::UnsafeRedirect)?;
        if !approved_redirect(origin, &target, curated) {
            return Err(DownloadError::UnsafeRedirect);
        }
        url = target;
    }
    Err(DownloadError::UnsafeRedirect)
}

#[derive(Deserialize, Serialize)]
struct ResumeState {
    source_key: String,
    etag: Option<String>,
    #[serde(default)]
    complete: bool,
}

pub(super) fn partial_metadata_path(partial: &Path) -> PathBuf {
    let mut path = partial.as_os_str().to_os_string();
    path.push(".meta");
    path.into()
}

fn source_key(source: &DownloadSource) -> String {
    let mut hash = Sha256::new();
    hash.update(source.bytes.to_le_bytes());
    hash.update(
        source
            .sha256
            .as_deref()
            .unwrap_or_default()
            .to_ascii_lowercase(),
    );
    hash.update(source.url.as_bytes());
    format!("{:x}", hash.finalize())
}

fn regular_file(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Do not follow an existing reparse point in the cache.
        if metadata.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    metadata.is_file()
}

fn existing_size(path: &Path) -> Result<Option<u64>, DownloadError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if regular_file(&metadata) => Ok(Some(metadata.len())),
        Ok(_) => Err(DownloadError::PartialChanged),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn read_state(path: &Path) -> Result<Option<ResumeState>, DownloadError> {
    match existing_size(path)? {
        Some(size) if size <= 4096 => {
            let mut data = Vec::new();
            File::open(path)?.take(4096).read_to_end(&mut data)?;
            Ok(serde_json::from_slice(&data).ok())
        }
        _ => Ok(None),
    }
}

fn write_state(path: &Path, state: &ResumeState) -> Result<(), DownloadError> {
    let directory = path.parent().ok_or(DownloadError::PartialChanged)?;
    let mut staging = tempfile::NamedTempFile::new_in(directory)?;
    serde_json::to_writer(staging.as_file_mut(), state).map_err(io::Error::other)?;
    staging.as_file().sync_all()?;
    staging.persist(path).map_err(|error| error.error)?;
    Ok(())
}

pub(super) fn completed_transfer(
    partial: &Path,
    source: &DownloadSource,
) -> Result<bool, DownloadError> {
    Ok(read_state(&partial_metadata_path(partial))?
        .is_some_and(|s| s.complete && s.source_key == source_key(source)))
}

fn strong_etag(value: &str) -> bool {
    value.len() >= 2
        && value.starts_with('"')
        && value.ends_with('"')
        && value[1..value.len() - 1]
            .bytes()
            .all(|byte| byte == 0x21 || (0x23..=0x7e).contains(&byte))
}

fn response_etag(response: &Response) -> Option<&str> {
    let mut values = response.headers().get_all(ETAG).iter();
    let value = values.next()?.to_str().ok()?;
    (values.next().is_none() && strong_etag(value)).then_some(value)
}

fn response_offset(
    response: &Response,
    size: u64,
    resume: Option<(u64, &str)>,
) -> Result<u64, DownloadError> {
    let headers = response.headers();
    if !response.status().is_success() {
        return Err(DownloadError::HttpStatus(response.status().as_u16()));
    }
    if headers
        .get_all(CONTENT_ENCODING)
        .iter()
        .any(|value| value != "identity")
    {
        return Err(DownloadError::InvalidRange);
    }
    let offset = match (response.status(), resume) {
        (StatusCode::OK, _) if !headers.contains_key(CONTENT_RANGE) => 0,
        (StatusCode::PARTIAL_CONTENT, Some((offset, etag))) => {
            let expected = format!("bytes {offset}-{}/{size}", size - 1);
            let mut ranges = headers.get_all(CONTENT_RANGE).iter();
            if response_etag(response) != Some(etag)
                || ranges.next().and_then(|value| value.to_str().ok()) != Some(expected.as_str())
                || ranges.next().is_some()
            {
                return Err(DownloadError::InvalidRange);
            }
            offset
        }
        _ => return Err(DownloadError::InvalidRange),
    };
    if headers.get_all(CONTENT_LENGTH).iter().any(|value| {
        value
            .to_str()
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            != Some(size - offset)
    }) {
        return Err(DownloadError::SizeMismatch);
    }
    Ok(offset)
}

pub(super) fn transfer(
    client: &Client,
    source: &DownloadSource,
    partial: &Path,
    control: &DownloadControl,
    progress: impl Fn(DownloadProgress),
) -> Result<(), DownloadError> {
    let origin = validate_source(source)?;
    transfer_body(source, partial, control, progress, |resume| {
        request(
            client,
            &origin,
            source.allow_hugging_face_cdn,
            resume,
            control,
        )
    })
}

fn transfer_body(
    source: &DownloadSource,
    partial: &Path,
    control: &DownloadControl,
    progress: impl Fn(DownloadProgress),
    get: impl FnOnce(Option<(u64, &str)>) -> Result<Response, DownloadError>,
) -> Result<(), DownloadError> {
    control.checkpoint()?;
    let state_path = partial_metadata_path(partial);
    let key = source_key(source);
    let state = read_state(&state_path)?.filter(|state| state.source_key == key);
    let existing = existing_size(partial)?;
    let size = source.bytes;
    if existing == Some(size) && state.as_ref().is_some_and(|state| state.complete) {
        progress(progress_at(size, size, size, Instant::now()));
        return control.checkpoint();
    }
    let resume = existing.filter(|offset| *offset > 0 && *offset < size).zip(
        state
            .as_ref()
            .and_then(|state| state.etag.as_deref())
            .filter(|value| strong_etag(value)),
    );
    let mut response = get(resume)?;
    let offset = response_offset(&response, size, resume)?;
    control.checkpoint()?;
    let mut options = OpenOptions::new();
    options.write(offset == 0).append(offset > 0);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_OPEN_REPARSE_POINT covers a replacement after preflight.
        options.custom_flags(0x0020_0000);
    }
    if offset == 0 {
        // Never truncate an existing inode in place (it might have other links).
        if existing.is_some() {
            fs::remove_file(partial)?;
        }
        options.create_new(true);
    }
    let mut file = options.open(partial)?;
    let metadata = file.metadata()?;
    if !regular_file(&metadata) || metadata.len() != offset {
        return Err(DownloadError::PartialChanged);
    }
    let etag = response_etag(&response).map(str::to_owned);
    if offset == 0 {
        write_state(
            &state_path,
            &ResumeState {
                source_key: key.clone(),
                etag: etag.clone(),
                complete: false,
            },
        )?;
    }
    let started = Instant::now();
    let mut last_report = started;
    let mut received = offset;
    progress(progress_at(received, offset, size, started));
    let mut buffer = vec![0; 128 * 1024];
    loop {
        control.checkpoint()?;
        let read = response.read(&mut buffer);
        control.checkpoint()?;
        let count = read.map_err(|_| DownloadError::Network)?;
        if count == 0 {
            break;
        }
        received = received
            .checked_add(count as u64)
            .ok_or(DownloadError::SizeMismatch)?;
        if received > size {
            return Err(DownloadError::SizeMismatch);
        }
        file.write_all(&buffer[..count])?;
        if received - offset == count as u64 || last_report.elapsed() >= Duration::from_millis(250)
        {
            progress(progress_at(received, offset, size, started));
            last_report = Instant::now();
        }
    }
    if received != size {
        return Err(DownloadError::SizeMismatch);
    }
    file.sync_all()?;
    write_state(
        &state_path,
        &ResumeState {
            source_key: key,
            etag,
            complete: true,
        },
    )?;
    progress(progress_at(received, offset, size, started));
    control.checkpoint()
}

fn progress_at(received: u64, offset: u64, total: u64, started: Instant) -> DownloadProgress {
    let elapsed = started.elapsed();
    let bytes_per_second = if elapsed.is_zero() {
        0
    } else {
        ((received - offset) as f64 / elapsed.as_secs_f64()) as u64
    };
    DownloadProgress {
        downloaded_bytes: received,
        total_bytes: total,
        bytes_per_second,
        eta_seconds: (bytes_per_second > 0).then(|| (total - received).div_ceil(bytes_per_second)),
    }
}

#[cfg(test)]
pub(super) fn stage_complete(source: &DownloadSource, path: &Path, bytes: &[u8]) {
    fs::write(path, bytes).unwrap();
    write_state(
        &partial_metadata_path(path),
        &ResumeState {
            source_key: source_key(source),
            etag: None,
            complete: true,
        },
    )
    .unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::{TcpListener, TcpStream};
    use std::thread;

    fn serve(stream: TcpStream, response: &str) -> Vec<String> {
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut stream = BufReader::new(stream);
        let mut lines = Vec::new();
        loop {
            let mut line = String::new();
            assert!(stream.read_line(&mut line).unwrap() > 0);
            if line == "\r\n" {
                break;
            }
            lines.push(line.to_ascii_lowercase());
        }
        stream.get_mut().write_all(response.as_bytes()).unwrap();
        lines
    }

    fn local_source(server: &TcpListener) -> DownloadSource {
        DownloadSource {
            url: format!("http://{}/model", server.local_addr().unwrap()),
            bytes: 8,
            sha256: Some("a".repeat(64)),
            allow_hugging_face_cdn: false,
        }
    }

    fn local_transfer(
        source: &DownloadSource,
        partial: &Path,
        control: &DownloadControl,
        report: impl Fn(DownloadProgress),
    ) -> Result<(), DownloadError> {
        // Exercise HTTP/range handling with a private transport. The production
        // client and source validator reject loopback and plaintext HTTP.
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        transfer_body(source, partial, control, report, |resume| {
            let mut action = client.get(&source.url);
            if let Some((offset, etag)) = resume {
                action = action
                    .header(RANGE, format!("bytes={offset}-"))
                    .header(IF_RANGE, etag);
            }
            action.send().map_err(|_| DownloadError::Network)
        })
    }

    #[test]
    fn authenticated_https_policy_denies_private_destinations_and_unknown_redirects() {
        for url in [
            "https://127.0.0.1/model",
            "https://[::ffff:127.0.0.1]/model",
            "https://10.0.0.1/model",
            "https://100.64.0.1/model",
            "https://host.home.arpa/model",
            "https://user:secret@host.example/model",
            "https://host.example:8080/model",
            "http://host.example/model",
        ] {
            assert!(!checked_https(&Url::parse(url).unwrap()), "{url}");
        }
        let origin = Url::parse("https://huggingface.co/author/model").unwrap();
        let cdn = Url::parse("https://cas-bridge.xethub.hf.co/file?signature=1").unwrap();
        let unrelated = Url::parse("https://huggingface.co.example/file").unwrap();
        assert!(approved_redirect(&origin, &origin, false));
        assert!(approved_redirect(&origin, &cdn, true));
        assert!(!approved_redirect(&origin, &cdn, false));
        assert!(!approved_redirect(&origin, &unrelated, true));
        let current_cdn = Url::parse("https://us.aws.cdn.hf.co/file?signature=1").unwrap();
        assert!(approved_redirect(&origin, &current_cdn, true));
        assert!(!approved_redirect(&origin, &current_cdn, false));
        assert!(!approved_redirect(
            &origin,
            &Url::parse("https://us.aws.cdn.hf.co.example/file").unwrap(),
            true
        ));
        let missing_hash = DownloadSource {
            url: origin.to_string(),
            bytes: 8,
            sha256: None,
            allow_hugging_face_cdn: false,
        };
        assert!(matches!(
            validate_source(&missing_hash),
            Err(DownloadError::InvalidSource)
        ));
    }

    #[test]
    fn interrupted_download_resumes_only_with_matching_range_and_validator() {
        let dir = tempfile::tempdir().unwrap();
        let partial = dir.path().join("test.part");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let source = local_source(&listener);
        let server = thread::spawn(move || {
            let initial = serve(
                listener.accept().unwrap().0,
                "HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\nETag: \"stable\"\r\n\r\nABCD",
            );
            let invalid = serve(
                listener.accept().unwrap().0,
                "HTTP/1.1 206 Partial Content\r\nContent-Length: 4\r\nConnection: close\r\nETag: \"different\"\r\nContent-Range: bytes 4-7/8\r\n\r\nEFGH",
            );
            let wrong_offset = serve(
                listener.accept().unwrap().0,
                "HTTP/1.1 206 Partial Content\r\nContent-Length: 4\r\nConnection: close\r\nETag: \"stable\"\r\nContent-Range: bytes 3-6/8\r\n\r\nEFGH",
            );
            let resumed = serve(
                listener.accept().unwrap().0,
                "HTTP/1.1 206 Partial Content\r\nContent-Length: 4\r\nConnection: close\r\nETag: \"stable\"\r\nContent-Range: bytes 4-7/8\r\n\r\nEFGH",
            );
            (initial, invalid, wrong_offset, resumed)
        });
        let control = DownloadControl::default();
        assert!(matches!(
            local_transfer(&source, &partial, &control, |_| {}),
            Err(DownloadError::Network | DownloadError::SizeMismatch)
        ));
        assert_eq!(fs::read(&partial).unwrap(), b"ABCD");
        for _ in 0..2 {
            assert!(matches!(
                local_transfer(&source, &partial, &control, |_| {}),
                Err(DownloadError::InvalidRange)
            ));
            assert_eq!(fs::read(&partial).unwrap(), b"ABCD");
        }
        let seen = std::sync::Mutex::new(Vec::new());
        local_transfer(&source, &partial, &control, |status| {
            seen.lock().unwrap().push(status)
        })
        .unwrap();
        assert_eq!(fs::read(&partial).unwrap(), b"ABCDEFGH");
        assert!(
            read_state(&partial_metadata_path(&partial))
                .unwrap()
                .unwrap()
                .complete
        );
        let (initial, invalid, wrong_offset, resumed) = server.join().unwrap();
        assert!(!initial.iter().any(|line| line.starts_with("range:")));
        for request in [invalid, wrong_offset, resumed] {
            assert!(request.iter().any(|line| line == "range: bytes=4-\r\n"));
            assert!(
                request
                    .iter()
                    .any(|line| line == "if-range: \"stable\"\r\n")
            );
        }
        let seen = seen.into_inner().unwrap();
        assert_eq!(seen.first().unwrap().downloaded_bytes, 4);
        assert_eq!(seen.last().unwrap().downloaded_bytes, 8);
    }

    #[test]
    fn range_ignored_restarts_and_pause_cancel_keep_distinct_results() {
        let dir = tempfile::tempdir().unwrap();
        let partial = dir.path().join("test.part");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let source = local_source(&listener);
        fs::write(&partial, b"OLD").unwrap();
        write_state(
            &partial_metadata_path(&partial),
            &ResumeState {
                source_key: source_key(&source),
                etag: Some("\"old\"".into()),
                complete: false,
            },
        )
        .unwrap();
        let server = thread::spawn(move || {
            serve(
                listener.accept().unwrap().0,
                "HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\nETag: \"new\"\r\n\r\nABCDEFGH",
            )
        });
        let control = DownloadControl::default();
        control.pause();
        assert!(matches!(
            local_transfer(&source, &partial, &control, |_| {}),
            Err(DownloadError::Paused)
        ));
        control.cancel();
        control.pause();
        assert!(matches!(
            local_transfer(&source, &partial, &control, |_| {}),
            Err(DownloadError::Cancelled)
        ));
        assert_eq!(fs::read(&partial).unwrap(), b"OLD");
        local_transfer(&source, &partial, &DownloadControl::default(), |_| {}).unwrap();
        assert_eq!(fs::read(&partial).unwrap(), b"ABCDEFGH");
        assert!(
            server
                .join()
                .unwrap()
                .iter()
                .any(|line| line == "range: bytes=3-\r\n")
        );
    }

    #[test]
    fn pause_during_response_preserves_only_the_written_prefix() {
        let dir = tempfile::tempdir().unwrap();
        let partial = dir.path().join("test.part");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let source = local_source(&listener);
        let control = DownloadControl::default();
        let (release, released) = std::sync::mpsc::channel::<()>();
        let server = thread::spawn(move || {
            let stream = listener.accept().unwrap().0;
            serve(
                stream.try_clone().unwrap(),
                "HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\nETag: \"stable\"\r\n\r\nABCD",
            );
            // Keep the response open until the client has observed the first write.
            let _ = released.recv_timeout(Duration::from_secs(15));
        });
        let result = local_transfer(&source, &partial, &control, |p| {
            if p.downloaded_bytes == 4 {
                control.pause();
            }
        });
        drop(release);
        server.join().unwrap();
        assert!(matches!(result, Err(DownloadError::Paused)));
        assert_eq!(fs::read(&partial).unwrap(), b"ABCD");
        assert!(
            !read_state(&partial_metadata_path(&partial))
                .unwrap()
                .unwrap()
                .complete
        );
    }
}
