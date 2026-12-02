//! Client app state + keyboard input handling + server message application.

use std::collections::HashMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ruchat_shared::{ClientMessage, RoomInfo, ServerMessage, UserInfo};

pub fn room_key(id: &str) -> String {
    format!("room::{id}")
}

pub fn dm_key(user: &str) -> String {
    format!("dm::{}", user.to_lowercase())
}

fn now_hhmm() -> String {
    chrono::Local::now().format("%H:%M").to_string()
}

fn fmt_ts(ts: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(ts)
        .map(|d| d.with_timezone(&chrono::Local).format("%H:%M").to_string())
        .unwrap_or_else(|_| ts.chars().take(5).collect())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    None,
    Room { id: String, name: String },
    Dm { user: String },
}

impl Target {
    pub fn key(&self) -> Option<String> {
        match self {
            Target::None => None,
            Target::Room { id, .. } => Some(room_key(id)),
            Target::Dm { user } => Some(dm_key(user)),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Target::None => "no target".to_string(),
            Target::Room { name, .. } => format!("#{name}"),
            Target::Dm { user } => format!("@{user} (DM)"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Input,
    Rooms,
    Users,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    System,
    Chat,
    Own,
    Dm,
    DmOwn,
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub kind: Kind,
    pub sender: String,
    pub content: String,
    pub time: String,
}

impl Entry {
    fn system(content: impl Into<String>) -> Self {
        Self {
            kind: Kind::System,
            sender: "system".to_string(),
            content: content.into(),
            time: now_hhmm(),
        }
    }
}

pub struct App {
    pub username: String,
    pub server: String,
    pub user_id: String,
    pub connected: bool,
    pub rooms: Vec<RoomInfo>,
    pub users: Vec<UserInfo>,
    pub target: Target,
    history: HashMap<String, Vec<Entry>>,
    pub unread: HashMap<String, usize>,
    pub input: String,
    pub status: String,
    pub focus: Focus,
    pub room_sel: usize,
    pub user_sel: usize,
    /// Number of lines scrolled up from the bottom.
    pub scroll: usize,
    pub quit: bool,
}

impl App {
    pub fn new(
        server: String,
        user_id: String,
        username: String,
        rooms: Vec<RoomInfo>,
        users: Vec<UserInfo>,
    ) -> Self {
        Self {
            server,
            user_id,
            username,
            connected: true,
            rooms,
            users,
            target: Target::None,
            history: HashMap::new(),
            unread: HashMap::new(),
            input: String::new(),
            status: "Connected. Tab to switch panels, /help for commands.".to_string(),
            focus: Focus::Input,
            room_sel: 0,
            user_sel: 0,
            scroll: 0,
            quit: false,
        }
    }

    // ---------- state helpers ----------

    pub fn target_label(&self) -> String {
        self.target.label()
    }

    pub fn active_entries(&self) -> &[Entry] {
        match self.target.key().and_then(|k| self.history.get(&k)) {
            Some(entries) => entries,
            None => &[],
        }
    }

    pub fn set_target(&mut self, target: Target) {
        if let Some(key) = target.key() {
            self.history.entry(key.clone()).or_default();
            self.unread.remove(&key);
        }
        self.target = target;
        self.scroll = 0;
    }

    fn push_entry(&mut self, key: String, entry: Entry) {
        self.history.entry(key.clone()).or_default().push(entry);
        if self.target.key().as_deref() != Some(key.as_str()) {
            *self.unread.entry(key).or_insert(0) += 1;
        }
    }

    fn system_to_active(&mut self, text: impl Into<String>) {
        let entry = Entry::system(text);
        match self.target.key() {
            Some(key) => self.push_entry(key, entry),
            None => self.status = entry.content,
        }
    }

    fn clamp_selections(&mut self) {
        if self.room_sel >= self.rooms.len() {
            self.room_sel = self.rooms.len().saturating_sub(1);
        }
        if self.user_sel >= self.users.len() {
            self.user_sel = self.users.len().saturating_sub(1);
        }
    }

    fn cycle_focus(&mut self) {
        self.focus = match self.focus {
            Focus::Input => Focus::Rooms,
            Focus::Rooms => Focus::Users,
            Focus::Users => Focus::Input,
        };
    }

    // ---------- messages from the server ----------

    pub fn apply(&mut self, msg: ServerMessage) {
        match msg {
            ServerMessage::AuthOk { .. } => {}
            ServerMessage::AuthError { message } => {
                self.status = format!("Authentication failed: {message}");
                self.quit = true;
            }
            ServerMessage::Pong => {}
            ServerMessage::RoomList { rooms } => {
                self.rooms = rooms;
                self.clamp_selections();
            }
            ServerMessage::UserList { users } => {
                self.users = users;
                self.clamp_selections();
            }
            ServerMessage::RoomJoined {
                room_id,
                name,
                members,
            } => {
                self.set_target(Target::Room {
                    id: room_id,
                    name: name.clone(),
                });
                self.system_to_active(format!(
                    "you joined room '{name}' ({} member(s) online)",
                    members.len()
                ));
                self.status = format!("Joined room '{name}'");
            }
            ServerMessage::RoomLeft { room_id, name } => {
                let key = room_key(&room_id);
                self.push_entry(key, Entry::system(format!("you left room '{name}'")));
                if self.target.key().as_deref() == Some(room_key(&room_id).as_str()) {
                    self.target = Target::None;
                }
                self.status = format!("Left room '{name}'");
            }
            ServerMessage::Message {
                room_id,
                sender,
                content,
                timestamp,
                ..
            } => {
                let key = room_key(&room_id);
                let kind = if sender == self.username {
                    Kind::Own
                } else {
                    Kind::Chat
                };
                self.push_entry(
                    key,
                    Entry {
                        kind,
                        sender,
                        content,
                        time: fmt_ts(&timestamp),
                    },
                );
            }
            ServerMessage::DirectMessage {
                sender,
                to,
                content,
                timestamp,
            } => {
                let from_me = sender == self.username;
                let other = if from_me { to } else { sender };
                let entry = Entry {
                    kind: if from_me { Kind::DmOwn } else { Kind::Dm },
                    sender: if from_me {
                        "you".to_string()
                    } else {
                        other.clone()
                    },
                    content,
                    time: fmt_ts(&timestamp),
                };
                self.push_entry(dm_key(&other), entry);
            }
            ServerMessage::UserJoined { room_id, username } => {
                self.push_entry(
                    room_key(&room_id),
                    Entry::system(format!("{username} joined")),
                );
            }
            ServerMessage::UserLeft { room_id, username } => {
                self.push_entry(
                    room_key(&room_id),
                    Entry::system(format!("{username} left")),
                );
            }
            ServerMessage::Error { message } => {
                self.status = format!("! {message}");
                self.system_to_active(format!("error: {message}"));
            }
        }
    }

    // ---------- keyboard input ----------

    pub fn handle_key(&mut self, key: KeyEvent) -> Vec<ClientMessage> {
        let mut out = Vec::new();

        if key.modifiers.contains(KeyModifiers::CONTROL) {
            if matches!(key.code, KeyCode::Char('c') | KeyCode::Char('q')) {
                self.quit = true;
            }
            return out;
        }

        match key.code {
            KeyCode::Tab => {
                self.cycle_focus();
                return out;
            }
            KeyCode::PageUp => {
                self.scroll = self.scroll.saturating_add(10);
                return out;
            }
            KeyCode::PageDown => {
                self.scroll = self.scroll.saturating_sub(10);
                return out;
            }
            KeyCode::Home => {
                self.scroll = usize::MAX / 4;
                return out;
            }
            KeyCode::End => {
                self.scroll = 0;
                return out;
            }
            KeyCode::Esc => {
                self.input.clear();
                self.focus = Focus::Input;
                return out;
            }
            _ => {}
        }

        match self.focus {
            Focus::Rooms => match key.code {
                KeyCode::Up | KeyCode::Char('k') => {
                    self.room_sel = self.room_sel.saturating_sub(1);
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    if self.room_sel + 1 < self.rooms.len() {
                        self.room_sel += 1;
                    }
                }
                KeyCode::Enter => {
                    if let Some(room) = self.rooms.get(self.room_sel) {
                        out.push(ClientMessage::JoinRoom {
                            room: room.name.clone(),
                        });
                        self.status = format!("Joining '{}'...", room.name);
                    }
                }
                _ => {}
            },
            Focus::Users => match key.code {
                KeyCode::Up | KeyCode::Char('k') => {
                    self.user_sel = self.user_sel.saturating_sub(1);
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    if self.user_sel + 1 < self.users.len() {
                        self.user_sel += 1;
                    }
                }
                KeyCode::Enter => {
                    if let Some(name) = self
                        .users
                        .get(self.user_sel)
                        .map(|u| u.username.clone())
                    {
                        if name.eq_ignore_ascii_case(&self.username) {
                            self.status = "That's you".to_string();
                        } else {
                            self.set_target(Target::Dm { user: name.clone() });
                            self.focus = Focus::Input;
                            self.status = format!("DM with {name}");
                        }
                    }
                }
                _ => {}
            },
            Focus::Input => match key.code {
                KeyCode::Up => self.scroll = self.scroll.saturating_add(1),
                KeyCode::Down => self.scroll = self.scroll.saturating_sub(1),
                KeyCode::Enter => {
                    out = self.submit();
                }
                KeyCode::Backspace => {
                    self.input.pop();
                }
                KeyCode::Char(c) => {
                    if !c.is_control() {
                        self.input.push(c);
                    }
                }
                _ => {}
            },
        }

        out
    }

    // ---------- send / commands ----------

    fn submit(&mut self) -> Vec<ClientMessage> {
        let text = self.input.trim().to_string();
        self.input.clear();
        self.scroll = 0;
        let mut out = Vec::new();

        if text.is_empty() {
            return out;
        }

        if let Some(rest) = text.strip_prefix('/') {
            let (cmd, arg) = match rest.split_once(char::is_whitespace) {
                Some((c, a)) => (c.to_lowercase(), a.trim().to_string()),
                None => (rest.to_lowercase(), String::new()),
            };
            match cmd.as_str() {
                "help" | "?" => {
                    self.system_to_active(
                        "commands: /create <name> · /join <name> · /leave · /rooms · /who · \
                         /dm <user> · /msg <user> <text> · /back · /clear · /quit",
                    );
                }
                "create" | "new" => {
                    if arg.is_empty() {
                        self.status = "usage: /create <room name>".to_string();
                    } else {
                        out.push(ClientMessage::CreateRoom { name: arg });
                    }
                }
                "join" | "j" => {
                    if arg.is_empty() {
                        self.status = "usage: /join <room name>".to_string();
                    } else {
                        out.push(ClientMessage::JoinRoom { room: arg });
                    }
                }
                "leave" | "part" => {
                    out.push(ClientMessage::LeaveRoom);
                }
                "rooms" | "list" => {
                    out.push(ClientMessage::ListRooms);
                }
                "who" | "users" => {
                    out.push(ClientMessage::ListUsers);
                }
                "dm" => {
                    if arg.is_empty() {
                        self.status = "usage: /dm <user>".to_string();
                    } else {
                        self.set_target(Target::Dm { user: arg });
                        self.status = "DM mode".to_string();
                    }
                }
                "msg" => {
                    let (to, body) = match arg.split_once(char::is_whitespace) {
                        Some((a, b)) => (a.trim().to_string(), b.trim().to_string()),
                        None => (arg.clone(), String::new()),
                    };
                    if to.is_empty() {
                        self.status = "usage: /msg <user> <text>".to_string();
                    } else if body.is_empty() {
                        self.set_target(Target::Dm { user: to });
                    } else {
                        self.set_target(Target::Dm { user: to.clone() });
                        out.push(ClientMessage::DirectMessage {
                            to,
                            content: body,
                        });
                    }
                }
                "back" => {
                    self.set_target(Target::None);
                    self.status =
                        "Back to the main view. /join <name> to enter a room.".to_string();
                }
                "clear" | "cls" => {
                    if let Some(key) = self.target.key() {
                        if let Some(entries) = self.history.get_mut(&key) {
                            entries.clear();
                        }
                    }
                    self.status = "History cleared".to_string();
                }
                "quit" | "exit" | "q" => {
                    self.quit = true;
                }
                "config" => {
                    let short_id: String = self.user_id.chars().take(8).collect();
                    self.system_to_active(format!(
                        "server: {} · user: {} (id {short_id})",
                        self.server, self.username
                    ));
                }
                other => {
                    self.status = format!("Unknown command: /{other} (try /help)");
                }
            }
            return out;
        }

        match &self.target {
            Target::None => {
                self.status =
                    "No target. Tab → pick a room/user → Enter, or /join <name>.".to_string();
            }
            Target::Room { id, .. } => {
                let _ = id;
                out.push(ClientMessage::SendMessage { content: text });
            }
            Target::Dm { user } => {
                out.push(ClientMessage::DirectMessage {
                    to: user.clone(),
                    content: text,
                });
            }
        }
        out
    }
}
