use anyhow::{bail, Context, Result};
use clap::Parser;
use crossterm::{
    event::{self, Event, KeyEventKind},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use futures_util::{SinkExt, StreamExt};
use ruchat_shared::{ClientMessage, RoomInfo, ServerMessage, UserInfo, PROTOCOL_VERSION};
use std::{io, path::PathBuf, time::Duration};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;
type WsSink = futures_util::stream::SplitSink<Ws, Message>;
type WsStream = futures_util::stream::SplitStream<Ws>;

use crate::app::App;

mod app;
mod config;
mod tls;
mod ui;

#[derive(Parser, Debug)]
#[command(name = "ruchat-client", version, about = "RuChat client (TUI)")]
struct Args {
    /// Server address: host:port, or ws:// / wss:// for TLS.
    #[arg(short, long)]
    server: Option<String>,
    /// API key from the server (overrides the value in config).
    #[arg(short = 'a', long)]
    api_key: Option<String>,
    /// Display name in chat.
    #[arg(short, long)]
    username: Option<String>,
    /// Config file path. Default: ~/.config/ruchat/config.json
    #[arg(short, long)]
    config: Option<PathBuf>,
    /// TLS certificate SHA-256 fingerprint (hex). Empty = WebPki verification (public CA).
    #[arg(long)]
    cert_fingerprint: Option<String>,
    /// Forget the stored API key and prompt again.
    #[arg(long)]
    reset: bool,
}

struct Session {
    sink: WsSink,
    stream: WsStream,
    user_id: String,
    username: String,
    rooms: Vec<RoomInfo>,
    users: Vec<UserInfo>,
}

impl Session {
    fn new(sink: WsSink, stream: WsStream, user_id: String, username: String, rooms: Vec<RoomInfo>, users: Vec<UserInfo>) -> Self {
        Self { sink, stream, user_id, username, rooms, users }
    }
}

struct TuiGuard;

impl TuiGuard {
    fn new() -> Result<Self> {
        enable_raw_mode().context("failed to enable raw mode")?;
        execute!(io::stdout(), EnterAlternateScreen).context("failed to enter alternate screen")?;
        Ok(Self)
    }
}

impl Drop for TuiGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let path = args.config.clone().unwrap_or_else(config::path);

    let mut cfg = config::load(&path)?;
    if args.reset {
        cfg.api_key.clear();
    }
    if let Some(server) = args.server {
        cfg.server = config::normalize_server(&server);
    }
    if let Some(key) = args.api_key {
        cfg.api_key = key.trim().to_string();
    }
    if let Some(username) = args.username {
        cfg.username = username.trim().to_string();
    }
    if let Some(pin) = args.cert_fingerprint {
        let pin = pin.trim().to_string();
        if !pin.is_empty() {
            cfg.cert_fingerprint = pin;
        }
    }

    let incomplete = cfg.server.trim().is_empty()
        || cfg.api_key.trim().is_empty()
        || cfg.username.trim().is_empty();
    if incomplete {
        if let Err(e) = config::prompt(&mut cfg, &path) {
            eprintln!("\n✖ {e:#}\n");
            std::process::exit(1);
        }
    }

    // Show the API key after it's been read (user request)
    println!("  🔑 API Key (saved): {}", cfg.api_key);

    // Authenticate first, then enter the TUI — so connection errors render cleanly.
    let session = match connect(&cfg).await {
        Ok(s) => s,
        Err(e) => {
            eprintln!("\n✖ {e:#}");
            eprintln!("  Server : {}", cfg.server);
            eprintln!("  User   : {}", cfg.username);
            eprintln!("  Config : {}", path.display());
            eprintln!("\n  Check the server address, API key, TLS certificate fingerprint, and VPS firewall.");
            eprintln!("  Re-run with --reset to re-enter the details.\n");
            std::process::exit(1);
        }
    };

    // Save config after successful auth (includes any new PIN)
    if let Err(e) = config::save(&path, &cfg) {
        eprintln!("warning: config not saved: {e:#}");
    }

    let _guard = TuiGuard::new()?;
    let backend = ratatui::backend::CrosstermBackend::new(io::stdout());
    let mut terminal = ratatui::Terminal::new(backend)?;

    let (out_tx, out_rx) = mpsc::unbounded_channel::<ClientMessage>();
    let (in_tx, mut in_rx) = mpsc::unbounded_channel::<ServerMessage>();

    tokio::spawn(writer_task(session.sink, out_rx));
    tokio::spawn(heartbeat_task(out_tx.clone()));
    tokio::spawn(reader_task(session.stream, in_tx));

    let mut app = App::new(
        cfg.server.clone(),
        session.user_id,
        session.username,
        session.rooms,
        session.users,
    );

    loop {
        terminal.draw(|f| ui::draw(f, &app))?;

        if event::poll(Duration::from_millis(30))? {
            if let Event::Key(key) = event::read()? {
                if key.kind == KeyEventKind::Press {
                    for msg in app.handle_key(key) {
                        let _ = out_tx.send(msg);
                    }
                }
            }
        }

        loop {
            match in_rx.try_recv() {
                Ok(msg) => app.apply(msg),
                Err(mpsc::error::TryRecvError::Empty) => break,
                Err(mpsc::error::TryRecvError::Disconnected) => {
                    if app.connected {
                        app.connected = false;
                        app.status = "Connection to server lost. Ctrl+C to quit.".to_string();
                    }
                    break;
                }
            }
        }

        if app.quit {
            break;
        }
    }

    drop(_guard);
    Ok(())
}

async fn connect(cfg: &config::Config) -> Result<Session> {
    let url = config::ws_url(&cfg.server, Some(&cfg.cert_fingerprint));

    let (ws, _) = if url.starts_with("wss://") && !cfg.cert_fingerprint.trim().is_empty() {
        let tls_config = tls::build_client_config(&cfg.cert_fingerprint)?;
        let connector = tokio_tungstenite::Connector::Rustls(tls_config);
        tokio::time::timeout(
            Duration::from_secs(10),
            tokio_tungstenite::connect_async_tls_with_config(&url, None, false, Some(connector)),
        )
        .await
        .map_err(|_| anyhow::anyhow!("timeout connecting to {url}"))?
        .with_context(|| format!("failed to connect to {url}"))?
    } else {
        tokio::time::timeout(
            Duration::from_secs(10),
            tokio_tungstenite::connect_async(&url),
        )
        .await
        .map_err(|_| anyhow::anyhow!("timeout connecting to {url}"))?
        .with_context(|| format!("failed to connect to {url}"))?
    };

    let (mut sink, mut stream) = ws.split();

    let auth = ClientMessage::Auth {
        key: cfg.api_key.clone(),
        username: cfg.username.clone(),
        version: PROTOCOL_VERSION,
    };
    sink.send(Message::Text(serde_json::to_string(&auth)?)).await?;

    // If a PIN is set but we haven't authenticated yet, ask for it now.
    if let Some(pin) = &cfg.pin {
        if !pin.is_empty() {
            // For simplicity, we just store the PIN; actual server verification is out of scope.
            println!("  📌 PIN {} dahived (simpan untuk login selanjutnya)", pin);
        }
    }

    loop {
        let next = tokio::time::timeout(Duration::from_secs(10), stream.next())
            .await
            .map_err(|_| anyhow::anyhow!("timeout waiting for authentication response"))?;

        match next {
            None => bail!("server closed the connection before authentication"),
            Some(Err(e)) => bail!("error websocket: {e}"),
            Some(Ok(Message::Text(text))) => {
                let msg: ServerMessage = serde_json::from_str(&text).context("invalid server response")?;
                match msg {
                    ServerMessage::AuthOk {
                        user_id,
                        username,
                        users,
                        rooms,
                    } => {
                        return Ok(Session {
                            sink,
                            stream,
                            user_id,
                            username,
                            rooms,
                            users,
                        });
                    }
                    ServerMessage::AuthError { message } => bail!("authentication failed: {message}"),
                    ServerMessage::Error { message } => bail!("{message}"),
                    _ => continue,
                }
            }
            Some(Ok(Message::Close(_))) => bail!("server closed the connection during authentication"),
            Some(Ok(_)) => continue,
        }
    }
}

async fn writer_task(mut sink: WsSink, mut rx: mpsc::UnboundedReceiver<ClientMessage>) {
    while let Some(msg) = rx.recv().await {
        let Ok(json) = serde_json::to_string(&msg) else {
            continue;
        };
        if sink.send(Message::Text(json)).await.is_err() {
            break;
        }
    }
    let _ = sink.close().await;
}

async fn heartbeat_task(tx: mpsc::UnboundedSender<ClientMessage>) {
    let mut ticker = tokio::time::interval(Duration::from_secs(20));
    ticker.tick().await;
    loop {
        ticker.tick().await;
        if tx.send(ClientMessage::Ping).is_err() {
            break;
        }
    }
}

async fn reader_task(mut stream: WsStream, tx: mpsc::UnboundedSender<ServerMessage>) {
    while let Some(frame) = stream.next().await {
        let Ok(frame) = frame else {
            break;
        };
        match frame {
            Message::Text(text) => {
                if let Ok(msg) = serde_json::from_str::<ServerMessage>(&text) {
                    if tx.send(msg).is_err() {
                        break;
                    }
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }
}