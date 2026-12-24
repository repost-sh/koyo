//! A host of the tests' own: a front door on loopback which serves the pool's exchange and the
//! health service, as a gateway does, and the network between it and the phone, where a
//! connection can be cut, go silent as one a phone slept through does, or not be made at all.

use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto::Builder;
use hyper_util::service::TowerToHyperService;
use koyo_pool_api::KeyPair;
use koyo_proto::pool::v1 as pb;
use koyo_proto::pool::v1::pool_service_server::{PoolService, PoolServiceServer};
use koyo_rpc::tls::{self, Identity, PoolPeers};
use tokio::io::copy_bidirectional;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio_stream::Stream;
use tonic::service::Routes;
use tonic::{Request, Response, Status, Streaming};

type Answers<T> = Pin<Box<dyn Stream<Item = Result<T, Status>> + Send>>;

/// What the network does to the connections made on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Crossing {
    /// Carries them.
    Carried,
    /// Ends them, both ends told.
    Cut,
    /// Carries nothing more on them, and tells neither end.
    Silent,
}

/// A host's front door, and the network the phone reaches it through.
pub struct Door {
    /// Where the phone reaches it.
    pub address: SocketAddr,
    /// What becomes of the connections made so far, and of none made after.
    crossing: watch::Sender<Crossing>,
    /// Whether a connection can be made.
    open: watch::Sender<bool>,
    /// How many were ended as they were made.
    refused: Arc<AtomicUsize>,
}

impl Door {
    /// The front door of the host whose key `key` is.
    pub fn of(key: &KeyPair) -> Door {
        let runtime = koyo_rpc::runtime().unwrap();
        let _entered = runtime.enter();
        let bind = || runtime.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
        let (door, network) = (bind(), bind());
        let (at, address) = (door.local_addr().unwrap(), network.local_addr().unwrap());
        runtime.spawn(serve(door, Identity::from_pkcs8(key.pkcs8()).unwrap()));
        let (crossing, open) = (
            watch::Sender::new(Crossing::Carried),
            watch::Sender::new(true),
        );
        let refused = Arc::<AtomicUsize>::default();
        let network = Network {
            listener: network,
            door: at,
            crossing: crossing.clone(),
            open: open.clone(),
            refused: Arc::clone(&refused),
        };
        runtime.spawn(network.carry());
        Door {
            address,
            crossing,
            open,
            refused,
        }
    }

    /// Ends every connection made so far.
    pub fn cut(&self) {
        self.crossing.send_replace(Crossing::Cut);
    }

    /// Loses every connection made so far, telling neither end.
    pub fn silence(&self) {
        self.crossing.send_replace(Crossing::Silent);
    }

    /// Lets connections be made from now on, or ends each as it's made.
    pub fn open(&self, open: bool) {
        self.open.send_replace(open);
    }

    /// Whether a connection was ended as it was made.
    pub fn refused(&self) -> bool {
        self.refused.load(Ordering::Acquire) > 0
    }
}

/// The network's own half: where the phone's connections come, and where they go.
struct Network {
    listener: TcpListener,
    door: SocketAddr,
    crossing: watch::Sender<Crossing>,
    open: watch::Sender<bool>,
    refused: Arc<AtomicUsize>,
}

impl Network {
    /// Carries each connection it takes to the door, as `crossing` says from then on.
    async fn carry(self) {
        while let Ok((mut phone, _)) = self.listener.accept().await {
            if !*self.open.borrow() {
                self.refused.fetch_add(1, Ordering::AcqRel);
                continue;
            }
            let (door, mut crossed) = (self.door, self.crossing.subscribe());
            tokio::spawn(async move {
                let mut host = TcpStream::connect(door).await.unwrap();
                tokio::select! {
                    _ = copy_bidirectional(&mut phone, &mut host) => {}
                    _ = crossed.changed() => {
                        if *crossed.borrow() == Crossing::Silent {
                            std::future::pending::<()>().await;
                        }
                    }
                }
            });
        }
    }
}

/// Serves each connection `door` takes as the host `identity` is.
async fn serve(door: TcpListener, identity: Identity) {
    let config = Arc::new(tls::server_config(&identity, PoolPeers::new(|_| false)).unwrap());
    while let Ok((tcp, _)) = door.accept().await {
        let config = Arc::clone(&config);
        tokio::spawn(async move {
            let Ok(inbound) = tls::accept(tcp, &config).await else {
                return;
            };
            let (_reporter, health) = tonic_health::server::health_reporter();
            let routes = Routes::new(PoolServiceServer::new(Pools)).add_service(health);
            let service = TowerToHyperService::new(routes.prepare());
            let _ = Builder::new(TokioExecutor::new())
                .http2_only()
                .serve_connection(TokioIo::new(inbound.stream), service)
                .await;
        });
    }
}

/// The pool's calls as the host answers them: an exchange it says nothing on.
struct Pools;

#[tonic::async_trait]
impl PoolService for Pools {
    type ExchangeStream = Answers<pb::ExchangeResponse>;
    type JoinStream = Answers<pb::JoinResponse>;
    type ReadContentsStream = Answers<pb::ReadContentsResponse>;
    type UpdateStream = Answers<pb::UpdateResponse>;

    async fn exchange(
        &self,
        _: Request<Streaming<pb::ExchangeRequest>>,
    ) -> Result<Response<Self::ExchangeStream>, Status> {
        Ok(Response::new(Box::pin(tokio_stream::pending())))
    }

    async fn join(
        &self,
        _: Request<Streaming<pb::JoinRequest>>,
    ) -> Result<Response<Self::JoinStream>, Status> {
        Err(Status::unimplemented("the tests' host shows no code"))
    }

    async fn remove_device(
        &self,
        _: Request<pb::RemoveDeviceRequest>,
    ) -> Result<Response<pb::RemoveDeviceResponse>, Status> {
        Err(Status::unimplemented("the tests' host removes no one"))
    }

    async fn read_contents(
        &self,
        _: Request<pb::ReadContentsRequest>,
    ) -> Result<Response<Self::ReadContentsStream>, Status> {
        Err(Status::unimplemented("the tests' host keeps no contents"))
    }

    async fn update(
        &self,
        _: Request<pb::UpdateRequest>,
    ) -> Result<Response<Self::UpdateStream>, Status> {
        Err(Status::unimplemented("the tests' host doesn't update"))
    }
}
