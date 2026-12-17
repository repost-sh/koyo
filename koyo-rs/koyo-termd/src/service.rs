//! The daemon as `koyo.term.v1.TerminalService`, made for each connection with the listener it
//! came on: a `Watch` makes a session of the caller that listener names (`koyo_rpc::Caller`);
//! every other call acts in the session it names, when it's that caller's; every `Attach` shows
//! a terminal in a view of its own, on a lane of its own. A call is carried out on a thread where it may block, and answered through
//! the reply its request holds (`request::Reply`).

mod calls;

use std::sync::Arc;

use koyo_proto::term::v1 as pb;
use koyo_proto::term::v1::terminal_service_server::TerminalServiceServer;
use koyo_rpc::{Caller, Origin};
use koyo_term_control::client::{MAX_MESSAGE, SESSION_HEADER};
use koyo_term_control::convert::{attach_mode, refusal};
use koyo_term_control::{
    AttachOptions, DAEMON_VERSION, ErrorCode, Handle, Hello, ProtocolError, Size, Welcome,
};
use tokio::sync::oneshot;
use tonic::{Request, Status, Streaming};

use crate::connection::{Client, Events, unanswered};
use crate::contained::{Held, TermReach};
use crate::outbound::{self, Lane, LaneStream};
use crate::request::{Reply, RequestBody};
use crate::server::Daemon;

/// The service over `daemon`, for a connection that came on the listener `origin` names.
pub struct Service {
    daemon: Arc<Daemon>,
    origin: Origin,
}

/// The service as the server adds it for a connection that came on the listener `origin`
/// names, its messages bounded.
pub fn service(daemon: Arc<Daemon>, origin: Origin) -> TerminalServiceServer<Service> {
    TerminalServiceServer::new(Service { daemon, origin })
        .max_decoding_message_size(MAX_MESSAGE)
        .max_encoding_message_size(MAX_MESSAGE)
}

impl Service {
    /// The session `request` names, when it's its caller's.
    fn client<T>(&self, request: &Request<T>) -> Result<Arc<Client>, Status> {
        let caller = Caller::of(&self.origin, request.metadata())?;
        let id = request
            .metadata()
            .get(SESSION_HEADER)
            .and_then(|named| named.to_str().ok())
            .and_then(|named| u32::from_str_radix(named, 16).ok())
            .ok_or_else(|| {
                Status::failed_precondition(format!(
                    "a call names its session in {SESSION_HEADER}, as Watch gave it"
                ))
            })?;
        self.daemon
            .client(id)
            .filter(|client| client.caller == caller)
            .ok_or_else(|| Status::failed_precondition("no such session: Watch opens one"))
    }

    /// Carries out the request `body` makes of the reply to `client`'s call, where blocking is
    /// fine, and waits for its answer: what the daemon refused at once, or what the reply was
    /// answered with.
    async fn ask<T: Send + 'static>(
        &self,
        client: Arc<Client>,
        body: impl FnOnce(Reply<T>) -> Result<RequestBody, Status>,
    ) -> Result<T, Status> {
        let (answer, answered) = oneshot::channel();
        let body = body(Reply::new(Arc::clone(&client), answer))?;
        let daemon = Arc::clone(&self.daemon);
        let asked = koyo_rpc::call::blocking(move || daemon.request(&client, body)).await?;
        asked.map_err(|error| refusal(&error))?;
        match answered.await {
            Ok(answer) => answer.map_err(|error| refusal(&error)),
            Err(_unanswered) => Err(refusal(&unanswered())),
        }
    }

    /// A session for `request`'s caller, as its `Watch` says: its stream of events, the welcome
    /// first.
    fn session(&self, request: Request<pb::WatchRequest>) -> Result<Events, Status> {
        if self.daemon.is_stopping() {
            return Err(Status::unavailable("the terminal daemon is stopping"));
        }
        let caller = Caller::of(&self.origin, request.metadata())?;
        let hello = Hello::try_from(request.into_inner())?;
        let reach = match &caller {
            Caller::Here | Caller::Device(_) => TermReach::Daemon,
            Caller::Container(name) => {
                TermReach::Worktree(Held::named(&self.daemon.host.places, name))
            }
        };
        let id = self.daemon.next_client_id();
        let release = self.daemon.host.release;
        let (client, mut events) = Client::new(id, (caller, reach), hello, |actor| Welcome {
            session: format!("{id:x}"),
            actor: actor.clone(),
            release: release.to_owned(),
            daemon_version: DAEMON_VERSION,
        });
        log::info!(
            "client {id} is {} ({} pid {}, Koyo {})",
            client.actor.id,
            client.hello.name,
            client.hello.pid,
            client.hello.release
        );
        self.daemon.add_client(Arc::clone(&client));
        let daemon = Arc::clone(&self.daemon);
        events.on_drop(move || {
            daemon.remove_client(&client);
            log::info!("client {id} left");
        });
        Ok(events)
    }

    /// Shows the terminal the stream's first message names, in a view of its own on a lane of
    /// its own, and hands what the client types and sizes on it to the terminal.
    async fn show(
        &self,
        request: Request<Streaming<pb::AttachRequest>>,
    ) -> Result<LaneStream, Status> {
        let client = self.client(&request)?;
        let mut typed = request.into_inner();
        let Some(pb::attach_request::Kind::Start(start)) =
            typed.message().await?.and_then(|first| first.kind)
        else {
            return Err(Status::invalid_argument(
                "an attach's first message names its terminal",
            ));
        };
        let handle = Handle(start.handle);
        let options = AttachOptions {
            size: start.size.map(TryInto::try_into).transpose()?,
            mode: attach_mode(start.mode)?,
            since: start.since_offset,
            lead: start.lead,
        };
        let (lane, mut stream) = outbound::lane(self.daemon.next_lane_id());
        let daemon = Arc::clone(&self.daemon);
        let (gone, shown, on) = (Arc::clone(&client), handle.clone(), Arc::clone(&lane));
        stream.on_drop(move || daemon.detached(&gone, &shown, &on));
        let (shown, on) = (handle.clone(), Arc::clone(&lane));
        self.ask(Arc::clone(&client), |reply| {
            Ok(RequestBody::Attach {
                handle: shown,
                options,
                lane: on,
                reply,
            })
        })
        .await?;
        let daemon = Arc::clone(&self.daemon);
        tokio::spawn(async move { type_into(&daemon, &client, (&handle, &lane), typed).await });
        Ok(stream)
    }
}

/// Hands what the client types and how it sizes its view on its attach stream to the
/// terminal, until it says no more; a second start ends the stream.
async fn type_into(
    daemon: &Daemon,
    client: &Arc<Client>,
    (handle, lane): (&Handle, &Arc<Lane>),
    mut typed: Streaming<pb::AttachRequest>,
) {
    use pb::attach_request::Kind;
    while let Ok(Some(message)) = typed.message().await {
        match message.kind {
            Some(Kind::Input(bytes)) => daemon.input(client, (handle, lane), bytes),
            Some(Kind::Paste(text)) => daemon.paste(client, (handle, lane), text),
            Some(Kind::Resize(size)) => match Size::try_from(size) {
                Ok(size) => daemon.resize(client, (handle, lane), size),
                Err(invalid) => {
                    lane.refused(&ProtocolError::new(ErrorCode::InvalidArgument, invalid.0));
                }
            },
            Some(Kind::Lead(_)) => daemon.lead(client, (handle, lane)),
            Some(Kind::Start(_)) => {
                lane.fail(Status::invalid_argument(
                    "an attach names its terminal once, in its first message",
                ));
                return;
            }
            None => log::debug!("client {} sent nothing this daemon reads", client.id),
        }
    }
}
