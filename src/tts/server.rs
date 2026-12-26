//! Local pocket-tts process, verified engine, health check and port ownership.

use super::voices::{self, Voice};
use super::Control;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER, HANDLE, NO_ERROR};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, MIB_TCP_STATE_ESTAB, TCP_TABLE_CLASS,
    TCP_TABLE_OWNER_PID_CONNECTIONS, TCP_TABLE_OWNER_PID_LISTENER,
};
use windows_sys::Win32::Networking::WinSock::AF_INET;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows_sys::Win32::System::Threading::{WaitForSingleObject, CREATE_NO_WINDOW};

const ENGINE: &str = "tts.error_engine";
const TIMEOUT: &str = "tts.error_timeout";
const PORT: &str = "tts.error_port";

// pocket-tts v4.0.1 release archive pocket-tts-3.3.0-x86_64-pc-windows-msvc.zip,
// file packaging/tts/pocket-tts.exe (22_080_000 bytes). Never embed or replace it.
const OFFICIAL_EXE_SHA256: &str =
    "813cabfc2f8fc7a4e5310deda6025426b3164610dd9f3c3098a6078e5cc1895a";
const START_TIMEOUT: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const PROBE_TIMEOUT: Duration = Duration::from_millis(200);
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const MAX_CONFIG_BYTES: u64 = 256 * 1024;

struct Prepared {
    root: PathBuf,
    exe: PathBuf,
    config: PathBuf,
    voice: PathBuf,
}

pub struct Server {
    child: Child,
    job: HANDLE,
    pid: u32,
    port: u16,
}

impl Server {
    pub fn start(root: &Path, voice: &Voice, control: &Control) -> Result<Self, &'static str> {
        let prepared = prepare(root, voice)?;
        with_retry(|| {
            if control.stopped.load(Ordering::Acquire) {
                return Err(TIMEOUT);
            }
            let port = free_port().map_err(|_| ENGINE)?;
            Self::launch(&prepared, port, control)
        })
    }

    pub fn connect(&self) -> Result<TcpStream, &'static str> {
        connect_owned(self.port, self.pid)
    }

    fn launch(prepared: &Prepared, port: u16, control: &Control) -> Result<Self, &'static str> {
        let job = create_job()?;
        let mut command = Command::new(&prepared.exe);
        command
            .current_dir(&prepared.root)
            .arg("serve")
            .arg("--host")
            .arg("127.0.0.1")
            .arg("--port")
            .arg(port.to_string())
            .arg("--config")
            .arg(&prepared.config)
            .arg("--default-voice")
            .arg(&prepared.voice)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .env("HF_HUB_OFFLINE", "1")
            .creation_flags(CREATE_NO_WINDOW);
        let child = match command.spawn() {
            Ok(child) => child,
            Err(_) => {
                unsafe { CloseHandle(job) };
                return Err(ENGINE);
            }
        };
        // shortcut: the job is assigned right after spawn; pocket-tts does not
        // spawn helper processes before this point (no suspended-start plumbing).
        if unsafe { AssignProcessToJobObject(job, child.as_raw_handle()) } == 0 {
            let mut child = child;
            let _ = child.kill();
            let _ = child.wait();
            unsafe { CloseHandle(job) };
            return Err(ENGINE);
        }
        let pid = child.id();
        let mut server = Server {
            child,
            job,
            pid,
            port,
        };
        server.wait_ready(control, START_TIMEOUT)?;
        Ok(server)
    }

    fn wait_ready(&mut self, control: &Control, timeout: Duration) -> Result<(), &'static str> {
        let deadline = Instant::now() + timeout;
        loop {
            if control.stopped.load(Ordering::Acquire) {
                return Err(TIMEOUT);
            }
            if listener_owner(self.port).is_some_and(|owner| owner != self.pid) {
                return Err(PORT);
            }
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return Err(
                    if listener_owner(self.port).is_some_and(|owner| owner != self.pid) {
                        PORT
                    } else {
                        ENGINE
                    },
                );
            }
            match probe(self.port) {
                Probe::Ready => {
                    if listener_owner(self.port).is_some_and(|owner| owner != self.pid) {
                        return Err(PORT);
                    }
                    return Ok(());
                }
                Probe::Bad => return Err(ENGINE),
                Probe::Unavailable => {}
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(TIMEOUT);
            }
            std::thread::sleep(POLL_INTERVAL.min(deadline - now));
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        unsafe {
            TerminateJobObject(self.job, 1);
            WaitForSingleObject(self.child.as_raw_handle(), 5000);
            CloseHandle(self.job);
        }
    }
}

fn with_retry<T>(mut launch: impl FnMut() -> Result<T, &'static str>) -> Result<T, &'static str> {
    let mut retried = false;
    loop {
        match launch() {
            Err(PORT) if !retried => retried = true,
            other => return other,
        }
    }
}

fn prepare(root: &Path, voice: &Voice) -> Result<Prepared, &'static str> {
    let root = fs::canonicalize(root).map_err(|_| ENGINE)?;
    if !root.is_dir() {
        return Err(ENGINE);
    }
    if !valid_language(&voice.language) {
        return Err(ENGINE);
    }
    let catalog = voices::scan(&root);
    if catalog.unavailable.is_some() {
        return Err(ENGINE);
    }
    let fresh = catalog
        .voices
        .iter()
        .find(|candidate| candidate.id == voice.id && candidate.language == voice.language)
        .ok_or(ENGINE)?;
    let voice_path = fs::canonicalize(&voice.path).map_err(|_| ENGINE)?;
    let fresh_path = fs::canonicalize(&fresh.path).map_err(|_| ENGINE)?;
    if voice_path != fresh_path || !fresh_path.is_file() {
        return Err(ENGINE);
    }
    let exe = verified_exe(&root)?;
    let config = checked_config(&root, &voice.language)?;
    Ok(Prepared {
        root,
        exe,
        config,
        voice: voice_path,
    })
}

fn verified_exe(root: &Path) -> Result<PathBuf, &'static str> {
    let exe = fs::canonicalize(root.join("pocket-tts.exe")).map_err(|_| ENGINE)?;
    if exe
        != fs::canonicalize(root)
            .map_err(|_| ENGINE)?
            .join("pocket-tts.exe")
        || !exe.is_file()
        || sha256_hex(&exe)? != OFFICIAL_EXE_SHA256
    {
        return Err(ENGINE);
    }
    Ok(exe)
}

fn valid_language(language: &str) -> bool {
    !language.is_empty()
        && language
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn checked_config(root: &Path, language: &str) -> Result<PathBuf, &'static str> {
    if !valid_language(language) {
        return Err(ENGINE);
    }
    let config = fs::canonicalize(root.join("config").join(format!("{language}.yaml")))
        .map_err(|_| ENGINE)?;
    if !config.starts_with(root.join("config")) || !config.is_file() {
        return Err(ENGINE);
    }
    if fs::metadata(&config).map_err(|_| ENGINE)?.len() > MAX_CONFIG_BYTES {
        return Err(ENGINE);
    }
    let text = fs::read_to_string(&config).map_err(|_| ENGINE)?;
    let mut weights = None;
    let mut tokenizer = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.contains("://") {
            return Err(ENGINE);
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let slot = match key.trim() {
            "weights_path" => &mut weights,
            "tokenizer_path" => &mut tokenizer,
            _ => continue,
        };
        if slot.is_some() {
            return Err(ENGINE);
        }
        let value = value.trim().trim_matches(['"', '\'']);
        if !local_relative_path(value) {
            return Err(ENGINE);
        }
        let path = fs::canonicalize(root.join(value)).map_err(|_| ENGINE)?;
        if !path.starts_with(root) || !path.is_file() {
            return Err(ENGINE);
        }
        *slot = Some(path);
    }
    if weights.is_none() || tokenizer.is_none() {
        return Err(ENGINE);
    }
    Ok(config)
}

fn local_relative_path(value: &str) -> bool {
    if value.is_empty() || value.starts_with('~') || value.contains('\\') || value.contains(':') {
        return false;
    }
    let path = Path::new(value);
    !path.is_absolute()
        && !path.components().any(|part| {
            matches!(
                part,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
}

fn sha256_hex(path: &Path) -> Result<String, &'static str> {
    let mut file = fs::File::open(path).map_err(|_| ENGINE)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|_| ENGINE)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
    }
    Ok(hex)
}

fn create_job() -> Result<HANDLE, &'static str> {
    let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if job.is_null() {
        return Err(ENGINE);
    }
    let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let ok = unsafe {
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&info).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    };
    if ok == 0 {
        unsafe { CloseHandle(job) };
        return Err(ENGINE);
    }
    Ok(job)
}

fn free_port() -> std::io::Result<u16> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    Ok(listener.local_addr()?.port())
}

enum Probe {
    Ready,
    Bad,
    Unavailable,
}

fn probe(port: u16) -> Probe {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, PROBE_TIMEOUT) else {
        return Probe::Unavailable;
    };
    let _ = stream.set_read_timeout(Some(PROBE_TIMEOUT));
    let _ = stream.set_write_timeout(Some(PROBE_TIMEOUT));
    let request =
        format!("GET /health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    if stream.write_all(request.as_bytes()).is_err() {
        return Probe::Unavailable;
    }
    let mut buffer = [0u8; 512];
    let mut len = 0;
    while len < buffer.len() {
        match stream.read(&mut buffer[len..]) {
            Ok(0) => break,
            Ok(read) => {
                len += read;
                let text = &buffer[..len];
                if text.windows(4).any(|w| w == b"\r\n\r\n")
                    || text.windows(2).any(|w| w == b"\n\n")
                {
                    break;
                }
            }
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                break;
            }
            Err(_) => return Probe::Unavailable,
        }
    }
    let text = &buffer[..len];
    let line_end = text.windows(2).position(|w| w == b"\r\n").unwrap_or(len);
    let line = String::from_utf8_lossy(&text[..line_end]);
    let mut parts = line.split_whitespace();
    if !parts
        .next()
        .is_some_and(|version| version.starts_with("HTTP/1."))
    {
        return Probe::Unavailable;
    }
    match parts.next() {
        Some("200") => Probe::Ready,
        Some(_) => Probe::Bad,
        None => Probe::Unavailable,
    }
}

fn connect_owned(port: u16, pid: u32) -> Result<TcpStream, &'static str> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).map_err(|error| {
        if error.kind() == std::io::ErrorKind::TimedOut {
            TIMEOUT
        } else {
            ENGINE
        }
    })?;
    let peer = stream.peer_addr().map_err(|_| ENGINE)?;
    let local = stream.local_addr().map_err(|_| ENGINE)?;
    if peer != addr || connection_owner(peer, local) != Some(pid) {
        return Err(PORT);
    }
    Ok(stream)
}

fn tcp_rows(class: TCP_TABLE_CLASS) -> Result<Vec<MIB_TCPROW_OWNER_PID>, u32> {
    let mut size = 0u32;
    let status = unsafe {
        GetExtendedTcpTable(std::ptr::null_mut(), &mut size, 0, AF_INET as u32, class, 0)
    };
    if status == NO_ERROR && size == 0 {
        return Ok(Vec::new());
    }
    if status != ERROR_INSUFFICIENT_BUFFER {
        return Err(status);
    }
    for _ in 0..4 {
        let mut buffer = vec![0u8; size as usize];
        let status = unsafe {
            GetExtendedTcpTable(
                buffer.as_mut_ptr().cast(),
                &mut size,
                0,
                AF_INET as u32,
                class,
                0,
            )
        };
        if status == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        if status != NO_ERROR {
            return Err(status);
        }
        if buffer.len() < 4 {
            return Ok(Vec::new());
        }
        let count = u32::from_ne_bytes(buffer[..4].try_into().unwrap()) as usize;
        let row_size = std::mem::size_of::<MIB_TCPROW_OWNER_PID>();
        let needed = 4usize
            .checked_add(count.checked_mul(row_size).ok_or(0u32)?)
            .ok_or(0u32)?;
        if needed > buffer.len() {
            return Err(0);
        }
        let mut rows = Vec::with_capacity(count);
        for index in 0..count {
            let offset = 4 + index * row_size;
            rows.push(unsafe {
                std::ptr::read_unaligned(buffer.as_ptr().add(offset).cast::<MIB_TCPROW_OWNER_PID>())
            });
        }
        return Ok(rows);
    }
    Err(ERROR_INSUFFICIENT_BUFFER)
}

fn row_ip(address: u32) -> IpAddr {
    IpAddr::V4(Ipv4Addr::from(address.to_ne_bytes()))
}

fn row_port(port: u32) -> u16 {
    u16::from_be(port as u16)
}

fn listener_owner(port: u16) -> Option<u32> {
    let rows = tcp_rows(TCP_TABLE_OWNER_PID_LISTENER).ok()?;
    rows.into_iter()
        .find(|row| {
            row_port(row.dwLocalPort) == port
                && matches!(row_ip(row.dwLocalAddr), IpAddr::V4(ip) if ip.is_loopback() || ip.is_unspecified())
        })
        .map(|row| row.dwOwningPid)
}

fn connection_owner(server: SocketAddr, client: SocketAddr) -> Option<u32> {
    let rows = tcp_rows(TCP_TABLE_OWNER_PID_CONNECTIONS).ok()?;
    rows.into_iter()
        .find(|row| {
            row.dwState == MIB_TCP_STATE_ESTAB as u32
                && row_ip(row.dwLocalAddr) == server.ip()
                && row_port(row.dwLocalPort) == server.port()
                && row_ip(row.dwRemoteAddr) == client.ip()
                && row_port(row.dwRemotePort) == client.port()
        })
        .map(|row| row.dwOwningPid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_TEMP: AtomicUsize = AtomicUsize::new(0);

    struct TempRoot(PathBuf);

    impl TempRoot {
        fn new(tag: &str) -> Self {
            let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "e-reader-tts-server-{}-{tag}-{id}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn test_server(child: Child, port: u16) -> Server {
        let job = create_job().unwrap();
        assert_ne!(
            unsafe { AssignProcessToJobObject(job, child.as_raw_handle()) },
            0
        );
        Server {
            pid: child.id(),
            child,
            job,
            port,
        }
    }

    fn fake_child(mode: &str, port: u16, mark: Option<&Path>) -> Child {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--ignored", "--nocapture", "fake_engine_child"])
            .env("TTS_FAKE_MODE", mode)
            .env("TTS_FAKE_PORT", port.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
        if let Some(mark) = mark {
            command.env("TTS_FAKE_MARK", mark);
        }
        command.spawn().unwrap()
    }

    fn process_alive(pid: u32) -> bool {
        const SYNCHRONIZE: u32 = 0x0010_0000;
        let handle =
            unsafe { windows_sys::Win32::System::Threading::OpenProcess(SYNCHRONIZE, 0, pid) };
        if handle.is_null() {
            return false;
        }
        let state = unsafe { WaitForSingleObject(handle, 0) };
        unsafe { CloseHandle(handle) };
        state == 258 // WAIT_TIMEOUT, process still running
    }

    #[test]
    #[ignore = "spawned by the server tests as a fake engine process"]
    fn fake_engine_child() {
        let Ok(mode) = std::env::var("TTS_FAKE_MODE") else {
            return;
        };
        let port: u16 = std::env::var("TTS_FAKE_PORT").unwrap().parse().unwrap();
        match mode.as_str() {
            "health" => {
                let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).unwrap();
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { continue };
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
                    let mut buffer = [0u8; 512];
                    let read = stream.read(&mut buffer).unwrap_or(0);
                    if buffer[..read].starts_with(b"GET /health ") {
                        let _ = stream.write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK",
                        );
                    } else {
                        let _ = stream.write_all(
                            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    }
                }
            }
            "mark" => {
                std::thread::sleep(Duration::from_millis(600));
                let mark = std::env::var("TTS_FAKE_MARK").unwrap();
                let _ = fs::write(mark, b"alive");
            }
            _ => std::thread::sleep(Duration::from_secs(60)),
        }
    }

    #[test]
    fn official_engine_hash_is_fixed() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("packaging")
            .join("tts")
            .join("pocket-tts.exe");
        assert_eq!(sha256_hex(&path).unwrap(), OFFICIAL_EXE_SHA256);
        assert_eq!(OFFICIAL_EXE_SHA256.len(), 64);
    }

    #[test]
    fn verified_exe_accepts_only_authentic_binary() {
        let official = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("packaging")
            .join("tts");
        assert_eq!(
            verified_exe(&official).unwrap(),
            fs::canonicalize(official.join("pocket-tts.exe")).unwrap()
        );
        let temp = TempRoot::new("exe");
        assert_eq!(verified_exe(temp.path()), Err(ENGINE));
        fs::write(temp.path().join("pocket-tts.exe"), b"not the engine").unwrap();
        assert_eq!(verified_exe(temp.path()), Err(ENGINE));
    }

    #[test]
    fn config_accepts_only_local_relative_paths() {
        let temp = TempRoot::new("config");
        let root = fs::canonicalize(temp.path()).unwrap();
        fs::create_dir_all(root.join("config")).unwrap();
        fs::create_dir_all(root.join("languages").join("english")).unwrap();
        fs::write(
            root.join("languages")
                .join("english")
                .join("model.safetensors"),
            b"model",
        )
        .unwrap();
        fs::write(
            root.join("languages")
                .join("english")
                .join("tokenizer.json"),
            b"{}",
        )
        .unwrap();
        let config = root.join("config").join("english.yaml");
        fs::write(
            &config,
            "weights_path: languages/english/model.safetensors\nlookup_table:\n  tokenizer_path: languages/english/tokenizer.json\n# weights_path: hf://example\n",
        )
        .unwrap();
        assert_eq!(checked_config(&root, "english"), Ok(config.clone()));
        assert_eq!(checked_config(&root, "german"), Err(ENGINE));
        assert_eq!(checked_config(&root, "../config/english"), Err(ENGINE));
        for bad in [
            "weights_path: hf://kyutai/model\n",
            "weights_path: https://example.test/model.safetensors\n",
            "weights_path: /absolute/model.safetensors\n",
            "weights_path: C:\\models\\model.safetensors\n",
            "weights_path: ../outside/model.safetensors\n",
            "weights_path: languages/english/model.safetensors\n",
            "tokenizer_path: languages/english/tokenizer.json\n",
            "weights_path: languages/english/missing.safetensors\n  tokenizer_path: languages/english/tokenizer.json\n",
            "weights_path: languages/english/model.safetensors\ntokenizer_path: languages/english/tokenizer.json\nweights_path: languages/english/model.safetensors\n",
        ] {
            fs::write(&config, bad).unwrap();
            assert_eq!(checked_config(&root, "english"), Err(ENGINE), "{bad}");
        }
        fs::write(
            &config,
            "weights_path: languages/english/model.safetensors\ntokenizer_path: languages/english/tokenizer.json\n",
        )
        .unwrap();
        assert_eq!(checked_config(&root, "english"), Ok(config));
    }

    #[test]
    fn local_relative_path_rejects_escapes() {
        assert!(local_relative_path("languages/german/model.safetensors"));
        for bad in [
            "",
            "~/model.bin",
            "/model.bin",
            "\\model.bin",
            "C:/model.bin",
            "C:\\model.bin",
            "../model.bin",
            "languages/../../model.bin",
            "hf://kyutai/model.bin",
        ] {
            assert!(!local_relative_path(bad), "{bad}");
        }
    }

    #[test]
    fn tcp_table_rows_decode_addresses_and_ports() {
        assert_eq!(row_ip(0x0100007f), IpAddr::V4(Ipv4Addr::LOCALHOST));
        for port in [1u16, 80, 54321, 65535] {
            assert_eq!(row_port(port.swap_bytes() as u32), port);
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert_eq!(listener_owner(port), Some(std::process::id()));
    }

    #[test]
    fn connection_owner_matches_actual_socket() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let server = listener.local_addr().unwrap();
        let client = TcpStream::connect(server).unwrap();
        let (_accepted, _) = listener.accept().unwrap();
        assert_eq!(
            connection_owner(server, client.local_addr().unwrap()),
            Some(std::process::id())
        );
    }

    #[test]
    fn probe_classifies_health_responses() {
        for (response, expected) in [
            (
                "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK",
                "ready",
            ),
            (
                "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                "bad",
            ),
        ] {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let port = listener.local_addr().unwrap().port();
            let handle = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buffer = [0u8; 512];
                let read = stream.read(&mut buffer).unwrap_or(0);
                assert!(buffer[..read].starts_with(b"GET /health "));
                let _ = stream.write_all(response.as_bytes());
            });
            let actual = match probe(port) {
                Probe::Ready => "ready",
                Probe::Bad => "bad",
                Probe::Unavailable => "unavailable",
            };
            handle.join().unwrap();
            assert_eq!(actual, expected);
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        assert!(matches!(probe(port), Probe::Unavailable));
    }

    #[test]
    fn retry_happens_only_once_on_port_conflict() {
        let mut calls = 0;
        let result = with_retry(|| {
            calls += 1;
            if calls == 1 {
                Err(PORT)
            } else {
                Ok(calls)
            }
        });
        assert_eq!(result, Ok(2));
        assert_eq!(calls, 2);

        let mut calls = 0;
        let result: Result<(), &'static str> = with_retry(|| {
            calls += 1;
            Err(PORT)
        });
        assert_eq!(result, Err(PORT));
        assert_eq!(calls, 2);

        let mut calls = 0;
        let result: Result<(), &'static str> = with_retry(|| {
            calls += 1;
            Err(ENGINE)
        });
        assert_eq!(result, Err(ENGINE));
        assert_eq!(calls, 1);

        let mut calls = 0;
        let result: Result<(), &'static str> = with_retry(|| {
            calls += 1;
            Err(TIMEOUT)
        });
        assert_eq!(result, Err(TIMEOUT));
        assert_eq!(calls, 1);
    }

    #[test]
    fn start_rejects_empty_root_before_spawning() {
        let temp = TempRoot::new("start");
        let voice = Voice {
            id: "english/alba".into(),
            language: "english".into(),
            name: "alba".into(),
            path: temp
                .path()
                .join("languages")
                .join("english")
                .join("embeddings")
                .join("alba.safetensors"),
        };
        let control = Control::default();
        assert_eq!(
            Server::start(temp.path(), &voice, &control).err(),
            Some(ENGINE)
        );
    }

    #[test]
    fn health_wait_and_connect_require_owned_process() {
        let port = free_port().unwrap();
        let mut server = test_server(fake_child("health", port, None), port);
        let control = Control::default();
        assert_eq!(server.wait_ready(&control, Duration::from_secs(15)), Ok(()));
        let stream = connect_owned(server.port, server.pid).unwrap();
        assert_eq!(stream.peer_addr().unwrap().port(), port);
        assert_eq!(
            connect_owned(server.port, server.pid.wrapping_add(1)).err(),
            Some(PORT)
        );
        let pid = server.pid;
        assert!(process_alive(pid));
        drop(server);
        assert!(!process_alive(pid));
    }

    #[test]
    fn health_wait_times_out_and_aborts() {
        let port = free_port().unwrap();
        let mut server = test_server(fake_child("sleep", port, None), port);
        let started = Instant::now();
        assert_eq!(
            server.wait_ready(&Control::default(), Duration::from_millis(150)),
            Err(TIMEOUT)
        );
        assert!(started.elapsed() < Duration::from_secs(3));
        drop(server);

        let port = free_port().unwrap();
        let mut server = test_server(fake_child("sleep", port, None), port);
        let control = Control::default();
        control.stopped.store(true, Ordering::Release);
        let started = Instant::now();
        assert_eq!(
            server.wait_ready(&control, Duration::from_secs(15)),
            Err(TIMEOUT)
        );
        assert!(started.elapsed() < Duration::from_millis(500));
        drop(server);
    }

    #[test]
    fn foreign_listener_on_port_is_reported_as_conflict() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut server = test_server(fake_child("sleep", port, None), port);
        assert_eq!(
            server.wait_ready(&Control::default(), Duration::from_secs(15)),
            Err(PORT)
        );
        drop(server);
        drop(listener);
    }

    #[test]
    fn drop_terminates_child_before_it_can_continue() {
        let temp = TempRoot::new("mark");
        let mark = temp.path().join("alive.txt");
        let port = free_port().unwrap();
        let server = test_server(fake_child("mark", port, Some(&mark)), port);
        let pid = server.pid;
        drop(server);
        assert!(!process_alive(pid));
        std::thread::sleep(Duration::from_millis(900));
        assert!(!mark.exists());
    }
}
