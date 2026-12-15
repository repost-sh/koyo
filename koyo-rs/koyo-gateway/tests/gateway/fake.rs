//! A member whose gateway is the test's own: a front door of its own on loopback, which takes
//! the exchange a host opens to it and says nothing on it, and answers each read of contents with
//! the bytes it's told to, whatever was asked for.

use std::pin::Pin;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioIo};
use koyo_gateway_control::contents::PIECE;
use koyo_proto::pool::v1 as pb;
use koyo_proto::pool::v1::pool_service_server::{PoolService, PoolServiceServer};
use koyo_rpc::tls::{self, PoolPeers};
use tokio::net::TcpListener;
use tokio_stream::Stream;
use tonic::service::Routes;
use tonic::{Request, Response, Status, Streaming};
use tower::ServiceExt as _;

use super::by_hand::Device;
use super::{Host, WAIT};

type Answers<T> = Pin<Box<dyn Stream<Item = Result<T, Status>> + Send>>;

/// A member of the test's own, serving its front door.
pub struct FakeHost {
    pub device: Device,
    serving: Arc<Mutex<Vec<u8>>>,
    /// A word each time a read of contents was answered.
    read: Receiver<()>,
}

impl FakeHost {
    /// Joins `host`'s pool, saying its gateway listens where its front door does, which answers
    /// each read of contents with `serving`.
    pub fn join(host: &Host, serving: Vec<u8>) -> FakeHost {
        let runtime = koyo_rpc::runtime().unwrap();
        let listener = runtime.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
        let device = Device::listening_at(listener.local_addr().unwrap());
        let config = tls::server_config(device.identity(), PoolPeers::new(|_| false)).unwrap();
        let config = Arc::new(config);
        let serving = Arc::new(Mutex::new(serving));
        let (told, read) = channel();
        let service = Fake {
            serving: Arc::clone(&serving),
            told: Mutex::new(told),
        };
        let routes = Routes::new(PoolServiceServer::new(service));
        runtime.spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let (config, routes) = (Arc::clone(&config), routes.clone());
                tokio::spawn(async move {
                    let Ok(inbound) = tls::accept(tcp, &config).await else {
                        return;
                    };
                    let (stream, _) = inbound.into_parts();
                    let builder = hyper::server::conn::http2::Builder::new(TokioExecutor::new());
                    let service = service_fn(move |request| routes.clone().oneshot(request));
                    let _ = builder
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });
        device.join(host);
        FakeHost {
            device,
            serving,
            read,
        }
    }

    /// Answers each read of contents with `bytes` from now on.
    pub fn serve(&self, bytes: Vec<u8>) {
        *self.serving.lock().unwrap() = bytes;
    }

    /// Waits until a read of contents was answered.
    pub fn read(&self) {
        self.read.recv_timeout(WAIT).unwrap_or_else(|error| {
            panic!("no read of contents reached the test's member: {error}")
        });
    }
}

struct Fake {
    serving: Arc<Mutex<Vec<u8>>>,
    told: Mutex<Sender<()>>,
}

#[tonic::async_trait]
impl PoolService for Fake {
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
        Err(Status::unimplemented("the test's member shows no code"))
    }

    async fn remove_device(
        &self,
        _: Request<pb::RemoveDeviceRequest>,
    ) -> Result<Response<pb::RemoveDeviceResponse>, Status> {
        Err(Status::unimplemented("the test's member removes no one"))
    }

    async fn read_contents(
        &self,
        _: Request<pb::ReadContentsRequest>,
    ) -> Result<Response<Self::ReadContentsStream>, Status> {
        use pb::read_contents_response::Kind;
        let bytes = self.serving.lock().unwrap().clone();
        let size = std::iter::once(Kind::Size(bytes.len() as u64));
        let pieces = bytes
            .chunks(PIECE)
            .map(|piece| Kind::Piece(piece.to_vec().into()));
        let said: Vec<_> = size
            .chain(pieces)
            .map(|kind| Ok(pb::ReadContentsResponse { kind: Some(kind) }))
            .collect();
        let _ = self.told.lock().unwrap().send(());
        Ok(Response::new(Box::pin(tokio_stream::iter(said))))
    }

    async fn update(
        &self,
        _: Request<pb::UpdateRequest>,
    ) -> Result<Response<Self::UpdateStream>, Status> {
        Err(Status::unimplemented("the test's member doesn't update"))
    }
}
