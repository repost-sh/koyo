//! A test's client of a gateway's own socket, `koyo.gateway.v1.GatewayService`: the generated
//! client on the gRPC runtime, each call waited for in turn, as a test reads best, a refusal read
//! as the `Failure` it carries.

use std::net::SocketAddr;
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use koyo_gateway_control::contents::PIECE;
use koyo_gateway_control::{Bytes, DeviceId, GatewayDir, Key, Kind, Record, Secret, Sha256};
use koyo_pool_api::convert::{key_bytes, refused};
use koyo_pool_api::failure::Failure;
use koyo_pool_api::local::{Code, Member, Snapshot, Status};
use koyo_proto::gateway::v1 as gw;
use koyo_proto::gateway::v1::gateway_service_client::GatewayServiceClient;
use koyo_proto::pool::v1 as pb;
use tokio::runtime::Runtime;
use tonic::transport::Channel;

/// A client of a gateway's socket.
pub struct Client {
    client: GatewayServiceClient<Channel>,
    runtime: &'static Runtime,
}

/// What a join came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Joined {
    pub members: usize,
    pub joined: bool,
}

/// What a write puts.
#[derive(Clone, Copy)]
pub enum Writing<'a> {
    Bytes(&'a Bytes),
    Contents {
        contents: &'a [u8],
        executable: bool,
    },
    Removed,
}

/// A change to the records a client follows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Followed {
    Taken(Vec<Record>),
    Dropped(Vec<Key>),
}

impl Client {
    /// A client of the gateway in `dir`.
    pub fn connect(dir: &GatewayDir) -> std::io::Result<Client> {
        Ok(Client::over(koyo_daemon::connect(&dir.socket())?))
    }

    /// A client over `stream`, a connection to a gateway's socket.
    pub fn over(stream: UnixStream) -> Client {
        let runtime = koyo_rpc::runtime().unwrap();
        let (channel, _) = runtime.block_on(koyo_rpc::channel::on(stream)).unwrap();
        Client {
            client: GatewayServiceClient::new(channel),
            runtime,
        }
    }

    pub fn status(&mut self) -> Result<Status, Failure> {
        let answer = self
            .runtime
            .block_on(self.client.get_status(gw::GetStatusRequest {}));
        let status = answer
            .map_err(|status| refused(&status))?
            .into_inner()
            .status;
        Ok(status.unwrap().try_into().unwrap())
    }

    pub fn pool(&mut self) -> Result<Vec<Member>, Failure> {
        let answer = self
            .runtime
            .block_on(self.client.list_members(gw::ListMembersRequest {}));
        let members = answer
            .map_err(|status| refused(&status))?
            .into_inner()
            .members;
        Ok(members
            .into_iter()
            .map(|member| member.try_into().unwrap())
            .collect())
    }

    pub fn mint_code(&mut self, lifetime: Duration) -> Result<Code, Failure> {
        let asked = gw::MintCodeRequest {
            lifetime_ms: u64::try_from(lifetime.as_millis()).unwrap(),
        };
        let answer = self.runtime.block_on(self.client.mint_code(asked));
        let code = answer.map_err(|status| refused(&status))?.into_inner().code;
        Ok(code.unwrap().try_into().unwrap())
    }

    pub fn join(
        &mut self,
        address: SocketAddr,
        secret: Secret,
        follows: bool,
    ) -> Result<Joined, Failure> {
        let asked = gw::JoinPoolRequest {
            address: address.to_string(),
            secret: secret.digits(),
            follows,
        };
        let answer = self.runtime.block_on(self.client.join_pool(asked));
        let joined = answer.map_err(|status| refused(&status))?.into_inner();
        Ok(Joined {
            members: joined.members as usize,
            joined: joined.joined,
        })
    }

    pub fn remove(&mut self, device: DeviceId) -> Result<(), Failure> {
        let asked = gw::RemoveDeviceRequest {
            device: key_bytes(&device),
        };
        let answer = self.runtime.block_on(self.client.remove_device(asked));
        answer.map(drop).map_err(|status| refused(&status))
    }

    pub fn stay_awake(&mut self, on: bool) -> Result<(), Failure> {
        let answer = self
            .runtime
            .block_on(self.client.set_stay_awake(gw::SetStayAwakeRequest { on }));
        answer.map(drop).map_err(|status| refused(&status))
    }

    /// Writes the record of `key`, as `writing` says: the record held of it then.
    pub fn write(&mut self, key: Key, writing: Writing<'_>) -> Result<Record, Failure> {
        use gw::put::Kind as Put;
        use gw::write_records_request::Kind as Sent;
        let (put, pieces): (Put, Vec<Vec<u8>>) = match writing {
            Writing::Bytes(bytes) => (Put::Bytes(bytes.as_slice().to_vec().into()), Vec::new()),
            Writing::Removed => (Put::Removed(pb::Removed {}), Vec::new()),
            Writing::Contents {
                contents,
                executable,
            } => (
                Put::Contents(gw::PutContents {
                    size: contents.len() as u64,
                    executable,
                }),
                contents.chunks(PIECE).map(<[u8]>::to_vec).collect(),
            ),
        };
        let page = gw::Writes {
            writes: vec![gw::Write {
                key: Some(key.into()),
                put: Some(gw::Put { kind: Some(put) }),
            }],
            last: true,
        };
        let sent = std::iter::once(Sent::Writes(page))
            .chain(pieces.into_iter().map(|piece| Sent::Piece(piece.into())))
            .map(|kind| gw::WriteRecordsRequest { kind: Some(kind) });
        let mut held = self.runtime.block_on(async {
            let answer = self.client.write_records(tokio_stream::iter(sent)).await;
            let mut pages = answer.map_err(|status| refused(&status))?.into_inner();
            let mut held = Vec::new();
            while let Some(page) = pages.message().await.map_err(|status| refused(&status))? {
                held.extend(page.records);
            }
            Ok::<_, Failure>(held)
        })?;
        Ok(held.remove(0).try_into().unwrap())
    }

    /// The records of `kind` held.
    pub fn records(&mut self, kind: &Kind) -> Result<Vec<Record>, Failure> {
        let asked = gw::ListRecordsRequest {
            kind: kind.to_string(),
        };
        self.runtime.block_on(async {
            let answer = self.client.list_records(asked).await;
            let mut pages = answer.map_err(|status| refused(&status))?.into_inner();
            let mut held = Vec::new();
            while let Some(page) = pages.message().await.map_err(|status| refused(&status))? {
                held.extend(
                    page.records
                        .into_iter()
                        .map(|record| record.try_into().unwrap()),
                );
            }
            Ok(held)
        })
    }

    /// Follows the records of `kinds`: those held now, then each change, on a thread of its own.
    pub fn follow(&mut self, kinds: &[Kind]) -> Result<(Vec<Record>, Receiver<Followed>), Failure> {
        use gw::follow_records_response::Kind as Heard;
        let asked = gw::FollowRecordsRequest {
            kinds: kinds.iter().map(ToString::to_string).collect(),
        };
        let answer = self.runtime.block_on(self.client.follow_records(asked));
        let mut heard = answer.map_err(|status| refused(&status))?.into_inner();
        let mut now = Vec::new();
        loop {
            let message = self.runtime.block_on(heard.message()).unwrap().unwrap();
            let Some(Heard::Held(page)) = message.kind else {
                panic!("the follow didn't begin with the records held: {message:?}");
            };
            now.extend(
                page.records
                    .into_iter()
                    .map(|record| record.try_into().unwrap()),
            );
            if page.last {
                break;
            }
        }
        let (told, changes) = channel();
        let runtime = self.runtime;
        std::thread::spawn(move || {
            while let Ok(Some(message)) = runtime.block_on(heard.message()) {
                let followed = match message.kind.unwrap() {
                    Heard::Taken(taken) => Followed::Taken(
                        taken
                            .records
                            .into_iter()
                            .map(|record| record.try_into().unwrap())
                            .collect(),
                    ),
                    Heard::Dropped(dropped) => Followed::Dropped(
                        dropped
                            .keys
                            .into_iter()
                            .map(|key| key.try_into().unwrap())
                            .collect(),
                    ),
                    Heard::Held(page) => panic!("records held came after the last page: {page:?}"),
                };
                if told.send(followed).is_err() {
                    return;
                }
            }
        });
        Ok((now, changes))
    }

    /// The contents `sha256`, written to `into`.
    pub fn contents(&mut self, sha256: Sha256, into: &mut Vec<u8>) -> Result<(), Failure> {
        use gw::read_contents_response::Kind as Read;
        let asked = gw::ReadContentsRequest {
            sha256: sha256.as_bytes().to_vec().into(),
        };
        self.runtime.block_on(async {
            let answer = self.client.read_contents(asked).await;
            let mut read = answer.map_err(|status| refused(&status))?.into_inner();
            let Some(Read::Size(size)) = read.message().await.unwrap().unwrap().kind else {
                panic!("the contents didn't start with their size");
            };
            while let Some(message) = read.message().await.map_err(|status| refused(&status))? {
                let Some(Read::Piece(piece)) = message.kind else {
                    panic!("a second size came among the pieces");
                };
                into.extend_from_slice(&piece);
            }
            assert_eq!(into.len() as u64, size);
            Ok(())
        })
    }

    /// The gateway's state now, then each change, on a thread of its own.
    pub fn watch(&mut self) -> Result<Receiver<Snapshot>, Failure> {
        let answer = self
            .runtime
            .block_on(self.client.follow_gateway(gw::FollowGatewayRequest {}));
        let mut snapshots = answer.map_err(|status| refused(&status))?.into_inner();
        let (told, heard) = channel();
        let runtime = self.runtime;
        std::thread::spawn(move || {
            while let Ok(Some(snapshot)) = runtime.block_on(snapshots.message()) {
                if told.send(snapshot.try_into().unwrap()).is_err() {
                    return;
                }
            }
        });
        Ok(heard)
    }
}
