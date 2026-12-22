//! Devices of the tests' own that speak the front door by hand, to do what a gateway never does:
//! say anything of any device, send a host any pool or records, keep no records as a phone does,
//! or hold a connection open and let it go silent. Each proves its own key in the handshake, as
//! every device does; what it says after is the test's.

use std::net::SocketAddr;
use std::sync::mpsc::{Receiver, channel};

use koyo_gateway_control::{
    Description, DeviceId, Entry, KeyPair, Pool, Record, Secret, Signature, Signer, System, random,
};
use koyo_pool_api::joining::{self, JoinError, Joined, Session};
use koyo_proto::pool::v1 as pb;
use koyo_proto::pool::v1::pool_service_client::PoolServiceClient;
use koyo_rpc::channel::Ended;
use koyo_rpc::tls::{self, DialError, Dialed, Expect, Identity};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tonic::Status;
use tonic::transport::Channel;

use super::{Host, WAIT};

/// A device that speaks the front door as a phone does; or, `keeping_records`, as a gateway does;
/// or, `listening_at` an address, as a gateway says it does.
pub struct Device {
    key: KeyPair,
    identity: Identity,
    /// Where it says its gateway listens; `None` for a phone.
    listens: Option<SocketAddr>,
    /// Whether its exchanges say it keeps the pool's records; a phone doesn't.
    keeps_records: bool,
}

impl Device {
    pub fn new() -> Device {
        let key = KeyPair::from_seed(&random().unwrap()).unwrap();
        let identity = Identity::from_pkcs8(key.pkcs8()).unwrap();
        Device {
            key,
            identity,
            listens: None,
            keeps_records: false,
        }
    }

    /// A device that keeps the pool's records, as a gateway does, and listens nowhere, as a
    /// gateway with no network.
    pub fn keeping_records() -> Device {
        Device {
            keeps_records: true,
            ..Device::new()
        }
    }

    pub fn listening_at(address: SocketAddr) -> Device {
        Device {
            listens: Some(address),
            ..Device::keeping_records()
        }
    }

    pub fn identity(&self) -> &Identity {
        &self.identity
    }

    /// Its word on itself, signed: listening at `address`, on this build's system, at `at`.
    pub fn says(&self, address: Option<SocketAddr>, at: u64) -> Entry {
        let description = Description {
            name: "device".parse().unwrap(),
            address,
            system: System::THIS,
            build: super::build(),
        };
        Entry::signed(self, description, at)
    }

    /// Its pool of one: itself, as it says it.
    pub fn pool(&self) -> Pool {
        Pool::of_one(self.device(), self.says(self.listens, 1))
    }

    /// Joins `host`'s pool with a code it shows now.
    pub fn join(&self, host: &Host) -> Joined {
        let code = host.code();
        self.join_at(code.address, code.secret).unwrap()
    }

    /// Joins the pool of the gateway at `address` with `secret`, as a phone joins.
    pub fn join_at(&self, address: SocketAddr, secret: Secret) -> Result<Joined, JoinError> {
        koyo_rpc::runtime().unwrap().block_on(async {
            let dialed = tls::dial(address, &self.identity, Expect::Any).await;
            let dialed =
                dialed.map_err(|error| JoinError::Ended(Status::unavailable(error.to_string())))?;
            let session = Session {
                joiner: self.device(),
                host: DeviceId::from_bytes(dialed.peer),
                exporter: dialed.exporter,
            };
            let (requests, asked) = mpsc::channel(4);
            let mut client = PoolServiceClient::new(dialed.channel);
            let answered = client
                .join(ReceiverStream::new(asked))
                .await
                .map_err(JoinError::Ended)?;
            let anywhere = |_| true;
            let joining = joining::join(
                &session,
                secret,
                self.pool(),
                &anywhere,
                requests,
                answered.into_inner(),
            );
            koyo_rpc::call::within(WAIT, joining).await.unwrap()
        })
    }

    /// Dials `host`'s front door, pinning its key.
    pub fn dial(&self, host: &Host) -> Result<Dialed, DialError> {
        let expect = Expect::Key(*host.device().as_bytes());
        koyo_rpc::runtime()
            .unwrap()
            .block_on(tls::dial(host.address(), &self.identity, expect))
    }

    /// Opens an exchange with the host whose key is `host` through `address`, which reaches it
    /// another way than its own address, its opening saying its own pool.
    pub fn exchange_through(&self, address: SocketAddr, host: DeviceId) -> Exchange {
        let expect = Expect::Key(*host.as_bytes());
        let dialing = tls::dial(address, &self.identity, expect);
        let dialed = koyo_rpc::runtime().unwrap().block_on(dialing).unwrap();
        Exchange::open(dialed, self.pool(), self.keeps_records)
    }

    /// Opens an exchange with `host` on a connection of its own, its opening saying `pool`.
    pub fn exchange_with(&self, host: &Host, pool: Pool) -> Exchange {
        let dialed = self.dial(host).unwrap();
        Exchange::open(dialed, pool, self.keeps_records)
    }

    /// Opens an exchange with `host`, its opening saying its own pool.
    pub fn exchange(&self, host: &Host) -> Exchange {
        self.exchange_with(host, self.pool())
    }
}

impl Signer for Device {
    fn device(&self) -> DeviceId {
        self.key.device()
    }

    fn sign(&self, message: &[u8]) -> Signature {
        self.key.sign(message)
    }
}

/// What a host said on an exchange.
#[derive(Debug)]
pub enum Heard {
    Pool(Pool),
    Records {
        records: Vec<Record>,
        last: bool,
    },
    /// Its app started.
    AppStarted,
    /// The exchange ended, with what the host's last word said.
    Ended(Result<(), Status>),
}

/// An exchange a test device runs with a host, as the caller.
pub struct Exchange {
    requests: mpsc::Sender<pb::ExchangeRequest>,
    heard: Receiver<Heard>,
    pub channel: Channel,
    pub ended: Ended,
}

impl Exchange {
    fn open(dialed: Dialed, pool: Pool, keeps_records: bool) -> Exchange {
        let runtime = koyo_rpc::runtime().unwrap();
        let (requests, asked) = mpsc::channel(64);
        let opening = pb::Opening {
            pool: Some(pool.into()),
            keeps_records,
        };
        let opening = pb::ExchangeRequest {
            kind: Some(pb::exchange_request::Kind::Opening(opening)),
        };
        requests.try_send(opening).unwrap();
        let mut client = PoolServiceClient::new(dialed.channel.clone());
        let (told, heard) = channel();
        runtime.spawn(async move {
            let mut answers = match client.exchange(ReceiverStream::new(asked)).await {
                Ok(answer) => answer.into_inner(),
                Err(status) => return drop(told.send(Heard::Ended(Err(status)))),
            };
            loop {
                let heard = match answers.message().await {
                    Ok(Some(answer)) => match answer.kind.unwrap() {
                        pb::exchange_response::Kind::Pool(pool) => {
                            Heard::Pool(pool.try_into().unwrap())
                        }
                        pb::exchange_response::Kind::Records(page) => Heard::Records {
                            records: page
                                .records
                                .into_iter()
                                .map(|record| record.try_into().unwrap())
                                .collect(),
                            last: page.last,
                        },
                        pb::exchange_response::Kind::AppStarted(_) => Heard::AppStarted,
                    },
                    Ok(None) => Heard::Ended(Ok(())),
                    Err(status) => Heard::Ended(Err(status)),
                };
                let ended = matches!(heard, Heard::Ended(_));
                if told.send(heard).is_err() || ended {
                    return;
                }
            }
        });
        Exchange {
            requests,
            heard,
            channel: dialed.channel,
            ended: dialed.ended,
        }
    }

    /// Sends `pool`, as a change.
    pub fn send_pool(&self, pool: Pool) {
        self.send(pb::exchange_request::Kind::Pool(pool.into()));
    }

    /// Sends `records`, as one page, the last of its set.
    pub fn send_records(&self, records: Vec<Record>) {
        let page = pb::RecordsPage {
            records: records.into_iter().map(Into::into).collect(),
            last: true,
        };
        self.send(pb::exchange_request::Kind::Records(page));
    }

    fn send(&self, kind: pb::exchange_request::Kind) {
        let request = pb::ExchangeRequest { kind: Some(kind) };
        koyo_rpc::runtime()
            .unwrap()
            .block_on(self.requests.send(request))
            .unwrap();
    }

    /// What the host said next, within [`WAIT`].
    pub fn next(&self) -> Heard {
        self.heard
            .recv_timeout(WAIT)
            .unwrap_or_else(|error| panic!("the host said nothing more within {WAIT:?}: {error}"))
    }

    /// The host's opening: its pool, then, when the caller keeps them, its records to the last
    /// page.
    pub fn opening(&self, keeps_records: bool) -> (Pool, Vec<Record>) {
        let Heard::Pool(pool) = self.next() else {
            panic!("the exchange didn't open with the host's pool");
        };
        let mut records = Vec::new();
        if keeps_records {
            loop {
                let Heard::Records {
                    records: page,
                    last,
                } = self.next()
                else {
                    panic!("the host's records didn't follow its pool");
                };
                records.extend(page);
                if last {
                    break;
                }
            }
        }
        (pool, records)
    }
}
