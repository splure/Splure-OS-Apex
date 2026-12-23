use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

enum Msg {
    Page(String),
    Shutdown,
}

pub struct Rpc {
    tx: Option<Sender<Msg>>,
    worker: Option<JoinHandle<()>>,
}

struct Config {
    client_id: String,
    website: String,
    github: String,
    version: String,
}

impl Rpc {
    pub fn start(version: &str) -> Self {
        let cfg: Value = serde_json::from_str(
            include_str!("../data/config.json").trim_start_matches('\u{feff}'),
        )
        .unwrap_or(Value::Null);
        let s = |k: &str| {
            cfg.get(k)
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string()
        };
        let enabled = cfg
            .get("discordRpc")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let conf = Config {
            client_id: s("discordClientId"),
            website: s("website"),
            github: s("github"),
            version: version.to_string(),
        };
        if !enabled || conf.client_id.is_empty() || !cfg!(windows) {
            return Self {
                tx: None,
                worker: None,
            };
        }
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("discord-rpc".into())
            .spawn(move || run(conf, rx))
            .ok();
        Self {
            tx: Some(tx),
            worker,
        }
    }

    pub fn set_page(&self, details: &str) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Msg::Page(details.to_string()));
        }
    }
}

impl Drop for Rpc {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(Msg::Shutdown);
        }
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

const MIN_GAP: Duration = Duration::from_secs(4);
const RETRY: Duration = Duration::from_secs(15);

fn run(cfg: Config, rx: Receiver<Msg>) {
    let start = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut want = String::from("Starting up");
    let mut sent: Option<String> = None;
    let mut pipe: Option<Pipe> = None;
    let mut next_connect = Instant::now();
    let mut last_send: Option<Instant> = None;
    let mut nonce = 0u64;

    loop {
        let mut quit = false;
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(Msg::Page(p)) => want = p,
            Ok(Msg::Shutdown) | Err(RecvTimeoutError::Disconnected) => quit = true,
            Err(RecvTimeoutError::Timeout) => {}
        }
        while let Ok(m) = rx.try_recv() {
            match m {
                Msg::Page(p) => want = p,
                Msg::Shutdown => quit = true,
            }
        }
        if quit {
            if let Some(p) = pipe.as_mut() {
                nonce += 1;
                let _ = p.request(1, &set_activity(Value::Null, nonce));
                let _ = p.write_frame(2, "{}");
            }
            return;
        }

        if pipe.is_none() && Instant::now() >= next_connect {
            pipe = Pipe::connect(&cfg.client_id);
            sent = None;
            if pipe.is_none() {
                next_connect = Instant::now() + RETRY;
            }
        }

        let Some(p) = pipe.as_mut() else { continue };
        if sent.as_deref() == Some(want.as_str()) {
            continue;
        }
        if last_send.is_some_and(|t| t.elapsed() < MIN_GAP) {
            continue;
        }

        let mut buttons = vec![];
        if !cfg.website.is_empty() {
            buttons.push(json!({ "label": "Get Splure OS", "url": cfg.website }));
        }
        if !cfg.github.is_empty() {
            buttons.push(json!({ "label": "Source Code", "url": cfg.github }));
        }
        let mut activity = json!({
            "details": want,
            "timestamps": { "start": start },
            "assets": { "large_image": "splure", "large_text": format!("Splure OS Apex {}", cfg.version) },
        });
        if !buttons.is_empty() {
            activity["buttons"] = Value::Array(buttons);
        }

        nonce += 1;
        last_send = Some(Instant::now());
        match p.request(1, &set_activity(activity, nonce)) {
            Ok(()) => sent = Some(want.clone()),
            Err(_) => {
                pipe = None;
                next_connect = Instant::now() + Duration::from_secs(3);
            }
        }
    }
}

fn set_activity(activity: Value, nonce: u64) -> String {
    json!({
        "cmd": "SET_ACTIVITY",
        "args": { "pid": std::process::id(), "activity": activity },
        "nonce": format!("splure-{}-{}", std::process::id(), nonce),
    })
    .to_string()
}

struct Pipe {
    f: std::fs::File,
}

impl Pipe {
    fn connect(client_id: &str) -> Option<Self> {
        for i in 0..10 {
            let path = format!(r"\\.\pipe\discord-ipc-{i}");
            if let Ok(f) = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)
            {
                let mut p = Pipe { f };
                if p.request(0, &json!({ "v": 1, "client_id": client_id }).to_string())
                    .is_ok()
                {
                    return Some(p);
                }
            }
        }
        None
    }

    fn write_frame(&mut self, op: u32, body: &str) -> std::io::Result<()> {
        use std::io::Write;
        let mut buf = Vec::with_capacity(8 + body.len());
        buf.extend_from_slice(&op.to_le_bytes());
        buf.extend_from_slice(&(body.len() as u32).to_le_bytes());
        buf.extend_from_slice(body.as_bytes());
        self.f.write_all(&buf)?;
        self.f.flush()
    }

    fn request(&mut self, op: u32, body: &str) -> std::io::Result<()> {
        use std::io::{Error, ErrorKind, Read};
        self.write_frame(op, body)?;
        let mut h = [0u8; 8];
        self.f.read_exact(&mut h)?;
        let rop = u32::from_le_bytes([h[0], h[1], h[2], h[3]]);
        let len = u32::from_le_bytes([h[4], h[5], h[6], h[7]]) as usize;
        if len > 1 << 20 {
            return Err(Error::new(ErrorKind::InvalidData, "bad frame"));
        }
        let mut body = vec![0u8; len];
        self.f.read_exact(&mut body)?;
        if rop == 2 {
            return Err(Error::new(
                ErrorKind::ConnectionAborted,
                "discord closed the connection",
            ));
        }
        Ok(())
    }
}
