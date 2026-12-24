//! The window's end of the AI connection: listens on the private local pipe
//! ([`simplesim_mcp::pipe`]) and answers each connected program through a
//! [`LiveSession`] on the window's thread.
//!
//! Threads: one accepts connections; one per connection reads a line, hands it to the
//! window's thread over a channel (and asks for a repaint), waits for the answer and writes
//! it back. [`SimpleSimApp::agent_pump`], called once per frame, answers the lines. A
//! picture is waited for on the connection thread, never on the window's thread. If the
//! window does not answer in time, the connection thread replies "SimpleSim is busy" and
//! goes on. A program that disconnects mid-call loses its reply; nothing waits for it.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, SystemTime};

use simplesim_core::run::RunResults;
use simplesim_core::{Assistant, FineModelId, Project, StudyId};
use simplesim_mcp::live::{
    self, FineResultsRef, LiveHost, LiveReply, LiveSession, Measured, PictureReply,
};
use simplesim_mcp::pipe::{self, Listener, Stream};

use crate::app::SimpleSimApp;
use crate::document::Document;
use crate::fine::FineState;
use crate::results::ResultsStore;

/// How long a connection waits for the window to answer a line.
pub const UI_TIMEOUT: Duration = Duration::from_secs(30);

/// How long a connection waits for a picture of the 3D view.
pub const PICTURE_TIMEOUT: Duration = super::picture::CAPTURE_TIMEOUT;

/// A picture request waiting for the next frame: send the PNG (or why there is none).
pub type PictureRequest = Sender<Result<Vec<u8>, String>>;

/// Something a connection thread tells the window.
#[derive(Debug)]
pub(crate) enum Event {
    /// A program connected.
    Connected(u64),
    /// A line to answer; send the answer (or `None`) on `reply`.
    Line {
        client: u64,
        line: String,
        reply: Sender<Option<LiveReply>>,
    },
    /// What a line waited for is measured; send the answer on `reply`.
    Measured {
        client: u64,
        measured: Box<Measured>,
        reply: Sender<Option<LiveReply>>,
    },
    /// The program disconnected.
    Disconnected(u64),
}

/// A listening server: its events and the session of each connected program.
#[derive(Debug)]
pub struct Listening {
    events: Receiver<Event>,
    sessions: HashMap<u64, (LiveSession, SystemTime)>,
    /// Where it listens (socket file or pipe path), for messages.
    pub location: String,
}

/// The state of the window's AI connection.
#[derive(Debug, Default)]
pub enum Connection {
    /// Not started (tests, screenshots).
    #[default]
    Off,
    /// Listening on the pipe.
    Listening(Listening),
    /// Another SimpleSim window owns the pipe.
    OtherWindow,
    /// The pipe could not be opened (plain-English reason).
    Failed(String),
}

/// Starts listening on pipe `name`. `ctx` (none in tests) is asked to repaint when a line
/// arrives; `ui_timeout` is how long a connection waits for the window.
pub(crate) fn start(
    name: &str,
    ctx: Option<egui::Context>,
    ui_timeout: Duration,
    picture_timeout: Duration,
) -> Connection {
    let mut listener = match Listener::bind(name) {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => return Connection::OtherWindow,
        Err(e) => return Connection::Failed(format!("The AI connection could not start: {e}")),
    };
    let location = pipe::location(name).unwrap_or_else(|_| name.to_string());
    let (tx, events) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("simplesim-ai-accept".into())
        .spawn(move || {
            let mut next_id = 0u64;
            loop {
                let Ok(stream) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                };
                next_id += 1;
                let (tx, ctx, id) = (tx.clone(), ctx.clone(), next_id);
                let _ = std::thread::Builder::new()
                    .name(format!("simplesim-ai-{id}"))
                    .spawn(move || {
                        serve(id, stream, &tx, ctx.as_ref(), (ui_timeout, picture_timeout));
                    });
            }
        });
    if let Err(e) = spawned {
        return Connection::Failed(format!("The AI connection could not start: {e}"));
    }
    Connection::Listening(Listening {
        events,
        sessions: HashMap::new(),
        location,
    })
}

fn repaint(ctx: Option<&egui::Context>) {
    if let Some(ctx) = ctx {
        ctx.request_repaint();
    }
}

/// One connection: line in, answer out, until the program disconnects or the window is
/// gone.
fn serve(
    id: u64,
    stream: Stream,
    tx: &Sender<Event>,
    ctx: Option<&egui::Context>,
    (ui_timeout, picture_timeout): (Duration, Duration),
) {
    let Ok(read_half) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(read_half);
    let mut writer = stream;
    if tx.send(Event::Connected(id)).is_err() {
        return;
    }
    repaint(ctx);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let reply = match String::from_utf8(buf.clone()) {
            Err(_) => Some(live::not_text_reply()),
            Ok(line) => {
                let (reply_tx, reply_rx) = mpsc::channel();
                let event = Event::Line {
                    client: id,
                    line: line.clone(),
                    reply: reply_tx,
                };
                if tx.send(event).is_err() {
                    break;
                }
                repaint(ctx);
                let mut answer = reply_rx.recv_timeout(ui_timeout);
                // Measuring waits for the CAD reader, so it happens here, not in the window.
                if let Ok(Some(LiveReply::Measure(job))) = answer {
                    let (reply_tx, reply_rx) = mpsc::channel();
                    let event = Event::Measured {
                        client: id,
                        measured: Box::new(job.run()),
                        reply: reply_tx,
                    };
                    if tx.send(event).is_err() {
                        break;
                    }
                    repaint(ctx);
                    answer = reply_rx.recv_timeout(ui_timeout);
                }
                match answer {
                    Ok(None) => None,
                    Ok(Some(LiveReply::Now(reply))) => Some(reply),
                    Ok(Some(LiveReply::WaitPicture {
                        picture,
                        id,
                        description,
                    })) => {
                        let png = picture
                            .recv_timeout(picture_timeout)
                            .unwrap_or_else(|_| Err(super::picture::NO_ANSWER.into()));
                        Some(LiveSession::picture_reply(&id, png, &description))
                    }
                    // Measured once; the second answer is never another wait.
                    Ok(Some(LiveReply::Measure(_))) => live::busy_reply(&line),
                    Err(RecvTimeoutError::Timeout) => live::busy_reply(&line),
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        };
        if let Some(reply) = reply
            && writeln!(writer, "{reply}")
                .and_then(|()| writer.flush())
                .is_err()
        {
            break;
        }
    }
    let _ = tx.send(Event::Disconnected(id));
    repaint(ctx);
}

/// [`LiveHost`] over the window: the open project, the assistant, the latest results.
struct AppHost<'a> {
    doc: &'a Document,
    store: &'a ResultsStore,
    fine: &'a FineState,
    assistant: &'a mut Assistant,
    pictures: &'a mut Vec<PictureRequest>,
    /// What the view shows now (see [`SimpleSimApp::view_description`]).
    view_text: String,
}

impl LiveHost for AppHost<'_> {
    fn project(&self) -> &Project {
        self.doc.project()
    }

    fn can_undo_redo(&self) -> (bool, bool) {
        (self.doc.can_undo(), self.doc.can_redo())
    }

    fn assistant(&mut self) -> &mut Assistant {
        self.assistant
    }

    fn results(&self, study: StudyId) -> Option<(&RunResults, bool)> {
        let run = self.store.get(study)?;
        Some((
            &*run.results,
            self.store.is_fresh(self.doc.project(), study),
        ))
    }

    fn active_study(&self) -> Option<StudyId> {
        self.doc.active_study().map(|s| s.id)
    }

    fn file_name(&self) -> Option<String> {
        self.doc.file_name()
    }

    fn view_description(&self) -> String {
        self.view_text.clone()
    }

    fn last_run_time(&self, study: StudyId) -> Option<Duration> {
        self.store.last_took(study)
    }

    fn fine_results(&self, id: FineModelId) -> Option<FineResultsRef<'_>> {
        // Current or not: the tools check that against the project.
        let stored = self.fine.results(id)?;
        Some(FineResultsRef {
            model: id,
            results: &stored.results,
            outcome: &stored.outcome,
            full_run: stored.full_run,
            full_inputs_hash: &stored.full_inputs_hash,
        })
    }

    fn view_picture(&mut self) -> PictureReply {
        // Answered by the window when its screenshot has arrived (see
        // `SimpleSimApp::pictures_frame`); the connection thread waits for it.
        let (tx, rx) = mpsc::channel();
        self.pictures.push(tx);
        PictureReply::Later(rx)
    }
}

#[cfg(test)]
impl SimpleSimApp {
    /// Tests: the window's answer to one line from an AI program, without the pipe.
    pub(crate) fn live_reply(&mut self, line: &str) -> String {
        let mut host = AppHost {
            doc: &self.doc,
            store: &self.store,
            fine: &self.fine,
            assistant: &mut self.agent.assistant,
            pictures: &mut self.agent.picture_requests,
            view_text: String::new(),
        };
        let mut session = LiveSession::new();
        let mut answer = session.handle_line(&mut host, line);
        if let Some(LiveReply::Measure(job)) = answer {
            answer = session.finish_measure(&mut host, job.run());
        }
        match answer {
            Some(LiveReply::Now(reply)) => reply,
            _ => String::new(),
        }
    }
}

impl SimpleSimApp {
    /// Starts the AI connection on the default pipe (the window does this at start).
    pub fn start_agent_server(&mut self, ctx: Option<egui::Context>) {
        self.start_agent_server_on(&pipe::default_name(), ctx, UI_TIMEOUT);
    }

    /// Starts the AI connection on pipe `name` (tests use a unique name).
    pub fn start_agent_server_on(
        &mut self,
        name: &str,
        ctx: Option<egui::Context>,
        ui_timeout: Duration,
    ) {
        self.start_agent_server_with(name, ctx, ui_timeout, PICTURE_TIMEOUT);
    }

    /// Like [`Self::start_agent_server_on`] with the wait for a picture too (tests make it
    /// short).
    pub fn start_agent_server_with(
        &mut self,
        name: &str,
        ctx: Option<egui::Context>,
        ui_timeout: Duration,
        picture_timeout: Duration,
    ) {
        self.agent.picture_timeout = picture_timeout;
        self.agent.connection = start(name, ctx, ui_timeout, picture_timeout);
    }

    /// Once per frame: answers the lines the connected programs sent, keeps the list of
    /// connected programs and answers picture requests. When a line changed the
    /// suggestions or questions, asks `ctx` for another frame so the badge and toast show
    /// at once.
    pub fn agent_pump(&mut self, ctx: Option<&egui::Context>) {
        let Connection::Listening(server) = &mut self.agent.connection else {
            return;
        };
        let events: Vec<Event> = server.events.try_iter().collect();
        if events.is_empty() {
            self.pictures_frame(ctx);
            return;
        }
        let view_text = self.view_description();
        let generation = self.agent.assistant.generation();
        for event in events {
            match event {
                Event::Connected(id) => {
                    if let Connection::Listening(s) = &mut self.agent.connection {
                        s.sessions
                            .insert(id, (LiveSession::new(), SystemTime::now()));
                    }
                }
                Event::Disconnected(id) => {
                    if let Connection::Listening(s) = &mut self.agent.connection {
                        s.sessions.remove(&id);
                    }
                }
                Event::Line {
                    client,
                    line,
                    reply,
                } => self.answer_for(client, &view_text, reply, |session, host| {
                    session.handle_line(host, &line)
                }),
                Event::Measured {
                    client,
                    measured,
                    reply,
                } => self.answer_for(client, &view_text, reply, |session, host| {
                    session.finish_measure(host, *measured)
                }),
            }
        }
        self.refresh_clients();
        self.pictures_frame(ctx);
        if self.agent.assistant.generation() != generation
            && let Some(ctx) = ctx
        {
            ctx.request_repaint();
        }
    }

    /// Lets the session of `client` answer on the window's thread and sends the answer.
    fn answer_for(
        &mut self,
        client: u64,
        view_text: &str,
        reply: Sender<Option<LiveReply>>,
        answer: impl FnOnce(&mut LiveSession, &mut dyn LiveHost) -> Option<LiveReply>,
    ) {
        let taken = match &mut self.agent.connection {
            Connection::Listening(s) => s.sessions.remove(&client),
            _ => None,
        };
        let (mut session, since) = taken.unwrap_or_else(|| (LiveSession::new(), SystemTime::now()));
        let answer = {
            let mut host = AppHost {
                doc: &self.doc,
                store: &self.store,
                fine: &self.fine,
                assistant: &mut self.agent.assistant,
                pictures: &mut self.agent.picture_requests,
                view_text: view_text.to_string(),
            };
            answer(&mut session, &mut host)
        };
        // The program may have gone: then nobody wants the answer.
        let _ = reply.send(answer);
        if let Connection::Listening(s) = &mut self.agent.connection {
            s.sessions.insert(client, (session, since));
        }
    }

    /// Rebuilds [`crate::agent::AgentState::clients`] from the connected sessions.
    fn refresh_clients(&mut self) {
        let Connection::Listening(s) = &self.agent.connection else {
            self.agent.clients.clear();
            return;
        };
        let mut ids: Vec<&u64> = s.sessions.keys().collect();
        ids.sort();
        self.agent.clients = ids
            .into_iter()
            .filter_map(|id| s.sessions.get(id))
            .map(|(session, since)| crate::agent::ClientInfo {
                name: session.client_name().unwrap_or("AI program").to_string(),
                connected_at: *since,
            })
            .collect();
    }
}
